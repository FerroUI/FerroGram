//! The player and the recorder of GStreamer, which is opened at run time: FerroGram starts without
//! it, and then has no sound.

use ferrogram_client::host::PlayState;
use libloading::Library;
use std::cell::{Cell, RefCell};
use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::path::Path;
use std::ptr::null_mut;
use std::sync::LazyLock;

pub const RECORDS_AS: &str = "ogg";

const PAUSED: c_int = 3;
const PLAYING: c_int = 4;
const NOTHING: c_int = 1;
const TIME: c_int = 3;
const SECOND: f64 = 1e9;

const ENDED: c_uint = 1;
const ERROR: c_uint = 1 << 1;
const ELEMENT: c_uint = 1 << 15;

/// The start of every message (`GstMiniObject`), and what kind it is of.
#[repr(C)]
struct Message {
    kind_of_object: usize,
    counts: [c_int; 2],
    flags: c_uint,
    functions: [*const c_void; 3],
    values: c_uint,
    more: *const c_void,
    kind: c_uint,
}

#[repr(C)]
struct Problem {
    domain: u32,
    code: c_int,
    text: *const c_char,
}

macro_rules! functions {
    ($($library:ident = $file:literal { $($name:ident($($kind:ty),*) $(-> $answer:ty)?;)* })*) => {
        /// The functions that are used, by the names they have in C.
        struct Gst {
            $($($name: unsafe extern "C" fn($($kind),*) $(-> $answer)?,)*)*
            _libraries: [Library; 2],
        }

        impl Gst {
            fn open() -> Result<Self, libloading::Error> {
                // SAFETY: the libraries of the system, whose functions have the types that are written here.
                unsafe {
                    $(let $library = Library::new($file)?;)*
                    Ok(Self {
                        $($($name: *$library.get(concat!(stringify!($name), "\0").as_bytes())?,)*)*
                        _libraries: [$($library),*],
                    })
                }
            }
        }
    };
}

functions! {
    gstreamer = "libgstreamer-1.0.so.0" {
        gst_init_check(*mut c_int, *mut *mut *mut c_char, *mut *mut Problem) -> c_int;
        gst_parse_launch(*const c_char, *mut *mut Problem) -> *mut c_void;
        gst_element_set_state(*mut c_void, c_int) -> c_int;
        gst_element_get_state(*mut c_void, *mut c_int, *mut c_int, u64) -> c_int;
        gst_element_query_position(*mut c_void, c_int, *mut i64) -> c_int;
        gst_element_query_duration(*mut c_void, c_int, *mut i64) -> c_int;
        gst_element_seek(*mut c_void, f64, c_int, c_int, c_int, i64, c_int, i64) -> c_int;
        gst_element_send_event(*mut c_void, *mut c_void) -> c_int;
        gst_event_new_eos() -> *mut c_void;
        gst_element_get_bus(*mut c_void) -> *mut c_void;
        gst_bus_pop(*mut c_void) -> *mut Message;
        gst_message_parse_error(*mut Message, *mut *mut Problem, *mut *mut c_char);
        gst_message_get_structure(*mut Message) -> *const c_void;
        gst_structure_to_string(*const c_void) -> *mut c_char;
        gst_mini_object_unref(*mut Message);
        gst_object_unref(*mut c_void);
    }
    glib = "libglib-2.0.so.0" {
        g_free(*mut c_void);
        g_error_free(*mut Problem);
    }
}

static GST: LazyLock<Option<Gst>> = LazyLock::new(|| {
    let gst = Gst::open().ok()?;
    // SAFETY: GStreamer takes no arguments of a command here, and may be started more than once.
    let ready = unsafe { (gst.gst_init_check)(null_mut(), null_mut(), null_mut()) };
    (ready != 0).then_some(gst)
});

fn gst() -> Result<&'static Gst, String> {
    GST.as_ref().ok_or_else(|| "GStreamer is not installed".to_string())
}

/// Takes the text out of a problem, and gives it back to the system.
///
/// # Safety
/// `problem` is null or comes from GStreamer, and is not used afterwards.
unsafe fn said(gst: &Gst, problem: *mut Problem) -> String {
    if problem.is_null() {
        return "GStreamer did not say why".to_string();
    }
    unsafe {
        let text = CStr::from_ptr((*problem).text).to_string_lossy().into_owned();
        (gst.g_error_free)(problem);
        text
    }
}

/// What the chain of elements said since the last look.
#[derive(Default)]
struct News {
    ended: bool,
    error: Option<String>,
    loud: Option<f64>,
}

/// A chain of elements that runs.
struct Chain {
    gst: &'static Gst,
    chain: *mut c_void,
    bus: *mut c_void,
}

impl Chain {
    fn new(elements: &str) -> Result<Self, String> {
        let gst = gst()?;
        let elements = CString::new(elements).map_err(|error| error.to_string())?;
        // SAFETY: the chain and its bus are given back when this is dropped, here as below.
        unsafe {
            let mut problem = null_mut();
            let chain = (gst.gst_parse_launch)(elements.as_ptr(), &mut problem);
            if chain.is_null() {
                return Err(said(gst, problem));
            }
            let chain = Self { gst, chain, bus: (gst.gst_element_get_bus)(chain) };
            // A chain with an element that is missing is given back with the problem.
            if problem.is_null() { Ok(chain) } else { Err(said(gst, problem)) }
        }
    }

    fn go(&self, state: c_int) -> bool {
        unsafe { (self.gst.gst_element_set_state)(self.chain, state) != 0 }
    }

    fn news(&self) -> News {
        let mut news = News::default();
        unsafe {
            loop {
                let message = (self.gst.gst_bus_pop)(self.bus);
                if message.is_null() {
                    return news;
                }
                match (*message).kind {
                    ENDED => news.ended = true,
                    ERROR => {
                        let (mut problem, mut more) = (null_mut(), null_mut());
                        (self.gst.gst_message_parse_error)(message, &mut problem, &mut more);
                        (self.gst.g_free)(more.cast());
                        news.error = Some(said(self.gst, problem));
                    }
                    ELEMENT => {
                        let told = (self.gst.gst_message_get_structure)(message);
                        if !told.is_null() {
                            let text = (self.gst.gst_structure_to_string)(told);
                            news.loud = loudness(&CStr::from_ptr(text).to_string_lossy()).or(news.loud);
                            (self.gst.g_free)(text.cast());
                        }
                    }
                    _ => {}
                }
                (self.gst.gst_mini_object_unref)(message);
            }
        }
    }

    fn time(&self, ask: unsafe extern "C" fn(*mut c_void, c_int, *mut i64) -> c_int) -> Option<f64> {
        let mut time = 0;
        let known = unsafe { ask(self.chain, TIME, &mut time) };
        (known != 0 && time >= 0).then_some(time as f64 / SECOND)
    }
}

impl Drop for Chain {
    fn drop(&mut self) {
        self.go(NOTHING);
        unsafe {
            (self.gst.gst_object_unref)(self.bus);
            (self.gst.gst_object_unref)(self.chain);
        }
    }
}

/// The decibels of a message of `level`, as a part of what an input can hold.
fn loudness(told: &str) -> Option<f64> {
    let values = told.strip_prefix("level,")?.split_once("rms=")?.1;
    let values = values.split_once(['<', '{'])?.1;
    let first = values.split([',', '>', '}']).next()?.trim();
    let decibels: f64 = first.trim_start_matches("(double)").trim().parse().ok()?;
    Some((10_f64.powf(decibels / 20.0) * 4.0).min(1.0))
}

fn quoted(path: &Path) -> Result<String, String> {
    let path = path.to_str().ok_or("the folder has a name that is not text")?;
    Ok(format!("\"{}\"", path.replace('\\', "\\\\").replace('"', "\\\"")))
}

pub struct Player {
    chain: Chain,
    paused: Cell<bool>,
    rate: Cell<f64>,
    ended: Cell<bool>,
}

impl Player {
    pub fn open(path: &Path) -> Result<Self, String> {
        Self::into_sink(path, "autoaudiosink")
    }

    fn into_sink(path: &Path, sink: &str) -> Result<Self, String> {
        let start = format!("filesrc location={} ! decodebin ! audioconvert ! audioresample", quoted(path)?);
        // `scaletempo` keeps the voice as high as it is when it speaks faster.
        let chain = Chain::new(&format!("{start} ! scaletempo ! audioconvert ! audioresample ! {sink}"))
            .or_else(|_| Chain::new(&format!("{start} ! {sink}")))?;
        chain.go(PAUSED);
        // The file is on the disk, so its start is there in a moment.
        let state = unsafe { (chain.gst.gst_element_get_state)(chain.chain, null_mut(), null_mut(), 2_000_000_000) };
        match chain.news().error {
            Some(error) => Err(error),
            None if state == 0 => Err("the sound cannot be read".to_string()),
            None => Ok(Self { chain, paused: Cell::new(true), rate: Cell::new(1.0), ended: Cell::new(false) }),
        }
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.set(paused);
        self.chain.go(if paused { PAUSED } else { PLAYING });
    }

    fn go_to(&self, seconds: f64) {
        const AT_ONCE: c_int = 1;
        const EXACTLY: c_int = 1 << 1;
        let time = (seconds.max(0.0) * SECOND) as i64;
        unsafe { (self.chain.gst.gst_element_seek)(self.chain.chain, self.rate.get(), TIME, AT_ONCE | EXACTLY, 1, time, 0, -1) };
    }

    pub fn seek(&self, seconds: f64) {
        self.go_to(seconds);
    }

    pub fn set_rate(&self, rate: f64) {
        if self.rate.replace(rate) != rate {
            self.go_to(self.chain.time(self.chain.gst.gst_element_query_position).unwrap_or(0.0));
        }
    }

    pub fn state(&self) -> Result<PlayState, String> {
        let news = self.chain.news();
        if let Some(error) = news.error {
            return Err(error);
        }
        let ended = self.ended.get() || news.ended;
        self.ended.set(ended);
        let position = self.chain.time(self.chain.gst.gst_element_query_position).unwrap_or(0.0);
        let duration = self.chain.time(self.chain.gst.gst_element_query_duration).unwrap_or(0.0);
        Ok(PlayState { playing: !ended && !self.paused.get(), position, duration, ended })
    }
}

// ---- Recording ------------------------------------------------------------------------------

pub fn can_record() -> bool {
    gst().is_ok()
}

/// The sound server of the desktop asks the user when it wants to.
pub fn ask(answer: Box<dyn FnOnce(Result<(), String>)>) {
    answer(Ok(()));
}

pub struct Recorder {
    chain: Chain,
    loud: Cell<Option<f64>>,
    written: RefCell<Option<Result<(), String>>>,
}

impl Recorder {
    pub fn start(path: &Path) -> Result<Self, String> {
        Self::from_source(path, "autoaudiosrc")
    }

    fn from_source(path: &Path, source: &str) -> Result<Self, String> {
        let chain = Chain::new(&format!(
            "{source} ! queue ! audioconvert ! audioresample ! audio/x-raw,rate=48000,channels=1 \
             ! level interval=50000000 ! opusenc bitrate=32000 audio-type=voice ! oggmux ! filesink location={}",
            quoted(path)?
        ))?;
        if !chain.go(PLAYING) {
            return Err(chain.news().error.unwrap_or_else(|| "No microphone was found".to_string()));
        }
        Ok(Self { chain, loud: Cell::new(None), written: RefCell::new(None) })
    }

    /// How loud it is, from 0 to 1, once it listens.
    pub fn level(&self) -> Result<Option<f64>, String> {
        let news = self.chain.news();
        if let Some(error) = news.error {
            eprintln!("The recorder stopped: {error}");
            return Err("The microphone cannot be used".to_string());
        }
        self.loud.set(news.loud.or(self.loud.get()));
        Ok(self.loud.get())
    }

    /// The end goes through the chain after the sound, and the file is complete when it came out.
    pub fn stop(&self) {
        unsafe { (self.chain.gst.gst_element_send_event)(self.chain.chain, (self.chain.gst.gst_event_new_eos)()) };
    }

    pub fn written(&self) -> Option<Result<(), String>> {
        let news = self.chain.news();
        let mut written = self.written.borrow_mut();
        if let Some(error) = news.error {
            *written = Some(Err(error));
        } else if news.ended {
            self.chain.go(NOTHING);
            *written = Some(Ok(()));
        }
        written.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn until<T>(mut look: impl FnMut() -> Option<T>) -> T {
        let since = Instant::now();
        loop {
            if let Some(found) = look() {
                return found;
            }
            assert!(since.elapsed() < Duration::from_secs(10), "it took too long");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_level_is_read_from_its_message() {
        let told = "level, endtime=(guint64)50000000, rms=(GValueArray)< -20, -3 >, peak=(GValueArray)< -1 >;";
        assert!((loudness(told).unwrap() - 0.4).abs() < 1e-9);
        assert!(loudness("level, rms=(double){ -inf };").unwrap() < 1e-9);
        assert!(loudness("other, rms=(double){ 1 };").is_none());
    }

    /// A tone in place of the microphone is recorded, and the file is played into nothing.
    #[test]
    fn what_was_recorded_can_be_played() {
        if gst().is_err() {
            return eprintln!("skipped: GStreamer is not installed");
        }
        let file = std::env::temp_dir().join(format!("ferrogram \"sound\" {}.ogg", std::process::id()));
        let recorder = Recorder::from_source(&file, "audiotestsrc is-live=true volume=0.25").unwrap();
        let loud = until(|| recorder.level().unwrap());
        assert!((0.3..=1.0).contains(&loud), "{loud}");
        std::thread::sleep(Duration::from_millis(600));
        recorder.stop();
        until(|| recorder.written()).unwrap();
        drop(recorder);
        let bytes = std::fs::read(&file).unwrap();
        assert!(bytes.starts_with(b"OggS") && bytes[28..].starts_with(b"OpusHead"), "{:?}", &bytes[..40]);

        let player = Player::into_sink(&file, "fakesink sync=true").unwrap();
        player.set_rate(2.0);
        let length = player.state().unwrap().duration;
        assert!((0.5..3.0).contains(&length), "{length}");
        player.set_paused(false);
        assert!(until(|| Some(player.state().unwrap()).filter(|state| state.ended)).duration > 0.5);
        drop(player);
        std::fs::remove_file(file).unwrap();
    }
}
