//! The font of the interface without its few characters that are emoji.
//!
//! Inter has letters for some of them, such as the heart. A text would show those instead of the
//! colour emoji, because a font of the system is only asked for what the font of the text lacks.

use ferroui_base::media::fonts::{EmbeddedFontCollection, IFontCollection};
use ferroui_base::platform::{register_assets, IAssetLoader};
use ferroui_base::utilities::UriRef;
use ferroui_base::{FerroLocator, LocatorExtensions};
use std::io::Read;
use std::rc::Rc;

/// The characters that are left to the fonts of the system.
const EMOJI: [(u32, u32); 15] = [
    (0x203C, 0x203C),
    (0x2049, 0x2049),
    (0x2194, 0x2199),
    (0x21A9, 0x21AA),
    (0x231A, 0x231B),
    (0x23CF, 0x23CF),
    (0x23E9, 0x23FA),
    (0x24C2, 0x24C2),
    (0x25AA, 0x25AB),
    (0x25B6, 0x25B6),
    (0x25C0, 0x25C0),
    (0x2600, 0x2604),
    (0x2660, 0x2767),
    (0x2934, 0x2935),
    (0x2B05, 0x2B55),
];

/// Characters in those ranges that are letters of the interface all the same: check marks, crosses
/// and stars.
const KEPT: [u32; 5] = [0x2661, 0x2713, 0x2717, 0x2605, 0x2606];

/// The collection `fonts:Inter` made from the files of the font. It takes the place of the one the
/// font package adds, so it comes after it.
pub fn inter_without_emoji(assembly: &str) -> Option<Rc<dyn IFontCollection>> {
    let loader = FerroLocator::current().get_required_service::<dyn IAssetLoader>();
    let source = UriRef::parse(&format!("ferres://{assembly}/Assets")).ok()?;
    for file in loader.get_assets(&source, None) {
        let mut bytes = Vec::new();
        loader.open(&UriRef::Absolute(file.clone()), None).ok()?.read_to_end(&mut bytes).ok()?;
        let changed: &'static [u8] = without(&bytes)?.leak();
        register_assets("FerroGram.Inter", &[(file.path(), changed)]);
    }
    let key = UriRef::parse_absolute("fonts:Inter").ok()?;
    let own = UriRef::parse_absolute("ferres://FerroGram.Inter/Assets").ok()?;
    Some(Rc::new(EmbeddedFontCollection::new(key, own)))
}

fn read_u16(bytes: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?)))
}

fn read_u32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// The font file with a new table of its characters at the end.
fn without(font: &[u8]) -> Option<Vec<u8>> {
    let entry = (0..read_u16(font, 4)?).map(|at| 12 + at * 16).find(|at| font.get(*at..at + 4) == Some(b"cmap"))?;
    let table = read_u32(font, entry + 8)? as usize;
    // The subtable of format 12 has all characters as groups: the first, the last, and the glyph of
    // the first.
    let groups_at = (0..read_u16(font, table + 2)?)
        .filter_map(|at| Some(table + read_u32(font, table + 4 + at * 8 + 4)? as usize))
        .find(|at| read_u16(font, *at) == Some(12))?;
    let mut groups: Vec<[u32; 3]> = Vec::new();
    for at in 0..read_u32(font, groups_at + 12)? as usize {
        let at = groups_at + 16 + at * 12;
        let (first, last, glyph) = (read_u32(font, at)?, read_u32(font, at + 4)?, read_u32(font, at + 8)?);
        let mut start = first;
        for character in first..=last {
            let dropped = EMOJI.iter().any(|(from, to)| (*from..=*to).contains(&character)) && !KEPT.contains(&character);
            if dropped {
                if start < character {
                    groups.push([start, character - 1, glyph + start - first]);
                }
                start = character + 1;
            }
        }
        if start <= last {
            groups.push([start, last, glyph + start - first]);
        }
    }

    let mut out = font.to_vec();
    out.resize(out.len().next_multiple_of(4), 0);
    let place = out.len() as u32;
    for value in [0_u16, 2, 0, 4, 0, 20, 3, 10, 0, 20, 12, 0] {
        out.extend(value.to_be_bytes());
    }
    for value in [16 + groups.len() as u32 * 12, 0, groups.len() as u32] {
        out.extend(value.to_be_bytes());
    }
    for value in groups.iter().flatten() {
        out.extend(value.to_be_bytes());
    }
    let length = out.len() as u32 - place;
    out[entry + 8..entry + 12].copy_from_slice(&place.to_be_bytes());
    out[entry + 12..entry + 16].copy_from_slice(&length.to_be_bytes());
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glyph_of(font: &[u8], character: u32) -> Option<u32> {
        let entry = (0..read_u16(font, 4)?).map(|at| 12 + at * 16).find(|at| font.get(*at..at + 4) == Some(b"cmap"))?;
        let table = read_u32(font, entry + 8)? as usize;
        let groups = (0..read_u16(font, table + 2)?)
            .filter_map(|at| Some(table + read_u32(font, table + 4 + at * 8 + 4)? as usize))
            .find(|at| read_u16(font, *at) == Some(12))?;
        (0..read_u32(font, groups + 12)? as usize).map(|at| groups + 16 + at * 12).find_map(|at| {
            let (first, last) = (read_u32(font, at)?, read_u32(font, at + 4)?);
            let glyph = read_u32(font, at + 8)?;
            (first..=last).contains(&character).then(|| glyph + character - first)
        })
    }

    #[test]
    fn only_the_emoji_leave_the_font() {
        let font = include_bytes!("../../../FerroUI/src/FerroUI.Fonts.Inter/Assets/Inter-Regular.ttf");
        let changed = without(font).expect("the font has a table of its characters");
        assert!(glyph_of(font, 0x2764).is_some());
        assert_eq!(glyph_of(&changed, 0x2764), None);
        assert_eq!(glyph_of(&changed, 0x25B6), None);
        for character in (0x20..0x3000).filter(|character| !EMOJI.iter().any(|(from, to)| (*from..=*to).contains(character))) {
            assert_eq!(glyph_of(&changed, character), glyph_of(font, character), "{character:x}");
        }
        for character in KEPT {
            assert_eq!(glyph_of(&changed, character), glyph_of(font, character), "{character:x}");
        }
    }
}
