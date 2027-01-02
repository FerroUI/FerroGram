//! The camera of the browser for video messages, with the sound of the microphone.
//!
//! The page asks for both at once and writes the file. The pictures for the screen go from the video
//! element of the page into a texture of the renderer and never through the memory of the application.

use ferrogram_app::round::{MOST_SECONDS, SIDE};
use ferroui_browser::interop::completion_helper::{await_promise, PromiseError};
use ferroui_media::frames::{FrameBudget, FrameLease};
use ferroui_media::{MediaError, MediaErrorKind};
use ferroui_media_browser::{BrowserFrameStream, BrowserImageFrame, WebGlFrameProducer};
use ferroui_media_camera::{
    CameraControl, CameraDevice, CameraError, CameraErrorKind, CameraFacing, CameraFormat, CameraFuture, CameraPermission,
    CameraPhoto, CameraProvider, CameraSettings, CameraStartOptions, CameraVideo, NativeCameraRecording, NativeCameraSession,
    PhotoOrigin,
};
use std::rc::Rc;
use std::time::Duration;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    /// Whether the browser writes videos that every application of Telegram plays.
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = canFilm)]
    pub fn can_film() -> bool;
    #[wasm_bindgen(js_namespace = ferrogramHost, js_name = film)]
    fn film(side: u32, most: u32) -> Film;

    type Film;
    #[wasm_bindgen(method, getter)]
    fn opened(this: &Film) -> JsValue;
    #[wasm_bindgen(method, getter)]
    fn front(this: &Film) -> bool;
    #[wasm_bindgen(method, catch)]
    fn sample(this: &Film) -> Result<Option<Shot>, JsValue>;
    #[wasm_bindgen(method)]
    fn still(this: &Film) -> JsValue;
    #[wasm_bindgen(method, catch)]
    fn start(this: &Film) -> Result<(), JsValue>;
    #[wasm_bindgen(method)]
    fn finish(this: &Film) -> JsValue;
    #[wasm_bindgen(method)]
    fn close(this: &Film);

    type Shot;
    #[wasm_bindgen(method, getter)]
    fn image(this: &Shot) -> JsValue;
    #[wasm_bindgen(method, getter)]
    fn sequence(this: &Shot) -> f64;
    #[wasm_bindgen(method, getter)]
    fn timestamp(this: &Shot) -> f64;
    #[wasm_bindgen(method, getter)]
    fn width(this: &Shot) -> u32;
    #[wasm_bindgen(method, getter)]
    fn height(this: &Shot) -> u32;

    type Made;
    #[wasm_bindgen(method, getter)]
    fn bytes(this: &Made) -> Vec<u8>;
    #[wasm_bindgen(method, getter)]
    fn mime(this: &Made) -> String;
    #[wasm_bindgen(method, getter, js_name = width)]
    fn made_width(this: &Made) -> u32;
    #[wasm_bindgen(method, getter, js_name = height)]
    fn made_height(this: &Made) -> u32;
    #[wasm_bindgen(method, getter)]
    fn seconds(this: &Made) -> f64;
}

/// Gives the camera back with the last one that holds it, also when that happens while the browser
/// still asks the user.
struct Held(Film);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.close();
    }
}

pub struct PageCamera {
    pub frames: WebGlFrameProducer,
}

impl CameraProvider for PageCamera {
    fn devices(&self) -> CameraFuture<Vec<CameraDevice>> {
        Box::pin(async { Ok(vec![device(true)]) })
    }

    fn permission(&self) -> CameraPermission {
        CameraPermission::NotDetermined
    }

    fn start(&self, _: CameraStartOptions, source: u64, generation: u64, budget: FrameBudget) -> CameraFuture<Rc<dyn NativeCameraSession>> {
        let frames = self.frames.with_budget(budget).stream(source, generation);
        let held = Rc::new(Held(film(SIDE, MOST_SECONDS)));
        let opened = await_promise(&held.0.opened());
        Box::pin(async move {
            opened.await.map_err(refused)?;
            Ok(Rc::new(Session { held, frames }) as Rc<dyn NativeCameraSession>)
        })
    }
}

struct Session {
    held: Rc<Held>,
    frames: BrowserFrameStream,
}

impl NativeCameraSession for Session {
    fn settings(&self) -> CameraSettings {
        CameraSettings {
            device: device(self.held.0.front()),
            format: CameraFormat { width: SIDE, height: SIDE, frames_per_second: 30.0 },
            native_still: false,
            torch: false,
            zoom: None,
        }
    }

    fn take_frame(&self) -> Result<Option<FrameLease>, CameraError> {
        let mut gone = None;
        let frame = self.frames.poll(|| {
            let shot = match self.held.0.sample() {
                Ok(shot) => shot,
                Err(_) => {
                    gone = Some(CameraError::new(CameraErrorKind::Disconnected, "The camera was taken away"));
                    None
                }
            };
            Ok(shot.map(|shot| BrowserImageFrame {
                image: shot.image(),
                sequence: shot.sequence() as u64,
                timestamp: Duration::try_from_secs_f64(shot.timestamp()).unwrap_or_default(),
                width: shot.width(),
                height: shot.height(),
            }))
        });
        match gone {
            Some(error) => Err(error),
            None => frame.map_err(|error: MediaError| {
                let lost = error.kind == MediaErrorKind::DeviceLost;
                CameraError::new(if lost { CameraErrorKind::DeviceLost } else { CameraErrorKind::NativeFailure }, error.to_string())
            }),
        }
    }

    fn photo(&self) -> CameraFuture<CameraPhoto> {
        let (taken, held) = (await_promise(&self.held.0.still()), self.held.clone());
        Box::pin(async move {
            let bytes: Vec<u8> = js_sys::Uint8Array::new(&taken.await.map_err(refused)?).to_vec();
            drop(held);
            Ok(CameraPhoto {
                encoded: bytes.into(),
                content_type: "image/jpeg".into(),
                width: SIDE,
                height: SIDE,
                timestamp: Duration::ZERO,
                rotation_degrees: 0,
                mirrored: false,
                origin: PhotoOrigin::PreviewSnapshot,
            })
        })
    }

    fn supports_video_recording(&self) -> bool {
        true
    }

    fn start_recording(&self) -> CameraFuture<Rc<dyn NativeCameraRecording>> {
        let (started, held) = (self.held.0.start(), self.held.clone());
        Box::pin(async move {
            match started {
                Ok(()) => Ok(Rc::new(Running(held)) as Rc<dyn NativeCameraRecording>),
                Err(error) => Err(CameraError::new(CameraErrorKind::NativeFailure, format!("{error:?}"))),
            }
        })
    }

    fn set_control(&self, _: CameraControl) -> Result<(), CameraError> {
        Err(CameraError::new(CameraErrorKind::Unsupported, "The camera of the browser has no controls"))
    }

    fn stop(&self) {
        self.frames.clear();
        self.held.0.close();
    }
}

struct Running(Rc<Held>);

impl NativeCameraRecording for Running {
    fn finish(&self) -> CameraFuture<CameraVideo> {
        let (made, held) = (await_promise(&self.0 .0.finish()), self.0.clone());
        Box::pin(async move {
            let made: Made = made.await.map_err(refused)?.unchecked_into();
            drop(held);
            Ok(CameraVideo {
                encoded: made.bytes().into(),
                content_type: made.mime(),
                width: made.made_width(),
                height: made.made_height(),
                duration: Duration::try_from_secs_f64(made.seconds()).unwrap_or_default(),
            })
        })
    }

    fn cancel(&self) {
        self.0 .0.close();
    }
}

fn device(front: bool) -> CameraDevice {
    let facing = if front { CameraFacing::Front } else { CameraFacing::Rear };
    CameraDevice { id: String::new(), label: None, facing, formats: Vec::new() }
}

fn refused(error: PromiseError) -> CameraError {
    let kind = match error.name() {
        "NotAllowedError" => CameraErrorKind::Denied,
        "SecurityError" => CameraErrorKind::Restricted,
        "NotFoundError" | "OverconstrainedError" => CameraErrorKind::NoDevice,
        "NotReadableError" => CameraErrorKind::Busy,
        "AbortError" => CameraErrorKind::Cancelled,
        _ => CameraErrorKind::NativeFailure,
    };
    CameraError::new(kind, error.to_string())
}
