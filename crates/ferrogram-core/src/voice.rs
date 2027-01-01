//! Voice messages. The browsers record Opus into WebM, and a voice message is Opus in Ogg, so the
//! packets move from one box into the other without being touched.

const RATE: u64 = 48_000;

/// Whether the bytes are a WebM file.
pub fn is_webm(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0x1A, 0x45, 0xDF, 0xA3])
}

/// The Opus sound of a WebM file as an Ogg file.
pub fn webm_to_ogg(bytes: &[u8]) -> Option<Vec<u8>> {
    let (header, packets) = webm_packets(bytes)?;
    Some(ogg_file(&header, &packets))
}

/// A number of variable length. With `keep` the bits that tell the length stay, as in a name.
fn number(bytes: &[u8], at: &mut usize, keep: bool) -> Option<u64> {
    let first = *bytes.get(*at)?;
    let length = first.leading_zeros() as usize + 1;
    if length > 8 {
        return None;
    }
    let mut value = u64::from(if keep || length == 8 { first } else { first & (0xFF >> length) });
    if !keep && length == 8 {
        value = 0;
    }
    for byte in bytes.get(*at + 1..*at + length)? {
        value = value << 8 | u64::from(*byte);
    }
    *at += length;
    Some(value)
}

/// The header of the Opus track and its packets.
fn webm_packets(bytes: &[u8]) -> Option<(Vec<u8>, Vec<&[u8]>)> {
    const SEGMENT: u64 = 0x1853_8067;
    const CLUSTER: u64 = 0x1F43_B675;
    const TRACKS: u64 = 0x1654_AE6B;
    const TRACK: u64 = 0xAE;
    const GROUP: u64 = 0xA0;
    const CODEC_DATA: u64 = 0x63A2;
    const SIMPLE_BLOCK: u64 = 0xA3;
    const BLOCK: u64 = 0xA1;
    let (mut header, mut packets) = (None, Vec::new());
    let mut at = 0;
    while at < bytes.len() {
        let Some(name) = number(bytes, &mut at, true) else { break };
        let Some(size) = number(bytes, &mut at, false) else { break };
        // What holds other elements is only stepped into: its size may be open.
        if matches!(name, SEGMENT | CLUSTER | TRACKS | TRACK | GROUP) {
            continue;
        }
        let Some(data) = usize::try_from(size).ok().and_then(|size| bytes.get(at..at.checked_add(size)?)) else { break };
        match name {
            CODEC_DATA => header = Some(data.to_vec()),
            SIMPLE_BLOCK | BLOCK => {
                let mut from = 0;
                number(data, &mut from, false)?;
                // The time in two bytes and the flags in one; laced frames are not used for voice.
                if let Some(packet) = data.get(from + 3..).filter(|packet| !packet.is_empty()) {
                    packets.push(packet);
                }
            }
            _ => {}
        }
        at += data.len();
    }
    let header = header.filter(|header| header.starts_with(b"OpusHead") && header.len() >= 19)?;
    (!packets.is_empty()).then_some((header, packets))
}

/// How many samples a packet has, from its first bytes.
fn samples(packet: &[u8]) -> u64 {
    let kind = packet[0];
    let frame = match kind >> 3 {
        config @ 0..=11 => [480, 960, 1920, 2880][usize::from(config % 4)],
        config @ 12..=15 => [480, 960][usize::from(config % 2)],
        config => [120, 240, 480, 960][usize::from(config % 4)],
    };
    let count = match kind & 3 {
        0 => 1,
        1 | 2 => 2,
        _ => packet.get(1).map_or(1, |count| u64::from(count & 0x3F)),
    };
    frame * count
}

fn checksum(page: &[u8]) -> u32 {
    page.iter().fold(0u32, |sum, byte| {
        (0..8).fold(sum ^ u32::from(*byte) << 24, |sum, _| if sum >> 31 == 1 { sum << 1 ^ 0x04C1_1DB7 } else { sum << 1 })
    })
}

struct Ogg {
    file: Vec<u8>,
    pages: u32,
}

impl Ogg {
    fn page(&mut self, flags: u8, place: u64, packets: &[&[u8]]) {
        let mut sizes = Vec::new();
        for packet in packets {
            sizes.extend(std::iter::repeat_n(255u8, packet.len() / 255));
            sizes.push((packet.len() % 255) as u8);
        }
        let start = self.file.len();
        self.file.extend_from_slice(b"OggS\0");
        self.file.push(flags);
        self.file.extend_from_slice(&place.to_le_bytes());
        self.file.extend_from_slice(b"FGRM");
        self.file.extend_from_slice(&self.pages.to_le_bytes());
        self.file.extend_from_slice(&[0; 4]);
        self.file.push(sizes.len() as u8);
        self.file.extend(&sizes);
        for packet in packets {
            self.file.extend_from_slice(packet);
        }
        let sum = checksum(&self.file[start..]);
        self.file[start + 22..start + 26].copy_from_slice(&sum.to_le_bytes());
        self.pages += 1;
    }
}

fn ogg_file(header: &[u8], packets: &[&[u8]]) -> Vec<u8> {
    const NAME: &[u8] = b"FerroGram";
    let mut ogg = Ogg { file: Vec::new(), pages: 0 };
    ogg.page(2, 0, &[header]);
    let mut tags = b"OpusTags".to_vec();
    tags.extend((NAME.len() as u32).to_le_bytes());
    tags.extend_from_slice(NAME);
    tags.extend([0; 4]);
    ogg.page(0, 0, &[&tags]);
    let mut place = 0;
    let (mut page, mut segments, mut length): (Vec<&[u8]>, usize, u64) = (Vec::new(), 0, 0);
    for packet in packets {
        let more = packet.len() / 255 + 1;
        if !page.is_empty() && (segments + more > 255 || length >= RATE) {
            ogg.page(0, place, &page);
            (page, segments, length) = (Vec::new(), 0, 0);
        }
        page.push(packet);
        segments += more;
        length += samples(packet);
        place += samples(packet);
    }
    ogg.page(4, place, &page);
    ogg.file
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(name: &[u8], data: &[u8]) -> Vec<u8> {
        let size = (data.len() as u32 | 0x1000_0000).to_be_bytes();
        [name, &size, data].concat()
    }

    #[test]
    fn a_recording_moves_from_webm_to_ogg() {
        let mut header = b"OpusHead\x01\x01".to_vec();
        header.extend([0x38, 0x01, 0x80, 0xBB, 0, 0, 0, 0, 0]);
        // Twenty milliseconds each, one of them longer than a segment.
        let first = [&[0x78u8][..], &[1; 40]].concat();
        let second = [&[0x78u8][..], &[2; 300]].concat();
        let block = |packet: &[u8]| element(&[0xA3], &[&[0x81, 0, 0, 0x80][..], packet].concat());
        let track = element(&[0xAE], &element(&[0x63, 0xA2], &header));
        let mut webm = element(&[0x1A, 0x45, 0xDF, 0xA3], b"");
        // The sizes of the segment and of the cluster are open, as a recorder writes them.
        webm.extend([0x18, 0x53, 0x80, 0x67, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
        webm.extend(element(&[0x16, 0x54, 0xAE, 0x6B], &track));
        webm.extend([0x1F, 0x43, 0xB6, 0x75, 0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
        webm.extend([block(&first), block(&second)].concat());
        assert!(is_webm(&webm));

        let ogg = webm_to_ogg(&webm).expect("an Ogg file");
        let pages: Vec<usize> = (0..ogg.len() - 4).filter(|at| ogg[*at..].starts_with(b"OggS")).collect();
        assert_eq!(pages.len(), 3);
        for (at, start) in pages.iter().enumerate() {
            let mut page = ogg[*start..pages.get(at + 1).copied().unwrap_or(ogg.len())].to_vec();
            let sum: [u8; 4] = page[22..26].try_into().expect("four bytes");
            page[22..26].fill(0);
            assert_eq!(checksum(&page).to_le_bytes(), sum);
        }
        let last = &ogg[pages[2]..];
        assert_eq!(last[5], 4, "the last page says so");
        assert_eq!(u64::from_le_bytes(last[6..14].try_into().expect("eight bytes")), 1920);
        assert_eq!(&last[26..30], &[3, 41, 255, 46]);
        assert!(last.ends_with(&second));
        assert_eq!(webm_to_ogg(b"something else"), None);
    }
}
