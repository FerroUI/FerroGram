//! Opus in a WebM file, for Windows. Windows decodes Opus, and opens an Ogg file only with an
//! extension of its store. WebM is open to every installation, and holds the same packets.

use super::opus::{read_ogg, samples, Sound, RATE};

/// What a decoder hears before the place that it jumps to (RFC 7845, section 4.6).
const RUNS_UP: u64 = 80_000_000;

fn element(id: &[u8], body: &[u8]) -> Vec<u8> {
    // The size takes eight bytes, of which the first says so.
    [id, &(body.len() as u64 | 1 << 56).to_be_bytes(), body].concat()
}

fn number(id: &[u8], value: u64) -> Vec<u8> {
    element(id, &value.to_be_bytes())
}

fn milliseconds(samples: u64) -> u64 {
    samples * 1000 / u64::from(RATE)
}

fn write_webm(sound: &Sound) -> Vec<u8> {
    let head = element(&[0x1A, 0x45, 0xDF, 0xA3], &[
        number(&[0x42, 0x86], 1),
        number(&[0x42, 0xF7], 1),
        number(&[0x42, 0xF2], 4),
        number(&[0x42, 0xF3], 8),
        element(&[0x42, 0x82], b"webm"),
        number(&[0x42, 0x87], 4),
        number(&[0x42, 0x85], 2),
    ].concat());
    let length = sound.length as f64 * 1000.0 / f64::from(RATE);
    let about = element(&[0x15, 0x49, 0xA9, 0x66], &[
        // The times below are milliseconds.
        number(&[0x2A, 0xD7, 0xB1], 1_000_000),
        element(&[0x44, 0x89], &length.to_be_bytes()),
        element(&[0x4D, 0x80], b"FerroGram"),
        element(&[0x57, 0x41], b"FerroGram"),
    ].concat());
    let heard = element(&[0xE1], &[
        element(&[0xB5], &f64::from(RATE).to_be_bytes()),
        number(&[0x9F], u64::from(sound.channels)),
    ].concat());
    let track = element(&[0x16, 0x54, 0xAE, 0x6B], &element(&[0xAE], &[
        number(&[0xD7], 1),
        number(&[0x73, 0xC5], 1),
        number(&[0x83], 2),
        element(&[0x86], b"A_OPUS"),
        number(&[0x56, 0xAA], u64::from(sound.lead) * 1_000_000_000 / u64::from(RATE)),
        number(&[0x56, 0xBB], RUNS_UP),
        element(&[0x63, 0xA2], &sound.head()),
        heard,
    ].concat()));

    // A second of packets is a cluster, and the cues tell where each of them is.
    let (mut clusters, mut from, mut time) = (Vec::new(), 0, 0_u64);
    while from < sound.packets.len() {
        let start = milliseconds(time);
        let mut cluster = number(&[0xE7], start);
        while let Some(packet) = sound.packets.get(from).filter(|_| milliseconds(time) < start + 1000) {
            let after = (milliseconds(time) - start) as u16;
            cluster.extend(element(&[0xA3], &[&[0x81][..], &after.to_be_bytes(), &[0x80], packet].concat()));
            time += u64::from(samples(packet));
            from += 1;
        }
        clusters.push((start, element(&[0x1F, 0x43, 0xB6, 0x75], &cluster)));
    }
    let cues = |first: usize| {
        let mut at = first as u64;
        let points: Vec<u8> = clusters.iter().flat_map(|(start, cluster)| {
            let place = element(&[0xB7], &[number(&[0xF7], 1), number(&[0xF1], at)].concat());
            at += cluster.len() as u64;
            element(&[0xBB], &[number(&[0xB3], *start), place].concat())
        }).collect();
        element(&[0x1C, 0x53, 0xBB, 0x6B], &points)
    };
    // Every number has eight bytes, so the cues are as long wherever the first cluster is.
    let cues = cues(about.len() + track.len() + cues(0).len());
    let clusters: Vec<u8> = clusters.into_iter().flat_map(|(_, cluster)| cluster).collect();
    [head, element(&[0x18, 0x53, 0x80, 0x67], &[about, track, cues, clusters].concat())].concat()
}

/// The WebM file of Opus in an Ogg file. Nothing for every other file.
pub fn webm_of_ogg(bytes: &[u8]) -> Option<Vec<u8>> {
    Some(write_webm(&read_ogg(bytes)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::opus::tests::{made, spoken};

    /// The elements of a part of the file: where each one starts, its name and its body.
    fn parts(mut bytes: &[u8]) -> Vec<(usize, &[u8], &[u8])> {
        let (all, mut found) = (bytes.len(), Vec::new());
        while !bytes.is_empty() {
            let (id, rest) = bytes.split_at(bytes[0].leading_zeros() as usize + 1);
            let (size, rest) = rest.split_at(8);
            let size = u64::from_be_bytes(size.try_into().unwrap()) - (1 << 56);
            let (body, rest) = rest.split_at(size as usize);
            found.push((all - bytes.len(), id, body));
            bytes = rest;
        }
        found
    }

    fn number_of(body: &[u8]) -> u64 {
        u64::from_be_bytes(body.try_into().unwrap())
    }

    #[test]
    fn the_packets_are_in_the_clusters_that_the_cues_name() {
        let sound = made(&[90; 130]);
        let file = write_webm(&sound);
        let whole = parts(&file);
        assert_eq!(whole.len(), 2);
        let inside = parts(whole[1].2);
        let (mut packets, mut starts) = (Vec::new(), Vec::new());
        for (at, _, body) in inside.iter().filter(|part| part.1 == [0x1F, 0x43, 0xB6, 0x75]) {
            let blocks = parts(body);
            starts.push((number_of(blocks[0].2), *at as u64));
            packets.extend(blocks[1..].iter().map(|block| block.2[4..].to_vec()));
        }
        assert_eq!(packets, sound.packets);
        let cues: Vec<(u64, u64)> = parts(inside[2].2).iter().map(|(_, _, point)| {
            let point = parts(point);
            (number_of(point[0].2), number_of(parts(point[1].2)[1].2))
        }).collect();
        assert_eq!(cues, starts);
        assert_eq!(starts.iter().map(|start| start.0).collect::<Vec<_>>(), [0, 1000, 2000]);
    }

    #[test]
    fn other_files_are_left_alone() {
        assert!(webm_of_ogg(b"RIFF....WAVE").is_none());
        assert!(webm_of_ogg(&spoken()).unwrap().starts_with(&[0x1A, 0x45, 0xDF, 0xA3]));
    }
}
