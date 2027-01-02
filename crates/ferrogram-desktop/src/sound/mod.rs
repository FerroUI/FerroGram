//! Sound: what plays voice messages, music and the tones, and what records a voice message. Each
//! system does both with its own player and recorder; the part here is the same for all of them.

#[cfg(target_os = "macos")]
#[path = "apple.rs"]
mod system;
#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod system;
#[cfg(windows)]
#[path = "windows.rs"]
mod system;
#[cfg(any(test, target_os = "macos"))]
mod caf;
#[cfg(any(test, windows, target_os = "macos"))]
mod opus;
#[cfg(any(test, windows))]
mod webm;

use crate::host::write_private;
use ferrogram_client::client;
use ferrogram_client::host::{after, PlayState, Recording};
use ferroui_base::reactive::Subscription;
use ferroui_base::ferro_thread_local;
use ferroui_base::threading::{DispatcherPriority, DispatcherTimer};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How often a playing sound says where it is, and a recording how loud it is.
const PLAYS: Duration = Duration::from_millis(100);
const RECORDS: Duration = Duration::from_millis(50);
/// A recorder that did not write its file after this time has lost it.
const WRITES: Duration = Duration::from_secs(5);

/// A file that is gone once nothing uses it.
struct Kept(PathBuf);

impl Kept {
    fn new(folder: &Path, extension: &str) -> Self {
        ferro_thread_local! {
            static NUMBER: Cell<u32> = const { Cell::new(0) };
        }
        let number = NUMBER.with(|number| number.replace(number.get() + 1));
        Self(folder.join(format!("sound-{number}.{extension}")))
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The player goes before its file.
struct Open {
    player: system::Player,
    _file: Kept,
}

fn open(folder: &Path, bytes: &[u8], mime: &str) -> Result<Open, String> {
    #[cfg(target_os = "macos")]
    let repacked = caf::caf_of_ogg(bytes);
    #[cfg(windows)]
    let repacked = webm::webm_of_ogg(bytes);
    #[cfg(any(windows, target_os = "macos"))]
    let bytes = repacked.as_deref().unwrap_or(bytes);
    let file = Kept::new(folder, extension(bytes, mime));
    write_private(&file.0, bytes).map_err(|error| error.to_string())?;
    Ok(Open { player: system::Player::open(&file.0)?, _file: file })
}

/// The players go by the name of a file, and the kind that a sender wrote down may be wrong.
fn extension(bytes: &[u8], mime: &str) -> &'static str {
    match bytes {
        [b'R', b'I', b'F', b'F', ..] => "wav",
        [b'O', b'g', b'g', b'S', ..] => "ogg",
        [b'f', b'L', b'a', b'C', ..] => "flac",
        [b'c', b'a', b'f', b'f', ..] => "caf",
        [0x1A, 0x45, 0xDF, 0xA3, ..] => "webm",
        [b'I', b'D', b'3', ..] => "mp3",
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => "m4a",
        [0xFF, second, ..] if second & 0xF6 == 0xF0 => "aac",
        [0xFF, second, ..] if second & 0xE0 == 0xE0 => "mp3",
        _ if mime.contains("mpeg") => "mp3",
        _ if mime.contains("mp4") => "m4a",
        _ => "bin",
    }
}

// ---- Playing --------------------------------------------------------------------------------

struct Playing {
    open: Open,
    events: Box<dyn Fn(PlayState)>,
    told: Cell<Option<PlayState>>,
    watch: RefCell<Option<Subscription>>,
}

ferro_thread_local! {
    static PLAYING: RefCell<Option<Rc<Playing>>> = const { RefCell::new(None) };
    static TONE: RefCell<Option<Open>> = const { RefCell::new(None) };
    static TAKE: RefCell<Take> = const { RefCell::new(Take::None) };
}

fn playing() -> Option<Rc<Playing>> {
    PLAYING.with(|playing| playing.borrow().clone())
}

impl Playing {
    /// Tells where the sound is, when that changed.
    fn look(self: &Rc<Self>) {
        let state = match self.open.player.state() {
            Ok(state) => state,
            Err(error) => {
                self.end(PlayState { playing: false, position: 0.0, duration: 0.0, ended: true });
                return cannot_play(&error);
            }
        };
        if state.ended {
            self.end(state);
        } else if self.told.replace(Some(state)) != Some(state) {
            (self.events)(state);
        }
    }

    /// Whoever hears of the end may play the next sound at once.
    fn end(self: &Rc<Self>, state: PlayState) {
        if playing().is_some_and(|playing| Rc::ptr_eq(&playing, self)) {
            stop();
            (self.events)(state);
        }
    }
}

fn cannot_play(error: &str) {
    eprintln!("The sound was not played: {error}");
    #[cfg(windows)]
    if !system::can_be_heard() {
        return client().complain("Connect a speaker or headphones to listen to this.");
    }
    client().complain("This computer cannot play the sound. Save it to listen to it.");
}

pub fn play(folder: &Path, bytes: &[u8], mime: &str, rate: f64, events: Box<dyn Fn(PlayState)>) {
    stop();
    let open = match open(folder, bytes, mime) {
        Ok(open) => open,
        Err(error) => {
            events(PlayState { playing: false, position: 0.0, duration: 0.0, ended: true });
            return cannot_play(&error);
        }
    };
    open.player.set_rate(rate);
    open.player.set_paused(false);
    let sound = Rc::new(Playing { open, events, told: Cell::new(None), watch: RefCell::new(None) });
    let watched = Rc::downgrade(&sound);
    let look = move || {
        watched.upgrade().inspect(Playing::look).is_some()
    };
    *sound.watch.borrow_mut() = Some(DispatcherTimer::run(look, PLAYS, DispatcherPriority::DEFAULT));
    PLAYING.with(|playing| *playing.borrow_mut() = Some(sound));
}

/// Changes something about the sound that plays, and tells it at once.
fn change(change: impl FnOnce(&system::Player)) {
    if let Some(playing) = playing() {
        change(&playing.open.player);
        playing.look();
    }
}

pub fn pause(paused: bool) {
    change(|player| player.set_paused(paused));
}

pub fn seek(seconds: f64) {
    change(|player| player.seek(seconds.max(0.0)));
}

pub fn rate(rate: f64) {
    change(|player| player.set_rate(rate));
}

pub fn stop() {
    let stopped = PLAYING.with(|playing| playing.borrow_mut().take());
    drop(stopped);
}

/// Plays a sound of the account, or the one of the application when there is none or it cannot be read.
pub fn tone(folder: &Path, sound: Option<(&[u8], &str)>) {
    let before = TONE.with(|tone| tone.borrow_mut().take());
    drop(before);
    let own = sound.and_then(|(bytes, mime)| open(folder, bytes, mime).ok());
    let Some(open) = own.or_else(|| open(folder, &chime(), "audio/wav").ok()) else { return };
    open.player.set_paused(false);
    TONE.with(|tone| *tone.borrow_mut() = Some(open));
}

/// Two soft notes, the same that the page in the browser plays.
fn chime() -> Vec<u8> {
    const RATE: f32 = 48_000.0;
    const SECONDS: f32 = 0.42;
    let note = |time: f32, pitch: f32, from: f32| {
        let time = time - from;
        let volume = match time {
            time if !(0.0..0.3).contains(&time) => return 0.0,
            time if time < 0.015 => 1e-4 * 900_f32.powf(time / 0.015),
            time => 0.09 * (1.0 / 900_f32).powf(((time - 0.015) / 0.265).min(1.0)),
        };
        volume * (time * pitch * std::f32::consts::TAU).sin()
    };
    let samples = (0..(RATE * SECONDS) as u32).map(|at| {
        let time = at as f32 / RATE;
        ((note(time, 784.0, 0.0) + note(time, 1175.0, 0.09)) * 32_767.0) as i16
    });
    let sound: Vec<u8> = samples.flat_map(i16::to_le_bytes).collect();
    let mut wav = Vec::with_capacity(44 + sound.len());
    wav.extend(b"RIFF");
    wav.extend((36 + sound.len() as u32).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16_u32.to_le_bytes());
    for value in [1_u16, 1] {
        wav.extend(value.to_le_bytes());
    }
    for value in [RATE as u32, RATE as u32 * 2] {
        wav.extend(value.to_le_bytes());
    }
    for value in [2_u16, 16] {
        wav.extend(value.to_le_bytes());
    }
    wav.extend(b"data");
    wav.extend((sound.len() as u32).to_le_bytes());
    wav.extend(sound);
    wav
}

// ---- Recording ------------------------------------------------------------------------------

enum Take {
    None,
    /// The user is asked for the microphone.
    Asking(Rc<()>),
    Running(Rc<Taking>),
}

struct Taking {
    recorder: system::Recorder,
    file: Kept,
    /// The recorder takes its time until it hears something.
    since: Cell<Option<Instant>>,
    levels: RefCell<Vec<f64>>,
    watch: RefCell<Option<Subscription>>,
}

impl Taking {
    fn seconds(&self) -> f64 {
        self.since.get().map_or(0.0, |since| since.elapsed().as_secs_f64())
    }
}

fn take() -> Take {
    TAKE.with(|take| std::mem::replace(&mut *take.borrow_mut(), Take::None))
}

pub fn can_record() -> bool {
    system::can_record()
}

pub fn record(folder: &Path, level: Box<dyn Fn(f64, f64)>, failed: Box<dyn Fn(String)>) {
    let asked = Rc::new(());
    TAKE.with(|take| *take.borrow_mut() = Take::Asking(asked.clone()));
    let folder = folder.to_path_buf();
    system::ask(Box::new(move |answer| {
        let wanted = TAKE.with(|take| matches!(&*take.borrow(), Take::Asking(known) if Rc::ptr_eq(known, &asked)));
        if !wanted {
            return;
        }
        drop(take());
        let failed: Rc<dyn Fn(String)> = failed.into();
        if let Err(error) = answer.and_then(|()| start(&folder, level, failed.clone())) {
            failed(error);
        }
    }));
}

fn start(folder: &Path, level: Box<dyn Fn(f64, f64)>, failed: Rc<dyn Fn(String)>) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    let file = Kept::new(folder, system::RECORDS_AS);
    let recorder = system::Recorder::start(&file.0)?;
    let taking = Rc::new(Taking { recorder, file, since: Cell::new(None), levels: RefCell::default(), watch: RefCell::new(None) });
    let watched = Rc::downgrade(&taking);
    let look = move || {
        let Some(taking) = watched.upgrade() else { return false };
        match taking.recorder.level() {
            Ok(None) => {}
            Ok(Some(loud)) => {
                if taking.since.get().is_none() {
                    taking.since.set(Some(Instant::now()));
                }
                taking.levels.borrow_mut().push(loud);
                level(taking.seconds(), loud);
            }
            Err(error) => {
                drop(take());
                failed(error);
                return false;
            }
        }
        true
    };
    *taking.watch.borrow_mut() = Some(DispatcherTimer::run(look, RECORDS, DispatcherPriority::DEFAULT));
    TAKE.with(|take| *take.borrow_mut() = Take::Running(taking));
    Ok(())
}

pub fn end_record(keep: bool, done: Box<dyn FnOnce(Option<Recording>)>) {
    let Take::Running(taking) = take() else { return done(None) };
    let seconds = taking.seconds();
    drop(taking.watch.borrow_mut().take());
    taking.recorder.stop();
    if !keep || taking.since.get().is_none() {
        return done(None);
    }
    when_written(taking, seconds, Instant::now(), done);
}

/// Waits until the recorder wrote its file, without holding up the window.
fn when_written(taking: Rc<Taking>, duration: f64, since: Instant, done: Box<dyn FnOnce(Option<Recording>)>) {
    let written = match taking.recorder.written() {
        None if since.elapsed() < WRITES => {
            return after(Duration::from_millis(15), move || when_written(taking, duration, since, done));
        }
        None => Err("it took too long".to_string()),
        Some(Err(error)) => Err(error),
        Some(Ok(())) => std::fs::read(&taking.file.0).map_err(|error| error.to_string()),
    };
    match written.and_then(|bytes| finished(bytes).ok_or_else(|| "the file is not complete".to_string())) {
        Ok((bytes, mime)) => done(Some(Recording { bytes: bytes.into(), mime: mime.into(), duration, waveform: waveform(&taking.levels.borrow()) })),
        Err(error) => {
            eprintln!("The recording was not written: {error}");
            client().complain("The recording failed. Try it again.");
            done(None);
        }
    }
}

/// Telegram takes Opus in an Ogg file, which the recorder of macOS cannot write.
#[cfg(target_os = "macos")]
fn finished(bytes: Vec<u8>) -> Option<(Vec<u8>, &'static str)> {
    Some((caf::ogg_of_caf(&bytes)?, "audio/ogg"))
}

#[cfg(not(target_os = "macos"))]
fn finished(bytes: Vec<u8>) -> Option<(Vec<u8>, &'static str)> {
    let mime = if system::RECORDS_AS == "ogg" { "audio/ogg" } else { "audio/mp4" };
    (!bytes.is_empty()).then_some((bytes, mime))
}

/// A hundred values from 0 to 31.
fn waveform(levels: &[f64]) -> Vec<u8> {
    let most = levels.iter().copied().fold(0.05, f64::max);
    let part = |at: usize| {
        let from = at * levels.len() / 100;
        let to = ((at + 1) * levels.len() / 100).max(from + 1).min(levels.len());
        levels.get(from..to).unwrap_or_default().iter().copied().fold(0.0, f64::max)
    };
    (0..100).map(|at| (part(at) / most * 31.0).round() as u8).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_waveform_has_a_hundred_values() {
        assert_eq!(waveform(&[]), vec![0; 100]);
        assert_eq!(waveform(&[0.4]), vec![31; 100]);
        let rising: Vec<f64> = (0..400).map(|at| f64::from(at) / 400.0).collect();
        let values = waveform(&rising);
        assert!(values.is_sorted() && values[99] == 31 && values[0] == 0, "{values:?}");
    }

    #[test]
    fn a_sound_is_known_by_its_first_bytes() {
        assert_eq!(extension(b"OggS....", "audio/mpeg"), "ogg");
        assert_eq!(extension(&[0xFF, 0xFB, 0x90], ""), "mp3");
        assert_eq!(extension(&[0xFF, 0xF1, 0x50], ""), "aac");
        assert_eq!(extension(b"\0\0\0\x20ftypM4A ", ""), "m4a");
        assert_eq!(extension(&chime(), ""), "wav");
        assert_eq!(extension(b"", "audio/mp4"), "m4a");
    }

    /// The player of the system takes what it gets for a tone and for a voice message.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn the_player_knows_the_length_of_a_sound() {
        let folder = std::env::temp_dir().join(format!("ferrogram-sound-{}", std::process::id()));
        let length = |bytes: &[u8]| {
            let open = open(&folder, bytes, "")?;
            let since = Instant::now();
            // Windows opens a file behind the back of the program.
            loop {
                let state = open.player.state()?;
                if state.duration > 0.0 || since.elapsed() > Duration::from_secs(20) {
                    return Ok::<_, String>(state);
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let sounds = [("a tone", chime()), ("a voice message", opus::tests::spoken())];
        let found = sounds.clone().map(|(name, bytes)| (name, length(&bytes)));
        let right = |state: &PlayState| (0.4..1.5).contains(&state.duration) && !state.playing && !state.ended;
        // Windows plays nothing when nothing is there to hear it with, and still reads the files.
        #[cfg(windows)]
        let heard = {
            let read = sounds.map(|(name, bytes)| (name, open(&folder, &bytes, "").and_then(|open| system::length(&open._file.0))));
            assert!(read.iter().all(|(_, length)| length.as_ref().is_ok_and(|length| (0.4..1.5).contains(length))), "{read:?}");
            system::can_be_heard()
        };
        #[cfg(not(windows))]
        let heard = true;
        if heard {
            assert!(found.iter().all(|(_, state)| state.as_ref().is_ok_and(right)), "{found:?}");
        } else {
            println!("There is nothing to hear a sound with: {found:?}");
            assert!(found.iter().all(|(_, state)| state.is_err()), "{found:?}");
        }
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0, "a file was left");
        let _ = std::fs::remove_dir(folder);
    }
}
