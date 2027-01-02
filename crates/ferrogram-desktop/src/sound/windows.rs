//! The player and the recorder of Windows.

use ferrogram_client::host::PlayState;
use std::cell::Cell;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use windows::core::{Interface, HSTRING};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::Capture::{MediaCapture, MediaCaptureInitializationSettings, StreamingCaptureMode};
use windows::Media::Core::MediaSource;
use windows::Media::MediaProperties::{AudioEncodingQuality, MediaEncodingProfile};
use windows::Media::Playback::{MediaPlaybackState, MediaPlayer, MediaPlayerError, MediaPlayerFailedEventArgs};
use windows::Storage::StorageFile;
use windows::Win32::Foundation::{ERROR_NOT_FOUND, E_ACCESSDENIED};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{eCapture, eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

/// Windows has no encoder for Opus. Telegram takes AAC for a voice message too.
pub const RECORDS_AS: &str = "m4a";

const UNITS: f64 = 1e7;

fn name(path: &Path) -> HSTRING {
    HSTRING::from(path.as_os_str())
}

fn seconds(time: TimeSpan) -> f64 {
    time.Duration as f64 / UNITS
}

/// What the player says about a sound that it does not play. Its own message is often empty.
fn why(what: &MediaPlayerFailedEventArgs) -> windows::core::Result<String> {
    let kind = match what.Error()? {
        MediaPlayerError::Aborted => "it was stopped",
        MediaPlayerError::NetworkError => "the file did not come",
        MediaPlayerError::DecodingError => "the sound is damaged",
        MediaPlayerError::SourceNotSupported => "the kind of sound is not known",
        _ => "the reason is not known",
    };
    let code = what.ExtendedErrorCode()?;
    Ok(format!("{kind}, 0x{:08X} {}", code.0, code.message()).trim_end().to_string())
}

/// Whether a speaker or something like it is there. Windows plays nothing without one.
pub fn can_be_heard() -> bool {
    // SAFETY: the call makes an object of the system and asks it. That this thread may have been
    // made ready for it in another way before is no failure.
    let found = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
            .and_then(|all| all.GetDefaultAudioEndpoint(eRender, eConsole))
    };
    !found.is_err_and(|error| error.code() == ERROR_NOT_FOUND.to_hresult())
}

/// The length that Windows reads from a file, without anything to hear it with.
#[cfg(test)]
pub fn length(path: &Path) -> Result<f64, String> {
    let read = || {
        let file = StorageFile::GetFileFromPathAsync(&name(path))?.join()?;
        let source = MediaSource::CreateFromStorageFile(&file)?;
        source.OpenAsync()?.join()?;
        let length = source.Duration()?.Value()?;
        source.Close()?;
        Ok(seconds(length))
    };
    read().map_err(|error: windows::core::Error| error.to_string())
}

pub struct Player {
    player: MediaPlayer,
    ended: Arc<AtomicBool>,
    failed: Arc<Mutex<Option<String>>>,
    paused: Cell<bool>,
}

impl Player {
    pub fn open(path: &Path) -> Result<Self, String> {
        Self::try_open(path).map_err(|error| error.message())
    }

    fn try_open(path: &Path) -> windows::core::Result<Self> {
        let player = MediaPlayer::new()?;
        let (ended, failed) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(None)));
        let told = ended.clone();
        player.MediaEnded(&TypedEventHandler::new(move |_, _| {
            told.store(true, Ordering::Release);
            Ok(())
        }))?;
        let told = failed.clone();
        player.MediaFailed(&TypedEventHandler::<MediaPlayer, _>::new(move |_, what: windows::core::Ref<MediaPlayerFailedEventArgs>| {
            let text = what.as_ref().map(why).transpose()?.unwrap_or_default();
            *told.lock().unwrap_or_else(PoisonError::into_inner) = Some(text);
            Ok(())
        }))?;
        // The keys of a keyboard for music stay with the player that the user listens to.
        player.CommandManager()?.SetIsEnabled(false)?;
        let file = StorageFile::GetFileFromPathAsync(&name(path))?.join()?;
        player.SetSource(&MediaSource::CreateFromStorageFile(&file)?)?;
        Ok(Self { player, ended, failed, paused: Cell::new(true) })
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.set(paused);
        let _ = if paused { self.player.Pause() } else { self.player.Play() };
    }

    pub fn seek(&self, seconds: f64) {
        if let Ok(session) = self.player.PlaybackSession() {
            let _ = session.SetPosition(TimeSpan { Duration: (seconds * UNITS) as i64 });
        }
    }

    pub fn set_rate(&self, rate: f64) {
        if let Ok(session) = self.player.PlaybackSession() {
            let _ = session.SetPlaybackRate(rate);
        }
    }

    pub fn state(&self) -> Result<PlayState, String> {
        if let Some(error) = self.failed.lock().unwrap_or_else(PoisonError::into_inner).clone() {
            return Err(error);
        }
        self.try_state().map_err(|error| error.message())
    }

    fn try_state(&self) -> windows::core::Result<PlayState> {
        let session = self.player.PlaybackSession()?;
        let ended = self.ended.load(Ordering::Acquire);
        let playing = !ended && !self.paused.get() && session.PlaybackState()? != MediaPlaybackState::Paused;
        let (position, duration) = (seconds(session.Position()?), seconds(session.NaturalDuration()?));
        Ok(PlayState { playing, position, duration, ended })
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // The file is free once the player is closed.
        let _ = self.player.Close();
    }
}

// ---- Recording ------------------------------------------------------------------------------

pub fn can_record() -> bool {
    true
}

/// Windows has one switch for all applications on the desktop, and does not ask.
pub fn ask(answer: Box<dyn FnOnce(Result<(), String>)>) {
    answer(Ok(()));
}

/// What the thread of the recorder tells the window.
struct Told {
    loud: Mutex<Result<Option<f64>, String>>,
    written: Mutex<Option<Result<(), String>>>,
    stop: AtomicBool,
}

impl Default for Recorder {
    fn default() -> Self {
        Self(Arc::new(Told { loud: Mutex::new(Ok(None)), written: Mutex::new(None), stop: AtomicBool::new(false) }))
    }
}

/// The steps of a recorder wait for the system, so they have a thread of their own.
pub struct Recorder(Arc<Told>);

impl Recorder {
    pub fn start(path: &Path) -> Result<Self, String> {
        let recorder = Self::default();
        let (told, path) = (recorder.0.clone(), path.to_path_buf());
        let run = move || {
            let ended = record(&path, &told).map_err(|error| match error.code() {
                E_ACCESSDENIED => "Windows does not let FerroGram use the microphone. Allow it in the Settings, under Privacy & security.".to_string(),
                _ => {
                    eprintln!("The recorder stopped: {}", error.message());
                    "The microphone cannot be used".to_string()
                }
            });
            if let Err(error) = &ended {
                *told.loud.lock().unwrap_or_else(PoisonError::into_inner) = Err(error.clone());
            }
            *told.written.lock().unwrap_or_else(PoisonError::into_inner) = Some(ended);
        };
        std::thread::Builder::new().name("recorder".into()).spawn(run).map_err(|error| error.to_string())?;
        Ok(recorder)
    }

    /// How loud it is, from 0 to 1, once it listens.
    pub fn level(&self) -> Result<Option<f64>, String> {
        self.0.loud.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn stop(&self) {
        self.0.stop.store(true, Ordering::Release);
    }

    pub fn written(&self) -> Option<Result<(), String>> {
        self.0.written.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop();
    }
}

fn record(path: &Path, told: &Told) -> windows::core::Result<()> {
    // SAFETY: a thread of its own, which takes part in no other COM apartment.
    let meter = unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        devices.GetDefaultAudioEndpoint(eCapture, eConsole)?.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None)?
    };
    std::fs::File::create(path)?;
    let file = StorageFile::GetFileFromPathAsync(&name(path))?.join()?;
    let settings = MediaCaptureInitializationSettings::new()?;
    settings.SetStreamingCaptureMode(StreamingCaptureMode::Audio)?;
    let capture = MediaCapture::new()?;
    capture.InitializeWithSettingsAsync(&settings)?.join()?;
    capture.StartRecordToStorageFileAsync(&MediaEncodingProfile::CreateM4a(AudioEncodingQuality::Low)?, &file)?.join()?;
    while !told.stop.load(Ordering::Acquire) {
        // SAFETY: the meter belongs to this thread.
        let peak = unsafe { meter.GetPeakValue() }.unwrap_or(0.0);
        *told.loud.lock().unwrap_or_else(PoisonError::into_inner) = Ok(Some(f64::from(peak)));
        std::thread::sleep(Duration::from_millis(40));
    }
    capture.StopRecordAsync()?.join()?;
    capture.cast::<windows::Foundation::IClosable>()?.Close()
}
