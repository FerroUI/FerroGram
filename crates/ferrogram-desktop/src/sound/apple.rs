//! The player and the recorder of AVFoundation.

use block2::RcBlock;
use ferrogram_client::host::PlayState;
use ferroui_base::ferro_thread_local;
use ferroui_base::threading::{Dispatcher, DispatcherPriority};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};
use objc2_foundation::{NSError, NSString};
use std::cell::{Cell, RefCell};
use std::path::Path;

pub const RECORDS_AS: &str = "caf";

#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {
    static AVFormatIDKey: &'static NSString;
    static AVSampleRateKey: &'static NSString;
    static AVNumberOfChannelsKey: &'static NSString;
    static AVEncoderBitRateKey: &'static NSString;
    static AVMediaTypeAudio: &'static NSString;
}

fn address(path: &Path) -> Result<Retained<AnyObject>, String> {
    let path = NSString::from_str(path.to_str().ok_or("the folder has a name that is not text")?);
    // SAFETY: `fileURLWithPath:` takes a string and gives back an address.
    Ok(unsafe { msg_send![class!(NSURL), fileURLWithPath: &*path] })
}

fn said(error: &NSError) -> String {
    error.localizedDescription().to_string()
}

pub struct Player {
    player: Retained<AnyObject>,
    duration: f64,
    paused: Cell<bool>,
}

impl Player {
    pub fn open(path: &Path) -> Result<Self, String> {
        let address = address(path)?;
        // SAFETY: the names and the types are those of `AVAudioPlayer`, here as below.
        let player: Retained<AnyObject> = unsafe {
            let fresh: Allocated<AnyObject> = msg_send![class!(AVAudioPlayer), alloc];
            let player: Result<_, Retained<NSError>> = msg_send![fresh, initWithContentsOfURL: &*address, error: _];
            player.map_err(|error| said(&error))?
        };
        let duration = unsafe {
            let _: () = msg_send![&*player, setEnableRate: true];
            msg_send![&*player, duration]
        };
        Ok(Self { player, duration, paused: Cell::new(true) })
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.set(paused);
        // SAFETY: as above. `play` answers whether there is something to hear it with.
        unsafe {
            if paused {
                let _: () = msg_send![&*self.player, pause];
            } else {
                let _: bool = msg_send![&*self.player, play];
            }
        }
    }

    pub fn seek(&self, seconds: f64) {
        // At the very end the player starts from the beginning.
        let seconds = seconds.min(self.duration - 0.05).max(0.0);
        // SAFETY: as above.
        unsafe { msg_send![&*self.player, setCurrentTime: seconds] }
    }

    pub fn set_rate(&self, rate: f64) {
        // SAFETY: as above.
        unsafe { msg_send![&*self.player, setRate: rate as f32] }
    }

    pub fn state(&self) -> Result<PlayState, String> {
        // SAFETY: as above.
        let (playing, position): (bool, f64) = unsafe { (msg_send![&*self.player, isPlaying], msg_send![&*self.player, currentTime]) };
        let ended = !playing && !self.paused.get();
        let position = if ended { self.duration } else { position };
        Ok(PlayState { playing, position, duration: self.duration, ended })
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // SAFETY: as above.
        unsafe { msg_send![&*self.player, stop] }
    }
}

// ---- Recording ------------------------------------------------------------------------------

type Answer = Box<dyn FnOnce(Result<(), String>)>;

ferro_thread_local! {
    static WAITS: RefCell<Option<Answer>> = const { RefCell::new(None) };
}

const REFUSED: &str = "macOS does not let FerroGram use the microphone. Allow it in the System Settings, under Privacy & Security.";

pub fn can_record() -> bool {
    true
}

/// Asks the user for the microphone, the first time.
pub fn ask(answer: Answer) {
    const OPEN: isize = 0;
    const ALLOWED: isize = 3;
    // SAFETY: the names and the types are those of `AVCaptureDevice`, here as below.
    let known: isize = unsafe { msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: AVMediaTypeAudio] };
    match known {
        ALLOWED => return answer(Ok(())),
        OPEN => {}
        _ => return answer(Err(REFUSED.to_string())),
    }
    WAITS.with(|waits| *waits.borrow_mut() = Some(answer));
    // The answer comes on a thread of the system.
    let heard = RcBlock::new(|allowed: Bool| {
        let allowed = allowed.as_bool();
        Dispatcher::ui_thread().post(
            move || {
                if let Some(answer) = WAITS.with(|waits| waits.borrow_mut().take()) {
                    answer(if allowed { Ok(()) } else { Err(REFUSED.to_string()) });
                }
            },
            DispatcherPriority::NORMAL,
        );
    });
    unsafe { msg_send![class!(AVCaptureDevice), requestAccessForMediaType: AVMediaTypeAudio, completionHandler: &*heard] }
}

pub struct Recorder(Retained<AnyObject>);

impl Recorder {
    /// A recorder for one channel of Opus, which does not listen yet.
    fn new(path: &Path) -> Result<Self, String> {
        const OPUS: u32 = u32::from_be_bytes(*b"opus");
        let address = address(path)?;
        // SAFETY: the names and the types are those of the classes that are named.
        unsafe {
            let settings: Retained<AnyObject> = msg_send![class!(NSMutableDictionary), dictionary];
            let set = |key: &NSString, value: f64| {
                let value: Retained<AnyObject> = msg_send![class!(NSNumber), numberWithDouble: value];
                let _: () = msg_send![&*settings, setObject: &*value, forKey: key];
            };
            set(AVFormatIDKey, f64::from(OPUS));
            set(AVSampleRateKey, 48_000.0);
            set(AVNumberOfChannelsKey, 1.0);
            set(AVEncoderBitRateKey, 32_000.0);
            let fresh: Allocated<AnyObject> = msg_send![class!(AVAudioRecorder), alloc];
            let recorder: Result<_, Retained<NSError>> = msg_send![fresh, initWithURL: &*address, settings: &*settings, error: _];
            recorder.map(Self).map_err(|error| said(&error))
        }
    }

    pub fn start(path: &Path) -> Result<Self, String> {
        let recorder = Self::new(path)?;
        // SAFETY: the names and the types are those of `AVAudioRecorder`, here as below.
        let records: bool = unsafe {
            let _: () = msg_send![&*recorder.0, setMeteringEnabled: true];
            msg_send![&*recorder.0, record]
        };
        records.then_some(recorder).ok_or_else(|| "No microphone was found".to_string())
    }

    /// How loud it is, from 0 to 1, once it listens.
    pub fn level(&self) -> Result<Option<f64>, String> {
        let (records, decibels): (bool, f32) = unsafe {
            let _: () = msg_send![&*self.0, updateMeters];
            (msg_send![&*self.0, isRecording], msg_send![&*self.0, averagePowerForChannel: 0_usize])
        };
        if !records {
            return Err("The microphone stopped".to_string());
        }
        Ok(Some((10_f64.powf(f64::from(decibels) / 20.0) * 4.0).min(1.0)))
    }

    pub fn stop(&self) {
        unsafe { msg_send![&*self.0, stop] }
    }

    /// The file is complete when the recorder is stopped.
    pub fn written(&self) -> Option<Result<(), String>> {
        let records: bool = unsafe { msg_send![&*self.0, isRecording] };
        (!records).then_some(Ok(()))
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    /// The system knows the settings. Nothing is recorded, so nobody is asked for the microphone.
    #[test]
    fn the_recorder_takes_opus() {
        let file = std::env::temp_dir().join(format!("ferrogram-recorder-{}.caf", std::process::id()));
        super::Recorder::new(&file).map(drop).unwrap();
        let _ = std::fs::remove_file(file);
    }
}
