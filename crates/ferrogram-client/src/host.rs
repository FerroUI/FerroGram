//! What the client needs from the system it runs on: sockets, storage, files, sound.
//!
//! The browser and the desktop host implement [`Host`]; every function has a default that does
//! nothing, so a host offers what it can. Callbacks run on the thread of the user interface.

use ferroui_base::ferro_thread_local;
use ferroui_base::threading::{DispatcherPriority, DispatcherTimer};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

/// What happens to a connection.
pub struct SocketEvents {
    pub open: Box<dyn Fn()>,
    pub bytes: Box<dyn Fn(Vec<u8>)>,
    /// The connection ended, with the reason. Nothing follows.
    pub closed: Box<dyn Fn(String)>,
}

/// What the user may choose in the file dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickKind {
    Any,
    Media,
    Image,
}

/// A file the user chose, pasted or dropped.
#[derive(Clone, Debug, PartialEq)]
pub struct PickedFile {
    pub name: String,
    pub mime: String,
    pub bytes: Rc<[u8]>,
    /// The size of a picture or a video, or zero.
    pub width: i32,
    pub height: i32,
    pub duration: f64,
}

/// What a file is, from its name.
pub fn mime_of(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or_default().to_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "avif" => "image/avif",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "ogg" | "oga" => "audio/ogg",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "json" => "application/json",
        "html" | "htm" => "text/html",
        "txt" | "md" | "rs" | "toml" | "csv" => "text/plain",
        _ => "application/octet-stream",
    }
}

/// The pixels of a picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Decoded {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// A voice message that was recorded.
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    pub bytes: Rc<[u8]>,
    pub mime: String,
    pub duration: f64,
    /// A hundred values from 0 to 31.
    pub waveform: Vec<u8>,
}

/// Where the playing sound is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayState {
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
    pub ended: bool,
}

pub trait Host {
    fn socket_open(&self, _connection: u64, _dc: i32, events: SocketEvents) {
        (events.closed)("this host has no network".into());
    }
    fn socket_send(&self, _connection: u64, _bytes: Vec<u8>) {}
    fn socket_close(&self, _connection: u64) {}

    fn load(&self, _key: &str) -> Option<String> {
        None
    }
    fn save(&self, _key: &str, _value: &str) {}
    fn remove(&self, _key: &str) {}

    /// Reads a file of the cache of downloads.
    fn cache_get(&self, _key: &str, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        done(None);
    }
    fn cache_put(&self, _key: &str, _bytes: Rc<[u8]>) {}
    fn cache_clear(&self) {}

    /// Reads a file that lies beside the application.
    fn fetch(&self, _url: &str, done: Box<dyn FnOnce(Result<Vec<u8>, String>)>) {
        done(Err("this host cannot read files of the site".into()));
    }

    /// The address under which a player opens a file that lies beside the application.
    fn site_address(&self, url: &str) -> Option<String> {
        Some(url.to_string())
    }

    fn copy_text(&self, _text: &str) {}
    fn open_url(&self, _url: &str) {}
    fn pick_files(&self, _kind: PickKind, _multiple: bool, done: Box<dyn FnOnce(Vec<PickedFile>)>) {
        done(Vec::new());
    }
    fn save_file(&self, _name: &str, _mime: &str, _bytes: Rc<[u8]>) {}
    /// Opens a file with the application of the system for its kind. It tells whether it can.
    fn open_file(&self, _name: &str, _mime: &str, _bytes: Rc<[u8]>) -> bool {
        false
    }
    /// The largest file that can be read at once, where there is a limit.
    fn largest_file(&self) -> Option<u64> {
        None
    }
    /// Finds out the size of pictures and videos and the length of sounds.
    fn measure(&self, files: Vec<PickedFile>, done: Box<dyn FnOnce(Vec<PickedFile>)>) {
        done(files);
    }

    /// Decodes a picture the renderer does not know, such as WebP, to RGBA that is not
    /// premultiplied, with its longest side no larger than `side` unless that is zero.
    fn decode_image(&self, _bytes: Rc<[u8]>, _side: u32, done: Box<dyn FnOnce(Option<Decoded>)>) {
        done(None);
    }

    /// An address under which a file in memory can be opened by a player or a page of the web, until
    /// it is released.
    fn address_of(&self, _name: &str, _mime: &str, _bytes: Rc<[u8]>) -> Option<String> {
        None
    }
    fn release_address(&self, _address: &str) {}
    /// Whether the web engine of the system shows documents.
    fn has_documents(&self) -> bool {
        false
    }
    /// Whether it shows no more than the first page.
    fn shows_one_page(&self) -> bool {
        false
    }

    /// Whether a video with an alpha channel lets the scene through, as stickers made of video need it.
    fn plays_clear_videos(&self) -> bool {
        false
    }

    /// Whether the host can play and record.
    fn has_audio(&self) -> bool {
        false
    }
    fn audio_play(&self, _bytes: Rc<[u8]>, _mime: &str, _rate: f64, _events: Box<dyn Fn(PlayState)>) {}
    fn audio_pause(&self, _paused: bool) {}
    fn audio_seek(&self, _seconds: f64) {}
    fn audio_rate(&self, _rate: f64) {}
    fn audio_stop(&self) {}
    /// The keyboard of the system does not open by itself while the app shows its own.
    fn keep_system_keyboard(&self, _closed: bool) {}

    fn can_record(&self) -> bool {
        false
    }
    fn record_start(&self, _level: Box<dyn Fn(f64, f64)>, _failed: Box<dyn Fn(String)>) {}
    fn record_stop(&self, _keep: bool, done: Box<dyn FnOnce(Option<Recording>)>) {
        done(None);
    }

    /// Shows the number of unread messages in the title of the window.
    fn set_unread(&self, _count: i32) {}
    /// Whether the window can play the sound of a notification now. Otherwise the system does.
    fn plays_tones(&self) -> bool {
        false
    }
    /// Plays a sound with its kind, or the one of the application.
    fn play_tone(&self, _sound: Option<(Rc<[u8]>, &str)>) {}
    /// Puts a picture or a sound where the notifications of the system can read it.
    fn notice_address(&self, _name: &str, _mime: &str, _bytes: &[u8]) -> Option<String> {
        None
    }
    /// The same for the picture of somebody without a photo: initials on one of seven colours.
    fn face_address(&self, _initials: &str, _color: i32) -> Option<String> {
        None
    }
    /// Whether a keyboard comes up on the screen when an input gets the focus.
    fn has_screen_keyboard(&self) -> bool {
        false
    }
    /// Gives what surrounds the window the colors of the theme.
    fn set_dark(&self, _dark: bool) {}

    fn utc_offset(&self) -> i64 {
        0
    }
    /// Whether the user looks at the window.
    fn is_visible(&self) -> bool {
        true
    }
    /// Tells when the user comes back to the window.
    fn on_seen(&self, _seen: Rc<dyn Fn()>) {}
    /// The names of the device and of the system, for the list of sessions.
    fn device(&self) -> (String, String) {
        ("Computer".into(), "Unknown".into())
    }
}

struct NoHost;

impl Host for NoHost {}

type Timer = Rc<dyn Fn(Duration, Box<dyn FnOnce()>)>;

ferro_thread_local! {
    static HOST: RefCell<Rc<dyn Host>> = RefCell::new(Rc::new(NoHost));
    static TIMER: RefCell<Option<Timer>> = const { RefCell::new(None) };
}

pub fn set_host(host: Rc<dyn Host>) {
    ferrogram_core::time::set_utc_offset(host.utc_offset());
    HOST.with(|slot| *slot.borrow_mut() = host);
}

pub fn host() -> Rc<dyn Host> {
    HOST.with(|slot| slot.borrow().clone())
}

/// Replaces the timers, for tests.
pub fn set_timer(timer: Option<Timer>) {
    TIMER.with(|slot| *slot.borrow_mut() = timer);
}

/// Runs an action once after a while.
pub fn after(delay: Duration, action: impl FnOnce() + 'static) {
    if let Some(timer) = TIMER.with(|slot| slot.borrow().clone()) {
        timer(delay, Box::new(action));
        return;
    }
    let action = RefCell::new(Some(action));
    DispatcherTimer::run_once(
        move || {
            if let Some(action) = action.borrow_mut().take() {
                action();
            }
        },
        delay,
        DispatcherPriority::DEFAULT,
    )
    .detach();
}

// ---- What comes from others ---------------------------------------------------------------------

/// Whether an address that somebody sent may be given to the system or to a new window. Others could
/// run a script in the page, open a file of the disk or start a program.
pub fn may_open(url: &str) -> bool {
    let (scheme, rest) = url.split_once(':').unwrap_or_default();
    match scheme.to_ascii_lowercase().as_str() {
        "https" | "http" => rest.starts_with("//"),
        "mailto" | "tel" => true,
        _ => false,
    }
}

/// Whether the program of the system for a file only shows or plays it. All others are saved, because
/// opening some of them would run them.
pub fn is_only_shown(name: &str) -> bool {
    const KINDS: &str = " pdf txt md csv rtf epub png jpg jpeg gif webp bmp heic tif tiff avif \
        mp4 m4v mov webm mkv avi mp3 m4a aac ogg oga opus flac wav docx xlsx pptx odt ods odp ";
    let kind = name.rsplit_once('.').map(|(_, kind)| kind.to_ascii_lowercase()).unwrap_or_default();
    !kind.is_empty() && kind.chars().all(|c| c.is_ascii_alphanumeric()) && KINDS.contains(&format!(" {kind} "))
}

/// A name without the characters that turn the direction of the text, which hide the kind of a file.
pub fn plain_name(name: &str) -> String {
    let turns = |c: char| matches!(c, '\u{200E}' | '\u{200F}' | '\u{061C}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}');
    name.chars().filter(|&c| !turns(c) && !c.is_control()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_addresses_of_the_web_are_opened() {
        for url in ["https://ferroui.com", "HTTP://example.com/a", "mailto:a@example.com", "tel:+15550100"] {
            assert!(may_open(url), "{url}");
        }
        for url in ["javascript:alert(1)", "JavaScript://%0aalert(1)", "file:///etc/passwd", "smb://host/share", "data:text/html,x", "vbscript:x", "https:x", "ferroui.com", ""] {
            assert!(!may_open(url), "{url}");
        }
    }

    #[test]
    fn what_could_run_is_saved() {
        for name in ["plan.PDF", "film.mp4", "a.b.docx", "voice.ogg"] {
            assert!(is_only_shown(name), "{name}");
        }
        for name in ["setup.exe", "run.command", "x.terminal", "a.pdf.scr", "page.html", "picture.svg", "macro.docm", "link.lnk", "app.jar", "none", "odd. ", "two.mp4 mp3", ""] {
            assert!(!is_only_shown(name), "{name}");
        }
    }

    #[test]
    fn a_name_hides_nothing() {
        assert_eq!(plain_name("photo\u{202E}gpj.exe"), "photogpj.exe");
        assert_eq!(plain_name("plan \u{2066}2027\u{2069}\n.pdf"), "plan 2027.pdf");
    }
}
