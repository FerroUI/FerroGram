//! The background and the colour of a single chat, as its people chose them.

use crate::Picture;
use std::rc::Rc;

/// What lies behind the messages of one chat: colours, with or without a pattern, or a picture.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Backdrop {
    pub id: i64,
    pub access_hash: i64,
    /// One to four colours (`0xRRGGBB`): a plain one, a gradient, or lights that go over into each other.
    pub colors: Vec<u32>,
    /// The direction of a gradient, in degrees clockwise; 0 is from the top to the bottom.
    pub rotation: i32,
    /// There are small drawings on the colours.
    pub pattern: bool,
    /// How strong the drawings are, from -100 to 100. Below zero the colours shine through them.
    pub intensity: i32,
    pub picture: Option<Picture>,
    pub blur: bool,
    /// It is made for dark themes.
    pub dark: bool,
}

impl Backdrop {
    pub fn fill(colors: &[u32]) -> Self {
        Self { colors: colors.to_vec(), rotation: 45, pattern: true, intensity: 50, ..Self::default() }
    }

    /// The colour that stands for all of it.
    pub fn middle(&self) -> u32 {
        let count = self.colors.len().max(1) as u32;
        let part = |shift: u32| self.colors.iter().map(|color| color >> shift & 0xFF).sum::<u32>() / count;
        part(16) << 16 | part(8) << 8 | part(0)
    }
}

/// How a theme for chats looks in a light or a dark interface.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StyleSide {
    /// The colour of the own messages (`0xRRGGBB`), or 0 for the usual one.
    pub own: u32,
    pub backdrop: Option<Rc<Backdrop>>,
}

/// A theme for chats. It is known by an emoji.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatStyle {
    pub emoji: String,
    pub light: StyleSide,
    pub dark: StyleSide,
}

impl ChatStyle {
    pub fn side(&self, dark: bool) -> &StyleSide {
        if dark { &self.dark } else { &self.light }
    }
}

/// Colours that can be chosen without asking the server.
pub const FILLS: [&[u32]; 7] = [
    &[0xB9D8F2, 0xE2ECF5, 0xA9C6EA, 0xCFE6DF],
    &[0xBFDDB8, 0xE3EBC4, 0x9FCFA9, 0xD3E59B],
    &[0xF3D2B8, 0xF5E4C0, 0xEBB3A6, 0xE9C3D4],
    &[0xD3C8F0, 0xE8DDF2, 0xB9ABE8, 0xB8CFF0],
    &[0xF2C4D0, 0xF8E0DC, 0xE7A9C4, 0xF3D0A9],
    &[0xBFE4E2, 0xDDF0E9, 0x9CCFD6, 0xBBD8EE],
    &[0xDADFE4],
];

/// The themes of the demo. The server has its own.
pub fn demo_styles() -> Vec<Rc<ChatStyle>> {
    let style = |emoji: &str, own: (u32, u32), light: &[u32], dark: &[u32]| {
        let side = |own, colors: &[u32], dark| StyleSide {
            own,
            backdrop: Some(Rc::new(Backdrop { dark, intensity: if dark { -60 } else { 50 }, ..Backdrop::fill(colors) })),
        };
        Rc::new(ChatStyle { emoji: emoji.into(), light: side(own.0, light, false), dark: side(own.1, dark, true) })
    };
    vec![
        style("🏠", (0x2A7FC9, 0x3E97E8), &[0xA9CDEE, 0xDCE9F4, 0x8FB8E6, 0xC4E0DA], &[0x1E4C78, 0x2A3F6E, 0x17608A, 0x3A4C8C]),
        style("🐥", (0xB7791F, 0xE0A437), &[0xF7E3A8, 0xFBF0CF, 0xF0C987, 0xE8DC9A], &[0x6A4E14, 0x7C5A22, 0x59480F, 0x8A6A2A]),
        style("🌱", (0x2F8540, 0x4BAF61), &[0xB6DBAE, 0xE0EDC2, 0x93C99C, 0xCBE08F], &[0x1E5A33, 0x2F6B3A, 0x1A5548, 0x55702A]),
        style("❄️", (0x0E7C93, 0x35AEC7), &[0xBCE3EA, 0xE4F2F4, 0x9BCFE0, 0xC3DCF0], &[0x145264, 0x1E4A70, 0x17606A, 0x2C4B7E]),
        style("💜", (0x7656D6, 0x957BEB), &[0xCFC2F1, 0xE8DDF5, 0xB7A4EA, 0xC0CBF3], &[0x46348C, 0x5A3A86, 0x3A3F92, 0x6A418A]),
        style("🌷", (0xC93D73, 0xE06A97), &[0xF4C6D4, 0xFBE3E0, 0xEBAAC5, 0xF5D1B3], &[0x7A2A4C, 0x8A3A4A, 0x6C2C66, 0x8E4E3A]),
        style("🎃", (0xB2500F, 0xE0762B), &[0xF5CBA6, 0xFAE3C4, 0xEBA98A, 0xEFCB8C], &[0x7A3A12, 0x8C4A1A, 0x6A2F22, 0x8A5A1E]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_middle_of_colours_is_a_colour() {
        assert_eq!(Backdrop::fill(&[0x000000, 0xFFFFFF]).middle(), 0x7F7F7F);
        assert_eq!(Backdrop::fill(&[0x123456]).middle(), 0x123456);
        assert_eq!(Backdrop::default().middle(), 0);
    }

    #[test]
    fn every_theme_of_the_demo_has_both_sides() {
        let styles = demo_styles();
        for style in &styles {
            assert!(style.side(true).backdrop.as_ref().is_some_and(|backdrop| backdrop.dark), "{}", style.emoji);
            assert!(style.side(false).backdrop.as_ref().is_some_and(|backdrop| !backdrop.dark), "{}", style.emoji);
        }
        let mut names: Vec<&str> = styles.iter().map(|style| style.emoji.as_str()).collect();
        names.dedup();
        assert_eq!(names.len(), styles.len());
    }
}
