//! The page behind the client: `wwwroot/host.js` does the work, and its answers come back through
//! `hostEvent`.

use ferrogram_app::ui;
use ferrogram_client::client;
use ferrogram_client::host::{
    set_host, Decoded, Host, PickKind, PickedFile, PlayState, Recording, SocketEvents, VideoSource,
};
use ferrogram_controls::avatar::gradient;
use ferrogram_controls::device_fonts::{Drawer, Wanted};
use ferrogram_core::voice;
use ferrogram_mtproto::dc_endpoint;
use ferroui_base::ferro_thread_local;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = socketOpen)]
    fn socket_open(id: u32, url: &str, other: &str);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = socketSend)]
    fn socket_send(id: u32, bytes: &[u8]);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = socketClose)]
    fn socket_close(id: u32);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = load)]
    fn load(key: &str) -> Option<String>;
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = save)]
    fn save(key: &str, value: &str);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = remove)]
    fn remove(key: &str);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = cacheGet)]
    fn cache_get(id: u32, key: &str);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = cachePut)]
    fn cache_put(key: &str, bytes: &[u8]);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = cacheClear)]
    fn cache_clear();
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = fetchFile)]
    fn fetch_file(id: u32, url: &str);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = copyText)]
    fn copy_text(text: &str);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = openUrl)]
    fn open_url(url: &str);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = pickFiles)]
    fn pick_files(id: u32, kinds: &str, multiple: bool);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = saveFile)]
    fn save_file(name: &str, mime: &str, bytes: &[u8]);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = openFile)]
    fn open_file(mime: &str, bytes: &[u8]) -> bool;
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = decodeImage)]
    fn decode_image(id: u32, bytes: &[u8], side: u32);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = drawGlyphs)]
    fn draw_glyphs(id: u32, wanted: &str);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = hasDocuments)]
    fn has_documents() -> bool;
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = showsOnePage)]
    fn shows_one_page() -> bool;
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = documentShow)]
    fn document_show(bytes: &[u8], x: f64, y: f64, width: f64, height: f64);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = documentMove)]
    fn document_move(x: f64, y: f64, width: f64, height: f64);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = documentHide)]
    fn document_hide();
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = videoShow)]
    fn video_show(bytes: &[u8], mime: &str, url: &str, looped: bool, x: f64, y: f64, width: f64, height: f64);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = videoMove)]
    fn video_move(x: f64, y: f64, width: f64, height: f64);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = videoHide)]
    fn video_hide();
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = audioPlay)]
    fn audio_play(id: u32, bytes: &[u8], mime: &str, rate: f64);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = audioPause)]
    fn audio_pause(paused: bool);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = audioSeek)]
    fn audio_seek(seconds: f64);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = audioRate)]
    fn audio_rate(rate: f64);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = audioStop)]
    fn audio_stop();
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = canRecord)]
    fn can_record() -> bool;
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = recordStart)]
    fn record_start(id: u32);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = recordStop)]
    fn record_stop(id: u32, keep: bool);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = setUnread)]
    fn set_unread(count: i32);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = hasScreenKeyboard)]
    fn has_screen_keyboard() -> bool;
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = setDark)]
    fn set_dark(dark: bool);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = playsTones)]
    fn plays_tones() -> bool;
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = playTone)]
    fn play_tone(bytes: &[u8]);
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = dataAddress)]
    fn data_address(mime: &str, bytes: &[u8]) -> Option<String>;
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = faceAddress)]
    fn face_address(initials: &str, top: &str, bottom: &str) -> Option<String>;
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = utcOffset)]
    fn utc_offset() -> f64;
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = isVisible)]
    fn is_visible() -> bool;
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = device)]
    fn device() -> String;
}

/// Something the page tells.
struct Event {
    name: String,
    bytes: Vec<u8>,
    text: String,
    numbers: Vec<f64>,
}

impl Event {
    fn number(&self, at: usize) -> f64 {
        self.numbers.get(at).copied().unwrap_or(0.0)
    }

    fn file(self) -> PickedFile {
        let (width, height, duration) = (self.number(0) as i32, self.number(1) as i32, self.number(2));
        let (name, mime) = self.text.split_once('\n').unwrap_or((&self.text, "application/octet-stream"));
        PickedFile { name: name.to_string(), mime: mime.to_string(), bytes: self.bytes.into(), width, height, duration }
    }
}

/// Takes what the page tells about one request. It answers whether more may come.
type Listener = Rc<dyn Fn(Event) -> bool>;

ferro_thread_local! {
    static LISTENERS: RefCell<HashMap<u32, Listener>> = RefCell::new(HashMap::new());
    static LAST: Cell<u32> = const { Cell::new(0) };
}

fn listen(listener: impl Fn(Event) -> bool + 'static) -> u32 {
    let id = LAST.with(|last| {
        last.set(last.get() + 1);
        last.get()
    });
    LISTENERS.with(|all| all.borrow_mut().insert(id, Rc::new(listener)));
    id
}

/// Waits for one answer.
fn listen_once(listener: impl FnOnce(Event) + 'static) -> u32 {
    let listener = Cell::new(Some(listener));
    listen(move |event| {
        if let Some(listener) = listener.take() {
            listener(event);
        }
        false
    })
}

fn forget(id: u32) {
    LISTENERS.with(|all| all.borrow_mut().remove(&id));
}

#[wasm_bindgen(js_name = hostEvent)]
pub fn host_event(id: u32, name: String, bytes: Vec<u8>, text: String, numbers: Vec<f64>) {
    let listener = LISTENERS.with(|all| all.borrow().get(&id).cloned());
    if let Some(listener) = listener {
        if !listener(Event { name, bytes, text, numbers }) {
            forget(id);
        }
    }
}

/// Collects the files of one choice and hands them over together.
fn collect_files(files: &RefCell<Vec<PickedFile>>, event: Event) -> Option<Vec<PickedFile>> {
    match event.name.as_str() {
        "file" => files.borrow_mut().push(event.file()),
        "too-large" => client().complain(format!("{} is too large to be sent from a browser.", event.text)),
        "unreadable" => client().complain(format!("The file could not be read. {}", event.text)),
        _ => return Some(files.take()),
    }
    None
}

#[derive(Default)]
struct Page {
    sockets: RefCell<HashMap<u64, u32>>,
    files: RefCell<Option<Rc<dyn Fn(Vec<PickedFile>)>>>,
    seen: RefCell<Option<Rc<dyn Fn()>>>,
}

impl Page {
    /// What the page tells without being asked.
    fn told(&self, dropped: &RefCell<Vec<PickedFile>>, event: Event) {
        match event.name.as_str() {
            "seen" => {
                let seen = self.seen.borrow().clone();
                if let Some(seen) = seen {
                    seen();
                }
            }
            "escape" => {
                ui().back();
            }
            "video-failed" => client().complain("This browser cannot play the video. Save it to watch it."),
            "sound-failed" => client().complain("This browser cannot play the sound. Save it to listen to it."),
            _ => {
                let taken = self.files.borrow().clone();
                if let (Some(files), Some(taken)) = (collect_files(dropped, event), taken) {
                    taken(files);
                }
            }
        }
    }
}

impl Host for Page {
    fn socket_open(&self, connection: u64, dc: i32, events: SocketEvents) {
        let id = listen(move |event| {
            match event.name.as_str() {
                "open" => (events.open)(),
                "bytes" => (events.bytes)(event.bytes),
                _ => {
                    (events.closed)(event.text);
                    return false;
                }
            }
            true
        });
        self.sockets.borrow_mut().insert(connection, id);
        let server = dc_endpoint(dc);
        socket_open(id, server.ws_url, server.ws_fallback_url);
    }
    fn socket_send(&self, connection: u64, bytes: Vec<u8>) {
        if let Some(id) = self.sockets.borrow().get(&connection) {
            socket_send(*id, &bytes);
        }
    }
    fn socket_close(&self, connection: u64) {
        if let Some(id) = self.sockets.borrow_mut().remove(&connection) {
            forget(id);
            socket_close(id);
        }
    }

    fn load(&self, key: &str) -> Option<String> {
        load(key)
    }
    fn save(&self, key: &str, value: &str) {
        save(key, value);
    }
    fn remove(&self, key: &str) {
        remove(key);
    }

    fn cache_get(&self, key: &str, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        cache_get(listen_once(|event| done((event.name == "found").then_some(event.bytes))), key);
    }
    fn cache_put(&self, key: &str, bytes: Rc<[u8]>) {
        cache_put(key, &bytes);
    }
    fn cache_clear(&self) {
        cache_clear();
    }

    fn fetch(&self, url: &str, done: Box<dyn FnOnce(Result<Vec<u8>, String>)>) {
        fetch_file(listen_once(|event| done(if event.name == "found" { Ok(event.bytes) } else { Err(event.text) })), url);
    }

    fn copy_text(&self, text: &str) {
        copy_text(text);
    }
    fn open_url(&self, url: &str) {
        open_url(url);
    }
    fn pick_files(&self, kind: PickKind, multiple: bool, done: Box<dyn FnOnce(Vec<PickedFile>)>) {
        let (files, done) = (RefCell::default(), Cell::new(Some(done)));
        let id = listen(move |event| match collect_files(&files, event) {
            Some(files) => {
                if let Some(done) = done.take() {
                    done(files);
                }
                false
            }
            None => true,
        });
        let kinds = match kind {
            PickKind::Any => "",
            PickKind::Media => "image/*,video/*",
            PickKind::Image => "image/*",
        };
        pick_files(id, kinds, multiple);
    }
    fn save_file(&self, name: &str, mime: &str, bytes: Rc<[u8]>) {
        save_file(name, mime, &bytes);
    }
    fn open_file(&self, _name: &str, mime: &str, bytes: Rc<[u8]>) -> bool {
        open_file(mime, &bytes)
    }
    fn on_files(&self, taken: Rc<dyn Fn(Vec<PickedFile>)>) {
        *self.files.borrow_mut() = Some(taken);
    }

    fn decode_image(&self, bytes: Rc<[u8]>, side: u32, done: Box<dyn FnOnce(Option<Decoded>)>) {
        let id = listen_once(|event| {
            let (width, height) = (event.number(0) as u32, event.number(1) as u32);
            done((event.name == "picture").then_some(Decoded { width, height, rgba: event.bytes }));
        });
        decode_image(id, &bytes, side);
    }

    fn has_documents(&self) -> bool {
        has_documents()
    }
    fn shows_one_page(&self) -> bool {
        shows_one_page()
    }

    fn document_show(&self, bytes: Rc<[u8]>, _mime: &str, [x, y, width, height]: [f64; 4]) {
        document_show(&bytes, x, y, width, height);
    }
    fn document_move(&self, [x, y, width, height]: [f64; 4]) {
        document_move(x, y, width, height);
    }
    fn document_hide(&self) {
        document_hide();
    }

    fn has_audio(&self) -> bool {
        true
    }
    fn audio_play(&self, bytes: Rc<[u8]>, mime: &str, rate: f64, events: Box<dyn Fn(PlayState)>) {
        let id = listen(move |event| {
            let ended = event.number(3) > 0.0;
            events(PlayState {
                playing: event.number(0) > 0.0,
                position: event.number(1),
                duration: event.number(2),
                ended,
            });
            !ended
        });
        audio_play(id, &bytes, mime, rate);
    }
    fn audio_pause(&self, paused: bool) {
        audio_pause(paused);
    }
    fn audio_seek(&self, seconds: f64) {
        audio_seek(seconds);
    }
    fn audio_rate(&self, rate: f64) {
        audio_rate(rate);
    }
    fn audio_stop(&self) {
        audio_stop();
    }
    fn can_record(&self) -> bool {
        can_record()
    }
    fn record_start(&self, level: Box<dyn Fn(f64, f64)>, failed: Box<dyn Fn(String)>) {
        record_start(listen(move |event| {
            if event.name == "level" {
                level(event.number(0), event.number(1));
                return true;
            }
            failed(event.text);
            false
        }));
    }
    fn record_stop(&self, keep: bool, done: Box<dyn FnOnce(Option<Recording>)>) {
        let id = listen_once(|event| {
            done((event.name == "recording").then(|| {
                let duration = event.number(0);
                let waveform = event.numbers.iter().skip(1).map(|value| *value as u8).collect();
                let in_ogg = voice::is_webm(&event.bytes).then(|| voice::webm_to_ogg(&event.bytes)).flatten();
                match in_ogg {
                    Some(bytes) => Recording { bytes: bytes.into(), mime: "audio/ogg".into(), duration, waveform },
                    None => Recording { bytes: event.bytes.into(), mime: event.text, duration, waveform },
                }
            }));
        });
        record_stop(id, keep);
    }

    fn has_video(&self) -> bool {
        true
    }
    fn video_show(&self, source: VideoSource, [x, y, width, height]: [f64; 4], looped: bool) {
        match source {
            VideoSource::Bytes { bytes, mime } => video_show(&bytes, &mime, "", looped, x, y, width, height),
            VideoSource::Url(url) => video_show(&[], "", &url, looped, x, y, width, height),
        }
    }
    fn video_move(&self, [x, y, width, height]: [f64; 4]) {
        video_move(x, y, width, height);
    }
    fn video_hide(&self) {
        video_hide();
    }

    fn set_unread(&self, count: i32) {
        set_unread(count);
    }
    fn plays_tones(&self) -> bool {
        plays_tones()
    }
    fn play_tone(&self, sound: Option<(Rc<[u8]>, &str)>) {
        play_tone(sound.as_ref().map_or(&[], |(bytes, _)| bytes));
    }
    fn notice_address(&self, _name: &str, mime: &str, bytes: &[u8]) -> Option<String> {
        data_address(mime, bytes)
    }
    fn face_address(&self, initials: &str, color: i32) -> Option<String> {
        let css = |argb: u32| format!("#{:06x}", argb & 0x00FF_FFFF);
        let (top, bottom) = gradient(color);
        face_address(initials, &css(top), &css(bottom))
    }
    fn has_screen_keyboard(&self) -> bool {
        has_screen_keyboard()
    }
    fn set_dark(&self, dark: bool) {
        set_dark(dark);
    }

    fn utc_offset(&self) -> i64 {
        utc_offset() as i64
    }
    fn is_visible(&self) -> bool {
        is_visible()
    }
    fn on_seen(&self, seen: Rc<dyn Fn()>) {
        *self.seen.borrow_mut() = Some(seen);
    }
    fn device(&self) -> (String, String) {
        let device = device();
        let (browser, system) = device.split_once('\n').unwrap_or((&device, "Unknown"));
        (browser.to_string(), system.to_string())
    }
}

/// Makes the page the host of the client.
pub fn install() {
    let page = Rc::new(Page::default());
    set_host(page.clone());
    let dropped = RefCell::default();
    let listener: Listener = Rc::new(move |event| {
        page.told(&dropped, event);
        true
    });
    LISTENERS.with(|all| all.borrow_mut().insert(0, listener));
}

/// Draws glyphs with the fonts of the device.
pub fn drawer() -> Drawer {
    Rc::new(|wanted: Vec<Wanted>, done: Box<dyn FnOnce(Vec<u8>)>| {
        let lines: Vec<String> =
            wanted.iter().map(|item| format!("{}{}", if item.bold { 'b' } else { 'r' }, item.text)).collect();
        draw_glyphs(listen_once(|event| done(event.bytes)), &lines.join("\n"));
    })
}
