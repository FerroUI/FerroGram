//! Videos in the scene. Each frame is a texture of the graphics card that the window is drawn with,
//! so menus, dialogs and round corners lie over a video as over everything else.

use crate::common::*;
use crate::web::{FileAddress, PageSource, WebPlace};
use ferroui_base::rendering::composition::frames::FrameBudget;
use ferroui_base::rendering::composition::{ElementComposition, ICompositionGpuInterop};
use ferroui_base::threading::Dispatcher;
use ferroui_base::{ferro_thread_local, Rect, WeakRef};
use ferroui_controls::Border as Plate;
use ferroui_controls_webview::WebViewFrameAccess;
use ferroui_media::{MediaError, MediaErrorKind, MediaSubscription};
use ferroui_media_controls::TextureFrameImporter;
use ferroui_media_video::{MediaPlayer, MediaPlayerEvent, MediaPlayerProvider, MediaSource};
use ferroui_media_video_controls::MediaPlayerElement;
use ferroui_view::ComponentHost;
use std::cell::{Cell, RefCell};
use std::time::Duration;

/// The decoder of the system, and what hands its frames to the renderer.
pub type Decoder = (Rc<dyn MediaPlayerProvider>, Rc<dyn TextureFrameImporter>);
type Decoders = dyn Fn(&dyn ICompositionGpuInterop, FrameBudget) -> Result<Decoder, MediaError>;

ferro_thread_local! {
    static DECODERS: RefCell<Option<Rc<Decoders>>> = const { RefCell::new(None) };
    static WATCHED: RefCell<std::rc::Weak<Show>> = const { RefCell::new(std::rc::Weak::new()) };
}

/// Gives the application the decoders of the platform it runs on.
pub fn set_decoders(decoders: impl Fn(&dyn ICompositionGpuInterop, FrameBudget) -> Result<Decoder, MediaError> + 'static) {
    DECODERS.with(|slot| *slot.borrow_mut() = Some(Rc::new(decoders)));
}

/// Whether videos can play inside the window.
pub fn can_play() -> bool {
    DECODERS.with(|slot| slot.borrow().is_some())
}

/// Whether stickers made of video move.
pub fn can_play_clear() -> bool {
    can_play() && ferrogram_client::host::host().plays_clear_videos()
}

/// How many seconds of the open video were shown. Nothing plays when it stays at zero.
pub fn watched_seconds() -> f64 {
    let show = WATCHED.with(|watched| watched.borrow().upgrade());
    show.and_then(|show| show.player()).map_or(0.0, |player| player.playback_session().position.as_secs_f64())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoLook {
    /// With sound and the controls of a player.
    Player,
    /// Again and again, without controls, and without a sound until `loud` says so. It rests
    /// while it is out of sight.
    Loop,
    /// Once, with sound and without controls.
    Once,
}

struct Show {
    view: WeakRef<MediaPlayerElement>,
    address: FileAddress,
    look: VideoLook,
    budget: FrameBudget,
    /// Counts the starts: an answer that comes after the next one is not for this view.
    turn: Cell<u32>,
    failed: Signal<Option<MediaErrorKind>>,
    paused: Option<Signal<bool>>,
    loud: Option<Signal<bool>>,
    /// A part of it can be seen.
    in_sight: Cell<bool>,
    started: Cell<bool>,
    sounds: Cell<bool>,
    ended: RefCell<Option<MediaSubscription>>,
}

impl Show {
    fn player(&self) -> Option<MediaPlayer> {
        self.view.upgrade().and_then(|view| view.media_player())
    }

    fn fail(&self, error: &MediaError) {
        // The browser wants a press before it plays a sound: the controls are there for it.
        if !matches!(error.kind, MediaErrorKind::Cancelled | MediaErrorKind::AutoplayDenied) && self.failed.is_alive() {
            self.failed.set(Some(error.kind));
        }
    }

    /// What of the view can be seen changed.
    fn look_at(self: &Rc<Self>, in_sight: bool) {
        if self.in_sight.replace(in_sight) == in_sight {
            return;
        }
        if self.started.get() {
            self.apply();
        } else if in_sight {
            self.start();
        }
    }

    fn start(self: &Rc<Self>) {
        if !self.in_sight.get() {
            return;
        }
        self.started.set(true);
        let turn = self.turn.get().wrapping_add(1);
        self.turn.set(turn);
        let Some(decoders) = DECODERS.with(|slot| slot.borrow().clone()) else { return };
        let Some(visual) = self.view.upgrade().and_then(|view| ElementComposition::get_element_visual(&view)) else { return };
        let compositor = visual.compositor().clone();
        let weak = Rc::downgrade(self);
        Dispatcher::ui_thread().spawn_local(async move {
            let interop = compositor.try_get_composition_gpu_interop().await;
            let Some(show) = weak.upgrade().filter(|show| show.turn.get() == turn) else { return };
            let Some(view) = show.view.upgrade().filter(|view| view.is_attached_to_visual_tree()) else { return };
            let decoder = match &interop {
                Some(interop) => decoders(interop.as_ref(), show.budget.clone()),
                None => Err(MediaError::new(MediaErrorKind::Unsupported, "the renderer takes no frames")),
            };
            let opened = match decoder {
                Ok((provider, importer)) => {
                    let opened = view.set_source(MediaSource::Url(show.address.text().to_string()), provider, importer);
                    show.hear_the_end();
                    show.apply();
                    drop((show, view));
                    opened.await
                }
                Err(error) => Err(error),
            };
            if let (Err(error), Some(show)) = (opened, weak.upgrade().filter(|show| show.turn.get() == turn)) {
                show.fail(&error);
            }
        });
    }

    /// A video that got its sound in the chat plays once with it, and goes on without.
    fn hear_the_end(self: &Rc<Self>) {
        let Some(loud) = self.loud.filter(|_| self.look == VideoLook::Loop) else { return };
        let ended = self.player().map(|player| {
            player.events().subscribe(move |event| {
                if matches!(event, MediaPlayerEvent::Ended) && loud.is_alive() {
                    loud.set_if_changed(false);
                }
            })
        });
        *self.ended.borrow_mut() = ended;
    }

    fn stop(&self) {
        self.started.set(false);
        if self.look == VideoLook::Loop {
            self.in_sight.set(false);
        }
        self.turn.set(self.turn.get().wrapping_add(1));
    }

    /// Gives the player what the signals say.
    fn apply(&self) {
        let Some(player) = self.player() else { return };
        let paused = self.paused.is_some_and(|paused| paused.get_untracked()) || !self.in_sight.get();
        let silent = match self.loud {
            Some(loud) => !loud.get_untracked(),
            None => self.look == VideoLook::Loop,
        };
        let mut options = player.options();
        options.looping = self.look == VideoLook::Loop && silent;
        options.muted = silent;
        options.autoplay = !paused;
        let _ = player.set_options(options);
        if self.sounds.replace(!silent) == silent && !silent && self.look == VideoLook::Loop {
            player.seek(Duration::ZERO).detach_result();
        }
        if paused {
            let _ = player.pause();
        } else {
            player.play().detach_result();
        }
    }
}

/// Runs a command of the player that nobody waits for.
trait DetachResult {
    fn detach_result(self);
}

impl<T: 'static> DetachResult for ferroui_media::MediaFuture<T> {
    fn detach_result(self) {
        Dispatcher::ui_thread().spawn_local(async move {
            let _ = self.await;
        });
    }
}

/// A video. `small` is there until the first frame is.
#[component]
pub fn VideoView(
    address: FileAddress,
    look: VideoLook,
    #[prop(default)] small: Option<PictureKey>,
    #[prop(default)] paused: Option<Signal<bool>>,
    #[prop(default)] loud: Option<Signal<bool>>,
) -> Element {
    let failed = signal(None::<MediaErrorKind>);
    let view = MediaPlayerElement::new();
    let fit = if look == VideoLook::Loop { Fit::Cover } else { Fit::Contain };
    view.set_stretch(if look == VideoLook::Loop { ferroui_base::media::Stretch::UniformToFill } else { ferroui_base::media::Stretch::Uniform });
    view.set_autoplay(true);
    // What moves again and again may let the scene through, so its still picture leaves with the
    // first frame. Below the others it stays.
    let (small, before) = if look == VideoLook::Loop { (None, small) } else { (small, None) };
    view.set_placeholder(Some(match before.clone() {
        Some(still) => ComponentHost::with_view(move || rsx! { Picture { source: Some(still.clone()), fit } }).upcast(),
        None => Plate::new().upcast(),
    }));
    if look == VideoLook::Player {
        let controls = view.transport_controls();
        controls.set_is_stop_button_visible(false);
        controls.set_is_full_window_button_visible(false);
        controls.set_is_zoom_button_visible(false);
        controls.set_is_cast_button_visible(false);
        controls.set_is_audio_tracks_button_visible(false);
        controls.set_is_closed_captions_button_visible(false);
        view.set_are_transport_controls_enabled(true);
    } else {
        view.set_is_hit_test_visible(false);
    }
    let show = Rc::new(Show {
        view: view.downgrade(),
        address: address.clone(),
        look,
        budget: FrameBudget::new(Default::default()),
        turn: Cell::new(0),
        failed,
        paused,
        loud,
        in_sight: Cell::new(look != VideoLook::Loop),
        started: Cell::new(false),
        sounds: Cell::new(false),
        ended: RefCell::new(None),
    });
    if look == VideoLook::Player {
        WATCHED.with(|watched| *watched.borrow_mut() = Rc::downgrade(&show));
    }
    let errors: MediaSubscription = view.errors().subscribe({
        let show = Rc::downgrade(&show);
        move |error| {
            if let Some(show) = show.upgrade() {
                show.fail(error);
            }
        }
    });
    let events = [
        view.attached_to_visual_tree({
            let show = show.clone();
            move |_| show.start()
        }),
        view.detached_from_visual_tree({
            let show = show.clone();
            move |_| show.stop()
        }),
    ];
    let sight = (look == VideoLook::Loop).then(|| {
        let (show, place) = (show.clone(), view.downgrade());
        view.effective_viewport_changed(move |e| {
            let Some(size) = place.upgrade().map(|view| view.bounds().size()) else { return };
            let seen = e.effective_viewport().intersect(Rect::from_size(size));
            show.look_at(seen.width > 0.0 && seen.height > 0.0);
        })
    });
    let first = Cell::new(true);
    effect(move || {
        let _ = (paused.map(|paused| paused.get()), loud.map(|loud| loud.get()));
        if !first.replace(false) {
            show.apply();
        }
    });
    on_cleanup(move || drop((errors, events, sight)));
    let place = view.clone();
    let address = address.clone();
    rsx! {
        Grid {
            Picture { source: small, fit }
            {
                ferroui_view::dynamic(move || match failed.get() {
                    None => place.clone().into_element(),
                    // A renderer that takes no frames leaves the video to the player of the browser.
                    Some(MediaErrorKind::Unsupported) if look == VideoLook::Player => {
                        let source = PageSource::Address(address.text().to_string());
                        let access = if address.is_own() { WebViewFrameAccess::Document } else { WebViewFrameAccess::OwnOrigin };
                        rsx! { WebPlace { source, access } }
                    }
                    Some(_) if look == VideoLook::Loop => rsx! { Picture { source: before.clone(), fit } },
                    Some(_) => rsx! {
                        Border {
                            horizontal_alignment: HorizontalAlignment::Center,
                            vertical_alignment: VerticalAlignment::Center,
                            padding: (18.0, 12.0),
                            corner_radius: Radius::SURFACE,
                            background: color(0xCC10161D),
                            { words("This video cannot be played here. Save it to watch it.", Font::BODY, 0xFFF3F6F9).max_width(300.0).text_alignment(TextAlignment::Center) }
                        }
                    },
                })
            }
        }
    }
}
