//! Curated WinUI 3 surface & accent palettes for FerroGram.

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
            Self::TelegramCobalt => ThemePalette {
                preset: self,
                window_bg: 0xFF111620,
                sidebar_bg: 0xFF151C28,
                surface_bg: 0xFF18202E,
                surface_elevated: 0xFF1F293B,
                card_bg: 0xFF1D2738,
                card_hover: 0xFF253247,
                header_bg: 0xFF161E2C,
                input_bg: 0xFF0F141D,
                border_subtle: 0xFF283549,
                border_strong: 0xFF384A66,
                divider: 0xFF233044,
                accent: 0xFF2AABEE,
                accent_light: 0xFF54C5FF,
                accent_dark: 0xFF1C8AC6,
                accent_subtle: 0x2B2AABEE,
                text_primary: 0xFFF1F5F9,
                text_secondary: 0xFF9FB0C7,
                text_tertiary: 0xFF6B7F99,
                text_on_accent: 0xFFFFFFFF,
                bubble_in_bg: 0xFF1E293B,
                bubble_in_border: 0xFF2D3C53,
                bubble_out_bg: 0xFF18456E,
                bubble_out_border: 0xFF256196,
                badge_unread_bg: 0xFF2AABEE,
                badge_muted_bg: 0xFF3B4A60,
                online_green: 0xFF22C55E,
                danger: 0xFFEF4444,
                warning: 0xFFF59E0B,
                success: 0xFF34D399,
                code_bg: 0xFF0D131D,
                quote_bar: 0xFF38BDF8,
                selection_bg: 0x442AABEE,
            },
            Self::DaylightMica => ThemePalette {
                preset: self,
                window_bg: 0xFFEEF3F8,
                sidebar_bg: 0xFFF5F8FC,
                surface_bg: 0xFFFAFCFF,
                surface_elevated: 0xFFFFFFFF,
                card_bg: 0xFFFFFFFF,
                card_hover: 0xFFEAF2FA,
                header_bg: 0xFFF6F9FD,
                input_bg: 0xFFFFFFFF,
                border_subtle: 0xFFD9E2EC,
                border_strong: 0xFFBCCCDC,
                divider: 0xFFE2E8F0,
                accent: 0xFF0088CC,
                accent_light: 0xFF2AABEE,
                accent_dark: 0xFF006BA1,
                accent_subtle: 0x1F0088CC,
                text_primary: 0xFF0F172A,
                text_secondary: 0xFF475569,
                text_tertiary: 0xFF64748B,
                text_on_accent: 0xFFFFFFFF,
                bubble_in_bg: 0xFFFFFFFF,
                bubble_in_border: 0xFFDCE5F0,
                bubble_out_bg: 0xFFD9F0FF,
                bubble_out_border: 0xFFAADAF9,
                badge_unread_bg: 0xFF0088CC,
                badge_muted_bg: 0xFF94A3B8,
                online_green: 0xFF16A34A,
                danger: 0xFFDC2626,
                warning: 0xFFD97706,
                success: 0xFF059669,
                code_bg: 0xFFF1F5F9,
                quote_bar: 0xFF0088CC,
                selection_bg: 0x330088CC,
            },
            Self::MidnightObsidian => ThemePalette {
                preset: self,
                window_bg: 0xFF090C12,
                sidebar_bg: 0xFF0E131D,
                surface_bg: 0xFF111722,
                surface_elevated: 0xFF182132,
                card_bg: 0xFF141B29,
                card_hover: 0xFF1C2639,
                header_bg: 0xFF0D111A,
                input_bg: 0xFF080B10,
                border_subtle: 0xFF1F2B3F,
                border_strong: 0xFF30425E,
                divider: 0xFF1B2537,
                accent: 0xFF60A5FA,
                accent_light: 0xFF93C5FD,
                accent_dark: 0xFF3B82F6,
                accent_subtle: 0x2960A5FA,
                text_primary: 0xFFF8FAFC,
                text_secondary: 0xFF94A3B8,
                text_tertiary: 0xFF64748B,
                text_on_accent: 0xFF040914,
                bubble_in_bg: 0xFF151E2E,
                bubble_in_border: 0xFF233148,
                bubble_out_bg: 0xFF173558,
                bubble_out_border: 0xFF27548A,
                badge_unread_bg: 0xFF3B82F6,
                badge_muted_bg: 0xFF334155,
                online_green: 0xFF4ADE80,
                danger: 0xFFF87171,
                warning: 0xFFFBBF24,
                success: 0xFF34D399,
                code_bg: 0xFF070A10,
                quote_bar: 0xFF60A5FA,
                selection_bg: 0x4460A5FA,
            },
            Self::EmeraldGraphite => ThemePalette {
                preset: self,
                window_bg: 0xFF0E1513,
                sidebar_bg: 0xFF131D1A,
                surface_bg: 0xFF16221F,
                surface_elevated: 0xFF1E2E2A,
                card_bg: 0xFF1A2824,
                card_hover: 0xFF233631,
                header_bg: 0xFF121C19,
                input_bg: 0xFF0C1210,
                border_subtle: 0xFF253B35,
                border_strong: 0xFF35544B,
                divider: 0xFF20332E,
                accent: 0xFF10B981,
                accent_light: 0xFF34D399,
                accent_dark: 0xFF059669,
                accent_subtle: 0x2B10B981,
                text_primary: 0xFFECFDF5,
                text_secondary: 0xFF9AB8AF,
                text_tertiary: 0xFF6A8A80,
                text_on_accent: 0xFF031711,
                bubble_in_bg: 0xFF1A2925,
                bubble_in_border: 0xFF284039,
                bubble_out_bg: 0xFF13483A,
                bubble_out_border: 0xFF1E6A55,
                badge_unread_bg: 0xFF10B981,
                badge_muted_bg: 0xFF354F47,
                online_green: 0xFF34D399,
                danger: 0xFFF87171,
                warning: 0xFFFBBF24,
                success: 0xFF6EE7B7,
                code_bg: 0xFF0A100E,
                quote_bar: 0xFF34D399,
                selection_bg: 0x4410B981,
            },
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
