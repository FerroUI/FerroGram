//! Curated Telegram × WinUI 3 Fluent 2 surface, wallpaper & accent palettes for FerroGram.

use ferroui_base::media::immutable::ImmutableSolidColorBrush;
use ferroui_base::media::{Color, IBrush};
use ferroui_base::styling::ThemeVariant;
use ferroui_themes_winui::WinUITheme;
use std::rc::Rc;

/// Selectable visual presets built on top of FerroUI's WinUI 3 theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ThemePreset {
    TelegramCobalt,
    DaylightMica,
    MidnightObsidian,
    EmeraldGraphite,
    HighContrast,
}

impl ThemePreset {
    pub const ALL: [ThemePreset; 5] = [
        Self::TelegramCobalt,
        Self::DaylightMica,
        Self::MidnightObsidian,
        Self::EmeraldGraphite,
        Self::HighContrast,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::TelegramCobalt => "Cobalt Dark",
            Self::DaylightMica => "Daylight Mica",
            Self::MidnightObsidian => "AMOLED Obsidian",
            Self::EmeraldGraphite => "Emerald Graphite",
            Self::HighContrast => "High Contrast",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Self::TelegramCobalt => "Cobalt",
            Self::DaylightMica => "Daylight",
            Self::MidnightObsidian => "Obsidian",
            Self::EmeraldGraphite => "Emerald",
            Self::HighContrast => "Contrast",
        }
    }

    pub fn is_dark(self) -> bool {
        !matches!(self, Self::DaylightMica)
    }

    pub fn theme_variant(self) -> ThemeVariant {
        match self {
            Self::DaylightMica => ThemeVariant::light(),
            Self::HighContrast => WinUITheme::high_contrast(),
            _ => ThemeVariant::dark(),
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::TelegramCobalt => Self::DaylightMica,
            Self::DaylightMica => Self::MidnightObsidian,
            Self::MidnightObsidian => Self::EmeraldGraphite,
            Self::EmeraldGraphite => Self::HighContrast,
            Self::HighContrast => Self::TelegramCobalt,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let low = name.trim().to_ascii_lowercase();
        match low.as_str() {
            "cobalt" | "dark" | "telegramcobalt" | "cobalt dark" => Some(Self::TelegramCobalt),
            "daylight" | "light" | "daylightmica" | "daylight mica" => Some(Self::DaylightMica),
            "obsidian" | "amoled" | "midnightobsidian" => Some(Self::MidnightObsidian),
            "emerald" | "graphite" | "emeraldgraphite" => Some(Self::EmeraldGraphite),
            "contrast" | "highcontrast" | "high contrast" => Some(Self::HighContrast),
            _ => None,
        }
    }

    pub fn palette(self) -> ThemePalette {
        match self {
            // Signature "Telegram Midnight Glass" — deep obsidian-indigo surfaces, luminous sky-cyan accent,
            // ultra-subtle translucent glass hairlines, and lush sapphire outgoing bubbles.
            Self::TelegramCobalt => ThemePalette {
                preset: self,
                window_bg: 0xFF0C121C,
                sidebar_bg: 0xFF111926,
                surface_bg: 0xFF151F2E,
                surface_elevated: 0xFF1A2638,
                card_bg: 0xFF182233,
                card_hover: 0xFF213047,
                header_bg: 0xFF101724,
                input_bg: 0xFF162030,
                border_subtle: 0x1EFFFFFF,
                border_strong: 0x33FFFFFF,
                divider: 0x14FFFFFF,
                accent: 0xFF2AABEE,
                accent_light: 0xFF56CCF2,
                accent_dark: 0xFF1A8CD8,
                accent_subtle: 0x262AABEE,
                text_primary: 0xFFF4F7FB,
                text_secondary: 0xFF98AAC2,
                text_tertiary: 0xFF667B96,
                text_on_accent: 0xFFFFFFFF,
                bubble_in_bg: 0xFF182334,
                bubble_in_border: 0x1AFFFFFF,
                bubble_out_bg: 0xFF1F5382,
                bubble_out_bg_end: 0xFF2B6BA3,
                bubble_out_border: 0x3063B3ED,
                badge_unread_bg: 0xFF2AABEE,
                badge_muted_bg: 0xFF33445C,
                online_green: 0xFF22C55E,
                danger: 0xFFF43F5E,
                warning: 0xFFF59E0B,
                success: 0xFF34D399,
                code_bg: 0xFF0B1019,
                quote_bar: 0xFF47C1FF,
                selection_bg: 0x382AABEE,
                wallpaper_top: 0xFF0B1220,
                wallpaper_bottom: 0xFF111D30,
                wallpaper_glow_a: 0x2C2AABEE,
                wallpaper_glow_b: 0x226366F1,
                wallpaper_motif: 0x0E93C5FD,
                composer_bg: 0xFF162030,
            },
            // Signature "Telegram Alpine Light" — crisp pure-white sidebar, airy glacier-sky chat wallpaper,
            // shadow-framed white incoming bubbles, and iconic Telegram soft-azure outgoing bubbles.
            Self::DaylightMica => ThemePalette {
                preset: self,
                window_bg: 0xFFE6EEF6,
                sidebar_bg: 0xFFFFFFFF,
                surface_bg: 0xFFF7FAFD,
                surface_elevated: 0xFFFFFFFF,
                card_bg: 0xFFF3F7FB,
                card_hover: 0xFFE8F1FA,
                header_bg: 0xFFFFFFFF,
                input_bg: 0xFFF1F5F9,
                border_subtle: 0x180F172A,
                border_strong: 0x2B0F172A,
                divider: 0x120F172A,
                accent: 0xFF1A96DE,
                accent_light: 0xFF2AABEE,
                accent_dark: 0xFF0E74B3,
                accent_subtle: 0x1B1A96DE,
                text_primary: 0xFF0F172A,
                text_secondary: 0xFF52637A,
                text_tertiary: 0xFF7B8CA3,
                text_on_accent: 0xFFFFFFFF,
                bubble_in_bg: 0xFFFFFFFF,
                bubble_in_border: 0x160F172A,
                bubble_out_bg: 0xFFD6EEFF,
                bubble_out_bg_end: 0xFFE4F6FF,
                bubble_out_border: 0x331A96DE,
                badge_unread_bg: 0xFF1A96DE,
                badge_muted_bg: 0xFF94A3B8,
                online_green: 0xFF16A34A,
                danger: 0xFFDC2626,
                warning: 0xFFD97706,
                success: 0xFF059669,
                code_bg: 0xFFF1F5F9,
                quote_bar: 0xFF1A96DE,
                selection_bg: 0x291A96DE,
                wallpaper_top: 0xFFDAE8F5,
                wallpaper_bottom: 0xFFE5EFF7,
                wallpaper_glow_a: 0x3838BDF8,
                wallpaper_glow_b: 0x2834D399,
                wallpaper_motif: 0x140E74B3,
                composer_bg: 0xFFFFFFFF,
            },
            // True AMOLED pure-black dark mode with indigo-blue accents
            Self::MidnightObsidian => ThemePalette {
                preset: self,
                window_bg: 0xFF06080D,
                sidebar_bg: 0xFF0B0F17,
                surface_bg: 0xFF101520,
                surface_elevated: 0xFF151C2B,
                card_bg: 0xFF121826,
                card_hover: 0xFF1A2336,
                header_bg: 0xFF0A0D14,
                input_bg: 0xFF121824,
                border_subtle: 0x1AFFFFFF,
                border_strong: 0x2EFFFFFF,
                divider: 0x12FFFFFF,
                accent: 0xFF3B82F6,
                accent_light: 0xFF60A5FA,
                accent_dark: 0xFF2563EB,
                accent_subtle: 0x263B82F6,
                text_primary: 0xFFF8FAFC,
                text_secondary: 0xFF94A3B8,
                text_tertiary: 0xFF64748B,
                text_on_accent: 0xFFFFFFFF,
                bubble_in_bg: 0xFF141B29,
                bubble_in_border: 0x18FFFFFF,
                bubble_out_bg: 0xFF1A3C6E,
                bubble_out_bg_end: 0xFF224E8F,
                bubble_out_border: 0x3060A5FA,
                badge_unread_bg: 0xFF3B82F6,
                badge_muted_bg: 0xFF334155,
                online_green: 0xFF4ADE80,
                danger: 0xFFF87171,
                warning: 0xFFFBBF24,
                success: 0xFF34D399,
                code_bg: 0xFF05070B,
                quote_bar: 0xFF60A5FA,
                selection_bg: 0x383B82F6,
                wallpaper_top: 0xFF05070C,
                wallpaper_bottom: 0xFF0B101C,
                wallpaper_glow_a: 0x243B82F6,
                wallpaper_glow_b: 0x1E8B5CF6,
                wallpaper_motif: 0x0C93C5FD,
                composer_bg: 0xFF111722,
            },
            // Lush forest emerald & graphite palette
            Self::EmeraldGraphite => ThemePalette {
                preset: self,
                window_bg: 0xFF0B1210,
                sidebar_bg: 0xFF101A17,
                surface_bg: 0xFF14211D,
                surface_elevated: 0xFF1B2B26,
                card_bg: 0xFF172621,
                card_hover: 0xFF20342E,
                header_bg: 0xFF0F1815,
                input_bg: 0xFF15221E,
                border_subtle: 0x1EFFFFFF,
                border_strong: 0x33FFFFFF,
                divider: 0x14FFFFFF,
                accent: 0xFF10B981,
                accent_light: 0xFF34D399,
                accent_dark: 0xFF059669,
                accent_subtle: 0x2610B981,
                text_primary: 0xFFECFDF5,
                text_secondary: 0xFF9AB8AF,
                text_tertiary: 0xFF688A80,
                text_on_accent: 0xFF031711,
                bubble_in_bg: 0xFF172722,
                bubble_in_border: 0x1AFFFFFF,
                bubble_out_bg: 0xFF104F3E,
                bubble_out_bg_end: 0xFF166852,
                bubble_out_border: 0x3034D399,
                badge_unread_bg: 0xFF10B981,
                badge_muted_bg: 0xFF354F47,
                online_green: 0xFF34D399,
                danger: 0xFFF87171,
                warning: 0xFFFBBF24,
                success: 0xFF6EE7B7,
                code_bg: 0xFF080E0C,
                quote_bar: 0xFF34D399,
                selection_bg: 0x3810B981,
                wallpaper_top: 0xFF0A1210,
                wallpaper_bottom: 0xFF0F1E1A,
                wallpaper_glow_a: 0x2610B981,
                wallpaper_glow_b: 0x1E06B6D4,
                wallpaper_motif: 0x0E6EE7B7,
                composer_bg: 0xFF15221E,
            },
            // Accessible High Contrast
            Self::HighContrast => ThemePalette {
                preset: self,
                window_bg: 0xFF000000,
                sidebar_bg: 0xFF000000,
                surface_bg: 0xFF080808,
                surface_elevated: 0xFF121212,
                card_bg: 0xFF000000,
                card_hover: 0xFF1A1A1A,
                header_bg: 0xFF000000,
                input_bg: 0xFF000000,
                border_subtle: 0xFFFFFFFF,
                border_strong: 0xFF1AEBFF,
                divider: 0xFFFFFFFF,
                accent: 0xFF1AEBFF,
                accent_light: 0xFF7CF5FF,
                accent_dark: 0xFF00B8CC,
                accent_subtle: 0x331AEBFF,
                text_primary: 0xFFFFFFFF,
                text_secondary: 0xFFE2E8F0,
                text_tertiary: 0xFFCBD5E1,
                text_on_accent: 0xFF000000,
                bubble_in_bg: 0xFF000000,
                bubble_in_border: 0xFFFFFFFF,
                bubble_out_bg: 0xFF002B36,
                bubble_out_bg_end: 0xFF003B4A,
                bubble_out_border: 0xFF1AEBFF,
                badge_unread_bg: 0xFF1AEBFF,
                badge_muted_bg: 0xFF475569,
                online_green: 0xFF00FF66,
                danger: 0xFFFF4D6D,
                warning: 0xFFFFEE00,
                success: 0xFF00FF66,
                code_bg: 0xFF000000,
                quote_bar: 0xFF1AEBFF,
                selection_bg: 0x551AEBFF,
                wallpaper_top: 0xFF000000,
                wallpaper_bottom: 0xFF000000,
                wallpaper_glow_a: 0x00000000,
                wallpaper_glow_b: 0x00000000,
                wallpaper_motif: 0x181AEBFF,
                composer_bg: 0xFF080808,
            },
        }
    }
}

/// Resolved semantic color tokens for the active FerroGram WinUI 3 preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemePalette {
    pub preset: ThemePreset,
    pub window_bg: u32,
    pub sidebar_bg: u32,
    pub surface_bg: u32,
    pub surface_elevated: u32,
    pub card_bg: u32,
    pub card_hover: u32,
    pub header_bg: u32,
    pub input_bg: u32,
    pub border_subtle: u32,
    pub border_strong: u32,
    pub divider: u32,
    pub accent: u32,
    pub accent_light: u32,
    pub accent_dark: u32,
    pub accent_subtle: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
    pub text_tertiary: u32,
    pub text_on_accent: u32,
    pub bubble_in_bg: u32,
    pub bubble_in_border: u32,
    pub bubble_out_bg: u32,
    pub bubble_out_bg_end: u32,
    pub bubble_out_border: u32,
    pub badge_unread_bg: u32,
    pub badge_muted_bg: u32,
    pub online_green: u32,
    pub danger: u32,
    pub warning: u32,
    pub success: u32,
    pub code_bg: u32,
    pub quote_bar: u32,
    pub selection_bg: u32,
    pub wallpaper_top: u32,
    pub wallpaper_bottom: u32,
    pub wallpaper_glow_a: u32,
    pub wallpaper_glow_b: u32,
    pub wallpaper_motif: u32,
    pub composer_bg: u32,
}

impl ThemePalette {
    pub fn color(argb: u32) -> Color {
        Color::from_argb(
            ((argb >> 24) & 0xFF) as u8,
            ((argb >> 16) & 0xFF) as u8,
            ((argb >> 8) & 0xFF) as u8,
            (argb & 0xFF) as u8,
        )
    }

    pub fn brush(argb: u32) -> Rc<dyn IBrush> {
        Rc::new(ImmutableSolidColorBrush::from_uint32(argb))
    }

    pub fn hex(argb: u32) -> String {
        format!("#{argb:08X}")
    }
}
