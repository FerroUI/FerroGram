//! What opens over the chats: pictures and videos, stories, and the previews of files.

use crate::activity::new_story;
use crate::common::*;
use crate::media::{save_document, video_kind, TransferMark};
use crate::passing::PassingClock;
use crate::player::{can_play, VideoLook, VideoView};
use crate::sponsored::VideoSponsored;
use crate::ui::{LoosePhoto, StoryAt};
use crate::web::{FileAddress, PageSource, WebPlace};
use ferrogram_client::host::is_only_shown;
use ferrogram_client::FileState;
use ferrogram_code::CodeView;
use ferrogram_controls::reading::room;
use ferrogram_core::{code_language, FileSource, PreviewKind, Shelf, Story};
use ferrogram_markdown::MarkdownView;
use ferroui_base::ferro_thread_local;
use ferroui_base::input::gesture_recognizers::PinchGestureRecognizer;
use ferroui_base::Point;
use ferroui_controls_webview::WebViewFrameAccess;
use std::cell::Cell;
use std::time::Duration;

/// Something is open above the story.
fn is_covered() -> bool {
    ui().covered.get() > 0 || ui().dialog.with(Option::is_some)
}

// ---- Pictures and videos --------------------------------------------------------------------

const VEIL: u32 = 0xFA0A0E13;
const LIGHT: u32 = 0xFFF3F6F9;
const SOFT: u32 = 0xFFB3BEC9;

/// A round button on the dark veil.
#[component(rerender)]
pub fn VeilButton(icon: &'static str, tip: &'static str, press: Act, #[prop(default = 44.0)] size: f64) -> Element {
    rsx! {
        Button {
            class: "dim",
            width: size,
            height: size,
            corner_radius: size / 2.0,
            ToolTip.tip: tip,
            AutomationProperties.name: tip,
            on_click: move |_| press(),
            Icon { path: icon, size: size * 0.46, color: LIGHT }
        }
    }
}

/// The side the next picture comes from, or how the first one does.
fn way_in() -> Way {
    match STEP.get() {
        0 => Way::Surface,
        by if by > 0 => Way::Right,
        _ => Way::Left,
    }
}

ferro_thread_local! {
    /// The direction of the last step. Nothing when a picture or a story was just opened.
    static STEP: Cell<isize> = const { Cell::new(0) };
}

/// How far a picture is pulled up or down until it closes.
const PULLED_AWAY: f64 = 96.0;

#[component(rerender)]
pub fn Viewer() -> Element {
    let node: NodeRef<Grid> = use_hook(NodeRef::new);
    let veil: NodeRef<Border> = use_hook(NodeRef::new);
    let opened = use_opened(ui().viewing.get());
    if opened.as_ref().is_none_or(|opened| opened.leaving) {
        STEP.set(0);
    }
    let Some(Opened { what: viewing, leaving, turn }) = opened else {
        return border().is_visible(false).into_element();
    };
    let (width, height) = ui().size.get();
    let message = viewing.items.get(viewing.at).cloned();
    let loose = viewing.photos.get(viewing.at).cloned();
    let (title, second) = match (&message, &loose) {
        (Some(message), _) => {
            let name = client().read(Part::CHATS, |store| store.sender_name(message));
            (name, time::full(message.date))
        }
        (None, Some(photo)) => (photo.title.clone(), if photo.date > 0 { time::full(photo.date) } else { String::new() }),
        _ => (String::new(), String::new()),
    };
    let count = viewing.count();
    let at = viewing.at;
    let document = match (&message, &loose) {
        (Some(message), _) => match &message.media {
            Some(Media::Photo(photo)) => Some(Document::of_photo(photo, format!("photo_{}.jpg", message.id.0))),
            Some(Media::Document(document)) => Some(document.clone()),
            _ => None,
        },
        (None, Some(LoosePhoto { file, title, .. })) => {
            let name = if title.contains('.') { title.clone() } else { format!("{title}.jpg") };
            let full = ferrogram_core::Picture { file: file.clone(), width: 0, height: 0, tiny: None };
            Some(Document::of_photo(&ferrogram_core::Photo { id: 0, preview: full.clone(), full, spoiler: false }, name))
        }
        _ => None,
    };
    let protected = message.as_ref().is_some_and(|message| message.protected);
    let caption = message.as_ref().map(|message| message.body.clone()).filter(|body| !body.is_empty());
    let video = message.as_ref().and_then(|message| message.document()).cloned();
    let origin = message.as_ref().map(|message| (message.peer, message.id));
    let room = (width, (height - 64.0 - if caption.is_some() { 84.0 } else { 20.0 }).max(80.0));
    let key = message.as_ref().map_or_else(|| format!("photo {at}"), |message| message.id.0.to_string());
    let content = match video {
        Some(document) => {
            let (width, height) = fitted((document.width, document.height), room);
            rsx! { VideoStage { key, document, origin, width, height, veil } }
        }
        None => {
            let file = document.as_ref().map(|document| document.file.clone());
            let tiny = message.as_ref().and_then(|message| match &message.media {
                Some(Media::Photo(photo)) => ready(&photo.preview.file, 800).or_else(|| photo.preview.tiny.as_ref().map(|tiny| PictureKey::new(tiny, 0))),
                _ => loose.as_ref().and_then(|photo| ready(photo.small.as_ref()?, 800)),
            });
            let size = document.as_ref().map_or((0, 0), |document| (document.width, document.height));
            rsx! { PhotoPage { key, file, small: tiny, size, room, veil } }
        }
    };
    let phone = ui().is_phone();
    // What passes and what is sponsored has no message to go to.
    let alone = viewing.lasts.is_some() || viewing.sponsored.is_some();
    let show = message.clone().filter(|_| !alone);
    let clock = message.clone().zip(viewing.lasts);
    let sponsored = viewing.sponsored.clone();
    let over_video = message.as_ref().filter(|message| !alone && message.document().is_some()).map(|message| (message.peer, message.id));
    let over_video = over_video.filter(|(peer, _)| client().store.borrow().chats.get(peer).is_some_and(|chat| chat.is_broadcast()));
    let forwarded = message.clone();
    let saved = document.clone();
    rsx! {
        Grid {
            key: turn as i64,
            node_ref(node),
            focusable: true,
            is_visible: !leaving,
            with(|viewer| motion::comes_and_goes(viewer, Way::Fade)),
            row_definitions: "64,*,Auto",
            on_key_down: move |e| match e.key {
                KeyName::Left => { e.set_handled(true); step(-1); }
                KeyName::Right => { e.set_handled(true); step(1); }
                _ => {}
            },
            with(|grid| {
                let grid = grid.downgrade();
                ferrogram_client::host::after(Duration::from_millis(40), move || {
                    if let Some(grid) = grid.upgrade() {
                        grid.focus();
                    }
                });
            }),
            Border { node_ref(veil), Grid.row_span: 3, background: color(VEIL) }
            Decorator { Grid.row: 1, { content } }
            Grid {
                column_definitions: "*,Auto",
                margin: (20.0, 0.0, 12.0, 0.0),
                StackPanel {
                    vertical_alignment: VerticalAlignment::Center,
                    spacing: 2.0,
                    { strong(title, Font::BODY + 0.5, LIGHT).horizontal_alignment(HorizontalAlignment::Left) }
                    if !second.is_empty() {
                        {
                            line(if count > 1 { format!("{second} \u{00b7} {} of {count}", at + 1) } else { second }, Font::CAPTION, SOFT)
                                .horizontal_alignment(HorizontalAlignment::Left)
                        }
                    }
                }
                StackPanel {
                    Grid.column: 1,
                    orientation: Orientation::Horizontal,
                    vertical_alignment: VerticalAlignment::Center,
                    spacing: 6.0,
                    if let Some((message, lasts)) = clock {
                        PassingClock { message, lasts }
                    }
                    if let Some(message) = show {
                        VeilButton {
                            icon: icons::CHAT,
                            tip: "Show in chat",
                            size: 40.0,
                            press: act(move || {
                                ui().close_viewer();
                                ui().open_message(message.key(), message.id);
                            }),
                        }
                    }
                    if !protected {
                        if let Some(message) = forwarded {
                            VeilButton {
                                icon: icons::FORWARD,
                                tip: "Forward",
                                size: 40.0,
                                press: act(move || {
                                    ui().close_viewer();
                                    ui().show(Dialog::Forward { from: message.peer, messages: vec![message.id] });
                                }),
                            }
                        }
                        if let Some(document) = saved {
                            VeilButton { icon: icons::DOWNLOAD, tip: "Save", size: 40.0, press: act(move || save_document(&document, origin)) }
                        }
                    }
                    VeilButton { icon: icons::CLOSE, tip: "Close", size: 40.0, press: act(|| ui().close_viewer()) }
                }
            }
            if let Some((peer, video)) = over_video {
                Decorator {
                    key: "sponsored",
                    Grid.row: 1,
                    horizontal_alignment: HorizontalAlignment::Left,
                    vertical_alignment: VerticalAlignment::Bottom,
                    margin: (16.0, 0.0, 16.0, 92.0),
                    VideoSponsored { peer, video }
                }
            }
            if let Some(sponsored) = sponsored {
                Decorator {
                    Grid.row: 2,
                    max_width: 360.0,
                    margin: (20.0, 0.0, 20.0, 18.0),
                    WordButton {
                        text: if sponsored.button.is_empty() { "Open".to_string() } else { sponsored.button.clone() },
                        press: act(move || {
                            ui().close_viewer();
                            crate::sponsored::follow(&sponsored, true, true);
                        }),
                    }
                }
            }
            if at > 0 {
                Decorator {
                    Grid.row: 1,
                    horizontal_alignment: HorizontalAlignment::Left,
                    vertical_alignment: VerticalAlignment::Center,
                    margin: (if phone { 6.0 } else { 18.0 }, 0.0),
                    VeilButton { icon: icons::LEFT, tip: "Previous", press: act(move || step(-1)) }
                }
            }
            if at + 1 < count {
                Decorator {
                    Grid.row: 1,
                    horizontal_alignment: HorizontalAlignment::Right,
                    vertical_alignment: VerticalAlignment::Center,
                    margin: (if phone { 6.0 } else { 18.0 }, 0.0),
                    VeilButton { icon: icons::RIGHT, tip: "Next", press: act(move || step(1)) }
                }
            }
            if let Some(caption) = caption {
                ScrollViewer {
                    Grid.row: 2,
                    max_height: 110.0,
                    max_width: 720.0,
                    horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                    Decorator {
                        margin: (20.0, 12.0, 20.0, 18.0),
                        FormattedText { body: caption, look: TextLook::plain(Theme { dark: true, ..theme() }, Font::BODY + 0.5), find: String::new() }
                    }
                }
            }
        }
    }
}

/// Goes to another picture of the viewer.
fn step(by: isize) {
    ui().viewing.update(|viewing| {
        if let Some(viewing) = viewing {
            let to = viewing.at as isize + by;
            if (0..viewing.count() as isize).contains(&to) {
                STEP.set(by);
                viewing.at = to as usize;
            }
        }
    });
}

/// How a picture lies in the room it has: its size before the zoom.
fn fitted(size: (i32, i32), room: (f64, f64)) -> (f64, f64) {
    let (width, height) = (size.0 as f64, size.1 as f64);
    if width < 1.0 || height < 1.0 {
        return room;
    }
    // Small pictures grow to no more than twice their size.
    let part = (room.0 / width).min(room.1 / height).min(2.0);
    (width * part, height * part)
}

/// Keeps a picture that is larger than the room from being pushed out of it.
fn held(offset: f64, size: f64, room: f64) -> f64 {
    let most = ((size - room) / 2.0).max(0.0);
    offset.clamp(-most, most)
}

#[component(rerender)]
fn PhotoPage(file: Option<FileRef>, small: Option<PictureKey>, size: (i32, i32), room: (f64, f64), veil: NodeRef<Border>) -> Element {
    let picture: NodeRef<ferroui_controls::Decorator> = use_hook(NodeRef::new);
    let zoom = use_signal(|| 1.0_f64);
    let offset = use_signal(|| (0.0_f64, 0.0_f64));
    let drag = use_hook(|| Rc::new(Cell::new(None::<(Point, (f64, f64), bool)>)));
    let pinch = use_hook(|| Rc::new(Cell::new(None::<f64>)));
    let node: NodeRef<ferroui_controls::Canvas> = use_hook(NodeRef::new);
    let source = file.as_ref().and_then(|file| ready(file, 0));
    // A photo of a profile does not tell its size before it is here.
    let size = match (size, source.as_ref().and_then(ferrogram_controls::decoded)) {
        ((0, _) | (_, 0), Some(bitmap)) => (bitmap.pixel_size().width, bitmap.pixel_size().height),
        // The photos of a profile are squares.
        ((0, _) | (_, 0), None) => (640, 640),
        (size, _) => size,
    };
    let base = fitted(size, room);
    let scale = zoom.get();
    ui().zoomed.set(scale);
    let (width, height) = (base.0 * scale, base.1 * scale);
    let (x, y) = offset.get();
    let (x, y) = (held(x, width, room.0), held(y, height, room.1));
    // Zooms so that the point below the pointer stays where it is.
    let zoom_to = move |to: f64, at: Point| {
        let before = zoom.get_untracked();
        let to = to.clamp(1.0, 8.0);
        let (x, y) = offset.get_untracked();
        let (px, py) = (at.x - room.0 / 2.0, at.y - room.1 / 2.0);
        let part = to / before;
        batch(|| {
            zoom.set(to);
            offset.set((held(px - (px - x) * part, base.0 * to, room.0), held(py - (py - y) * part, base.1 * to, room.1)));
        });
    };
    let (pressed, moved, released, dropped) = (drag.clone(), drag.clone(), drag.clone(), drag);
    let (pinched, pinch_end) = (pinch.clone(), pinch);
    rsx! {
        Grid {
            Canvas {
                node_ref(node),
                with(|canvas| canvas.gesture_recognizers().add(PinchGestureRecognizer::new())),
                background: color(0),
                clip_to_bounds: true,
                on_pointer_wheel_changed: move |e| {
                    e.set_handled(true);
                    if let Some(canvas) = node.get() {
                        zoom_to(zoom.get_untracked() * (1.0 + e.delta().y * 0.18).clamp(0.5, 1.6), e.get_position(Some(&canvas)));
                    }
                },
                on_double_tapped: move |e| {
                    e.set_handled(true);
                    if let Some(canvas) = node.get() {
                        zoom_to(if zoom.get_untracked() > 1.01 { 1.0 } else { 2.5 }, e.get_position(Some(&canvas)));
                    }
                },
                on_pinch: move |e| {
                    // Two fingers neither push the picture nor go to the next one.
                    dropped.set(None);
                    let start = pinched.get().unwrap_or_else(|| {
                        let now = zoom.get_untracked();
                        pinched.set(Some(now));
                        now
                    });
                    zoom_to(start * e.scale(), e.scale_origin());
                },
                on_pinch_ended: move |_| pinch_end.set(None),
                on_pointer_pressed: move |e| {
                    if let Some(canvas) = node.get() {
                        pressed.set(Some((e.get_position(Some(&canvas)), offset.get_untracked(), false)));
                    }
                },
                on_pointer_moved: move |e| {
                    let (Some((start, from, _)), Some(canvas)) = (moved.get(), node.get()) else { return };
                    let now = e.get_position(Some(&canvas));
                    let (dx, dy) = (now.x - start.x, now.y - start.y);
                    if dx.abs() + dy.abs() > 4.0 {
                        moved.set(Some((start, from, true)));
                        let scale = zoom.get_untracked();
                        if scale <= 1.01 {
                            // As a whole it follows the finger: up or down and away, or to the next one.
                            if let Some(picture) = picture.get() {
                                let (dx, dy) = if dy.abs() > dx.abs() { (0.0, dy) } else { (dx, 0.0) };
                                motion::follows(&picture, dx, dy);
                            }
                            return;
                        }
                        offset.set((held(from.0 + dx, base.0 * scale, room.0), held(from.1 + dy, base.1 * scale, room.1)));
                    }
                },
                on_pointer_released: move |e| {
                    let (Some((start, _, dragged)), Some(canvas)) = (released.take(), node.get()) else { return };
                    let end = e.get_position(Some(&canvas));
                    let scale = zoom.get_untracked();
                    if dragged {
                        // A swipe over a picture that is not enlarged goes to the next one.
                        let (across, along) = (end.x - start.x, end.y - start.y);
                        if scale > 1.01 {
                            return;
                        }
                        if along.abs() > across.abs() && along.abs() > PULLED_AWAY {
                            return ui().close_viewer();
                        }
                        if let Some(picture) = picture.get() {
                            motion::springs_to(&picture, 0.0, 0.0, motion::SOFT);
                        }
                        // Last: with the next picture this one is gone, and what belongs to it.
                        if across.abs() > along.abs() && across.abs() > 70.0 {
                            step(if across > 0.0 { -1 } else { 1 });
                        }
                        return;
                    }
                    let inside = (end.x - room.0 / 2.0).abs() <= base.0 * scale / 2.0 && (end.y - room.1 / 2.0).abs() <= base.1 * scale / 2.0;
                    if !inside {
                        ui().close_viewer();
                    }
                },
                Decorator {
                    node_ref(picture),
                    with(move |picture| {
                        motion::lives(picture, "viewer".to_owned());
                        motion::lands(picture, "photo".to_owned(), Some(way_in()));
                        if let Some(veil) = veil.get() {
                            motion::fades_with(&veil, picture, 420.0);
                        }
                    }),
                    canvas_left: (room.0 - width) / 2.0 + x,
                    canvas_top: (room.1 - height) / 2.0 + y,
                    width,
                    height,
                    Picture { source, small, fit: Fit::Contain }
                }
            }
            if let Some(file) = file {
                Waiting { file, origin: None, size: 54.0 }
            }
        }
    }
}

/// A video in the place its picture grows into, out of the message. The video itself has the whole
/// room, for what controls it, and comes when the picture is there.
#[component(rerender)]
fn VideoStage(document: Document, origin: Option<(PeerId, MessageId)>, width: f64, height: f64, veil: NodeRef<Border>) -> Element {
    let poster = document.thumb.as_ref().and_then(|thumb| ready(&thumb.file, 800).or_else(|| thumb.tiny.as_ref().map(|tiny| PictureKey::new(tiny, 0))));
    rsx! {
        Grid {
            Decorator {
                with(move |picture| {
                    motion::lives(picture, "viewer".to_owned());
                    motion::lands(picture, "photo".to_owned(), Some(way_in()));
                    if let Some(veil) = veil.get() {
                        motion::fades_with(&veil, picture, 420.0);
                    }
                }),
                horizontal_alignment: HorizontalAlignment::Center,
                vertical_alignment: VerticalAlignment::Center,
                width,
                height,
                Picture { source: poster, fit: Fit::Contain }
            }
            Decorator {
                with(|video| motion::arrives_after(video, Way::Fade, motion::STEPS)),
                ThemeVariantScope {
                    with(|scope| ferrogram_theme::darken(scope)),
                    VideoPage { document, origin }
                }
            }
        }
    }
}

#[component(rerender)]
pub fn VideoPage(document: Document, origin: Option<(PeerId, MessageId)>, #[prop(default)] paused: Option<Signal<bool>>) -> Element {
    let url = matches!(document.file.source, FileSource::Url(_));
    let address = use_signal(|| None::<FileAddress>);
    use_hook(|| {
        if !url && can_play() {
            client().load_file(&document.file, origin);
        }
    });
    let small = document.thumb.as_ref().and_then(|thumb| ready(&thumb.file, 800).or_else(|| thumb.tiny.as_ref().map(|tiny| PictureKey::new(tiny, 0))));
    if !can_play() {
        let saved = document.clone();
        return rsx! {
            Grid {
                Picture { source: small, fit: Fit::Contain }
                StackPanel {
                    horizontal_alignment: HorizontalAlignment::Center,
                    vertical_alignment: VerticalAlignment::Center,
                    spacing: 12.0,
                    Border {
                        padding: (18.0, 12.0),
                        corner_radius: Radius::SURFACE,
                        background: color(0xCC10161D),
                        { words("This video opens in your system's player.", Font::BODY, LIGHT).max_width(300.0).text_alignment(TextAlignment::Center) }
                    }
                    Decorator { horizontal_alignment: HorizontalAlignment::Center, WordButton { text: "Save video", icon: icons::DOWNLOAD, press: act(move || save_document(&saved, origin)) } }
                }
            }
        };
    }
    if address.with_untracked(Option::is_none) {
        if let Some(found) = FileAddress::of_document(&document, video_kind(&document)) {
            address.set(Some(found));
        }
    }
    if let Some(address) = address.get() {
        let look = match (&document.kind, paused) {
            (DocumentKind::Gif, _) => VideoLook::Loop,
            (_, Some(_)) => VideoLook::Once,
            _ => VideoLook::Player,
        };
        return rsx! { VideoView { address, look, small, paused } };
    }
    let file = document.file.clone();
    rsx! {
        Grid {
            Picture { source: small, fit: Fit::Contain }
            Waiting { file, origin, size: 58.0 }
        }
    }
}

// ---- Stories --------------------------------------------------------------------------------

/// How long a picture stays.
const STORY_SECONDS: f64 = 6.0;

fn story_step(by: isize) {
    let Some(story) = ui().story.get_untracked() else { return };
    let client = client();
    if story.shelf != Shelf::News {
        let count = client.store.borrow().stories_on(story.peer, story.shelf).len();
        let to = story.at.checked_add_signed(by).filter(|to| *to < count);
        if story.shelf != Shelf::Shared && story.at + 5 > count {
            client.load_shelf(story.peer, story.shelf, true);
        }
        // Before the first one there is nothing, and after the last one it closes.
        return match to {
            Some(at) => {
                STEP.set(by);
                ui().story.set(Some(StoryAt { at, ..story }));
            }
            None if by > 0 => ui().close_story(),
            None => {}
        };
    }
    let (peer, at) = (story.peer, story.at);
    let next = {
        let store = client.store.borrow();
        let whose = store.stories.iter().position(|entry| entry.peer == peer);
        whose.and_then(|whose| {
            let count = store.stories[whose].stories.len() as isize;
            let to = at as isize + by;
            if (0..count).contains(&to) {
                return Some((peer, to as usize));
            }
            let other = whose as isize + by.signum();
            let entry = usize::try_from(other).ok().and_then(|other| store.stories.get(other))?;
            Some((entry.peer, if by > 0 { 0 } else { entry.stories.len().saturating_sub(1) }))
        })
    };
    STEP.set(by);
    ui().story.set(next.map(|(peer, at)| StoryAt { peer, shelf: Shelf::News, at }));
}

#[component(rerender)]
pub fn Stories() -> Element {
    let opened = use_opened(ui().story.get());
    if opened.as_ref().is_none_or(|opened| opened.leaving) {
        STEP.set(0);
    }
    let Some(Opened { what: StoryAt { peer, shelf, at }, leaving, turn }) = opened else {
        return border().is_visible(false).into_element();
    };
    let found = client().read(Part::ACCOUNT, |store| {
        let stories = store.stories_on(peer, shelf);
        let count = store.shelves.get(&(peer, shelf)).map_or(stories.len(), |shelf| shelf.count.max(0) as usize);
        stories.get(at).cloned().map(|story| (story, count))
    });
    let Some((story, count)) = found else {
        if !leaving {
            ferrogram_client::host::after(Duration::from_millis(1), || ui().story.set(None));
        }
        return border().is_visible(false).into_element();
    };
    if !story.loaded {
        client().complete_stories(peer);
    }
    rsx! { StoryPage { key: format!("{turn}:{}:{}:{}", peer.0, story.id, story.loaded), peer, shelf, story, at, count, leaving } }
}

#[component(rerender)]
fn StoryPage(peer: PeerId, shelf: Shelf, story: Story, at: usize, count: usize, leaving: bool) -> Element {
    let (width, height) = ui().size.get();
    let phone = ui().is_phone();
    let part = use_signal(|| 0.0_f64);
    let held = use_signal(|| false);
    let id = story.id;
    use_hook(move || match shelf {
        Shelf::News => client().saw_story(peer, id),
        _ => client().saw_kept_story(peer, id),
    });
    let document = match &story.media {
        Some(Media::Document(document)) => Some(document.clone()),
        _ => None,
    };
    let length = document.as_ref().map_or(STORY_SECONDS, |document| document.duration.max(2.0));
    use_hook(|| {
        fn tick(part: Signal<f64>, held: Signal<bool>, waits: Rc<dyn Fn() -> bool>, length: f64) {
            ferrogram_client::host::after(Duration::from_millis(50), move || {
                if !part.is_alive() {
                    return;
                }
                if !held.get_untracked() && !waits() {
                    part.update(|part| *part += 0.05 / length);
                }
                if part.get_untracked() >= 1.0 {
                    return story_step(1);
                }
                tick(part, held, waits, length);
            });
        }
        // The time runs once the picture is here.
        let file = match &story.media {
            Some(Media::Photo(photo)) => Some(photo.full.file.clone()),
            Some(Media::Document(document)) if !matches!(document.file.source, FileSource::Url(_)) => Some(document.file.clone()),
            _ => None,
        };
        let waits: Rc<dyn Fn() -> bool> = Rc::new(move || {
            file.as_ref().is_some_and(|file| client().file(file).with_untracked(|state| matches!(state, FileState::Away | FileState::Loading { .. })))
        });
        tick(part, held, waits, length);
    });
    let pressed = use_hook(|| {
        let pressed = signal(false);
        effect(move || held.set_if_changed(pressed.get() || is_covered()));
        pressed
    });
    let room = (width - if phone { 0.0 } else { 160.0 }, height - if phone { 0.0 } else { 48.0 });
    let tall = room.1.min(room.0 * 16.0 / 9.0);
    let (card_width, card_height) = if phone { (width, height) } else { (tall * 9.0 / 16.0, tall) };
    let content = match &story.media {
        Some(Media::Photo(photo)) => {
            let source = ready(&photo.full.file, 0);
            let small = ready(&photo.preview.file, 800).or_else(|| photo.preview.tiny.as_ref().map(|tiny| PictureKey::new(tiny, 0)));
            rsx! { Picture { source, small, fit: if phone { Fit::Contain } else { Fit::Cover }, radius: CornerRadius::uniform(if phone { 0.0 } else { 12.0 }) } }
        }
        Some(Media::Document(document)) => rsx! { Decorator { margin: (0.0, 64.0, 0.0, 74.0), VideoPage { document: document.clone(), origin: None, paused: held } } },
        _ if !story.loaded => rsx! { Spinner {} },
        _ => rsx! { Empty { icon: icons::PICTURE, title: "This story is not available" } },
    };
    // A profile may have hundreds of stories: there a number tells which one it is.
    let (bar_at, bar_count) = if shelf == Shelf::News { (at, count) } else { (0, 1) };
    let bars: Vec<Element> = (0..bar_count)
        .map(|index| {
            let done = match index.cmp(&bar_at) {
                std::cmp::Ordering::Less => 1.0,
                std::cmp::Ordering::Equal => part.get().clamp(0.0, 1.0),
                std::cmp::Ordering::Greater => 0.0,
            };
            let each = ((card_width - 24.0) / bar_count as f64 - 4.0).max(2.0);
            rsx! {
                Border {
                    key: index as i64,
                    height: 3.0,
                    width: each,
                    corner_radius: 1.5,
                    background: color(0x66FFFFFF),
                    Border { height: 3.0, width: (each * done).max(0.0), corner_radius: 1.5, background: color(LIGHT), horizontal_alignment: HorizontalAlignment::Left }
                }
            }
        })
        .collect();
    let (name, mine) = client().read(Part::CHATS, |store| (store.peer_name(peer), peer.bare() == store.me && peer.is_user()));
    let mut date = time::list_time(story.date, client().minute.get());
    if shelf != Shelf::News && count > 1 {
        date = format!("{date} \u{b7} {} of {}", at + 1, time::grouped(count as i32));
    }
    let counted = client().read(Part::CHATS, |store| store.chats.get(&peer).is_some_and(|chat| chat.has_stats));
    let link = crate::kept_stories::story_link(peer, id);
    let kept = story.kept;
    let caption = Some(story.caption.clone()).filter(|caption| !caption.is_empty());
    let can_write = peer.is_user() && !mine;
    let seen_by = match (story.views, story.reactions) {
        (0, _) => "No views yet".to_string(),
        (1, _) => "1 view".to_string(),
        (views, 0) => format!("{} views", time::grouped(views)),
        (views, 1) => format!("{} views, 1 reaction", time::grouped(views)),
        (views, reactions) => format!("{} views, {} reactions", time::grouped(views), time::grouped(reactions)),
    };
    let reactions: Vec<Element> = ["\u{2764}", "\u{1F525}", "\u{1F44D}", "\u{1F602}", "\u{1F62E}", "\u{1F44F}"]
        .into_iter()
        .map(|emoji| {
            rsx! {
                Button {
                    key: emoji,
                    class: "veil",
                    width: 42.0,
                    height: 42.0,
                    corner_radius: 21.0,
                    on_click: move |_| {
                        client().react_to_story(peer, id, emoji);
                        client().say("Your reaction was sent.");
                    },
                    { line(emoji, 23.0, LIGHT) }
                }
            }
        })
        .collect();
    rsx! {
        Grid {
            background: color(VEIL),
            is_visible: !leaving,
            with(|page| {
                // Between two stories the ground stays.
                if STEP.get() == 0 {
                    motion::arrives_once(page, Way::Fade);
                }
                motion::leaves(page, Way::Fade);
            }),
            on_pointer_pressed: |e| {
                if !e.handled() {
                    ui().close_story();
                }
            },
            Border {
                with(|card| {
                    motion::lives(card, "story".to_owned());
                    motion::lands(card, "story".to_owned(), Some(way_in()));
                }),
                width: card_width,
                height: card_height,
                horizontal_alignment: HorizontalAlignment::Center,
                vertical_alignment: VerticalAlignment::Center,
                corner_radius: if phone { 0.0 } else { 12.0 },
                clip_to_bounds: true,
                background: color(0xFF161D26),
                on_pointer_pressed: move |e| {
                    e.set_handled(true);
                    pressed.set(true);
                },
                on_pointer_released: move |_| pressed.set(false),
                on_pointer_exited: move |_| pressed.set(false),
                Grid {
                    row_definitions: "Auto,*,Auto",
                    Decorator { Grid.row_span: 3, { content } }
                    Grid {
                        Grid.row_span: 3,
                        column_definitions: "*,2*",
                        Button { class: "veil", background: color(0), opacity: 0.0, horizontal_alignment: HorizontalAlignment::Stretch, vertical_alignment: VerticalAlignment::Stretch, ToolTip.tip: "Previous", AutomationProperties.name: "Previous", on_click: |_| story_step(-1) }
                        Button { Grid.column: 1, class: "veil", background: color(0), opacity: 0.0, horizontal_alignment: HorizontalAlignment::Stretch, vertical_alignment: VerticalAlignment::Stretch, ToolTip.tip: "Next", AutomationProperties.name: "Next", on_click: |_| story_step(1) }
                    }
                    Border {
                        padding: (12.0, 10.0, 8.0, 18.0),
                        background: fade(0x99000000, 0),
                        StackPanel {
                            spacing: 9.0,
                            StackPanel { orientation: Orientation::Horizontal, spacing: 4.0, { in_order(bars) } }
                            Grid {
                                column_definitions: "Auto,*,Auto",
                                // The clip keeps the face above the fade: gradients are grouped, whatever their order is.
                                Border {
                                    with(|face| {
                                        motion::lives(face, "story-face".to_owned());
                                        motion::lands(face, "story-face".to_owned(), None);
                                    }),
                                    width: 36.0,
                                    height: 36.0,
                                    corner_radius: 18.0,
                                    clip_to_bounds: true,
                                    PeerFace { peer, size: 36.0, own: mine }
                                }
                                StackPanel {
                                    Grid.column: 1,
                                    margin: (10.0, 0.0),
                                    vertical_alignment: VerticalAlignment::Center,
                                    { strong(name, Font::BODY, LIGHT).horizontal_alignment(HorizontalAlignment::Left) }
                                    { line(date, Font::CAPTION, SOFT).horizontal_alignment(HorizontalAlignment::Left) }
                                }
                                StackPanel {
                                    Grid.column: 2,
                                    orientation: Orientation::Horizontal,
                                    if counted {
                                        VeilButton { icon: icons::POLL, tip: "Statistics", size: 36.0, press: act(move || count_story(peer, id)) }
                                    }
                                    if let Some(link) = link {
                                        VeilButton { icon: icons::LINK, tip: "Copy link", size: 36.0, press: act(move || client().copy(&link, "The link")) }
                                    }
                                    VeilButton { icon: icons::CLOSE, tip: "Close", size: 36.0, press: act(|| ui().close_story()) }
                                }
                            }
                        }
                    }
                    Border {
                        Grid.row: 2,
                        padding: (14.0, 26.0, 14.0, 12.0),
                        background: fade(0, 0xB3000000),
                        StackPanel {
                            spacing: 8.0,
                            if let Some(caption) = caption {
                                FormattedText { body: caption, look: TextLook::plain(Theme { dark: true, ..theme() }, Font::BODY + 0.5), find: String::new() }
                            }
                            if can_write {
                                StackPanel { orientation: Orientation::Horizontal, horizontal_alignment: HorizontalAlignment::Center, { in_order(reactions) } }
                            }
                            if mine {
                                Grid {
                                    column_definitions: "*,Auto,Auto,Auto",
                                    Button {
                                        class: "veil",
                                        horizontal_alignment: HorizontalAlignment::Left,
                                        corner_radius: Radius::CONTROL,
                                        ToolTip.tip: "Who has seen it",
                                        AutomationProperties.name: "Who has seen it",
                                        on_click: move |_| ui().show(Dialog::StoryViewers(id)),
                                        StackPanel {
                                            orientation: Orientation::Horizontal,
                                            spacing: 7.0,
                                            height: 36.0,
                                            Icon { path: icons::EYE, size: 18.0, color: LIGHT }
                                            { line(seen_by, Font::BODY - 0.5, LIGHT) }
                                        }
                                    }
                                    Decorator { Grid.column: 1, VeilButton { icon: icons::PLUS, tip: "New story", size: 36.0, press: act(new_story) } }
                                    Decorator {
                                        Grid.column: 2,
                                        margin: (8.0, 0.0, 0.0, 0.0),
                                        VeilButton { icon: if kept { icons::CLOSE } else { icons::PIN }, tip: if kept { "Take off my profile" } else { "Keep on my profile" }, size: 36.0, press: act(move || client().keep_story(id, !kept)) }
                                    }
                                    Decorator {
                                        Grid.column: 3,
                                        margin: (8.0, 0.0, 0.0, 0.0),
                                        VeilButton {
                                            icon: icons::TRASH,
                                            tip: "Delete",
                                            size: 36.0,
                                            press: act(move || crate::kept_stories::ask_delete(id)),
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !phone {
                Decorator { horizontal_alignment: HorizontalAlignment::Left, vertical_alignment: VerticalAlignment::Center, margin: (18.0, 0.0), StoryArrow { by: -1 } }
                Decorator { horizontal_alignment: HorizontalAlignment::Right, vertical_alignment: VerticalAlignment::Center, margin: (18.0, 0.0), StoryArrow { by: 1 } }
            }
        }
    }
}

/// Shows how a story of a channel does, beside that channel.
fn count_story(peer: PeerId, id: i32) {
    let ui = ui();
    ui.close_story();
    ui.open_chat(ThreadKey::chat(peer));
    ui.show_right(vec![RightPage::Info(peer), RightPage::Statistics(StatsOf::Story(peer, id))]);
}

#[component(rerender)]
fn StoryArrow(by: isize) -> Element {
    rsx! {
        VeilButton {
            icon: if by < 0 { icons::LEFT } else { icons::RIGHT },
            tip: if by < 0 { "Previous" } else { "Next" },
            press: act(move || story_step(by)),
        }
    }
}

/// A fade from one colour above to another one below.
fn fade(top: u32, bottom: u32) -> ferroui_view::LinearGradient {
    linear_gradient(&[(0.0, color(top)), (1.0, color(bottom))]).vertical()
}

/// What a file waits for, as a round button: a press loads it again or stops it.
#[component(rerender)]
fn Waiting(file: FileRef, origin: Option<(PeerId, MessageId)>, #[prop(default = 56.0)] size: f64, #[prop(default = 0x99000000)] surface: u32) -> Element {
    let state = client().file(&file).get();
    let (progress, icon) = match &state {
        FileState::Ready(_) => return border().is_visible(false).into_element(),
        FileState::Loading { .. } => (state.progress(), icons::CLOSE),
        FileState::Failed(_) => (None, icons::REFRESH),
        FileState::Away => (None, icons::DOWNLOAD),
    };
    rsx! {
        Button {
            class: "veil",
            corner_radius: size / 2.0,
            horizontal_alignment: HorizontalAlignment::Center,
            vertical_alignment: VerticalAlignment::Center,
            ToolTip.tip: if progress.is_some() { "Stop" } else { "Load" },
            AutomationProperties.name: if progress.is_some() { "Stop" } else { "Load" },
            on_click: move |_| match client().file(&file).get_untracked() {
                FileState::Loading { .. } => client().cancel_file(&file),
                _ => client().load_file(&file, origin),
            },
            TransferMark { progress, icon, size, surface }
        }
    }
}

// ---- Files ----------------------------------------------------------------------------------

/// The longest text that is shown.
const LONGEST_TEXT: usize = 3 * 1024 * 1024;

/// Reads a file as text, unless it is something else.
fn read_text(bytes: &[u8]) -> Option<(String, bool)> {
    let cut = bytes.len() > LONGEST_TEXT;
    let bytes = &bytes[..bytes.len().min(LONGEST_TEXT)];
    if bytes.iter().take(4096).any(|byte| *byte == 0) {
        return None;
    }
    Some((String::from_utf8_lossy(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes)).into_owned(), cut))
}

/// The preview of a file, in a tab or over the window of a phone.
#[component(rerender)]
pub fn FilePreview(id: String) -> Element {
    let theme = theme();
    let p = theme.palette();
    let known = use_hook(|| ui().document(&id));
    let source = use_signal(|| false);
    let wrap = use_signal(|| false);
    let size = use_signal(|| 13.0_f64);
    let text = use_signal(|| None::<Rc<(String, bool)>>);
    let address = use_signal(|| None::<FileAddress>);
    let Some((document, origin)) = known else {
        return rsx! { Empty { icon: icons::FILE, title: "This file is no longer open" } };
    };
    let kind = document.preview_kind();
    let state = client().file(&document.file).get();
    let blob = state.blob().cloned();
    if text.with_untracked(Option::is_none) && matches!(kind, PreviewKind::Code | PreviewKind::Markdown) {
        if let Some(read) = blob.as_ref().and_then(|blob| read_text(&blob.0)) {
            text.set(Some(Rc::new(read)));
        }
    }
    let read = text.get();
    let as_document = kind == PreviewKind::Markdown && !source.get();
    // What would run is not opened from here, only saved.
    let shown = kind == PreviewKind::Pdf || is_only_shown(&document.name);
    let open = blob.as_ref().filter(|_| shown).map(|blob| {
        let (document, bytes) = (document.clone(), blob.0.clone());
        act(move || {
            // Not every sender tells what a document is.
            let mime = if kind == PreviewKind::Pdf { "application/pdf" } else { &document.mime };
            if !host().open_file(&document.name, mime, bytes.clone()) {
                save_document(&document, origin);
            }
        })
    });
    let whole = open.clone().filter(|_| kind == PreviewKind::Pdf);
    let one_page = whole.clone().filter(|_| host().has_documents() && host().shows_one_page());
    let content = match (&blob, kind, &read) {
        (Some(_), PreviewKind::Markdown, Some(read)) if as_document => rsx! {
            ScrollViewer {
                horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                Border { max_width: 860.0, padding: (24.0, 18.0, 24.0, 40.0), MarkdownView { markdown: read.0.clone(), theme, font_size: size.get() + 1.5 } }
            }
        },
        (Some(_), PreviewKind::Code | PreviewKind::Markdown, Some(read)) => {
            let language = match kind {
                PreviewKind::Markdown => "markdown",
                _ => code_language(&document.name).unwrap_or("plaintext"),
            };
            rsx! { CodeView { code: read.0.clone(), language: language.to_string(), theme, word_wrap: wrap.get(), font_size: size.get() } }
        }
        (Some(blob), PreviewKind::Pdf, _) if host().has_documents() => {
            if address.with_untracked(Option::is_none) {
                address.set(FileAddress::of_file(&document.name, "application/pdf", blob));
            }
            match address.get() {
                Some(address) => rsx! { WebPlace { source: PageSource::Address(address.text().to_string()), access: WebViewFrameAccess::Document } },
                None => rsx! { Empty { icon: icons::FILE, title: document.name.clone(), text: "No preview is available for this file." } },
            }
        }
        (Some(_), ..) => {
            let saved = document.clone();
            rsx! {
                StackPanel {
                    vertical_alignment: VerticalAlignment::Center,
                    spacing: 14.0,
                    Empty { icon: icons::FILE, title: document.name.clone(), text: "No preview is available for this file." }
                    StackPanel {
                        orientation: Orientation::Horizontal,
                        horizontal_alignment: HorizontalAlignment::Center,
                        spacing: 8.0,
                        if let Some(open) = open {
                            WordButton { text: "Open", icon: icons::OPEN, press: open }
                        }
                        WordButton { text: "Save", icon: icons::DOWNLOAD, look: "soft", press: act(move || save_document(&saved, origin)) }
                    }
                }
            }
        }
        (None, ..) => {
            let file = document.file.clone();
            rsx! {
                StackPanel {
                    vertical_alignment: VerticalAlignment::Center,
                    spacing: 14.0,
                    Waiting { file, origin, size: 56.0, surface: p.accent_fill }
                    { line(time::file_size(document.file.size), Font::CAPTION, p.text_secondary).horizontal_alignment(HorizontalAlignment::Center) }
                }
            }
        }
    };
    let texts = read.is_some();
    let phone = ui().is_phone();
    let (copied, saved, closed) = (read.clone(), document.clone(), id.clone());
    let cut = read.as_ref().is_some_and(|read| read.1);
    let detail = match document.file.size {
        0 => String::new(),
        size => time::file_size(size),
    };
    rsx! {
        Grid {
            background: color(p.surface_bg),
            row_definitions: "Auto,Auto,*",
            Border {
                height: room(52.0, &[Font::BODY, Font::CAPTION]),
                background: color(p.header_bg),
                border_brush: color(p.divider),
                border_thickness: (0.0, 0.0, 0.0, 1.0),
                padding: (if phone { 6.0 } else { 16.0 }, 0.0, 8.0, 0.0),
                Grid {
                    column_definitions: "Auto,*,Auto",
                    if phone {
                        IconButton { icon: icons::BACK, tip: "Back", press: act(move || ui().close_document(&closed)) }
                    }
                    StackPanel {
                        Grid.column: 1,
                        vertical_alignment: VerticalAlignment::Center,
                        margin: (if phone { 6.0 } else { 0.0 }, 0.0, 8.0, 0.0),
                        { strong(document.name.clone(), Font::BODY, p.text_primary).horizontal_alignment(HorizontalAlignment::Left) }
                        { line(detail, Font::CAPTION, p.text_secondary).horizontal_alignment(HorizontalAlignment::Left) }
                    }
                    StackPanel {
                        Grid.column: 2,
                        orientation: Orientation::Horizontal,
                        vertical_alignment: VerticalAlignment::Center,
                        if kind == PreviewKind::Markdown && texts {
                            IconButton { icon: if source.get() { icons::EYE } else { icons::CODE }, tip: if source.get() { "Show preview" } else { "Show source" }, press: act(move || source.update(|on| *on = !*on)) }
                        }
                        if texts {
                            if !as_document {
                                IconButton { icon: icons::KEYBOARD, tip: "Word wrap", active: wrap.get(), press: act(move || wrap.update(|on| *on = !*on)) }
                            }
                            if !phone {
                                TextSize { size }
                            }
                            IconButton {
                                icon: icons::COPY,
                                tip: "Copy all",
                                press: act(move || {
                                    if let Some(read) = &copied {
                                        client().copy(&read.0, "The text");
                                    }
                                }),
                            }
                        }
                        if let Some(open) = whole {
                            IconButton { icon: icons::OPEN, tip: "Open outside", press: open }
                        }
                        IconButton { icon: icons::DOWNLOAD, tip: "Save", press: act(move || save_document(&saved, origin)) }
                        if let Some((peer, message)) = origin {
                            IconButton {
                                icon: icons::CHAT,
                                tip: "Show in chat",
                                press: act(move || {
                                    if ui().is_phone() {
                                        ui().file.set(None);
                                    }
                                    ui().open_message(ThreadKey::chat(peer), message);
                                }),
                            }
                        }
                    }
                }
            }
            if cut {
                Border {
                    Grid.row: 1,
                    background: color(p.accent_subtle),
                    padding: (16.0, 6.0),
                    { line(format!("Only the first {} are shown.", time::file_size(LONGEST_TEXT as i64)), Font::CAPTION, p.text_primary) }
                }
            }
            if let Some(open) = one_page {
                Border {
                    Grid.row: 1,
                    background: color(p.accent_subtle),
                    padding: (16.0, 0.0, 4.0, 0.0),
                    Grid {
                        column_definitions: "*,Auto",
                        { line("This is the first page.", Font::CAPTION, p.text_primary).vertical_alignment(VerticalAlignment::Center) }
                        Decorator { Grid.column: 1, WordButton { text: "Open all pages", look: "link", press: open } }
                    }
                }
            }
            Decorator { Grid.row: 2, { content } }
        }
    }
}

/// Makes the text of a preview smaller and larger.
#[component(rerender)]
pub fn TextSize(size: Signal<f64>, #[prop(default = 10.0)] least: f64, #[prop(default = 22.0)] most: f64) -> Element {
    let p = theme().palette();
    let sign = |sign: &'static str, tip: &'static str, by: f64| {
        rsx! {
            Button {
                class: "plain",
                width: 36.0,
                height: room(36.0, &[Font::BODY]),
                corner_radius: 18.0,
                ToolTip.tip: tip,
                AutomationProperties.name: tip,
                on_click: move |_| size.update(|size| *size = (*size + by).clamp(least, most)),
                { strong(sign, if by < 0.0 { 12.5 } else { 16.5 }, p.text_secondary) }
            }
        }
    };
    let buttons = vec![sign("A", "Smaller text", -1.0), sign("A", "Larger text", 1.0)];
    rsx! { StackPanel { orientation: Orientation::Horizontal, { in_order(buttons) } } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_fit_the_room_and_stay_in_it() {
        assert_eq!(fitted((1000, 500), (500.0, 500.0)), (500.0, 250.0));
        assert_eq!(fitted((100, 100), (1000.0, 1000.0)), (200.0, 200.0));
        assert_eq!(held(80.0, 100.0, 200.0), 0.0);
        assert_eq!(held(80.0, 300.0, 200.0), 50.0);
    }

    #[test]
    fn text_is_told_from_other_files() {
        assert_eq!(read_text(b"fn main() {}"), Some(("fn main() {}".into(), false)));
        assert_eq!(read_text(b"PK\x03\x04\x00\x00"), None);
    }
}
