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

/// What a video player shows.
#[derive(Clone, Debug, PartialEq)]
pub enum VideoSource {
    Bytes { bytes: Rc<[u8]>, mime: String },
    Url(String),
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
    /// Hands over files that are pasted or dropped on the window.
    fn on_files(&self, _taken: Rc<dyn Fn(Vec<PickedFile>)>) {}

    /// Decodes a picture the renderer does not know, such as WebP, to RGBA that is not
    /// premultiplied, with its longest side no larger than `side` unless that is zero.
    fn decode_image(&self, _bytes: Rc<[u8]>, _side: u32, done: Box<dyn FnOnce(Option<Decoded>)>) {
        done(None);
    }

    /// Shows a document with the viewer of the host over a part of the window.
    fn has_documents(&self) -> bool {
        false
    }
    /// Whether that viewer shows no more than the first page.
    fn shows_one_page(&self) -> bool {
        false
    }
    fn document_show(&self, _bytes: Rc<[u8]>, _mime: &str, _bounds: [f64; 4]) {}
    fn document_move(&self, _bounds: [f64; 4]) {}
    fn document_hide(&self) {}

    /// Whether the host can play and record.
    fn has_audio(&self) -> bool {
        false
    }
    fn audio_play(&self, _bytes: Rc<[u8]>, _mime: &str, _rate: f64, _events: Box<dyn Fn(PlayState)>) {}
    fn audio_pause(&self, _paused: bool) {}
    fn audio_seek(&self, _seconds: f64) {}
    fn audio_rate(&self, _rate: f64) {}
    fn audio_stop(&self) {}
    fn can_record(&self) -> bool {
        false
    }
    fn record_start(&self, _level: Box<dyn Fn(f64, f64)>, _failed: Box<dyn Fn(String)>) {}
    fn record_stop(&self, _keep: bool, done: Box<dyn FnOnce(Option<Recording>)>) {
        done(None);
    }

    /// Shows a video over a part of the window, in units of the window.
    fn has_video(&self) -> bool {
        false
    }
    fn video_show(&self, _source: VideoSource, _bounds: [f64; 4], _looped: bool) {}
    fn video_move(&self, _bounds: [f64; 4]) {}
    fn video_hide(&self) {}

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
