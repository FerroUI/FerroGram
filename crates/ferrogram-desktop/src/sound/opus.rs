//! Opus in an Ogg file, as voice messages of Telegram are. macOS takes the same packets in a Core
//! Audio file and Windows in a WebM file, so they are carried over as they are: nothing is decoded,
//! and nothing gets worse.

/// Opus counts its time in samples of 48 kHz, whatever was recorded.
pub const RATE: u32 = 48_000;
pub struct Sound {
    pub channels: u8,
    /// The samples before the sound starts.
    pub lead: u16,
    /// The samples to hear.
    pub length: u64,
    pub packets: Vec<Vec<u8>>,
}

impl Sound {
    /// What a decoder is told first (RFC 7845, section 5.1).
    pub fn head(&self) -> Vec<u8> {
        let mut head = b"OpusHead\x01".to_vec();
        head.push(self.channels);
        head.extend(self.lead.to_le_bytes());
        head.extend(RATE.to_le_bytes());
        head.extend([0; 3]);
        head
    }
}

/// The samples of a packet, which its first two bytes tell (RFC 6716, section 3.1).
pub fn samples(packet: &[u8]) -> u32 {
    let Some(&first) = packet.first() else { return 0 };
    let setting = u32::from(first >> 3);
    let frame = match setting {
        0..12 => [480, 960, 1920, 2880][(setting & 3) as usize],
        12..16 => [480, 960][(setting & 1) as usize],
        _ => [120, 240, 480, 960][(setting & 3) as usize],
    };
    let frames = match first & 3 {
        0 => 1,
        1 | 2 => 2,
        _ => packet.get(1).map_or(0, |count| u32::from(count & 63)),
    };
    frame * frames
}

/// The check of an Ogg page: 0x04C11DB7, the highest bit first.
#[cfg(any(test, target_os = "macos"))]
fn check(page: &[u8]) -> u32 {
    page.iter().fold(0, |sum, &byte| {
        (0..8).fold(sum ^ (u32::from(byte) << 24), |sum, _| (sum << 1) ^ if sum >> 31 == 1 { 0x04C1_1DB7 } else { 0 })
    })
}

pub fn read_ogg(bytes: &[u8]) -> Option<Sound> {
    let (mut packets, mut packet, mut end, mut at) = (Vec::new(), Vec::new(), 0, 0);
    while let Some(head) = bytes.get(at..at + 27).filter(|head| head.starts_with(b"OggS")) {
        let position = u64::from_le_bytes(head[6..14].try_into().ok()?);
        let sizes = bytes.get(at + 27..at + 27 + usize::from(head[26]))?;
        at += 27 + sizes.len();
        for &size in sizes {
            // A file that is cut off is heard as far as it goes.
            let Some(part) = bytes.get(at..at + usize::from(size)) else { break };
            packet.extend_from_slice(part);
            at += part.len();
            if size < 255 {
                packets.push(std::mem::take(&mut packet));
            }
        }
        if position != u64::MAX {
            end = position;
        }
    }
    let mut packets = packets.into_iter();
    let head = packets.next().filter(|head| head.starts_with(b"OpusHead") && head.len() >= 19)?;
    // One stream of one or two channels: everything else has a table that says which is which.
    if head[18] != 0 || !(1..=2).contains(&head[9]) {
        return None;
    }
    packets.next().filter(|tags| tags.starts_with(b"OpusTags"))?;
    let packets: Vec<_> = packets.filter(|packet| samples(packet) > 0).collect();
    let lead = u16::from_le_bytes([head[10], head[11]]);
    let all: u64 = packets.iter().map(|packet| u64::from(samples(packet))).sum();
    let heard = all.saturating_sub(u64::from(lead));
    let length = match end.saturating_sub(u64::from(lead)) {
        0 => heard,
        length => length.min(heard),
    };
    (!packets.is_empty()).then_some(Sound { channels: head[9], lead, length, packets })
}

#[cfg(any(test, target_os = "macos"))]
pub fn write_ogg(sound: &Sound) -> Vec<u8> {
    let mut file = Vec::new();
    let mut number = 0_u32;
    let mut page = |kind: u8, position: u64, packets: &[Vec<u8>]| {
        let start = file.len();
        file.extend(b"OggS\0");
        file.push(kind);
        file.extend(position.to_le_bytes());
        file.extend(u32::from_le_bytes(*b"Opus").to_le_bytes());
        file.extend(number.to_le_bytes());
        file.extend([0; 4]);
        number += 1;
        let sizes: Vec<u8> = packets.iter().flat_map(|packet| sizes(packet.len())).collect();
        file.push(sizes.len() as u8);
        file.extend(sizes);
        packets.iter().for_each(|packet| file.extend(packet));
        let sum = check(&file[start..]);
        file[start + 22..start + 26].copy_from_slice(&sum.to_le_bytes());
    };
    page(2, 0, &[sound.head()]);
    let mut tags = b"OpusTags".to_vec();
    tags.extend(9_u32.to_le_bytes());
    tags.extend(b"FerroGram");
    tags.extend(0_u32.to_le_bytes());
    page(0, 0, &[tags]);

    let (mut from, mut position) = (0, 0);
    while from < sound.packets.len() {
        // A page holds a second, and no more than 255 sizes.
        let (mut to, mut entries, mut time) = (from, 0, 0);
        while let Some(packet) = sound.packets.get(to) {
            entries += packet.len() / 255 + 1;
            if to > from && (entries > 255 || time >= RATE) {
                break;
            }
            time += samples(packet);
            to += 1;
        }
        position += u64::from(time);
        let last = to == sound.packets.len();
        let end = if last { position.min(u64::from(sound.lead) + sound.length) } else { position };
        page(if last { 4 } else { 0 }, end, &sound.packets[from..to]);
        from = to;
    }
    file
}

/// A packet is written in parts of 255 bytes, and ends with the first that is shorter.
#[cfg(any(test, target_os = "macos"))]
fn sizes(length: usize) -> impl Iterator<Item = u8> {
    std::iter::repeat_n(255, length / 255).chain([(length % 255) as u8])
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    const LEAD: u16 = 312;
    /// Around the places where a file counts the length of a packet differently.
    pub const SIZES: [usize; 10] = [1, 3, 127, 128, 254, 255, 256, 510, 700, 40];

    /// A second of packets: a setting of 20 ms, and bytes that are never decoded in the tests here.
    pub fn made(sizes: &[usize]) -> Sound {
        let packets: Vec<Vec<u8>> = sizes.iter().enumerate().map(|(at, &size)| {
            let mut packet = vec![at as u8; size];
            packet[0] = 15 << 3;
            packet
        }).collect();
        let length = packets.len() as u64 * 960 - u64::from(LEAD) - 100;
        Sound { channels: 1, lead: LEAD, length, packets }
    }

    /// A second of silence that a decoder takes: each packet is one frame of 20 ms without a sound.
    pub fn spoken() -> Vec<u8> {
        write_ogg(&Sound { channels: 1, lead: LEAD, length: 48_000, packets: vec![vec![31 << 3, 0xFF, 0xFE]; 51] })
    }

    pub fn same(one: &Sound, other: &Sound) {
        assert_eq!((one.channels, one.lead, one.length), (other.channels, other.lead, other.length));
        assert_eq!(one.packets, other.packets);
    }

    #[test]
    fn packets_survive_the_file() {
        let sound = made(&SIZES);
        same(&read_ogg(&write_ogg(&sound)).unwrap(), &sound);
    }

    #[test]
    fn a_long_sound_has_many_pages() {
        let sound = made(&[90; 500]);
        let file = write_ogg(&sound);
        let pages = file.windows(5).filter(|part| part == b"OggS\0").count();
        assert_eq!(pages, 2 + 10);
        same(&read_ogg(&file).unwrap(), &sound);
    }

    #[test]
    fn the_check_of_a_page_is_right() {
        // The well-known answer for these nine bytes without the turns at the start and the end.
        assert_eq!(check(b"123456789"), 0x89A1_897F);
    }

    #[test]
    fn the_length_of_a_packet() {
        assert_eq!(samples(&[]), 0);
        assert_eq!(samples(&[3 << 3]), 2880);
        assert_eq!(samples(&[15 << 3]), 960);
        assert_eq!(samples(&[31 << 3 | 1]), 1920);
        assert_eq!(samples(&[16 << 3 | 3, 5]), 600);
    }

    #[test]
    fn other_files_are_left_alone() {
        for bytes in [&b""[..], b"OggS", b"RIFF....WAVE"] {
            assert!(read_ogg(bytes).is_none());
        }
        let file = write_ogg(&made(&[20; 60]));
        for cut in 0..file.len() {
            let _ = read_ogg(&file[..cut]);
        }
    }
}
