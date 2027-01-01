//! The colours: two base schemes, six accents and five chat backgrounds.

use ferroui_base::media::immutable::ImmutableSolidColorBrush;
use ferroui_base::media::{Color, IBrush};
use ferroui_base::styling::ThemeVariant;
use std::rc::Rc;

/// An accent colour: what it is called and its value on light and on dark surfaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Accent {
    pub name: &'static str,
    light: u32,
    dark: u32,
}

/// A chat background: the corners of its gradient and two soft lights.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wallpaper {
    pub name: &'static str,
    light: [u32; 4],
    dark: [u32; 4],
}

pub const ACCENTS: [Accent; 6] = [
    Accent { name: "Blue", light: 0xFF1A74C0, dark: 0xFF3E97E8 },
    Accent { name: "Teal", light: 0xFF0B8378, dark: 0xFF1FA396 },
    Accent { name: "Green", light: 0xFF2F8540, dark: 0xFF43A357 },
    Accent { name: "Violet", light: 0xFF7656D6, dark: 0xFF957BEB },
    Accent { name: "Rose", light: 0xFFC93D73, dark: 0xFFE06A97 },
    Accent { name: "Amber", light: 0xFFB2600F, dark: 0xFFD6822B },
];

pub const WALLPAPERS: [Wallpaper; 5] = [
    Wallpaper {
        name: "Sky",
        light: [0xFFCFE0EE, 0xFFDDE9F1, 0x50A9CBEA, 0x40B9DCCB],
        dark: [0xFF0D1620, 0xFF101C29, 0x302B6CA8, 0x223C4FA0],
    },
    Wallpaper {
        name: "Meadow",
        light: [0xFFD3E5CF, 0xFFE3EBD2, 0x50A8D2A0, 0x45DAE3A0],
        dark: [0xFF0E1714, 0xFF121F19, 0x302F7D5C, 0x22668045],
    },
    Wallpaper {
        name: "Dusk",
        light: [0xFFEEDCD5, 0xFFF0E4D6, 0x50EBB7A0, 0x40DDB5CC],
        dark: [0xFF181316, 0xFF211A1C, 0x30A0523F, 0x226B3B74],
    },
    Wallpaper {
        name: "Lilac",
        light: [0xFFDDD9EF, 0xFFE8E2F1, 0x50BDB0E8, 0x40B3CDEA],
        dark: [0xFF13121F, 0xFF1A182A, 0x30594BA8, 0x22386B9C],
    },
    Wallpaper {
        name: "Plain",
        light: [0xFFE9EDF0, 0xFFE9EDF0, 0, 0],
        dark: [0xFF0F141A, 0xFF0F141A, 0, 0],
    },
];

/// What the whole interface is drawn with. It is small and comparable, so that a component that
/// takes it runs again only when it changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub dark: bool,
    pub accent: u8,
    pub wallpaper: u8,
}

impl Default for Theme {
    fn default() -> Self {
        Self { dark: false, accent: 0, wallpaper: 0 }
    }
}

impl Theme {
    pub fn is_dark(self) -> bool {
        self.dark
    }

    pub fn variant(self) -> ThemeVariant {
        if self.dark {
            ThemeVariant::dark()
        } else {
            ThemeVariant::light()
        }
    }

    /// The value of an accent in this scheme, for the choice in the settings.
    pub fn accent_color(self, accent: usize) -> u32 {
        let accent = ACCENTS[accent.min(ACCENTS.len() - 1)];
        if self.dark {
            accent.dark
        } else {
            accent.light
        }
    }

    /// The same theme with another background, for the choice in the settings.
    pub fn with_wallpaper(self, wallpaper: usize) -> Self {
        Self { wallpaper: wallpaper as u8, ..self }
    }

    /// The colour of a sender's name.
    pub fn peer(self, color: i32) -> u32 {
        const LIGHT: [u32; 7] =
            [0xFFC4453F, 0xFFAF600F, 0xFF7B55CC, 0xFF2F7F39, 0xFF0E7C86, 0xFF2272BE, 0xFFBD4079];
        const DARK: [u32; 7] =
            [0xFFF08C86, 0xFFEBA561, 0xFFB79CF2, 0xFF7FCB88, 0xFF5FC4CF, 0xFF70B5F2, 0xFFEE8AB4];
        let at = color.rem_euclid(7) as usize;
        if self.dark {
            DARK[at]
        } else {
            LIGHT[at]
        }
    }

    pub fn palette(self) -> Palette {
        let accent = self.accent_color(self.accent as usize);
        let wallpaper = WALLPAPERS[(self.wallpaper as usize).min(WALLPAPERS.len() - 1)];
        if self.dark {
            let bubble_out = mix(accent, 0xFF16222E, 0.50);
            Palette {
                window_bg: 0xFF0F161E,
                rail_bg: 0xFF0F161E,
                sidebar_bg: 0xFF17212B,
                surface_bg: 0xFF17212B,
                surface_elevated: 0xFF202D3A,
                card_bg: 0xFF1D2935,
                card_hover: 0xFF223040,
                header_bg: 0xFF17212B,
                composer_bg: 0xFF17212B,
                input_bg: 0xFF223040,
                border_subtle: 0x1FFFFFFF,
                border_strong: 0x38FFFFFF,
                divider: 0xFF0F1820,
                accent,
                accent_light: mix(accent, 0xFFFFFFFF, 0.72),
                accent_dark: mix(accent, 0xFF000000, 0.82),
                accent_fill: mix(accent, 0xFF000000, 0.84),
                accent_subtle: with_alpha(accent, 0x2E),
                text_primary: 0xFFF2F5F8,
                text_secondary: 0xFF93A4B5,
                text_tertiary: 0xFF7D8E9F,
                text_on_accent: 0xFFFFFFFF,
                bubble_in_bg: 0xFF1C2937,
                bubble_out_bg: bubble_out,
                bubble_shadow: 0x30000000,
                meta_in: 0xFF8C9DAE,
                meta_out: 0xFFC8D9E8,
                link_in: mix(accent, 0xFFFFFFFF, 0.72),
                link_out: 0xFFFFFFFF,
                part_in: with_alpha(accent, 0x26),
                part_out: 0x24FFFFFF,
                service_bg: 0xD9223140,
                service_text: 0xFFFFFFFF,
                badge_unread_bg: mix(accent, 0xFF000000, 0.84),
                badge_muted_bg: 0xFF44586A,
                badge_text: 0xFFFFFFFF,
                online_green: 0xFF4DCD5E,
                danger: 0xFFF2797B,
                warning: 0xFFE9B04A,
                success: 0xFF5CCB7A,
                code_bg: 0xFF111A23,
                selection_bg: with_alpha(accent, 0x59),
                row_selected_bg: mix(accent, 0xFF17212B, 0.46),
                scrim: 0x99000000,
                wallpaper_top: wallpaper.dark[0],
                wallpaper_bottom: wallpaper.dark[1],
                wallpaper_glow_a: wallpaper.dark[2],
                wallpaper_glow_b: wallpaper.dark[3],
                wallpaper_motif: if wallpaper.dark[2] == 0 { 0 } else { 0x0CFFFFFF },
            }
        } else {
            Palette {
                window_bg: 0xFFE9EDF0,
                rail_bg: 0xFFF1F4F6,
                sidebar_bg: 0xFFFFFFFF,
                surface_bg: 0xFFFFFFFF,
                surface_elevated: 0xFFFFFFFF,
                card_bg: 0xFFF3F6F8,
                card_hover: 0xFFEFF3F6,
                header_bg: 0xFFFFFFFF,
                composer_bg: 0xFFFFFFFF,
                input_bg: 0xFFF0F3F5,
                border_subtle: 0x1F0C1E2E,
                border_strong: 0x380C1E2E,
                divider: 0xFFE3E8EC,
                accent,
                accent_light: accent,
                accent_dark: mix(accent, 0xFF000000, 0.84),
                accent_fill: accent,
                accent_subtle: with_alpha(accent, 0x1F),
                text_primary: 0xFF111820,
                text_secondary: 0xFF5A6977,
                text_tertiary: 0xFF6B7A88,
                text_on_accent: 0xFFFFFFFF,
                bubble_in_bg: 0xFFFFFFFF,
                bubble_out_bg: mix(accent, 0xFFFFFFFF, 0.16),
                bubble_shadow: 0x1F1A3145,
                meta_in: 0xFF697887,
                meta_out: mix(accent, 0xFF1B2A38, 0.55),
                link_in: mix(accent, 0xFF000000, 0.92),
                link_out: mix(accent, 0xFF000000, 0.80),
                part_in: with_alpha(accent, 0x1A),
                part_out: with_alpha(accent, 0x2B),
                service_bg: 0x8A33495C,
                service_text: 0xFFFFFFFF,
                badge_unread_bg: accent,
                badge_muted_bg: 0xFF78899A,
                badge_text: 0xFFFFFFFF,
                online_green: 0xFF2DA144,
                danger: 0xFFC93A3D,
                warning: 0xFF9A6200,
                success: 0xFF1F8A3D,
                code_bg: 0xFFF1F4F7,
                selection_bg: with_alpha(accent, 0x4D),
                row_selected_bg: accent,
                scrim: 0x73000000,
                wallpaper_top: wallpaper.light[0],
                wallpaper_bottom: wallpaper.light[1],
                wallpaper_glow_a: wallpaper.light[2],
                wallpaper_glow_b: wallpaper.light[3],
                wallpaper_motif: if wallpaper.light[2] == 0 { 0 } else { 0x14203A50 },
            }
        }
    }
}

/// The colours of a theme, by what they are used for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub window_bg: u32,
    pub rail_bg: u32,
    pub sidebar_bg: u32,
    pub surface_bg: u32,
    pub surface_elevated: u32,
    pub card_bg: u32,
    pub card_hover: u32,
    pub header_bg: u32,
    pub composer_bg: u32,
    pub input_bg: u32,
    pub border_subtle: u32,
    pub border_strong: u32,
    pub divider: u32,
    /// For icons and lines. `accent_light` is for text and `accent_fill` is for surfaces with
    /// white text on them.
    pub accent: u32,
    pub accent_light: u32,
    pub accent_dark: u32,
    pub accent_fill: u32,
    pub accent_subtle: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
    pub text_tertiary: u32,
    pub text_on_accent: u32,
    pub bubble_in_bg: u32,
    pub bubble_out_bg: u32,
    pub bubble_shadow: u32,
    /// The time and the marks beside it, in received and in sent messages.
    pub meta_in: u32,
    pub meta_out: u32,
    pub link_in: u32,
    pub link_out: u32,
    /// The surface of a part inside a bubble: a quote, a reaction or a button.
    pub part_in: u32,
    pub part_out: u32,
    pub service_bg: u32,
    pub service_text: u32,
    pub badge_unread_bg: u32,
    pub badge_muted_bg: u32,
    pub badge_text: u32,
    pub online_green: u32,
    pub danger: u32,
    pub warning: u32,
    pub success: u32,
    pub code_bg: u32,
    pub selection_bg: u32,
    pub row_selected_bg: u32,
    pub scrim: u32,
    pub wallpaper_top: u32,
    pub wallpaper_bottom: u32,
    pub wallpaper_glow_a: u32,
    pub wallpaper_glow_b: u32,
    pub wallpaper_motif: u32,
}

impl Palette {
    pub fn color(argb: u32) -> Color {
        Color::from_argb((argb >> 24) as u8, (argb >> 16) as u8, (argb >> 8) as u8, argb as u8)
    }

    pub fn brush(argb: u32) -> Rc<dyn IBrush> {
        Rc::new(ImmutableSolidColorBrush::from_uint32(argb))
    }
}

/// `part` of the first colour and the rest of the second; both opaque.
pub fn mix(first: u32, second: u32, part: f64) -> u32 {
    let channel = |shift: u32| {
        let a = ((first >> shift) & 0xFF) as f64;
        let b = ((second >> shift) & 0xFF) as f64;
        ((a * part + b * (1.0 - part)).round() as u32) << shift
    };
    0xFF00_0000 | channel(16) | channel(8) | channel(0)
}

pub fn with_alpha(color: u32, alpha: u32) -> u32 {
    (color & 0x00FF_FFFF) | (alpha << 24)
}

/// A colour with transparency laid over an opaque one.
pub fn over(top: u32, bottom: u32) -> u32 {
    mix(top, bottom, (top >> 24) as f64 / 255.0)
}

/// The contrast of two opaque colours, from 1 to 21 (WCAG 2).
pub fn contrast(first: u32, second: u32) -> f64 {
    let luminance = |color: u32| {
        let part = |shift: u32| {
            let value = ((color >> shift) & 0xFF) as f64 / 255.0;
            if value <= 0.03928 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
    };
    let (a, b) = (luminance(first), luminance(second));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn themes() -> impl Iterator<Item = Theme> {
        [false, true].into_iter().flat_map(|dark| {
            (0..ACCENTS.len() as u8).map(move |accent| Theme { dark, accent, wallpaper: 0 })
        })
    }

    #[test]
    fn text_is_readable_on_every_surface_in_every_theme() {
        let mut weak = Vec::new();
        for theme in themes() {
            let p = theme.palette();
            let mut check = |what: &str, text: u32, surface: u32, least: f64| {
                let found = contrast(text, surface);
                if found < least {
                    weak.push(format!("{theme:?} {what}: {found:.2} is below {least}"));
                }
            };
            for (name, surface) in [
                ("sidebar", p.sidebar_bg),
                ("card", p.card_bg),
                ("hover", p.card_hover),
                ("input", p.input_bg),
                ("elevated", p.surface_elevated),
            ] {
                check(&format!("text on {name}"), p.text_primary, surface, 7.0);
                check(&format!("second text on {name}"), p.text_secondary, surface, 4.5);
                check(&format!("accent text on {name}"), p.accent_light, surface, 4.0);
            }
            check("third text", p.text_tertiary, p.sidebar_bg, 4.0);
            check("text in a received message", p.text_primary, p.bubble_in_bg, 7.0);
            check("text in a sent message", p.text_primary, p.bubble_out_bg, 4.5);
            check("time in a received message", p.meta_in, p.bubble_in_bg, 4.0);
            check("time in a sent message", p.meta_out, p.bubble_out_bg, 4.0);
            check("link in a received message", p.link_in, p.bubble_in_bg, 4.0);
            check("link in a sent message", p.link_out, p.bubble_out_bg, 4.5);
            check("link on a part of a sent message", p.link_out, over(p.part_out, p.bubble_out_bg), 3.9);
            check("text on the accent", p.text_on_accent, p.accent_fill, 3.9);
            check("text of a selected row", p.text_on_accent, p.row_selected_bg, 3.9);
            check("text of a badge", p.badge_text, p.badge_unread_bg, 3.9);
            check("text of a silent badge", p.badge_text, p.badge_muted_bg, 3.5);
            check("a warning", p.danger, p.sidebar_bg, 4.5);
            for color in 0..7 {
                check("a name", theme.peer(color), p.bubble_in_bg, 4.5);
            }
        }
        assert!(weak.is_empty(), "{}", weak.join("\n"));
    }

    #[test]
    fn a_choice_outside_the_lists_falls_back_to_the_last_one() {
        let theme = Theme { dark: true, accent: 200, wallpaper: 200 };
        assert_eq!(theme.palette().accent, ACCENTS[5].dark);
        assert_eq!(theme.palette().wallpaper_top, WALLPAPERS[4].dark[0]);
        assert_eq!(theme.peer(-1), theme.peer(6));
    }

    #[test]
    fn colours_mix_by_their_parts() {
        assert_eq!(mix(0xFFFFFFFF, 0xFF000000, 0.5), 0xFF808080);
        assert_eq!(over(0x00FFFFFF, 0xFF123456), 0xFF123456);
        assert_eq!(with_alpha(0xFF123456, 0x40), 0x40123456);
    }
}
