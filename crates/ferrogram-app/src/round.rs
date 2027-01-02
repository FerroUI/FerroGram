//! A video message while it is made: the picture of the camera in the circle it is seen in later,
//! over the chat it goes to.
//!
//! The camera is the one of the platform, behind the interface of FerroUI. Its pictures are textures
//! of the graphics card that the window is drawn with, as those of a video are.

use crate::common::*;
use crate::player::{VideoLook, VideoView};
use crate::web::FileAddress;
use ferrogram_client::host::{after, PickedFile};
use ferroui_base::media::{MediaContext, PenLineCap, ScaleTransform, Stretch};
use ferroui_base::rendering::composition::frames::FrameBudget;
use ferroui_base::rendering::composition::{ElementComposition, ICompositionGpuInterop};
use ferroui_base::threading::Dispatcher;
use ferroui_base::ferro_thread_local;
use ferroui_controls::shapes::{Arc, Ellipse};
use ferroui_media::{MediaError, MediaErrorKind, MediaSubscription};
use ferroui_media_camera::{
    CameraCapture, CameraError, CameraErrorKind, CameraFacing, CameraFormat, CameraProvider, CameraRecording, CameraSelection,
    CameraSession, CameraStartOptions, CameraVideo,
};
use ferroui_media_controls::{TextureFrameImporter, TexturePresenter};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

/// The side of the picture and the longest time of a video message, as the other applications of
/// Telegram make them.
pub const SIDE: u32 = 384;
pub const MOST_SECONDS: u32 = 60;
/// What is shorter was a press by mistake.
const LEAST: Duration = Duration::from_millis(700);
/// The ring around the picture.
const LINE: f64 = 4.0;
/// A camera that was just turned on is dark at first.
const STILL: Duration = Duration::from_millis(500);

/// The camera of the system, and what hands its pictures to the renderer.
pub type Camera = (Rc<dyn CameraProvider>, Rc<dyn TextureFrameImporter>);
type Cameras = dyn Fn(&dyn ICompositionGpuInterop, FrameBudget) -> Result<Camera, MediaError>;

ferro_thread_local! {
    static CAMERAS: RefCell<Option<Rc<Cameras>>> = const { RefCell::new(None) };
    static TAKE: RefCell<std::rc::Weak<Take>> = const { RefCell::new(std::rc::Weak::new()) };
}

/// Gives the application the camera of the platform it runs on. It writes the sound of the microphone
/// into the video.
pub fn set_cameras(cameras: impl Fn(&dyn ICompositionGpuInterop, FrameBudget) -> Result<Camera, MediaError> + 'static) {
    CAMERAS.with(|slot| *slot.borrow_mut() = Some(Rc::new(cameras)));
}

pub fn can_film() -> bool {
    CAMERAS.with(|slot| slot.borrow().is_some())
}

/// The video message that is being made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Filming {
    pub thread: ThreadKey,
    pub step: Step,
    pub seconds: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The camera starts, or the user is asked for it.
    Opening,
    Running,
    /// It is as long as it can be, and waits to be sent.
    Full,
}

/// A video message that is ready to be sent.
pub struct Film {
    pub file: PickedFile,
    /// A picture of it as a JPEG.
    pub still: Option<Rc<[u8]>>,
}

/// Turns the camera on in a chat that is open.
pub fn begin(thread: ThreadKey) {
    let ui = ui();
    ui.stop_playing();
    ui.sounding.set_if_changed(None);
    ui.filming.set(Some(Filming { thread, step: Step::Opening, seconds: 0 }));
}

/// Throws away what was recorded, and turns the camera off.
pub fn cancel() {
    ui().filming.set_if_changed(None);
}

/// Ends the recording and hands it over. What has hardly begun is thrown away.
pub fn finish(done: impl FnOnce(Film) + 'static) {
    let Some(take) = TAKE.with(|take| take.borrow().upgrade()) else { return cancel() };
    let ready = take.film.borrow_mut().take();
    if let Some(film) = ready {
        return hand_over(film, done);
    }
    if take.began.get().is_none_or(|began| began.elapsed() < LEAST) {
        return cancel();
    }
    *take.wanted.borrow_mut() = Some(Box::new(done));
    take.end();
}

/// The circle goes to where the message comes to lie.
fn hand_over(film: Film, done: impl FnOnce(Film)) {
    motion::departs(FLIGHT, FLIGHT);
    done(film);
    cancel();
}

/// The name of the circle, and of its way into the chat.
pub const FLIGHT: &str = "film";

/// One message from the camera to the file.
struct Take {
    view: Ref<TexturePresenter>,
    /// How much of the time is over.
    ring: NodeRef<Arc>,
    capture: RefCell<Option<CameraCapture>>,
    session: RefCell<Option<CameraSession>>,
    recording: RefCell<Option<CameraRecording>>,
    began: Cell<Option<Instant>>,
    still: RefCell<Option<Rc<[u8]>>>,
    film: RefCell<Option<Film>>,
    wanted: RefCell<Option<Box<dyn FnOnce(Film)>>>,
    /// The first picture is there.
    seen: Signal<bool>,
    /// A camera that looks at the user shows a mirror.
    mirrors: Signal<bool>,
    /// What was recorded, to look at before it is sent.
    again: Signal<Option<FileAddress>>,
    closed: Cell<bool>,
}

/// For the properties of a component.
#[derive(Clone)]
struct Taken(Rc<Take>);

impl PartialEq for Taken {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Take {
    fn open(self: &Rc<Self>) {
        let Some(cameras) = CAMERAS.with(|slot| slot.borrow().clone()) else { return cancel() };
        let Some(visual) = ElementComposition::get_element_visual(&self.view) else { return cancel() };
        let compositor = visual.compositor().clone();
        let weak = Rc::downgrade(self);
        Dispatcher::ui_thread().spawn_local(async move {
            let interop = compositor.try_get_composition_gpu_interop().await;
            let Some(take) = weak.upgrade().filter(|take| !take.closed.get()) else { return };
            let budget = FrameBudget::new(Default::default());
            let camera = match &interop {
                Some(interop) => cameras(interop.as_ref(), budget.clone()),
                None => Err(MediaError::new(MediaErrorKind::Unsupported, "the renderer takes no frames")),
            };
            let (provider, importer) = match camera {
                Ok(camera) => camera,
                Err(error) => return take.fail(&CameraError::new(CameraErrorKind::Unsupported, error.to_string())),
            };
            let capture = CameraCapture::new(provider, budget);
            let started = capture.start(CameraStartOptions {
                selection: CameraSelection {
                    preferred_facing: Some(CameraFacing::Front),
                    format: Some(CameraFormat { width: SIDE, height: SIDE, frames_per_second: 30.0 }),
                    ..Default::default()
                },
                ..Default::default()
            });
            *take.capture.borrow_mut() = Some(capture);
            drop(take);
            // The user is asked now, and may cancel the message instead of an answer.
            let session = started.await;
            let Some(take) = weak.upgrade().filter(|take| !take.closed.get()) else { return };
            let session = match session {
                Ok(session) => session,
                Err(error) => return take.fail(&error),
            };
            take.mirrors.set_if_changed(session.settings().device.facing != CameraFacing::Rear);
            take.view.set_frame_source(Some(session.frames()), Some(importer));
            *take.session.borrow_mut() = Some(session.clone());
            match session.start_recording().await {
                _ if take.closed.get() => {}
                Ok(recording) => take.runs(recording),
                Err(error) => take.fail(&error),
            }
        });
    }

    fn runs(self: &Rc<Self>, recording: CameraRecording) {
        *self.recording.borrow_mut() = Some(recording);
        self.began.set(Some(Instant::now()));
        self.tell(Step::Running, 0);
        self.follow();
        let weak = Rc::downgrade(self);
        after(STILL, move || {
            let Some(session) = weak.upgrade().and_then(|take| take.session.borrow().clone()) else { return };
            Dispatcher::ui_thread().spawn_local(async move {
                if let (Ok(photo), Some(take)) = (session.photo().await, weak.upgrade()) {
                    *take.still.borrow_mut() = Some(Rc::from(&photo.encoded[..]));
                }
            });
        });
    }

    fn tell(&self, step: Step, seconds: u32) {
        let filming = ui().filming;
        if let Some(now) = filming.get_untracked().filter(|_| !self.closed.get()) {
            filming.set_if_changed(Some(Filming { step, seconds, ..now }));
        }
    }

    /// Looks at the camera with each picture of the window, as long as it is on.
    fn follow(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        MediaContext::instance().request_animation_frame(move |_| {
            if let Some(take) = weak.upgrade().filter(|take| take.look()) {
                take.follow();
            }
        });
    }

    /// Whether it goes on.
    fn look(self: &Rc<Self>) -> bool {
        let (session, began) = (self.session.borrow().clone(), self.began.get());
        let (Some(session), Some(began)) = (session, began) else { return false };
        if let Err(error) = session.poll() {
            self.fail(&error);
            return false;
        }
        self.view.present_latest();
        if self.recording.borrow().is_some() {
            let went = began.elapsed().as_secs_f64().min(f64::from(MOST_SECONDS));
            if let Some(ring) = self.ring.get() {
                ring.set_sweep_angle(360.0 * went / f64::from(MOST_SECONDS));
            }
            self.tell(Step::Running, went as u32);
            if went >= f64::from(MOST_SECONDS) {
                self.end();
            }
        }
        true
    }

    fn end(self: &Rc<Self>) {
        let Some(recording) = self.recording.borrow_mut().take() else { return };
        let (take, made) = (self.clone(), recording.finish());
        Dispatcher::ui_thread().spawn_local(async move {
            let made = made.await;
            if take.closed.get() {
                return;
            }
            take.turn_off();
            match made {
                Ok(video) => take.made(&video),
                Err(error) => take.fail(&error),
            }
        });
    }

    fn made(&self, video: &CameraVideo) {
        let file = PickedFile {
            name: "video.mp4".into(),
            mime: video.content_type.clone(),
            bytes: Rc::from(&video.encoded[..]),
            width: video.width as i32,
            height: video.height as i32,
            duration: video.duration.as_secs_f64(),
        };
        let film = Film { still: self.still.borrow().clone(), file };
        let wanted = self.wanted.borrow_mut().take();
        if let Some(done) = wanted {
            return hand_over(film, done);
        }
        self.again.set(FileAddress::of_file(&film.file.name, &film.file.mime, &Blob(film.file.bytes.clone())));
        *self.film.borrow_mut() = Some(film);
        self.tell(Step::Full, MOST_SECONDS);
    }

    fn turn_off(&self) {
        // One after the other: an end may ask for the next.
        let recording = self.recording.borrow_mut().take();
        drop(recording);
        let session = self.session.borrow_mut().take();
        if let Some(session) = session {
            session.stop();
        }
        let capture = self.capture.borrow_mut().take();
        if let Some(capture) = capture {
            capture.cancel_pending_start();
        }
    }

    fn close(&self) {
        if !self.closed.replace(true) {
            self.turn_off();
        }
    }

    fn fail(&self, error: &CameraError) {
        if self.closed.get() {
            return;
        }
        self.close();
        cancel();
        match error.kind {
            CameraErrorKind::Cancelled => {}
            CameraErrorKind::Denied | CameraErrorKind::Restricted => client().complain("FerroGram may not use the camera and the microphone."),
            CameraErrorKind::NoDevice => client().complain("No camera with a microphone was found."),
            CameraErrorKind::Busy => client().complain("Another application uses the camera."),
            CameraErrorKind::Disconnected => client().complain("The camera was taken away."),
            _ => client().complain(format!("The camera does not work: {error}")),
        }
    }
}

// ---- What is seen ---------------------------------------------------------------------------

/// The place over a chat where its video message is made. Empty most of the time.
#[component(rerender)]
pub fn FilmPlace(thread: ThreadKey) -> Element {
    let here = use_memo(move || ui().filming.with(|filming| filming.is_some_and(|filming| filming.thread == thread)));
    rsx! {
        Grid {
            if here.get() {
                FilmRoll {}
            }
        }
    }
}

#[component(rerender)]
fn FilmRoll() -> Element {
    let taken = use_hook(|| {
        let view = TexturePresenter::new();
        view.set_stretch(Stretch::UniformToFill);
        let take = Rc::new(Take {
            view: view.clone(),
            ring: NodeRef::new(),
            capture: RefCell::default(),
            session: RefCell::default(),
            recording: RefCell::default(),
            began: Cell::new(None),
            still: RefCell::default(),
            film: RefCell::default(),
            wanted: RefCell::default(),
            seen: signal(false),
            mirrors: signal(true),
            again: signal(None),
            closed: Cell::new(false),
        });
        // A chat may be open twice. One camera is enough.
        let taken = TAKE.with(|known| {
            let mut known = known.borrow_mut();
            let free = known.upgrade().is_none_or(|take| take.closed.get());
            if free {
                *known = Rc::downgrade(&take);
            }
            !free
        });
        let seen = take.seen;
        let first: MediaSubscription = view.frame_presented().subscribe(move |_| {
            if seen.is_alive() {
                seen.set_if_changed(true);
            }
        });
        let opens = {
            let take = Rc::downgrade(&take);
            view.attached_to_visual_tree(move |_| {
                if let Some(take) = take.upgrade().filter(|take| !taken && take.capture.borrow().is_none()) {
                    take.open();
                }
            })
        };
        on_cleanup({
            let take = take.clone();
            move || {
                take.close();
                drop((first, opens));
                // The chat was left, and not only the recording ended.
                if !taken {
                    after(Duration::ZERO, || {
                        if TAKE.with(|take| take.borrow().upgrade().is_none_or(|take| take.closed.get())) {
                            cancel();
                        }
                    });
                }
            }
        });
        Taken(take)
    });
    let p = theme().palette();
    let take = taken.0.clone();
    let room_for = use_signal(|| 0.0);
    let side = room_for.get();
    let again = take.again.get();
    rsx! {
        Border {
            with(|ground| motion::comes_and_goes(ground, Way::Fade)),
            background: color(0x8C000000),
            on_size_changed: move |e| {
                let size = e.new_size();
                room_for.set_if_changed((size.width.min(size.height) - 48.0).clamp(120.0, 340.0).floor());
            },
            Grid {
                with(|circle| motion::arrives(circle, Way::Mark)),
                width: side,
                height: side,
                horizontal_alignment: HorizontalAlignment::Center,
                vertical_alignment: VerticalAlignment::Center,
                Border {
                    with(|circle| motion::lives(circle, FLIGHT.into())),
                    margin: LINE * 2.0,
                    corner_radius: side / 2.0,
                    clip_to_bounds: true,
                    background: color(0xFF10161D),
                    AutomationProperties.name: "What the camera sees",
                    Grid {
                        // The first of them, so that it stays when the others come and go.
                        Lens { taken: taken.clone() }
                        if !take.seen.get() {
                            Spinner {}
                        }
                        if let Some(address) = again {
                            VideoView { address, look: VideoLook::Loop }
                        }
                    }
                }
                // Once around is as long as it can be.
                Ellipse { width: side, height: side, stroke: color(0x40FFFFFF), stroke_thickness: LINE, is_hit_test_visible: false }
                Arc {
                    node_ref(take.ring),
                    width: side,
                    height: side,
                    stroke: color(p.accent_light),
                    stroke_thickness: LINE,
                    stroke_line_cap: PenLineCap::Round,
                    start_angle: -90.0,
                    is_hit_test_visible: false,
                }
            }
        }
    }
}

/// The picture of the camera. It is made once.
#[component]
fn Lens(taken: Taken) -> Element {
    let take = taken.0.clone();
    let glass = NodeRef::<Border>::new();
    effect(move || {
        let way = if take.mirrors.get() { -1.0 } else { 1.0 };
        if let Some(glass) = glass.get() {
            glass.set_render_transform(Some(ScaleTransform::with_scale(way, 1.0).into()));
        }
    });
    let view = taken.0.view.clone();
    rsx! { Border { node_ref(glass), { view.into_element() } } }
}
