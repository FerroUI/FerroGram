//! Opus in a Core Audio file, which the player and the recorder of macOS take.

use super::opus::{read_ogg, samples, write_ogg, Sound, RATE};

/// What a decoder needs before it is right, for a file that does not say.
const LEADS: u16 = 312;

/// Seven bits at a time, the highest first.
fn write_number(file: &mut Vec<u8>, number: usize) {
    for at in (0..5).rev().filter(|&at| at == 0 || number >> (7 * at) != 0) {
        file.push((number >> (7 * at)) as u8 & 0x7F | if at > 0 { 0x80 } else { 0 });
    }
}

fn read_number(table: &mut &[u8]) -> Option<usize> {
    let mut number = 0;
    loop {
        let (&byte, rest) = table.split_first()?;
        *table = rest;
        number = number << 7 | usize::from(byte & 0x7F);
        if byte & 0x80 == 0 {
            return Some(number);
        }
    }
}

fn read_caf(bytes: &[u8]) -> Option<Sound> {
    let mut at = bytes.starts_with(b"caff").then_some(8)?;
    let (mut kind, mut table, mut data) = (None, None, None);
    while let Some(head) = bytes.get(at..at + 12) {
        let rest = &bytes[at + 12..];
        // A file that was being written says that its last part goes on to the end.
        let size = usize::try_from(i64::from_be_bytes(head[4..12].try_into().ok()?)).unwrap_or(rest.len()).min(rest.len());
        let part = &rest[..size];
        match &head[..4] {
            b"desc" => kind = Some(part),
            b"pakt" => table = Some(part),
            // Four bytes count the changes.
            b"data" => data = part.get(4..),
            _ => {}
        }
        at += 12 + size;
    }
    let (kind, table, mut data) = (kind?, table?, data?);
    let word = |from: usize| Some(u32::from_be_bytes(kind.get(from..from + 4)?.try_into().ok()?));
    if kind.get(8..12)? != b"opus" {
        return None;
    }
    let (packet_size, packet_samples, channels) = (word(16)?, word(20)?, word(24)?);
    let count = usize::try_from(i64::from_be_bytes(table.get(..8)?.try_into().ok()?)).ok()?;
    let length = u64::from_be_bytes(table.get(8..16)?.try_into().ok()?);
    let lead = u32::from_be_bytes(table.get(16..20)?.try_into().ok()?);
    let mut numbers = table.get(24..)?;
    let mut packets = Vec::new();
    for _ in 0..count {
        let size = if packet_size == 0 { read_number(&mut numbers)? } else { packet_size as usize };
        if packet_samples == 0 {
            read_number(&mut numbers)?;
        }
        // The last packet is not there when the recorder was stopped in the middle of it.
        let Some((packet, rest)) = data.split_at_checked(size) else { break };
        data = rest;
        if samples(packet) > 0 {
            packets.push(packet.to_vec());
        }
    }
    let all: u64 = packets.iter().map(|packet| u64::from(samples(packet))).sum();
    let lead = if lead == 0 { LEADS } else { u16::try_from(lead).ok()? };
    let heard = all.saturating_sub(u64::from(lead));
    let length = if length == 0 { heard } else { length.min(heard) };
    (!packets.is_empty()).then_some(Sound { channels: u8::try_from(channels).ok()?, lead, length, packets })
}

fn write_caf(sound: &Sound) -> Vec<u8> {
    let first = samples(&sound.packets[0]);
    let same = sound.packets.iter().all(|packet| samples(packet) == first);
    let all: u64 = sound.packets.iter().map(|packet| u64::from(samples(packet))).sum();
    let mut file = b"caff\0\x01\0\0".to_vec();
    let mut part = |name: &[u8; 4], bytes: &[u8]| {
        file.extend(name);
        file.extend((bytes.len() as i64).to_be_bytes());
        file.extend(bytes);
    };
    let mut kind = f64::from(RATE).to_be_bytes().to_vec();
    kind.extend(b"opus");
    for value in [0, 0, if same { first } else { 0 }, u32::from(sound.channels), 0] {
        kind.extend(value.to_be_bytes());
    }
    part(b"desc", &kind);
    let mut table = (sound.packets.len() as i64).to_be_bytes().to_vec();
    table.extend(sound.length.to_be_bytes());
    table.extend(u32::from(sound.lead).to_be_bytes());
    table.extend((all.saturating_sub(u64::from(sound.lead) + sound.length) as u32).to_be_bytes());
    for packet in &sound.packets {
        write_number(&mut table, packet.len());
        if !same {
            write_number(&mut table, samples(packet) as usize);
        }
    }
    part(b"pakt", &table);
    part(b"data", &[&[0; 4][..], &sound.packets.concat()].concat());
    file
}

/// The Core Audio file of Opus in an Ogg file. Nothing for every other file.
pub fn caf_of_ogg(bytes: &[u8]) -> Option<Vec<u8>> {
    Some(write_caf(&read_ogg(bytes)?))
}

/// The Ogg file of Opus in a Core Audio file.
pub fn ogg_of_caf(bytes: &[u8]) -> Option<Vec<u8>> {
    Some(write_ogg(&read_caf(bytes)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::opus::tests::{made, same, SIZES};

    #[test]
    fn packets_survive_both_files() {
        let sound = made(&SIZES);
        same(&read_caf(&write_caf(&sound)).unwrap(), &sound);
        let file = write_ogg(&sound);
        assert_eq!(ogg_of_caf(&caf_of_ogg(&file).unwrap()).unwrap(), file);
    }

    #[test]
    fn other_files_are_left_alone() {
        for bytes in [&b""[..], b"OggS", b"RIFF....WAVE", b"caff\0\x01\0\0"] {
            assert!(caf_of_ogg(bytes).is_none() && ogg_of_caf(bytes).is_none());
        }
        let file = write_caf(&made(&[20; 60]));
        for cut in 0..file.len() {
            let _ = ogg_of_caf(&file[..cut]);
        }
    }
}
