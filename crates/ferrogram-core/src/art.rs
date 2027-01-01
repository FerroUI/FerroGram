//! Pictures, stickers and sounds drawn by the program, so the demo workspace needs no files.

use std::f32::consts::{PI, TAU};

/// A picture as PNG with its size.
pub struct Art {
    pub png: Vec<u8>,
    pub width: i32,
    pub height: i32,
}

type Color = [f32; 3];

const fn rgb(hex: u32) -> Color {
    [((hex >> 16) & 255) as f32 / 255.0, ((hex >> 8) & 255) as f32 / 255.0, (hex & 255) as f32 / 255.0]
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn smooth(low: f32, high: f32, x: f32) -> f32 {
    let t = ((x - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A repeatable number between 0 and 1.
fn noise(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77) ^ seed.wrapping_mul(0xc2b2_ae3d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^= h >> 12;
    (h & 0xffff) as f32 / 65_535.0
}

/// A landscape of hills below a sky. Every seed gives another one.
pub fn landscape(seed: u32, width: usize, height: usize) -> Art {
    // The top and the bottom of the sky, the sun, the far and the near hills.
    const SCENES: [[Color; 5]; 6] = [
        [rgb(0x1b2a6b), rgb(0xf59b7a), rgb(0xffe6b3), rgb(0x8a5a8c), rgb(0x1e1b3a)],
        [rgb(0x3aa0e8), rgb(0xd8f0fb), rgb(0xfff7d6), rgb(0x8fbfae), rgb(0x1f5d4c)],
        [rgb(0x0b1030), rgb(0x3c4f8f), rgb(0xf2f4ff), rgb(0x2c3a6c), rgb(0x080b1f)],
        [rgb(0xf06a5b), rgb(0xffd28a), rgb(0xfff3cf), rgb(0xc8605f), rgb(0x5b2440)],
        [rgb(0x6cc5c1), rgb(0xf6efd9), rgb(0xffffff), rgb(0x7fb7a8), rgb(0x2b4f60)],
        [rgb(0x7f6bd8), rgb(0xf7b7d2), rgb(0xfff0f5), rgb(0x9a6fb0), rgb(0x3a2557)],
    ];
    let [top, bottom, sun, far, near] = SCENES[seed as usize % SCENES.len()];
    let night = seed % 6 == 2;
    let phase = seed as f32 * 1.7;
    let sun_x = 0.25 + 0.5 * noise(3, 7, seed);
    let sun_y = 0.28 + 0.16 * noise(5, 1, seed);
    let aspect = width as f32 / height as f32;
    // The outlines of the five hills, for every column.
    let ridges: Vec<[f32; 5]> = (0..width)
        .map(|x| {
            let u = x as f32 / width as f32;
            std::array::from_fn(|layer| {
                let layer = layer as f32;
                let depth = layer / 4.0;
                let scale = 2.2 + depth * 2.6;
                let wave = (u * scale * PI + phase + layer * 2.1).sin() * 0.5
                    + (u * scale * 2.7 * PI + phase * 2.0 + layer).sin() * 0.22
                    + (u * scale * 6.1 * PI + phase).sin() * 0.06;
                0.56 + depth * 0.34 - wave * (0.10 - depth * 0.03)
            })
        })
        .collect();
    let mut pixels = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        let v = y as f32 / height as f32;
        for (x, ridges) in ridges.iter().enumerate() {
            let u = x as f32 / width as f32;
            let mut color = mix(top, bottom, v / 0.72);
            let distance = (((u - sun_x) * aspect).powi(2) + (v - sun_y).powi(2)).sqrt();
            color = mix(color, sun, 0.55 * (1.0 - distance / 0.5).max(0.0).powi(2));
            color = mix(color, sun, 1.0 - smooth(0.062, 0.067, distance));
            if night && v < 0.55 {
                let star = noise(x as i32 / 2, y as i32 / 2, seed);
                if star > 0.9985 {
                    color = mix(color, [1.0; 3], (star - 0.9985) * 600.0);
                }
            }
            for (layer, ridge) in ridges.iter().enumerate() {
                let depth = layer as f32 / 4.0;
                let cover = smooth(ridge - 0.003, ridge + 0.003, v);
                let shade = mix(far, near, depth);
                let haze = mix(shade, bottom, (0.35 * (1.0 - depth)) * (1.0 - (v - ridge) * 2.0).clamp(0.0, 1.0));
                color = mix(color, haze, cover);
            }
            let grain = (noise(x as i32, y as i32, seed ^ 99) - 0.5) * 0.012;
            pixels.extend(color.map(|c| ((c + grain).clamp(0.0, 1.0) * 255.0) as u8));
        }
    }
    Art { png: png(width, height, 2, &pixels), width: width as i32, height: height as i32 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Happy,
    Love,
    Surprised,
    Sleepy,
    Cool,
    Sad,
}

impl Mood {
    pub const ALL: [(Mood, &'static str); 6] = [
        (Mood::Happy, "😀"),
        (Mood::Love, "😍"),
        (Mood::Surprised, "😮"),
        (Mood::Sleepy, "😴"),
        (Mood::Cool, "😎"),
        (Mood::Sad, "😢"),
    ];

    pub(crate) fn color(self) -> u32 {
        match self {
            Mood::Happy => 0xff8a3d,
            Mood::Love => 0xff5d8f,
            Mood::Surprised => 0x35b6e6,
            Mood::Sleepy => 0x8b7cf6,
            Mood::Cool => 0x2fbf8f,
            Mood::Sad => 0x5b8def,
        }
    }
}

/// A sticker: a small robot with an expression, on a transparent ground.
pub fn sticker(mood: Mood, size: usize) -> Art {
    let body = rgb(mood.color());
    let ink = rgb(0x1f2430);
    let white = [1.0; 3];
    let edge = 2.4 / size as f32;
    let circle = |x: f32, y: f32, cx: f32, cy: f32, r: f32| ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r;
    let rounded = |x: f32, y: f32, cx: f32, cy: f32, w: f32, h: f32, r: f32| {
        let dx = ((x - cx).abs() - w + r).max(0.0);
        let dy = ((y - cy).abs() - h + r).max(0.0);
        let inside = ((x - cx).abs() - w).max((y - cy).abs() - h).min(0.0);
        (dx * dx + dy * dy).sqrt() - r + if dx == 0.0 && dy == 0.0 { inside + r } else { 0.0 }
    };
    let heart = |x: f32, y: f32, cx: f32, cy: f32, s: f32| {
        let (px, py) = (((x - cx) / s).abs(), -(y - cy) / s + 0.35);
        let d = if px + py > 1.0 {
            ((px - 0.25).powi(2) + (py - 0.75).powi(2)).sqrt() - 0.354
        } else {
            let t = (px + py).max(0.0) * 0.5;
            let a = (px.powi(2) + (py - 1.0).powi(2)).min((px - t).powi(2) + (py - t).powi(2)).sqrt();
            if px > py { a } else { -a }
        };
        d * s
    };
    let mut pixels = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let (px, py) = (x as f32 / size as f32, y as f32 / size as f32);
            let mut color = white;
            let mut alpha = 0.0f32;
            let mut paint = |distance: f32, fill: Color| {
                let cover = 1.0 - smooth(-edge, edge, distance);
                color = mix(color, fill, cover);
                alpha = alpha.max(cover);
            };
            let head = rounded(px, py, 0.5, 0.52, 0.34, 0.28, 0.16);
            let antenna = rounded(px, py, 0.5, 0.2, 0.018, 0.08, 0.018);
            let bulb = circle(px, py, 0.5, 0.11, 0.05);
            let ears = rounded((px - 0.5).abs(), py, 0.36, 0.52, 0.05, 0.09, 0.04);
            let feet = rounded((px - 0.5).abs(), py, 0.15, 0.84, 0.08, 0.05, 0.045);
            let outline = head.min(antenna).min(bulb).min(ears).min(feet) - 0.028;
            paint(outline, white);
            paint(feet, mix(body, ink, 0.35));
            paint(ears, mix(body, ink, 0.25));
            paint(antenna, mix(body, ink, 0.35));
            paint(bulb, rgb(0xffd54a));
            paint(head, mix(mix(body, white, 0.22), body, smooth(0.28, 0.72, py)));
            paint(rounded(px, py, 0.5, 0.5, 0.265, 0.175, 0.11), rgb(0xfdf6ee));
            let eye_x = (px - 0.5).abs();
            match mood {
                Mood::Happy | Mood::Sad => {
                    paint(circle(eye_x, py, 0.115, 0.46, 0.036), ink);
                    paint(circle(eye_x + if px < 0.5 { 0.012 } else { -0.012 }, py, 0.115, 0.448, 0.012), white);
                }
                Mood::Love => paint(heart(eye_x, py, 0.12, 0.455, 0.085), rgb(0xe8325f)),
                Mood::Surprised => {
                    paint(circle(eye_x, py, 0.115, 0.45, 0.048), ink);
                    paint(circle(eye_x, py, 0.115, 0.45, 0.03), white);
                    paint(circle(eye_x, py, 0.115, 0.45, 0.014), ink);
                }
                Mood::Sleepy => {
                    let arc = (circle(eye_x, py, 0.115, 0.44, 0.045)).abs() - 0.010;
                    paint(if py > 0.445 { arc } else { 1.0 }, ink);
                }
                Mood::Cool => {
                    paint(rounded(eye_x, py, 0.115, 0.45, 0.085, 0.05, 0.03), ink);
                    paint(rounded(px, py, 0.5, 0.43, 0.06, 0.012, 0.01), ink);
                    paint(rounded(eye_x - 0.02, py, 0.1, 0.44, 0.03, 0.008, 0.008), mix(ink, white, 0.45));
                }
            }
            match mood {
                Mood::Happy | Mood::Love | Mood::Cool => {
                    let arc = circle(px, py, 0.5, 0.535, 0.07).abs() - 0.011;
                    paint(if py > 0.55 { arc } else { 1.0 }, ink);
                }
                Mood::Surprised => paint(circle(px, py, 0.5, 0.6, 0.03), ink),
                Mood::Sleepy => paint(rounded(px, py, 0.5, 0.59, 0.035, 0.010, 0.01), ink),
                Mood::Sad => {
                    let arc = circle(px, py, 0.5, 0.66, 0.06).abs() - 0.010;
                    paint(if py < 0.625 { arc } else { 1.0 }, ink);
                    paint(circle(px, py + 0.0, 0.375, 0.535, 0.022), rgb(0x66c8ff));
                }
            }
            pixels.extend(color.map(|c| (c.clamp(0.0, 1.0) * 255.0) as u8));
            pixels.push((alpha * 255.0) as u8);
        }
    }
    Art { png: png(size, size, 6, &pixels), width: size as i32, height: size as i32 }
}

/// Writes pixels as PNG without compressing them.
fn png(width: usize, height: usize, color_type: u8, pixels: &[u8]) -> Vec<u8> {
    let stride = pixels.len() / height;
    let mut raw = Vec::with_capacity(pixels.len() + height);
    for row in pixels.chunks_exact(stride) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut data = vec![0x78, 0x01];
    let mut blocks = raw.chunks(65_535).peekable();
    while let Some(block) = blocks.next() {
        data.push(u8::from(blocks.peek().is_none()));
        data.extend((block.len() as u16).to_le_bytes());
        data.extend((!(block.len() as u16)).to_le_bytes());
        data.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in raw.chunks(5000) {
        for &byte in chunk {
            a += byte as u32;
            b += a;
        }
        a %= 65_521;
        b %= 65_521;
    }
    data.extend(((b << 16) | a).to_be_bytes());

    let table = crc_table();
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut chunk = |kind: &[u8; 4], body: &[u8]| {
        out.extend((body.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        let crc = kind.iter().chain(body).fold(!0u32, |crc, &byte| {
            table[((crc ^ byte as u32) & 255) as usize] ^ (crc >> 8)
        });
        out.extend((!crc).to_be_bytes());
    };
    let mut header = Vec::with_capacity(13);
    header.extend((width as u32).to_be_bytes());
    header.extend((height as u32).to_be_bytes());
    header.extend([8, color_type, 0, 0, 0]);
    chunk(b"IHDR", &header);
    chunk(b"IDAT", &data);
    chunk(b"IEND", &[]);
    out
}

fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    for (index, entry) in table.iter_mut().enumerate() {
        let mut value = index as u32;
        for _ in 0..8 {
            value = if value & 1 == 1 { 0xedb8_8320 ^ (value >> 1) } else { value >> 1 };
        }
        *entry = value;
    }
    table
}

/// A short melody as WAV with the waveform of a voice message (values from 0 to 31).
pub fn melody(notes: &[u32], seconds: f32) -> (Vec<u8>, Vec<u8>) {
    const RATE: u32 = 8000;
    let count = (RATE as f32 * seconds) as usize;
    let each = count / notes.len().max(1);
    let mut samples = Vec::with_capacity(count);
    for index in 0..each * notes.len() {
        let note = notes[index / each];
        let place = (index % each) as f32 / each as f32;
        let envelope = (place * 14.0).min(1.0) * (1.0 - place).powf(0.7);
        let t = index as f32 / RATE as f32;
        let tone = (t * note as f32 * TAU).sin() * 0.7 + (t * note as f32 * 2.0 * TAU).sin() * 0.2;
        samples.push((tone * envelope * 9000.0) as i16);
    }
    let mut wav = Vec::with_capacity(44 + samples.len() * 2);
    let bytes = samples.len() as u32 * 2;
    wav.extend(b"RIFF");
    wav.extend((36 + bytes).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * 2).to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(bytes.to_le_bytes());
    for sample in &samples {
        wav.extend(sample.to_le_bytes());
    }
    let waveform = (0..100)
        .map(|bar| {
            let part = &samples[samples.len() * bar / 100..samples.len() * (bar + 1) / 100];
            let peak = part.iter().map(|sample| sample.unsigned_abs() as u32).max().unwrap_or(0);
            (peak * 31 / 9000).min(31) as u8
        })
        .collect();
    (wav, waveform)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_complete_png_files() {
        let art = landscape(1, 64, 40);
        assert_eq!(&[0x89, b'P', b'N', b'G'], &art.png[..4]);
        // The checksum of an empty IEND chunk is a known number, so the table is right.
        assert_eq!(&[0xae, 0x42, 0x60, 0x82], &art.png[art.png.len() - 4..]);
        assert_eq!((64, 40), (art.width, art.height));
        assert_ne!(art.png, landscape(2, 64, 40).png);
    }

    #[test]
    fn stickers_are_transparent_around_the_figure() {
        let art = sticker(Mood::Happy, 32);
        assert_eq!(32, art.width);
        // Signature, header chunk, chunk head, zlib head, block head, filter of the first row.
        let first = 8 + 25 + 8 + 2 + 5 + 1;
        assert_eq!(0, art.png[first + 3]);
    }

    #[test]
    fn melodies_have_sound_and_a_waveform() {
        let (wav, waveform) = melody(&[440, 660], 1.0);
        assert_eq!(44 + 16_000, wav.len());
        assert_eq!(100, waveform.len());
        assert!(waveform.iter().any(|&bar| bar > 15));
        assert!(waveform.iter().all(|&bar| bar < 32));
    }
}
