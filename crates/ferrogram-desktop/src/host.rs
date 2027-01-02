//! The desktop behind the client: TCP connections, files on the disk and the applications of the system.

use crate::sound;
use ferrogram_client::host::{is_only_shown, may_open, Host, PickKind, PickedFile, PlayState, Recording, SocketEvents};
use ferrogram_controls::avatar::{self, Face};
use ferrogram_mtproto::dc_endpoint;
use ferroui_base::ferro_thread_local;
use ferroui_base::input::platform::ClipboardExtensions;
use ferroui_base::platform::storage::file_io::StorageProviderHelpers;
use ferroui_base::platform::storage::{FilePickerFileTypes, FilePickerOpenOptions, FilePickerSaveOptions, IStorageItem, IStorageProvider};
use ferroui_base::threading::{Dispatcher, DispatcherPriority};
use ferroui_base::Ref;
use ferroui_controls::{Application, Window};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
#[cfg(target_os = "macos")]
use std::ffi::{c_char, c_int, c_void, CString};
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{channel, Sender};
use std::time::Duration;

struct Connection {
    outgoing: Sender<Vec<u8>>,
    events: Rc<SocketEvents>,
}

ferro_thread_local! {
    static CONNECTIONS: RefCell<HashMap<u64, Connection>> = RefCell::new(HashMap::new());
}

/// Runs something with the events of a connection, on the thread of the interface.
fn tell(id: u64, last: bool, run: impl FnOnce(&SocketEvents) + Send + 'static) {
    Dispatcher::ui_thread().post(
        move || {
            let events = CONNECTIONS.with(|all| {
                let mut all = all.borrow_mut();
                let events = all.get(&id).map(|connection| connection.events.clone());
                if last {
                    all.remove(&id);
                }
                events
            });
            if let Some(events) = events {
                run(&events);
            }
        },
        DispatcherPriority::NORMAL,
    );
}

fn connect(address: &str) -> std::io::Result<TcpStream> {
    let mut problem = std::io::Error::other("the address has no number");
    for address in address.to_socket_addrs()? {
        match TcpStream::connect_timeout(&address, Duration::from_secs(12)) {
            Ok(stream) => return Ok(stream),
            Err(error) => problem = error,
        }
    }
    Err(problem)
}

fn run_connection(id: u64, address: String, outgoing: std::sync::mpsc::Receiver<Vec<u8>>) {
    let mut stream = match connect(&address) {
        Ok(stream) => stream,
        Err(error) => return tell(id, true, move |events| (events.closed)(error.to_string())),
    };
    let _ = stream.set_nodelay(true);
    let _ = stream.set_write_timeout(Some(Duration::from_secs(20)));
    let Ok(mut writer) = stream.try_clone() else {
        return tell(id, true, |events| (events.closed)("the connection cannot be written".into()));
    };
    std::thread::spawn(move || {
        // The channel ends when the connection is closed from this side.
        while let Ok(bytes) = outgoing.recv() {
            if writer.write_all(&bytes).is_err() {
                break;
            }
        }
        let _ = writer.shutdown(Shutdown::Both);
    });
    tell(id, false, |events| (events.open)());
    let mut buffer = vec![0_u8; 64 * 1024];
    loop {
        match stream.read(&mut buffer) {
            Ok(0) => return tell(id, true, |events| (events.closed)("the server closed the connection".into())),
            Ok(count) => {
                let bytes = buffer[..count].to_vec();
                tell(id, false, move |events| (events.bytes)(bytes));
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return tell(id, true, move |events| (events.closed)(error.to_string())),
        }
    }
}

fn main_window() -> Option<Ref<Window>> {
    let lifetime = Application::current()?.application_lifetime()?;
    lifetime.as_classic_desktop_style_application_lifetime()?.main_window()
}

pub struct Desktop {
    settings: PathBuf,
    cache: PathBuf,
    /// Counts the files that were given an address.
    shown: Cell<u32>,
}

/// The files that were shown are kept until the application ends, or a day when it could not end.
const KEPT_AFTER_A_CRASH: Duration = Duration::from_secs(24 * 60 * 60);

fn folder(variable: &str, below_home: &str) -> PathBuf {
    let base = std::env::var_os(variable).map(PathBuf::from).or_else(|| {
        let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
        Some(PathBuf::from(home).join(below_home))
    });
    base.unwrap_or_else(|| PathBuf::from(".")).join("ferrogram")
}

/// A name that no file system refuses.
fn safe_name(name: &str) -> String {
    let name: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    match name.trim_matches(['.', ' ']) {
        "" => "file".into(),
        name => name.chars().take(120).collect(),
    }
}

/// The name under which a file of a kind is shown. The programs of the system go by the name alone.
fn name_for(name: &str, mime: &str) -> String {
    let name = safe_name(name);
    let kind = name.rsplit_once('.').map(|(_, kind)| kind.to_ascii_lowercase()).unwrap_or_default();
    match mime {
        "application/pdf" if kind != "pdf" => format!("{name}.pdf"),
        "video/webm" if kind != "webm" => format!("{name}.webm"),
        "video/quicktime" if kind != "mov" => format!("{name}.mov"),
        _ if mime.starts_with("video/") && !["mp4", "m4v", "mov", "webm", "mkv", "avi"].contains(&kind.as_str()) => format!("{name}.mp4"),
        _ => name,
    }
}

/// Tells the system that a file came from somebody else, so it looks at a program before it runs it.
fn mark_as_received(path: &Path) {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt;
        unsafe extern "C" {
            fn setxattr(path: *const c_char, name: *const c_char, value: *const c_void, size: usize, position: u32, options: c_int) -> c_int;
        }
        let Ok(place) = CString::new(path.as_os_str().as_bytes()) else { return };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_secs());
        let mark = format!("0081;{now:x};FerroGram;");
        // SAFETY: both names end with a zero, and the value is as long as it says.
        unsafe { setxattr(place.as_ptr(), c"com.apple.quarantine".as_ptr(), mark.as_ptr().cast(), mark.len(), 0, 0) };
    }
    #[cfg(windows)]
    {
        let mut mark = path.as_os_str().to_owned();
        mark.push(":Zone.Identifier");
        // A disk that keeps no marks takes none.
        let _ = std::fs::write(mark, "[ZoneTransfer]\r\nZoneId=3\r\n");
    }
    // Elsewhere a file that is written is no program before the user makes it one.
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = path;
}

impl Desktop {
    pub fn new() -> Self {
        let cache = folder("XDG_CACHE_HOME", ".cache");
        for left in std::fs::read_dir(cache.join("shown")).into_iter().flatten().flatten() {
            let age = left.metadata().and_then(|data| data.modified()).ok().and_then(|time| time.elapsed().ok());
            if age.is_some_and(|age| age > KEPT_AFTER_A_CRASH) {
                let _ = std::fs::remove_dir_all(left.path());
            }
        }
        Self { settings: folder("XDG_CONFIG_HOME", ".config"), cache, shown: Cell::new(0) }
    }

    /// Where the files are that players and pages open, apart from those of another window of the application.
    fn shown_files(&self) -> PathBuf {
        self.cache.join("shown").join(std::process::id().to_string())
    }

    fn setting(&self, key: &str) -> PathBuf {
        self.settings.join(format!("{}.json", safe_name(key)))
    }

    fn cached(&self, key: &str) -> PathBuf {
        self.cache.join("files").join(safe_name(key))
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.shown_files());
    }
}

impl Desktop {
    /// Takes the shown files away when the application ends: macOS ends it without a drop.
    pub fn clean_up_at_the_end(&self) {
        let files = self.shown_files();
        later(move || {
            let Some(lifetime) = Application::current().and_then(|app| app.application_lifetime()) else { return };
            let Some(lifetime) = lifetime.as_classic_desktop_style_application_lifetime() else { return };
            let end = move |_: &_| {
                sound::stop();
                let _ = std::fs::remove_dir_all(&files);
            };
            lifetime.exit(Rc::new(end)).detach();
        });
    }
}

/// Writes a file that only the user can read: the session holds the key of the account.
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let fresh = path.with_extension("new");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&fresh)?.write_all(bytes)?;
    std::fs::rename(fresh, path)
}

fn storage() -> Option<Rc<dyn IStorageProvider>> {
    Some(main_window()?.storage_provider())
}

/// Runs something once the application has its window.
fn later(run: impl FnOnce() + 'static) {
    drop(Dispatcher::ui_thread().start_local(async move { run() }));
}

/// The size of a picture, from the start of its bytes.
fn picture_size(bytes: &[u8]) -> (i32, i32) {
    let word = |at: usize| bytes.get(at..at + 2).map_or(0, |b| u16::from_be_bytes([b[0], b[1]]) as i32);
    if bytes.starts_with(b"\x89PNG") {
        return (word(18), word(22));
    }
    if bytes.starts_with(b"GIF8") {
        let small = |at: usize| bytes.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as i32);
        return (small(6), small(8));
    }
    if bytes.starts_with(&[0xFF, 0xD8]) {
        let mut at = 2;
        while bytes.get(at) == Some(&0xFF) {
            let kind = bytes.get(at + 1).copied().unwrap_or(0);
            if (0xC0..=0xCF).contains(&kind) && ![0xC4, 0xC8, 0xCC].contains(&kind) {
                return (word(at + 7), word(at + 5));
            }
            at += 2 + word(at + 2).max(2) as usize;
        }
    }
    (0, 0)
}

fn kind_of(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or_default().to_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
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

/// Starts the application of the system for a file or an address.
fn start(target: &std::ffi::OsStr) -> bool {
    #[cfg(target_os = "macos")]
    let command = std::process::Command::new("open").arg(target).spawn();
    #[cfg(windows)]
    let command = std::process::Command::new("rundll32").arg("url.dll,FileProtocolHandler").arg(target).spawn();
    #[cfg(not(any(target_os = "macos", windows)))]
    let command = std::process::Command::new("xdg-open").arg(target).spawn();
    command.is_ok()
}

impl Host for Desktop {
    fn socket_open(&self, connection: u64, dc: i32, events: SocketEvents) {
        let (outgoing, queue) = channel();
        CONNECTIONS.with(|all| all.borrow_mut().insert(connection, Connection { outgoing, events: Rc::new(events) }));
        let address = dc_endpoint(dc).tcp_addr.to_string();
        std::thread::spawn(move || run_connection(connection, address, queue));
    }

    fn socket_send(&self, connection: u64, bytes: Vec<u8>) {
        CONNECTIONS.with(|all| {
            if let Some(connection) = all.borrow().get(&connection) {
                let _ = connection.outgoing.send(bytes);
            }
        });
    }

    fn socket_close(&self, connection: u64) {
        CONNECTIONS.with(|all| all.borrow_mut().remove(&connection));
    }

    fn load(&self, key: &str) -> Option<String> {
        std::fs::read_to_string(self.setting(key)).ok()
    }

    fn save(&self, key: &str, value: &str) {
        if let Err(error) = write_private(&self.setting(key), value.as_bytes()) {
            eprintln!("The settings were not written: {error}");
        }
    }

    fn remove(&self, key: &str) {
        let _ = std::fs::remove_file(self.setting(key));
    }

    fn cache_get(&self, key: &str, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        done(std::fs::read(self.cached(key)).ok());
    }

    fn cache_put(&self, key: &str, bytes: Rc<[u8]>) {
        let _ = write_private(&self.cached(key), &bytes);
    }

    fn cache_clear(&self) {
        let _ = std::fs::remove_dir_all(self.cache.join("files"));
    }

    fn copy_text(&self, text: &str) {
        if let Some(clipboard) = main_window().and_then(|window| window.clipboard()) {
            let text = text.to_string();
            drop(Dispatcher::ui_thread().start_local(async move {
                let _ = clipboard.set_text_async(Some(&text)).await;
            }));
        }
    }

    fn open_url(&self, url: &str) {
        if may_open(url) {
            start(url.as_ref());
        }
    }

    fn pick_files(&self, kind: PickKind, multiple: bool, done: Box<dyn FnOnce(Vec<PickedFile>)>) {
        let Some(storage) = storage() else { return done(Vec::new()) };
        let mut options = FilePickerOpenOptions::new();
        options.set_allow_multiple(multiple);
        if kind == PickKind::Image {
            options.set_file_type_filter(Some(vec![FilePickerFileTypes::image_all()]));
        }
        drop(Dispatcher::ui_thread().start_local(async move {
            let mut picked = Vec::new();
            for file in storage.open_file_picker_async(options).await.unwrap_or_default() {
                let Ok(mut stream) = file.open_read_async().await else { continue };
                let mut bytes = Vec::new();
                if stream.read_to_end(&mut bytes).is_ok() {
                    let (width, height) = picture_size(&bytes);
                    let name = file.name();
                    picked.push(PickedFile { mime: kind_of(&name).into(), name, bytes: bytes.into(), width, height, duration: 0.0 });
                }
            }
            done(picked);
        }));
    }

    fn save_file(&self, name: &str, _mime: &str, bytes: Rc<[u8]>) {
        let Some(storage) = storage() else { return };
        let mut options = FilePickerSaveOptions::new();
        options.set_suggested_file_name(Some(safe_name(name)));
        drop(Dispatcher::ui_thread().start_local(async move {
            let Ok(Some(file)) = storage.save_file_picker_async(options).await else { return };
            let written = match file.open_write_async().await {
                Ok(mut stream) => stream.write_all(&bytes).and_then(|()| stream.flush()),
                Err(error) => Err(error),
            };
            let item: &dyn IStorageItem = &*file;
            if let Some(path) = item.try_get_local_path() {
                mark_as_received(Path::new(&path));
            }
            match written {
                Ok(()) => ferrogram_client::client().say(&format!("{} was saved.", file.name())),
                Err(error) => ferrogram_client::client().complain(format!("The file was not saved: {error}")),
            }
        }));
    }

    fn open_file(&self, name: &str, mime: &str, bytes: Rc<[u8]>) -> bool {
        let name = name_for(name, mime);
        let path = self.cache.join("opened").join(&name);
        if !is_only_shown(&name) || write_private(&path, &bytes).is_err() {
            return false;
        }
        mark_as_received(&path);
        start(path.as_os_str())
    }

    fn fetch(&self, url: &str, done: Box<dyn FnOnce(Result<Vec<u8>, String>)>) {
        done(site_file(url).map(<[u8]>::to_vec).ok_or_else(|| "The file is not available here.".to_string()));
    }

    fn site_address(&self, url: &str) -> Option<String> {
        let path = self.shown_files().join("site").join(safe_name(url));
        if !path.exists() {
            write_private(&path, site_file(url)?).ok()?;
        }
        Some(file_address(path.to_str()?))
    }

    fn address_of(&self, name: &str, mime: &str, bytes: Rc<[u8]>) -> Option<String> {
        let name = name_for(name, mime);
        if !is_only_shown(&name) {
            return None;
        }
        let number = self.shown.get();
        self.shown.set(number + 1);
        let path = self.shown_files().join(number.to_string()).join(name);
        write_private(&path, &bytes).ok()?;
        Some(file_address(path.to_str()?))
    }

    fn release_address(&self, address: &str) {
        let Some(number) = address.rsplit('/').nth(1).filter(|number| number.parse::<u32>().is_ok()) else { return };
        let _ = std::fs::remove_dir_all(self.shown_files().join(number));
    }

    /// WebKitGTK has no viewer for documents.
    fn has_documents(&self) -> bool {
        cfg!(any(target_os = "macos", windows))
    }

    fn has_audio(&self) -> bool {
        true
    }

    fn audio_play(&self, bytes: Rc<[u8]>, mime: &str, rate: f64, events: Box<dyn Fn(PlayState)>) {
        sound::play(&self.shown_files(), &bytes, mime, rate, events);
    }

    fn audio_pause(&self, paused: bool) {
        sound::pause(paused);
    }

    fn audio_seek(&self, seconds: f64) {
        sound::seek(seconds);
    }

    fn audio_rate(&self, rate: f64) {
        sound::rate(rate);
    }

    fn audio_stop(&self) {
        sound::stop();
    }

    fn can_record(&self) -> bool {
        sound::can_record()
    }

    fn record_start(&self, level: Box<dyn Fn(f64, f64)>, failed: Box<dyn Fn(String)>) {
        sound::record(&self.shown_files(), level, failed);
    }

    fn record_stop(&self, keep: bool, done: Box<dyn FnOnce(Option<Recording>)>) {
        sound::end_record(keep, done);
    }

    /// The sounds inside of the window. Those of a notification are played by the system.
    fn play_tone(&self, tone: Option<(Rc<[u8]>, &str)>) {
        sound::tone(&self.shown_files(), tone.as_ref().map(|(bytes, mime)| (&bytes[..], *mime)));
    }

    fn set_unread(&self, count: i32) {
        // The count is known before the window is.
        later(move || {
            if let Some(window) = main_window() {
                window.set_title(Some(if count > 0 { format!("({count}) FerroGram") } else { "FerroGram".to_string() }));
            }
        });
    }

    fn notice_address(&self, name: &str, mime: &str, bytes: &[u8]) -> Option<String> {
        let kind = mime.rsplit('/').next().unwrap_or_default();
        let path = self.cache.join("notifications").join(format!("{}.{kind}", safe_name(name)));
        if std::fs::read(&path).ok().as_deref() != Some(bytes) {
            write_private(&path, bytes).ok()?;
        }
        Some(StorageProviderHelpers::uri_from_file_path(path.to_str()?, false).to_string())
    }

    fn face_address(&self, initials: &str, color: i32) -> Option<String> {
        let name = format!("initials-{}-{color}", initials.chars().map(|c| format!("{:x}", c as u32)).collect::<Vec<_>>().join("-"));
        let face = Face { initials: initials.to_string(), color, icon: None, photo: None };
        self.notice_address(&name, "image/png", &avatar::png(face, 192)?)
    }

    fn is_visible(&self) -> bool {
        main_window().is_some_and(|window| window.is_active())
    }

    fn on_seen(&self, seen: Rc<dyn Fn()>) {
        later(move || {
            if let Some(window) = main_window() {
                window.activated(move || seen()).detach();
            }
        });
    }

    fn utc_offset(&self) -> i64 {
        offset_of_the_system().unwrap_or(0)
    }

    fn device(&self) -> (String, String) {
        let system = match std::env::consts::OS {
            "macos" => "macOS",
            "windows" => "Windows",
            "linux" => "Linux",
            other => other,
        };
        (format!("{system} computer"), system.into())
    }
}

/// The `file` address of a full path.
fn file_address(path: &str) -> String {
    let mut address = String::from(if path.starts_with('/') { "file://" } else { "file:///" });
    for byte in path.replace('\\', "/").bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' | b':' => address.push(byte as char),
            _ => address.push_str(&format!("%{byte:02X}")),
        }
    }
    address
}

/// Seconds between local time and UTC.
fn offset_of_the_system() -> Option<i64> {
    #[cfg(windows)]
    let output = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", "(Get-TimeZone).GetUtcOffset((Get-Date)).TotalSeconds"])
        .output()
        .ok()?;
    #[cfg(windows)]
    return String::from_utf8_lossy(&output.stdout).trim().parse().ok();
    #[cfg(not(windows))]
    {
        let output = std::process::Command::new("date").arg("+%z").output().ok()?;
        zone(String::from_utf8_lossy(&output.stdout).trim())
    }
}

/// A file that lies beside the application on its site is within this one.
fn site_file(url: &str) -> Option<&'static [u8]> {
    match url {
        "media/sintel-sample.mp4" => Some(include_bytes!("../../ferrogram-browser/wwwroot/media/sintel-sample.mp4")),
        "media/sintel-round.mp4" => Some(include_bytes!("../../ferrogram-browser/wwwroot/media/sintel-round.mp4")),
        "media/sintel-loop.mp4" => Some(include_bytes!("../../ferrogram-browser/wwwroot/media/sintel-loop.mp4")),
        "media/planet.webm" => Some(include_bytes!("../../ferrogram-browser/wwwroot/media/planet.webm")),
        "media/planet.webp" => Some(include_bytes!("../../ferrogram-browser/wwwroot/media/planet.webp")),
        _ => None,
    }
}

/// Reads a zone such as `+0130`.
#[cfg_attr(windows, allow(dead_code))]
fn zone(text: &str) -> Option<i64> {
    let (sign, digits) = (if text.starts_with('-') { -1 } else { 1 }, text.trim_start_matches(['+', '-']));
    let (hours, minutes): (i64, i64) = (digits.get(..2)?.parse().ok()?, digits.get(2..4)?.parse().ok()?);
    Some(sign * (hours * 3600 + minutes * 60))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_of_files_are_escaped() {
        assert_eq!(super::file_address("/Users/me/a b/plan #1.pdf"), "file:///Users/me/a%20b/plan%20%231.pdf");
        assert_eq!(super::file_address("C:\\cache\\7\\clip.mp4"), "file:///C:/cache/7/clip.mp4");
    }

    /// The demo plays and saves the same films as on its site.
    #[test]
    fn the_files_of_the_demo_are_here() {
        let mut store = ferrogram_core::Store::default();
        ferrogram_core::demo::fill(&mut store, 1_800_000_000);
        let mut films = 0;
        for message in store.threads.values().flat_map(|thread| thread.messages.values()) {
            if let Some(ferrogram_core::FileSource::Url(url)) = message.document().map(|document| &document.file.source) {
                let size = message.document().map_or(0, |document| document.file.size);
                assert_eq!(site_file(url).map(|bytes| bytes.len() as i64), Some(size), "{url}");
                films += 1;
            }
        }
        assert!(films > 0);
    }

    #[test]
    fn a_file_is_shown_as_what_it_is() {
        for (name, mime, shown) in [
            ("plan", "application/pdf", "plan.pdf"),
            ("plan.xhtml", "application/pdf", "plan.xhtml.pdf"),
            ("plan.PDF", "application/pdf", "plan.PDF"),
            ("clip.html", "video/mp4", "clip.html.mp4"),
            ("clip.mov", "video/mp4", "clip.mov"),
            ("clip.mp4", "video/webm", "clip.mp4.webm"),
        ] {
            assert_eq!(name_for(name, mime), shown);
        }
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn a_received_file_is_marked() {
        let path = std::env::temp_dir().join(format!("ferrogram-received-{}.pdf", std::process::id()));
        std::fs::write(&path, b"%PDF").unwrap();
        mark_as_received(&path);
        #[cfg(target_os = "macos")]
        let mark = std::process::Command::new("xattr").args(["-p", "com.apple.quarantine"]).arg(&path).output().unwrap().stdout;
        #[cfg(windows)]
        let mark = std::fs::read(format!("{}:Zone.Identifier", path.display())).unwrap();
        let mark = String::from_utf8(mark).unwrap();
        assert!(mark.contains(if cfg!(windows) { "ZoneId=3" } else { ";FerroGram;" }), "{mark}");
        assert_eq!(std::fs::read(&path).unwrap(), b"%PDF");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn names_are_safe_for_every_disk() {
        assert_eq!(safe_name("a/b:c.txt"), "a_b_c.txt");
        assert_eq!(safe_name(".."), "file");
    }

    #[test]
    fn zones_are_seconds() {
        assert_eq!(zone("+0130"), Some(5400));
        assert_eq!(zone("-0500"), Some(-18_000));
        assert_eq!(zone("x"), None);
    }

    #[test]
    fn a_png_tells_its_size() {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend([0, 0, 1, 0, 0, 0, 0, 200]);
        assert_eq!(picture_size(&bytes), (256, 200));
    }
}
