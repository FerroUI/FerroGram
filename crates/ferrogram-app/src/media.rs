//! What a message carries besides text: pictures, videos, files, sound, polls and the rest.

use crate::common::*;
use crate::passing::PassingPart;
use crate::player::{can_play, can_play_clear, VideoLook, VideoView};
use crate::ui::is_sound;
use crate::web::FileAddress;
use ferrogram_client::host::{after, host};
use ferrogram_controls::reading::room;
use ferrogram_controls::lottie::Animation;
use ferrogram_controls::{Moving, Seek, Waveform};
use ferrogram_core::{Photo, Poll, PreviewKind, ReactionKind, SendState, StickerFormat, WebPage};
use ferroui_base::CornerRadius as Corners;
use std::time::Duration;

/// The colours of the parts of a message.
#[derive(Clone, Copy, PartialEq)]
pub struct Inks {
    pub text: u32,
    pub second: u32,
    pub accent: u32,
    pub part: u32,
    /// A filled circle or label, and what is drawn on it.
    pub fill: u32,
    pub on_fill: u32,
}

pub fn inks(theme: Theme, outgoing: bool) -> Inks {
    let p = theme.palette();
    let accent = if theme.strong { p.accent_light } else { p.accent };
    match (outgoing, theme.dark) {
        (true, true) => {
            Inks { text: p.text_primary, second: p.meta_out, accent: 0xFFFFFFFF, part: p.part_out, fill: 0xFFFFFFFF, on_fill: p.bubble_out_bg }
        }
        (true, false) => Inks { text: p.text_primary, second: p.meta_out, accent, part: p.part_out, fill: p.accent_fill, on_fill: p.text_on_accent },
        _ => Inks { text: p.text_primary, second: p.meta_in, accent, part: p.part_in, fill: p.accent_fill, on_fill: p.text_on_accent },
    }
}

/// The size of a picture in a message: as large as there is room, never distorted.
pub fn picture_size(width: i32, height: i32, most: f64) -> (f64, f64) {
    let (width, height) = (width.max(1) as f64, height.max(1) as f64);
    let most = most.min(430.0);
    let part = (most / width).min(430.0 / height).min(1.6);
    let (w, h) = ((width * part).round(), (height * part).round());
    (w.clamp(140.0_f64.min(most), most), h.clamp(90.0, 430.0))
}

/// The state of a transfer over a picture or beside a file: a circle with an icon and a ring.
#[component(rerender)]
pub fn TransferMark(
    progress: Option<f64>,
    icon: &'static str,
    #[prop(default = 48.0)] size: f64,
    #[prop(default = 0x73000000)] surface: u32,
    #[prop(default = 0xFFFFFFFF)] ink: u32,
) -> Element {
    let busy = progress.is_some();
    let part = progress.unwrap_or(0.0).clamp(0.03, 1.0);
    rsx! {
        Border {
            width: size,
            height: size,
            corner_radius: size / 2.0,
            background: color(surface),
            horizontal_alignment: HorizontalAlignment::Center,
            vertical_alignment: VerticalAlignment::Center,
            is_hit_test_visible: false,
            Grid {
                Icon { path: if busy { icons::CLOSE } else { icon }, size: size * 0.46, color: ink }
                if busy {
                    ProgressRing {
                        width: size - 6.0,
                        height: size - 6.0,
                        min_width: 0.0,
                        min_height: 0.0,
                        is_active: true,
                        is_indeterminate: false,
                        minimum: 0.0,
                        maximum: 1.0,
                        value: part,
                        foreground: color(ink),
                        background: color(with_alpha(ink, 0x33)),
                    }
                }
            }
        }
    }
}

/// How far the sending of a message is.
fn sending(message: &Message) -> Option<f64> {
    if message.state != SendState::Sending || message.random_id == 0 {
        return None;
    }
    client().upload_state(&ferrogram_client::upload_key(message.random_id)).with(|state| state.progress())
}

/// A photo, or the picture of a video, with what lies over it.
#[component(rerender)]
pub fn VisualPart(message: MessageRef, width: f64, height: f64, corners: Corners) -> Element {
    let p = theme().palette();
    let shown = use_signal(|| false);
    let client = client();
    let origin = Some((message.peer, message.id));
    let (auto, moving) = client.settings.with(|settings| (settings.load_photos, settings.play_gifs));
    let (picture, video, spoiler, label) = match &message.media {
        Some(Media::Photo(photo)) => {
            // A small place takes the small file.
            let side = width.max(height);
            let large = (photo.preview.width.max(photo.preview.height) as f64) < side * 1.2;
            (Some(if large { photo.full.clone() } else { photo.preview.clone() }), None, photo.spoiler, String::new())
        }
        Some(Media::Document(document)) => {
            let label = match document.kind {
                DocumentKind::Gif => "GIF".to_string(),
                _ if document.duration > 0.0 => time::duration(document.duration),
                _ => String::new(),
            };
            (document.thumb.clone(), Some(document.clone()), document.spoiler, label)
        }
        _ => (None, None, false, String::new()),
    };
    let side = ((width.max(height)) * 2.0) as u32;
    let state = picture.as_ref().map(|picture| client.file(&picture.file));
    if let (Some(picture), true) = (&picture, auto || video.is_some()) {
        client.load_file(&picture.file, origin);
    }
    let file = state.map(|state| state.get()).unwrap_or(FileState::Away);
    let source = file.blob().map(|blob| PictureKey::new(blob, side));
    let tiny = picture.as_ref().and_then(|picture| picture.tiny.as_ref()).map(|tiny| PictureKey::new(tiny, 0));
    let covered = spoiler && !shown.get();
    let missing = source.is_none() && video.is_none();
    let progress = sending(&message).or_else(|| file.progress());
    let failed = matches!(file, FileState::Failed(_));
    let waiting = missing && matches!(file, FileState::Away | FileState::Failed(_));
    let round = video.as_ref().is_some_and(|video| video.kind == DocumentKind::Video { round: true });
    let moves = video.as_ref().is_some_and(|video| {
        (round || video.kind == DocumentKind::Gif) && video.file.size <= MOST_MOVING && moving && can_play()
    }) && !covered
        && message.state == SendState::Sent;
    let mine = (message.peer, message.id);
    let sounds = use_memo(move || ui().sounding.get() == Some(mine));

    let pressed = message.clone();
    let wanted = picture.clone();
    // A message that is sent gets another number.
    let node: NodeRef<Border> = use_hook(NodeRef::new);
    let named = use_hook(|| Rc::new(std::cell::Cell::new(message.id)));
    if named.replace(message.id) != message.id {
        if let Some(node) = node.get() {
            motion::lives(&node, crate::ui::home_of(&message));
        }
    }
    let home = crate::ui::home_of(&message);
    // It may come from the circle it was made in.
    let fresh = round && message.outgoing;
    rsx! {
        Border {
            node_ref(node),
            with(move |picture| {
                motion::lives(picture, home.clone());
                if fresh {
                    motion::lands(picture, crate::round::FLIGHT.into(), None);
                }
            }),
            width: width,
            height: height,
            corner_radius: corners,
            clip_to_bounds: true,
            background: color(if covered { p.part_in } else { p.card_bg }),
            cursor: ferroui_base::input::Cursor::new(ferroui_base::input::StandardCursorType::Hand),
            on_tapped: move |e| {
                e.set_handled(true);
                if untrack(|| ui().selected.with(Option::is_some)) {
                    return ui().toggle_selected(pressed.key(), pressed.id);
                }
                if covered {
                    return shown.set(true);
                }
                if let (true, Some(picture)) = (waiting, &wanted) {
                    return crate::common::client().load_file(&picture.file, origin);
                }
                if moves && round {
                    return ui().sound(&pressed);
                }
                ui().view(&pressed);
            },
            Grid {
                if !covered {
                    Picture { source, small: tiny.clone(), fit: Fit::Cover, radius: corners }
                } else {
                    Picture { source: tiny.clone(), fit: Fit::Cover, radius: corners }
                }
                if let Some(document) = video.clone().filter(|_| moves) {
                    MovingPart { key: document.id, document, at: Some(mine) }
                }
                if covered {
                    TransferMark { progress: None, icon: icons::EYE }
                } else if progress.is_some() && source_missing(missing, &message) {
                    TransferMark { progress, icon: icons::DOWN }
                } else if waiting {
                    TransferMark { progress: None, icon: if failed { icons::REFRESH } else { icons::DOWN } }
                } else if video.is_some() && !moves {
                    TransferMark { progress: None, icon: icons::PLAY, size: if width < 130.0 { 36.0 } else { 52.0 } }
                }
                if !label.is_empty() {
                    Border {
                        horizontal_alignment: if round { HorizontalAlignment::Center } else { HorizontalAlignment::Left },
                        vertical_alignment: if round { VerticalAlignment::Bottom } else { VerticalAlignment::Top },
                        margin: if round { 12.0 } else { 7.0 },
                        padding: (6.0, 2.0),
                        corner_radius: 9.0,
                        background: color(0x80000000),
                        is_hit_test_visible: false,
                        StackPanel {
                            orientation: Orientation::Horizontal,
                            spacing: 4.0,
                            { strong(label, Font::SMALL, 0xFFFFFFFF) }
                            if moves && round {
                                Icon { path: if sounds.get() { icons::SPEAKER } else { icons::MUTED }, size: 11.0, color: 0xFFFFFFFF }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The largest file that is loaded to play in the chat by itself.
const MOST_MOVING: i64 = 12 * 1024 * 1024;

/// The kind of a video. Its sender wrote it down, and may have written anything.
pub fn video_kind(document: &Document) -> &str {
    if document.mime.starts_with("video/") { &document.mime } else { "video/mp4" }
}

/// A GIF or a video message that plays where it stands, without a sound, once its file is here.
#[component]
pub fn MovingPart(document: Document, at: Option<(PeerId, MessageId)>) -> Element {
    let client = client();
    client.load_file(&document.file, at);
    let file = client.file(&document.file);
    let address = signal(None::<FileAddress>);
    effect(move || {
        if file.with(|state| state.blob().is_some()) && address.with_untracked(Option::is_none) {
            address.set(FileAddress::of_document(&document, video_kind(&document)));
        }
    });
    let (paused, loud) = (signal(false), signal(false));
    effect(move || {
        let ui = ui();
        paused.set_if_changed(ui.viewing.with(Option::is_some) || ui.story.with(Option::is_some));
        loud.set_if_changed(at.is_some() && ui.sounding.get() == at);
    });
    // It came to its end with sound.
    effect(move || {
        if !loud.get() && at.is_some() && ui().sounding.get_untracked() == at {
            ui().sounding.set(None);
        }
    });
    on_cleanup(move || {
        if at.is_some() && ui().sounding.get_untracked() == at {
            ui().sounding.set(None);
        }
    });
    rsx! {
        Decorator {
            { dynamic(move || match address.get() {
                Some(address) => rsx! { VideoView { address, look: VideoLook::Loop, paused, loud } },
                None => border().is_visible(false).into_element(),
            }) }
        }
    }
}

fn source_missing(missing: bool, message: &Message) -> bool {
    missing || message.state == SendState::Sending
}

/// Lays the pictures of an album out in rows that are as wide as the message. Each row is a list
/// of widths and has one height.
pub fn album_rows(shapes: &[f64], width: f64) -> Vec<(f64, Vec<f64>)> {
    const GAP: f64 = 2.0;
    let plan: &[usize] = match shapes.len() {
        0 | 1 => &[1],
        2 if shapes.iter().all(|shape| *shape > 1.6) => &[1, 1],
        2 => &[2],
        3 if shapes[0] > 1.2 => &[1, 2],
        3 => &[3],
        4 if shapes[0] > 1.2 => &[1, 3],
        4 => &[2, 2],
        5 => &[2, 3],
        6 => &[3, 3],
        7 => &[2, 2, 3],
        8 => &[3, 2, 3],
        9 => &[3, 3, 3],
        _ => &[3, 4, 3],
    };
    let mut rows = Vec::new();
    let mut at = 0;
    for count in plan {
        let row: Vec<f64> = shapes.iter().skip(at).take(*count).map(|shape| shape.clamp(0.6, 2.4)).collect();
        at += count;
        if row.is_empty() {
            break;
        }
        let room = width - GAP * (row.len() - 1) as f64;
        let sum: f64 = row.iter().sum();
        let height = (room / sum).clamp(70.0, 320.0).round();
        rows.push((height, row.iter().map(|shape| (room * shape / sum).floor()).collect()));
    }
    rows
}

fn shape_of(message: &Message) -> f64 {
    let (width, height) = match &message.media {
        Some(Media::Photo(photo)) => (photo.full.width, photo.full.height),
        Some(Media::Document(document)) => (document.width, document.height),
        _ => (1, 1),
    };
    if width > 0 && height > 0 { width as f64 / height as f64 } else { 1.0 }
}

/// The pictures and videos of an album.
#[component(rerender)]
pub fn AlbumPart(messages: Vec<MessageRef>, width: f64, radius: f64) -> Element {
    let shapes: Vec<f64> = messages.iter().map(|message| shape_of(message)).collect();
    let rows = album_rows(&shapes, width);
    let last_row = rows.len().saturating_sub(1);
    let mut items = messages.into_iter();
    let mut out: Vec<Element> = Vec::new();
    for (index, (height, widths)) in rows.into_iter().enumerate() {
        let last = widths.len() - 1;
        let cells: Vec<Element> = widths
            .into_iter()
            .enumerate()
            .filter_map(|(column, width)| {
                let message = items.next()?;
                let corner = |here: bool| if here { radius } else { 2.0 };
                let corners = Corners::new(
                    corner(index == 0 && column == 0),
                    corner(index == 0 && column == last),
                    corner(index == last_row && column == last),
                    corner(index == last_row && column == 0),
                );
                let selecting = ui().selected.with(|selected| selected.is_some());
                let chosen = ui().selected.with(|selected| {
                    selected.as_ref().is_some_and(|(key, ids)| *key == message.key() && ids.contains(&message.id))
                });
                Some(rsx! {
                    Grid {
                        key: message.id.0,
                        VisualPart { message: message.clone(), width, height, corners }
                        if selecting {
                            Decorator {
                                horizontal_alignment: HorizontalAlignment::Right,
                                vertical_alignment: VerticalAlignment::Top,
                                margin: 8.0,
                                is_hit_test_visible: false,
                                CheckMark { on: chosen }
                            }
                        }
                    }
                })
            })
            .collect();
        out.push(
            stack_panel().orientation(Orientation::Horizontal).spacing(2.0).children(in_order(cells)).into_element(),
        );
    }
    stack_panel().spacing(2.0).children(in_order(out)).into_element()
}

/// What makes a sticker move.
#[derive(Clone)]
enum Motion {
    Drawn(Rc<Animation>),
    Film(FileAddress),
}

/// How long a sticker stays before it moves: those that are scrolled past do not.
const STICKER_WAIT: Duration = Duration::from_millis(120);

/// A sticker, or a picture without a frame. With `moving` it moves, if it can; otherwise, and until
/// it is loaded, its still picture is shown.
#[component(rerender)]
pub fn StickerPart(document: Document, #[prop(default = 176.0)] size: f64, #[prop(default = false)] moving: bool) -> Element {
    let client = client();
    let p = theme().palette();
    let ready = use_signal(|| None::<Motion>);
    let can_move = match document.kind {
        DocumentKind::Sticker { format: StickerFormat::Animated, .. } => true,
        DocumentKind::Sticker { format: StickerFormat::Video, .. } => can_play_clear(),
        _ => false,
    };
    let moves = moving && can_move && client.settings.with(|settings| settings.move_stickers);
    let motion = moves.then(|| {
        client.load_file(&document.file, None);
        client.file(&document.file).with(|state| state.blob().cloned())
    });
    let film = matches!(document.kind, DocumentKind::Sticker { format: StickerFormat::Video, .. }).then(|| document.clone());
    use_effect_with(motion.flatten(), move |file: &Option<Blob>| {
        ready.set(None);
        let Some(file) = file.clone() else { return };
        let film = film.clone();
        after(STICKER_WAIT, move || {
            if ready.is_alive() {
                ready.set(match &film {
                    Some(film) => FileAddress::of_document(film, video_kind(film)).map(Motion::Film),
                    None => ferrogram_controls::moving::animation(&file).map(Motion::Drawn),
                });
            }
        });
    });
    let still = matches!(document.kind, DocumentKind::Sticker { format: StickerFormat::Image, .. });
    let file = match (&document.thumb, still) {
        (Some(thumb), false) => thumb.file.clone(),
        _ => document.file.clone(),
    };
    client.load_file(&file, None);
    let state = client.file(&file).get();
    let source = state.blob().map(|blob| PictureKey::new(blob, (size * 2.0) as u32));
    let tiny = document.thumb.as_ref().and_then(|thumb| thumb.tiny.as_ref()).map(|tiny| PictureKey::new(tiny, 0));
    let (w, h) = match (document.width, document.height) {
        (w, h) if w > 0 && h > 0 => {
            let part = size / w.max(h) as f64;
            ((w as f64 * part).round(), (h as f64 * part).round())
        }
        _ => (size, size),
    };
    let emoji = match &document.kind {
        DocumentKind::Sticker { emoji, .. } => emoji.clone(),
        _ => String::new(),
    };
    let empty = source.is_none() && tiny.is_none();
    rsx! {
        Grid {
            width: w,
            height: h,
            horizontal_alignment: HorizontalAlignment::Center,
            vertical_alignment: VerticalAlignment::Center,
            if let Some(Motion::Drawn(animation)) = ready.get() {
                Moving { animation }
            } else if let Some(Motion::Film(address)) = ready.get() {
                VideoView { address, look: VideoLook::Loop, small: source.or(tiny.clone()) }
            } else if empty {
                { line(emoji, size * 0.3, with_alpha(p.text_primary, 0x80)).horizontal_alignment(HorizontalAlignment::Center) }
            } else {
                Picture { source, small: tiny.clone(), fit: Fit::Contain }
            }
        }
    }
}

/// The still picture of a sticker that stands in a line of text, once it is loaded.
pub fn small_sticker(id: i64) -> Option<PictureKey> {
    let client = client();
    let document = client.custom_emoji(id).get()?;
    let file = match (&document.thumb, &document.kind) {
        (_, DocumentKind::Sticker { format: StickerFormat::Image, .. }) | (None, _) => document.file.clone(),
        (Some(thumb), _) => thumb.file.clone(),
    };
    client.load_file(&file, None);
    client.file(&file).with(|state| state.blob().map(|blob| PictureKey::new(blob, 96)))
}

/// A message of nothing but pictures: they are large, and move.
#[component(rerender)]
pub fn LargePictures(ids: Vec<i64>, size: f64) -> Element {
    let parts: Vec<Element> = ids
        .into_iter()
        .enumerate()
        .map(|(at, id)| match client().custom_emoji(id).get() {
            Some(document) => rsx! { StickerPart { key: at, document, size, moving: true } },
            None => rsx! { Border { key: at, width: size, height: size } },
        })
        .collect();
    rsx! { StackPanel { orientation: Orientation::Horizontal, spacing: 4.0, { in_order(parts) } } }
}

/// What somebody reacted with: an emoji or a picture.
#[component(rerender)]
pub fn ReactionFace(kind: ReactionKind, size: f64, ink: u32) -> Element {
    let picture = match kind {
        ReactionKind::Custom(id) => small_sticker(id),
        _ => None,
    };
    let text = match &kind {
        // With the mark that makes an old character a picture.
        ReactionKind::Emoji(emoji) if emoji.chars().count() == 1 => format!("{emoji}\u{fe0f}"),
        ReactionKind::Emoji(emoji) => emoji.clone(),
        ReactionKind::Paid => "\u{2b50}".into(),
        ReactionKind::Custom(_) => "\u{2728}".into(),
    };
    rsx! {
        Decorator {
            is_hit_test_visible: false,
            vertical_alignment: VerticalAlignment::Center,
            if picture.is_some() {
                Decorator { width: size * 1.3, height: size * 1.3, Picture { source: picture, fit: Fit::Contain } }
            } else {
                { line(text, size, ink) }
            }
        }
    }
}

/// The mark beside a name: the picture its owner has chosen, or a star for Telegram Premium.
#[component(rerender)]
pub fn MarkOfName(mark: NameMark, size: f64, ink: u32) -> Element {
    let picture = match mark {
        NameMark::Picture(id) => small_sticker(id),
        NameMark::Premium => None,
    };
    rsx! {
        Decorator {
            is_hit_test_visible: false,
            vertical_alignment: VerticalAlignment::Center,
            if picture.is_some() {
                Decorator { width: size * 1.2, height: size * 1.2, Picture { source: picture, fit: Fit::Contain } }
            } else {
                Icon { path: icons::STAR, size, color: ink }
            }
        }
    }
}

/// A width at which nothing has to give way.
const WIDE_ENOUGH: f64 = 300.0;

/// A file with its name and size. A press opens it, downloads it or stops the download.
#[component(rerender)]
pub fn FilePart(message: MessageRef, document: Document, outgoing: bool, #[prop(default = WIDE_ENOUGH)] most: f64) -> Element {
    let theme = theme();
    let i = inks(theme, outgoing);
    let client = client();
    let origin = Some((message.peer, message.id));
    let limit = client.settings.with(|settings| settings.load_files_mb) as i64 * 1024 * 1024;
    let preview = document.preview_kind();
    if document.file.size > 0 && document.file.size <= limit {
        client.load_file(&document.file, origin);
    }
    let state = client.file(&document.file).get();
    let progress = sending(&message).or_else(|| state.progress());
    let thumb = document.thumb.as_ref().and_then(|thumb| {
        client.load_file(&thumb.file, origin);
        client.file(&thumb.file).with(|state| state.blob().map(|blob| PictureKey::new(blob, 120)))
    });
    let has_thumb = thumb.is_some();
    let extension = document.extension();
    let detail = match (&state, progress) {
        (FileState::Failed(error), _) => error.to_string(),
        (_, Some(part)) => format!("{} of {}", time::file_size((part * document.file.size as f64) as i64), time::file_size(document.file.size)),
        _ => match preview {
            PreviewKind::None => time::file_size(document.file.size),
            _ => format!("{} \u{00b7} Open", time::file_size(document.file.size)),
        },
    };
    let icon = match (&state, preview) {
        (FileState::Ready(_), PreviewKind::Code) => icons::CODE,
        (FileState::Ready(_), PreviewKind::Image) => icons::PICTURE,
        (FileState::Ready(_), _) => icons::FILE,
        (FileState::Failed(_), _) => icons::REFRESH,
        _ => icons::DOWN,
    };
    let (pressed, opened) = (message.clone(), document.clone());
    rsx! {
        Button {
            class: "veil",
            corner_radius: Radius::CONTROL,
            horizontal_alignment: HorizontalAlignment::Stretch,
            horizontal_content_alignment: HorizontalAlignment::Stretch,
            on_click: move |_| press_file(&pressed, &opened),
            Grid {
                column_definitions: "Auto,*",
                margin: (2.0, 4.0),
                min_width: most.min(210.0),
                if has_thumb {
                    Grid {
                        width: 52.0,
                        height: room(52.0, &[Font::BODY, Font::CAPTION]),
                        Picture { source: thumb, radius: Corners::uniform(Radius::CONTROL) }
                        if progress.is_some() || !matches!(state, FileState::Ready(_)) {
                            TransferMark { progress, icon, size: 34.0 }
                        }
                    }
                } else {
                    TransferMark { progress, icon, size: 44.0, surface: i.fill, ink: i.on_fill }
                }
                StackPanel {
                    Grid.column: 1,
                    margin: (12.0, 0.0, 6.0, 0.0),
                    spacing: 3.0,
                    vertical_alignment: VerticalAlignment::Center,
                    { strong(document.name.clone(), Font::BODY, i.text).max_width(290.0).horizontal_alignment(HorizontalAlignment::Left) }
                    {
                        line(match extension.is_empty() {
                            true => detail,
                            false => format!("{} \u{00b7} {detail}", extension.to_uppercase()),
                        }, Font::CAPTION, i.second)
                    }
                }
            }
        }
    }
}

fn press_file(message: &MessageRef, document: &Document) {
    let client = client();
    if untrack(|| ui().selected.with(Option::is_some)) {
        return ui().toggle_selected(message.key(), message.id);
    }
    let state = client.file(&document.file).get_untracked();
    match state {
        FileState::Loading { .. } => client.cancel_file(&document.file),
        // What can be shown here is shown while it comes in.
        _ if document.preview_kind() != PreviewKind::None => ui().open_document(document, Some(message)),
        FileState::Ready(blob) => host().save_file(&document.name, &document.mime, blob.0),
        _ => client.load_file(&document.file, Some((message.peer, message.id))),
    }
}

/// Downloads a file when needed and hands it to the system.
pub fn save_document(document: &Document, origin: Option<(PeerId, MessageId)>) {
    let client = client();
    let file = client.file(&document.file);
    client.load_file(&document.file, origin);
    save_when_ready(document.clone(), file, 0);
}

fn save_when_ready(document: Document, file: Signal<FileState>, turn: u32) {
    match file.get_untracked() {
        FileState::Ready(blob) => {
            let name = if document.name.is_empty() { "file".to_string() } else { document.name.clone() };
            host().save_file(&name, &document.mime, blob.0);
        }
        FileState::Failed(error) => client().complain(format!("The file could not be saved: {error}")),
        _ if turn < 6000 => {
            if turn == 4 {
                client().say("Downloading the file...");
            }
            ferrogram_client::host::after(std::time::Duration::from_millis(100), move || {
                save_when_ready(document, file, turn + 1)
            });
        }
        _ => {}
    }
}

/// A voice message or a piece of music.
#[component(rerender)]
pub fn SoundPart(message: MessageRef, document: Document, outgoing: bool, #[prop(default = WIDE_ENOUGH)] most: f64) -> Element {
    let theme = theme();
    let i = inks(theme, outgoing);
    let client = client();
    let mine = message.clone();
    let playing = use_memo(move || {
        ui().playing.with(|playing| playing.as_ref().filter(|playing| playing.message.is_same(&mine)).map(|playing| playing.state))
    });
    let playing = playing.get();
    let state = client.file(&document.file).get();
    let waits = playing.is_some() && state.blob().is_none();
    let progress = sending(&message).or(if waits { Some(state.progress().unwrap_or(0.0)) } else { None });
    let duration = playing.map(|state| state.duration).filter(|length| *length > 0.0).unwrap_or(document.duration);
    let position = playing.map_or(0.0, |state| state.position);
    let part = if duration > 0.0 { position / duration } else { 0.0 };
    let active = playing.is_some_and(|state| state.playing);
    let icon = if active { icons::PAUSE } else { icons::PLAY };
    let pressed = message.clone();
    let seeker = message.clone();
    let seek = Seek(Rc::new(move |part: f64| {
        let is_mine = ui().playing.with_untracked(|playing| playing.as_ref().is_some_and(|playing| playing.message.is_same(&seeker)));
        if is_mine {
            host().audio_seek(part * duration);
        } else {
            ui().play(&seeker);
        }
    }));
    let clock = match playing {
        Some(_) => format!("{} / {}", time::duration(position), time::duration(duration)),
        None => time::duration(duration),
    };
    let body = match &document.kind {
        DocumentKind::Audio { title, performer } => {
            let title = if title.is_empty() { document.name.clone() } else { title.clone() };
            let second = if performer.is_empty() { clock } else { format!("{performer} \u{00b7} {clock}") };
            rsx! {
                StackPanel {
                    spacing: 3.0,
                    { strong(title, Font::BODY, i.text).max_width(230.0).horizontal_alignment(HorizontalAlignment::Left) }
                    { line(second, Font::CAPTION, i.second) }
                    if playing.is_some() {
                        ProgressLine { part, ink: i.accent, rest: with_alpha(i.accent, 0x40), seek: seek.clone() }
                    }
                }
            }
        }
        DocumentKind::Voice { waveform } => rsx! {
            StackPanel {
                spacing: 4.0,
                Decorator {
                    // Beside the button and its margins.
                    width: (most - 60.0).min(196.0),
                    Waveform { bars: waveform.clone(), part, played: i.accent, rest: with_alpha(i.accent, 0x59), seek: Some(seek.clone()) }
                }
                StackPanel {
                    orientation: Orientation::Horizontal,
                    spacing: 6.0,
                    { line(clock, Font::SMALL, i.second) }
                    if message.unheard {
                        Border { width: 6.0, height: 6.0, corner_radius: 3.0, background: color(i.accent), vertical_alignment: VerticalAlignment::Center, ToolTip.tip: "Not played yet" }
                    }
                }
            }
        },
        _ => border().into_element(),
    };
    let can_write_out = matches!(document.kind, DocumentKind::Voice { .. }) && client.can_write_out(&message);
    let player = rsx! {
        Grid {
            column_definitions: "Auto,*,Auto",
            margin: (2.0, 4.0),
            min_width: most.min(220.0),
            Button {
                class: "veil",
                width: 44.0,
                height: 44.0,
                min_width: 0.0,
                corner_radius: 22.0,
                ToolTip.tip: if active { "Pause" } else { "Play" },
                AutomationProperties.name: if active { "Pause" } else { "Play" },
                on_click: move |_| ui().play(&pressed),
                TransferMark { progress, icon, size: 44.0, surface: i.fill, ink: i.on_fill }
            }
            Decorator { Grid.column: 1, margin: (12.0, 0.0, 4.0, 0.0), vertical_alignment: VerticalAlignment::Center, { body } }
            if can_write_out {
                Decorator { Grid.column: 2, margin: (4.0, 0.0, 0.0, 0.0), vertical_alignment: VerticalAlignment::Top, WriteOut { message: message.clone(), ink: i.accent, surface: i.part } }
            }
        }
    };
    if !can_write_out {
        return player;
    }
    rsx! {
        StackPanel {
            { player }
            SpokenText { message: message.clone(), ink: i.text, quiet: i.second }
        }
    }
}

/// The button that shows a voice message as text, and hides the text again.
#[component(rerender)]
fn WriteOut(message: MessageRef, ink: u32, surface: u32) -> Element {
    let (peer, id) = (message.peer, message.id);
    let now = client().read(Part::TRANSLATIONS, |store| store.spoken.get(&(peer, id)).map(|spoken| (spoken.shown, spoken.pending)));
    let (shown, pending) = now.unwrap_or_default();
    let tip = if shown { "Hide the text" } else { "Show as text" };
    rsx! {
        Button {
            class: "veil",
            width: 30.0,
            height: 26.0,
            min_width: 0.0,
            corner_radius: Radius::CONTROL,
            background: color(surface),
            ToolTip.tip: tip,
            AutomationProperties.name: tip,
            on_click: move |_| client().write_out(peer, id, !shown),
            if shown && pending {
                Spinner { size: 14.0, tint: ink }
            } else {
                Icon { path: if shown { icons::UP } else { icons::WORDS }, size: 16.0, color: ink }
            }
        }
    }
}

/// What is said in a message, below it.
#[component(rerender)]
pub fn SpokenText(message: MessageRef, ink: u32, quiet: u32) -> Element {
    let (peer, id) = (message.peer, message.id);
    let spoken = client().read(Part::TRANSLATIONS, |store| store.spoken.get(&(peer, id)).cloned()).filter(|spoken| spoken.shown);
    let Some(spoken) = spoken else { return border().is_visible(false).into_element() };
    let (text, ink) = match (spoken.text.is_empty(), spoken.pending) {
        (true, true) => ("Listening...".to_string(), quiet),
        (true, false) => ("Nobody speaks in this message.".to_string(), quiet),
        (false, true) => (format!("{} ...", spoken.text), ink),
        (false, false) => (spoken.text, ink),
    };
    rsx! {
        Decorator {
            margin: (2.0, 4.0, 2.0, 2.0),
            with(|text| motion::arrives(text, Way::Drop)),
            { words(text, Font::BODY, ink) }
        }
    }
}

/// A thin line that shows how far something is and takes presses.
#[component(rerender)]
pub fn ProgressLine(part: f64, ink: u32, rest: u32, seek: Seek) -> Element {
    let bars: Rc<[u8]> = Rc::from([2_u8; 1]);
    rsx! { Decorator { height: 10.0, Waveform { bars, part, played: ink, rest, seek: Some(seek.clone()) } } }
}

/// A poll or a quiz.
#[component(rerender)]
pub fn PollPart(message: MessageRef, poll: Poll, outgoing: bool, most: f64) -> Element {
    let theme = theme();
    let i = inks(theme, outgoing);
    let p = theme.palette();
    let chosen = use_signal(Vec::<Vec<u8>>::new);
    let voted = poll.voted();
    let done = voted || poll.closed;
    let kind = match (poll.closed, poll.quiz, poll.public_voters) {
        (true, _, _) => "Final results",
        (_, true, _) => "Quiz",
        (_, _, true) => "Poll",
        _ => "Anonymous poll",
    };
    let (peer, id) = (message.peer, message.id);
    let marked = chosen.get();
    let footer = match poll.total_voters {
        0 => "No votes yet".to_string(),
        1 => "1 vote".to_string(),
        count => format!("{} votes", time::grouped(count)),
    };
    let options: Vec<Element> = poll
        .options
        .iter()
        .map(|option| {
            let percent = poll.percent(option);
            let data = option.data.clone();
            let on = option.chosen || marked.contains(&option.data);
            let right = !poll.quiz || option.correct;
            let tint = if poll.quiz && done && option.chosen && !right { p.danger } else { i.accent };
            let multiple = poll.multiple;
            let bar = with_alpha(tint, 0x2E);
            rsx! {
                Button {
                    key: data.iter().fold(7_i64, |sum, byte| sum.wrapping_mul(31).wrapping_add(*byte as i64)),
                    class: "veil",
                    corner_radius: Radius::CONTROL,
                    is_enabled: true,
                    horizontal_alignment: HorizontalAlignment::Stretch,
                    horizontal_content_alignment: HorizontalAlignment::Stretch,
                    on_click: {
                        let data = data.clone();
                        move |_| {
                            if done {
                                return;
                            }
                            if multiple {
                                chosen.update(|chosen| match chosen.iter().position(|known| *known == data) {
                                    Some(at) => { chosen.remove(at); }
                                    None => chosen.push(data.clone()),
                                });
                            } else {
                                client().vote(peer, id, vec![data.clone()]);
                            }
                        }
                    },
                    Grid {
                        min_height: 36.0,
                        column_definitions: "Auto,*,Auto",
                        if done {
                            Border {
                                Grid.column_span: 3,
                                corner_radius: Radius::CONTROL,
                                background: color(i.part),
                                ShareBar { part: percent as f64 / 100.0, ink: bar }
                            }
                        }
                        Decorator {
                            margin: (8.0, 0.0, 9.0, 0.0),
                            if done {
                                if option.chosen || (poll.quiz && option.correct) {
                                    Icon { path: if right { icons::CHECK } else { icons::CLOSE }, size: 15.0, color: tint }
                                }
                            } else {
                                CheckMark { on, size: 18.0 }
                            }
                        }
                        { words(option.text.clone(), Font::BODY, i.text).grid_column(1).vertical_alignment(VerticalAlignment::Center).margin((0.0, 6.0)) }
                        if done {
                            { strong(format!("{percent}%"), Font::CAPTION, i.text).grid_column(2).margin((10.0, 0.0)) }
                        }
                    }
                }
            }
        })
        .collect();
    let can_retract = voted && !poll.closed && !poll.quiz;
    let show_vote = poll.multiple && !done;
    let show_voters = poll.public_voters && done && poll.total_voters > 0 && message.id.server_id().is_some();
    let solution = if done && !poll.solution.is_empty() { poll.solution.clone() } else { String::new() };
    rsx! {
        StackPanel {
            min_width: most.min(260.0),
            spacing: 4.0,
            margin: (2.0, 2.0, 2.0, 4.0),
            { words(poll.question.clone(), Font::TITLE, i.text).font_weight(FontWeight::SemiBold) }
            { line(kind, Font::CAPTION, i.second).margin((0.0, 0.0, 0.0, 4.0)) }
            { in_order(options) }
            if !solution.is_empty() {
                { words(solution, Font::CAPTION, i.second).margin((0.0, 4.0, 0.0, 0.0)) }
            }
            StackPanel {
                orientation: Orientation::Horizontal,
                spacing: 10.0,
                margin: (0.0, 4.0, 0.0, 0.0),
                { line(footer, Font::CAPTION, i.second) }
                if show_vote {
                    WordButton {
                        text: "Vote",
                        look: "link",
                        enabled: !marked.is_empty(),
                        press: act(move || client().vote(peer, id, chosen.get_untracked())),
                    }
                }
                if show_voters {
                    WordButton { text: "View votes", look: "link", press: act(move || ui().show(Dialog::Voters { peer, id })) }
                }
                if can_retract {
                    WordButton { text: "Retract vote", look: "link", press: act(move || client().vote(peer, id, Vec::new())) }
                }
            }
        }
    }
}

/// A list of tasks to tick off.
#[component(rerender)]
pub fn ChecklistPart(message: MessageRef, list: Checklist, outgoing: bool, most: f64) -> Element {
    let theme = theme();
    let i = inks(theme, outgoing);
    let (peer, id) = (message.peer, message.id);
    let (may_mark, may_add) = (client().can_change_tasks(&message, false), client().can_change_tasks(&message, true));
    let may_add = may_add && list.tasks.len() < ferrogram_client::MOST_TASKS;
    let (finished, count) = (list.finished(), list.tasks.len());
    let shared = list.others_finish && !(peer.is_user() && peer.bare() == client().me());
    let rows: Vec<Element> = list
        .tasks
        .iter()
        .map(|task| {
            let (task_id, done) = (task.id, task.done_by.is_some());
            let who = task.done_by.filter(|_| shared).map(|who| client().read(Part::CHATS, |store| store.peer_name(who)));
            let text = words(task.text.clone(), Font::BODY, if done { i.second } else { i.text });
            let text = if done { text.text_decorations(TextDecorations::strikethrough()) } else { text };
            rsx! {
                Button {
                    key: task_id,
                    class: "veil",
                    corner_radius: Radius::CONTROL,
                    is_hit_test_visible: may_mark,
                    focusable: may_mark,
                    horizontal_alignment: HorizontalAlignment::Stretch,
                    horizontal_content_alignment: HorizontalAlignment::Stretch,
                    on_click: move |_| client().mark_task(peer, id, task_id, !done),
                    Grid {
                        min_height: 34.0,
                        column_definitions: "Auto,*",
                        Decorator { margin: (0.0, 0.0, 10.0, 0.0), CheckMark { on: done, size: 19.0 } }
                        StackPanel {
                            Grid.column: 1,
                            vertical_alignment: VerticalAlignment::Center,
                            margin: (0.0, 5.0),
                            { text }
                            if let Some(who) = who {
                                { line(who, Font::CAPTION, i.second) }
                            }
                        }
                    }
                }
            }
        })
        .collect();
    rsx! {
        StackPanel {
            min_width: most.min(250.0),
            spacing: 2.0,
            margin: (2.0, 2.0, 2.0, 4.0),
            { words(list.title.clone(), Font::TITLE, i.text).font_weight(FontWeight::SemiBold) }
            { line(if list.others_finish { "Group checklist" } else { "Checklist" }, Font::CAPTION, i.second).margin((0.0, 0.0, 0.0, 4.0)) }
            { in_order(rows) }
            Border {
                height: 4.0,
                corner_radius: 2.0,
                margin: (0.0, 6.0, 0.0, 0.0),
                background: color(i.part),
                ShareBar { part: finished as f64 / count.max(1) as f64, ink: i.accent }
            }
            StackPanel {
                orientation: Orientation::Horizontal,
                spacing: 10.0,
                margin: (0.0, 4.0, 0.0, 0.0),
                { line(format!("{finished} of {count} done"), Font::CAPTION, i.second) }
                if may_add {
                    WordButton { text: "Add a task", look: "link", press: act(move || ui().show(Dialog::Tasks { peer, id })) }
                }
            }
        }
    }
}

/// The share of the votes as a bar.
#[component(rerender)]
fn ShareBar(part: f64, ink: u32) -> Element {
    let first = part.clamp(0.0, 1.0);
    let columns = format!("{}*,{}*", (first * 1000.0).round().max(0.0), ((1.0 - first) * 1000.0).round().max(0.0));
    rsx! {
        Grid {
            column_definitions: columns,
            Border { corner_radius: Radius::CONTROL, background: color(ink) }
        }
    }
}

/// The preview of a link.
#[component(rerender)]
pub fn WebPagePart(message: MessageRef, page: WebPage, outgoing: bool, most: f64) -> Element {
    let theme = theme();
    let i = inks(theme, outgoing);
    let client = client();
    let origin = Some((message.peer, message.id));
    let picture = page.photo.as_ref().and_then(|photo| {
        client.load_file(&photo.preview.file, origin);
        let state = client.file(&photo.preview.file).get();
        let tiny = photo.preview.tiny.as_ref().map(|tiny| PictureKey::new(tiny, 0));
        let source = state.blob().map(|blob| PictureKey::new(blob, 800));
        (source.is_some() || tiny.is_some()).then_some((source, tiny, photo.preview.width, photo.preview.height))
    });
    let small = page.small;
    let (beside, below) = match picture {
        Some(picture) if small => (Some(picture), None),
        picture => (None, picture),
    };
    let inner = (most - 24.0).clamp(160.0, 400.0);
    let (url, title, article) = (page.url.clone(), page.title.clone(), page.article);
    let has_beside = beside.is_some();
    let open = act(move || if article { ui().open_article(&url, &title) } else { ui().follow(&url) });
    let again = open.clone();
    let card = rsx! {
        Button {
            class: "veil",
            corner_radius: Radius::MICRO + 2.0,
            margin: (0.0, 6.0, 0.0, 2.0),
            horizontal_alignment: HorizontalAlignment::Stretch,
            horizontal_content_alignment: HorizontalAlignment::Stretch,
            ToolTip.tip: page.display_url.clone(),
            on_click: move |_| open(),
            Border {
                background: color(i.part),
                border_brush: color(i.accent),
                border_thickness: (3.0, 0.0, 0.0, 0.0),
                corner_radius: Radius::MICRO + 2.0,
                padding: (9.0, 6.0, 9.0, 7.0),
                Grid {
                    column_definitions: "*,Auto",
                    row_definitions: "Auto,Auto",
                    StackPanel {
                        spacing: 2.0,
                        if !page.site_name.is_empty() {
                            { strong(page.site_name.clone(), Font::CAPTION + 0.5, i.accent) }
                        }
                        if !page.title.is_empty() {
                            { words(page.title.clone(), Font::BODY, i.text).font_weight(FontWeight::SemiBold).max_lines(2) }
                        }
                        if !page.description.is_empty() {
                            {
                                words(page.description.clone(), Font::BODY - 0.5, i.text)
                                    .max_lines(if has_beside { 3 } else { 5 })
                                    .text_trimming(<dyn TextTrimming>::word_ellipsis())
                            }
                        }
                    }
                    if let Some((source, tiny, _, _)) = beside {
                        Border {
                            Grid.column: 1,
                            width: 62.0,
                            height: room(62.0, &[Font::CAPTION, Font::CAPTION, Font::CAPTION]),
                            margin: (10.0, 2.0, 0.0, 0.0),
                            vertical_alignment: VerticalAlignment::Top,
                            Picture { source, small: tiny, radius: Corners::uniform(Radius::MICRO + 2.0) }
                        }
                    }
                    if let Some((source, tiny, width, height)) = below {
                        Border {
                            Grid.row: 1,
                            Grid.column_span: 2,
                            margin: (0.0, 7.0, 0.0, 0.0),
                            width: picture_size(width, height, inner).0,
                            height: picture_size(width, height, inner).1,
                            horizontal_alignment: HorizontalAlignment::Left,
                            Picture { source, small: tiny, radius: Corners::uniform(Radius::MICRO + 2.0) }
                        }
                    }
                }
            }
        }
    };
    if !article {
        return card;
    }
    rsx! {
        StackPanel {
            spacing: 4.0,
            { card }
            PartButton { text: "Instant View", icon: icons::QUICK, outgoing, press: again }
        }
    }
}

/// A game of a bot, with its picture.
#[component(rerender)]
fn GamePart(message: MessageRef, title: String, text: String, photo: Option<Photo>, outgoing: bool, most: f64) -> Element {
    let i = inks(theme(), outgoing);
    let client = client();
    let picture = photo.as_ref().map(|photo| {
        client.load_file(&photo.preview.file, Some((message.peer, message.id)));
        let state = client.file(&photo.preview.file).get();
        let tiny = photo.preview.tiny.as_ref().map(|tiny| PictureKey::new(tiny, 0));
        let (width, height) = picture_size(photo.preview.width, photo.preview.height, (most - 12.0).clamp(160.0, 340.0));
        (state.blob().map(|blob| PictureKey::new(blob, 800)), tiny, width, height)
    });
    // The bot puts the button to play below its message, and somebody who shares it may have none.
    let alone = message.keyboard.is_none();
    rsx! {
        StackPanel {
            spacing: 3.0,
            margin: (2.0, 4.0),
            if let Some((source, tiny, width, height)) = picture {
                Border {
                    width: width,
                    height: height,
                    margin: (0.0, 0.0, 0.0, 5.0),
                    background: color(i.part),
                    corner_radius: Radius::CONTROL,
                    Picture { source, small: tiny, radius: Corners::uniform(Radius::CONTROL) }
                }
            }
            { words(title, Font::BODY, i.text).font_weight(FontWeight::SemiBold) }
            { words(text.clone(), Font::BODY - 0.5, i.text).is_visible(!text.is_empty()) }
            if alone {
                Border {
                    margin: (0.0, 5.0, 0.0, 0.0),
                    PartButton { text: "Play", icon: icons::PLAY, outgoing, press: act(move || crate::mini_app::play(&message)) }
                }
            }
        }
    }
}

/// A card with an icon, two lines and perhaps an action: places, contacts, invoices.
#[component(rerender)]
pub fn InfoPart(
    icon: &'static str,
    title: String,
    text: String,
    outgoing: bool,
    most: f64,
    #[prop(default = None)] peer: Option<PeerId>,
    #[prop(default = None)] action: Option<(String, Act)>,
) -> Element {
    let i = inks(theme(), outgoing);
    let (action_text, press) = match action {
        Some((text, press)) => (text, Some(press)),
        None => (String::new(), None),
    };
    rsx! {
        StackPanel {
            spacing: 8.0,
            margin: (2.0, 4.0),
            min_width: most.min(230.0),
            Grid {
                column_definitions: "Auto,*",
                if let Some(peer) = peer {
                    PeerFace { peer, size: 46.0 }
                } else {
                    Border {
                        width: 46.0,
                        height: 46.0,
                        corner_radius: 23.0,
                        background: color(i.fill),
                        Icon { path: icon, size: 23.0, color: i.on_fill }
                    }
                }
                StackPanel {
                    Grid.column: 1,
                    spacing: 2.0,
                    margin: (12.0, 0.0, 4.0, 0.0),
                    vertical_alignment: VerticalAlignment::Center,
                    { words(title, Font::BODY, i.text).font_weight(FontWeight::SemiBold) }
                    if !text.is_empty() {
                        { words(text, Font::CAPTION, i.second) }
                    }
                }
            }
            if let Some(press) = press {
                PartButton { text: action_text, outgoing, press }
            }
        }
    }
}

/// A button inside a message, as wide as the message.
#[component(rerender)]
pub fn PartButton(text: String, outgoing: bool, press: Act, #[prop(default = "")] icon: &'static str) -> Element {
    let i = inks(theme(), outgoing);
    rsx! {
        Button {
            class: "veil",
            corner_radius: Radius::CONTROL,
            horizontal_alignment: HorizontalAlignment::Stretch,
            horizontal_content_alignment: HorizontalAlignment::Stretch,
            on_click: move |_| press(),
            Border {
                background: color(i.part),
                corner_radius: Radius::CONTROL,
                padding: (14.0, 8.0),
                StackPanel {
                    orientation: Orientation::Horizontal,
                    horizontal_alignment: HorizontalAlignment::Center,
                    spacing: 6.0,
                    if !icon.is_empty() {
                        Icon { path: icon, size: 16.0, color: i.accent }
                    }
                    { strong(text, Font::BODY, i.accent) }
                }
            }
        }
    }
}

/// The address of a place on a map.
pub fn map_of(latitude: f64, longitude: f64) -> String {
    format!("https://www.openstreetmap.org/?mlat={latitude}&mlon={longitude}#map=16/{latitude}/{longitude}")
}

/// The part of a message that is not text, and whether it is drawn without a bubble.
pub fn is_bare(message: &Message) -> bool {
    match &message.media {
        Some(Media::Document(document)) => {
            matches!(document.kind, DocumentKind::Sticker { .. } | DocumentKind::Video { round: true })
        }
        Some(Media::Dice { .. }) => true,
        _ => false,
    }
}

/// Whether the media fills the bubble to its edges.
pub fn is_wide(message: &Message) -> bool {
    match &message.media {
        Some(Media::Photo(_)) => true,
        Some(Media::Document(document)) => matches!(document.kind, DocumentKind::Gif | DocumentKind::Video { round: false }),
        _ => false,
    }
}

#[component(rerender)]
pub fn MediaPart(message: MessageRef, most: f64, corners: Corners) -> Element {
    let outgoing = message.outgoing;
    match message.media.clone() {
        Some(Media::Photo(photo)) => {
            let (width, height) = picture_size(photo.full.width, photo.full.height, most);
            rsx! { VisualPart { message: message.clone(), width, height, corners } }
        }
        Some(Media::Document(document)) => match &document.kind {
            DocumentKind::Video { round: true } => {
                let size = most.min(220.0);
                let p = theme().palette();
                let (peer, id) = (message.peer, message.id);
                let side = if outgoing { HorizontalAlignment::Right } else { HorizontalAlignment::Left };
                let written = client().read(Part::TRANSLATIONS, |store| store.spoken.get(&(peer, id)).is_some_and(|spoken| spoken.shown));
                rsx! {
                    StackPanel {
                        spacing: 6.0,
                        Decorator { horizontal_alignment: side, VisualPart { message: message.clone(), width: size, height: size, corners: Corners::uniform(size / 2.0) } }
                        Border {
                            is_visible: written,
                            horizontal_alignment: side,
                            max_width: most.min(320.0),
                            padding: (9.0, 3.0, 9.0, 5.0),
                            corner_radius: 14.0,
                            background: color(if outgoing { p.bubble_out_bg } else { p.bubble_in_bg }),
                            SpokenText { message: message.clone(), ink: p.text_primary, quiet: p.text_secondary }
                        }
                    }
                }
            }
            DocumentKind::Video { .. } | DocumentKind::Gif => {
                let (width, height) = match (document.width, document.height) {
                    (w, h) if w > 0 && h > 0 => (w, h),
                    _ => (320, 200),
                };
                let (width, height) = picture_size(width, height, most);
                rsx! { VisualPart { message: message.clone(), width, height, corners } }
            }
            DocumentKind::Sticker { set_id, set_hash, .. } => {
                let (id, access_hash) = (*set_id, *set_hash);
                rsx! {
                    Border {
                        background: color(0x01000000),
                        on_tapped: move |e| {
                            e.set_handled(true);
                            if id != 0 {
                                ui().show(Dialog::Stickers { id, access_hash });
                            }
                        },
                        StickerPart { document: document.clone(), moving: true }
                    }
                }
            }
            _ if is_sound(&message) => rsx! { SoundPart { message: message.clone(), document: document.clone(), outgoing, most } },
            _ => rsx! { FilePart { message: message.clone(), document: document.clone(), outgoing, most } },
        },
        Some(Media::WebPage(page)) => rsx! { WebPagePart { message: message.clone(), page, outgoing, most } },
        Some(Media::Poll(poll)) => rsx! { PollPart { message: message.clone(), poll, outgoing, most } },
        Some(Media::Checklist(list)) => rsx! { ChecklistPart { message: message.clone(), list, outgoing, most } },
        Some(Media::Contact { first_name, last_name, phone, user }) => {
            let name = format!("{first_name} {last_name}").trim().to_string();
            let action = user.map(|peer| ("Send message".to_string(), act(move || ui().open_peer(peer))));
            rsx! { InfoPart { icon: icons::PERSON, title: name, text: phone, outgoing, most, peer: user, action } }
        }
        Some(Media::Location { latitude, longitude, title, address, live_until }) => {
            let live = live_until > time::now();
            let title = match (title.is_empty(), live) {
                (false, _) => title,
                (true, true) => "Live location".to_string(),
                (true, false) => "Location".to_string(),
            };
            let place = format!("{latitude:.5}, {longitude:.5}");
            let text = if address.is_empty() { place } else { format!("{address}\n{place}") };
            let url = map_of(latitude, longitude);
            let action = Some(("Open map".to_string(), act(move || host().open_url(&url))));
            rsx! { InfoPart { icon: icons::PLACE, title, text, outgoing, most, action } }
        }
        Some(Media::Dice { emoji, value }) => {
            let p = theme().palette();
            let result = if value > 0 { format!("{emoji} {value}") } else { emoji.clone() };
            rsx! {
                StackPanel {
                    spacing: 4.0,
                    { line(emoji, 84.0, p.text_primary) }
                    Border {
                        horizontal_alignment: HorizontalAlignment::Center,
                        background: color(p.service_bg),
                        corner_radius: 11.0,
                        padding: (10.0, 3.0),
                        { strong(result, Font::CAPTION, p.service_text) }
                    }
                }
            }
        }
        Some(Media::Invoice { title, description, amount }) => {
            let text = format!("{description}\n{amount}").trim().to_string();
            rsx! { InfoPart { icon: icons::GIFT, title, text, outgoing, most } }
        }
        Some(Media::Game { title, description, photo }) => {
            rsx! { GamePart { message: message.clone(), title, text: description, photo, outgoing, most } }
        }
        Some(Media::Story { peer, id }) => {
            let name = client().chat_title(peer);
            let action = Some(("View story".to_string(), act(move || ui().open_shared_story(peer, id))));
            rsx! { InfoPart { icon: icons::EYE, title: "Story", text: name, outgoing, most, action } }
        }
        Some(Media::Passing { lasts, .. }) => rsx! { PassingPart { message: message.clone(), lasts, most } },
        Some(Media::Gone(what)) => rsx! { InfoPart { icon: icons::CLOCK, title: what, text: String::new(), outgoing, most } },
        Some(Media::Unsupported(what)) => {
            rsx! { InfoPart { icon: icons::INFO, title: what, text: "This message is not supported yet.", outgoing, most } }
        }
        None => border().into_element(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_keeps_its_shape_and_fits() {
        let (w, h) = picture_size(1280, 720, 400.0);
        assert_eq!(w, 400.0);
        assert!((h - 225.0).abs() < 1.0);
        let (w, h) = picture_size(500, 3000, 400.0);
        assert!(w >= 140.0 && h <= 430.0);
    }

    #[test]
    fn an_album_fills_the_width_in_each_row() {
        for count in 1..=10 {
            let shapes = vec![1.33; count];
            let rows = album_rows(&shapes, 400.0);
            assert_eq!(rows.iter().map(|(_, row)| row.len()).sum::<usize>(), count);
            for (height, row) in rows {
                let width: f64 = row.iter().sum::<f64>() + 2.0 * (row.len() - 1) as f64;
                assert!(width <= 400.0 && width > 390.0, "{count}: {width}");
                assert!(height >= 70.0);
            }
        }
    }
}
