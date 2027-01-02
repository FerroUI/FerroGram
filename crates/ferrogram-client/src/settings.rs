//! The settings of this device. They are kept beside the session and never leave the device.

use crate::host::host;
use serde::{Deserialize, Serialize};

const KEY: &str = "ferrogram_settings_v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeChoice {
    System,
    Light,
    Dark,
}

/// Where a tool panel is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PanelPlace {
    /// Beside the chat, always visible.
    Pinned,
    /// A tab on the edge of the window that opens over the chat.
    AutoHide,
    Hidden,
}

/// How much moves in the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Motion {
    /// As the system says: everything, or only fades when it asks for less.
    #[default]
    System,
    Full,
    Calm,
    Off,
}

/// How far the colours are from each other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Contrast {
    #[default]
    System,
    Usual,
    More,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeChoice,
    /// The place of the accent colour in the list of the theme.
    pub accent: usize,
    pub wallpaper: usize,
    pub motion: Motion,
    pub contrast: Contrast,
    /// The size of all text in percent, on top of that of the system.
    pub interface_size: u32,
    pub text_size: i32,
    /// Menus are those of the system, where it has its own.
    pub system_menus: bool,
    /// Enter sends and Shift+Enter starts a line, or the other way round.
    pub enter_sends: bool,
    pub notifications: bool,
    /// A notification says who wrote, and what.
    pub notification_names: bool,
    pub notification_text: bool,
    pub sounds: bool,
    /// What the window itself tells while it is in front.
    pub in_app_banners: bool,
    pub in_app_text: bool,
    pub in_app_sounds: bool,
    /// Messages that are pinned for everybody count like mentions.
    pub notify_pinned: bool,
    /// The number on the icon, with the muted chats, and of chats instead of messages.
    pub badge: bool,
    pub badge_muted: bool,
    pub badge_chats: bool,
    pub load_photos: bool,
    /// Files up to this size are downloaded without a click.
    pub load_files_mb: i32,
    /// Stickers that can move do so in the chats.
    pub move_stickers: bool,
    /// GIFs and video messages play by themselves in the chats.
    pub play_gifs: bool,
    /// The on-screen keyboard, and how it is set, as JSON.
    pub keyboard: bool,
    pub keyboard_look: String,
    pub recent_emoji: Vec<String>,
    /// The bots whose pages were opened after a question.
    pub known_apps: Vec<i64>,
    pub chats_panel: PanelPlace,
    pub info_panel: PanelPlace,
    pub chats_width: f64,
    pub info_width: f64,
    pub voice_rate: f64,
    /// Saved Messages are shown by the chats they come from.
    pub saved_by_chat: bool,
    /// The language messages are translated to.
    pub translate_to: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::System,
            accent: 0,
            wallpaper: 0,
            motion: Motion::System,
            contrast: Contrast::System,
            interface_size: 100,
            text_size: 14,
            system_menus: true,
            enter_sends: true,
            notifications: true,
            notification_names: true,
            notification_text: true,
            sounds: true,
            in_app_banners: true,
            in_app_text: true,
            in_app_sounds: true,
            notify_pinned: true,
            badge: true,
            badge_muted: false,
            badge_chats: false,
            load_photos: true,
            load_files_mb: 5,
            move_stickers: true,
            play_gifs: true,
            keyboard: false,
            keyboard_look: String::new(),
            recent_emoji: Vec::new(),
            known_apps: Vec::new(),
            chats_panel: PanelPlace::Pinned,
            info_panel: PanelPlace::Hidden,
            chats_width: 340.0,
            info_width: 340.0,
            voice_rate: 1.0,
            saved_by_chat: false,
            translate_to: "en".into(),
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        host().load(KEY).and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        if let Ok(json) = serde_json::to_string(self) {
            host().save(KEY, &json);
        }
    }

    /// Puts an emoji first in the list of those used last.
    pub fn use_emoji(&mut self, emoji: &str) {
        self.recent_emoji.retain(|known| known != emoji);
        self.recent_emoji.insert(0, emoji.to_string());
        self.recent_emoji.truncate(36);
    }
}
