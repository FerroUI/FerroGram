//! What can be seen for a short time only: its cover in the chat, and the clock in the viewer.
//!
//! The cover shows no more than the small blurred picture that comes with the message. The file is
//! loaded when somebody opens it, and never kept.

use crate::common::*;
use crate::media::{inks, picture_size, TransferMark};
use crate::ui::home_of;
use ferrogram_controls::reading::room;
use ferrogram_core::{Lasts, SendState};
use ferroui_base::CornerRadius as Corners;
use std::time::Duration;

/// The round sign of it: how often, or for how long.
#[component(rerender)]
fn LastsMark(lasts: Lasts, size: f64, surface: u32, ink: u32) -> Element {
    rsx! {
        Border {
            width: size,
            height: size,
            corner_radius: size / 2.0,
            background: color(surface),
            border_brush: color(ink),
            border_thickness: (size / 22.0).max(1.0),
            { strong(lasts.mark(), size * 0.38, ink).horizontal_alignment(HorizontalAlignment::Center) }
        }
    }
}

/// Opens what is behind a cover, in the viewer.
fn open(message: &MessageRef) {
    if untrack(|| ui().selected.with(Option::is_some)) {
        return ui().toggle_selected(message.key(), message.id);
    }
    ui().view(message);
}

/// The cover of a photo, a video or a voice message that passes.
#[component(rerender)]
pub fn PassingPart(message: MessageRef, lasts: Lasts, most: f64) -> Element {
    let theme = theme();
    let i = inks(theme, message.outgoing);
    let Some((inside, _)) = message.looked_into() else { return border().into_element() };
    let waits = message.outgoing;
    let what = inside.media_label();
    let hint = match (waits, lasts) {
        (true, _) => "Not opened yet".to_string(),
        (false, Lasts::Once) => "Can be opened once".to_string(),
        (false, lasts) => format!("Gone {} after you open it", lasts.label()),
    };
    if inside.is_voice() && !matches!(inside.document().map(|document| &document.kind), Some(DocumentKind::Video { .. })) {
        let inside = MessageRef::new(inside);
        let document = inside.document().cloned();
        return rsx! {
            StackPanel {
                spacing: 2.0,
                if let (Some(document), false) = (document, waits) {
                    crate::media::SoundPart { message: inside.clone(), document, outgoing: false, most }
                } else {
                    { strong(what, Font::BODY, i.text).horizontal_alignment(HorizontalAlignment::Left) }
                }
                StackPanel {
                    orientation: Orientation::Horizontal,
                    spacing: 7.0,
                    margin: (2.0, 0.0, 0.0, 3.0),
                    LastsMark { lasts, size: 18.0, surface: 0, ink: i.accent }
                    { line(if waits { hint } else { "Can be played once".to_string() }, Font::CAPTION, i.second) }
                }
            }
        };
    }
    let (size, tiny) = match &inside.media {
        Some(Media::Photo(photo)) => ((photo.full.width, photo.full.height), photo.preview.tiny.clone()),
        Some(Media::Document(document)) => ((document.width, document.height), document.thumb.as_ref().and_then(|thumb| thumb.tiny.clone())),
        _ => ((0, 0), None),
    };
    let round = inside.is_voice();
    let (width, height) = match (round, size) {
        (true, _) => (most.min(200.0), most.min(200.0)),
        (false, (0, _) | (_, 0)) => (most.min(240.0), 180.0),
        (false, (width, height)) => picture_size(width, height, most.min(260.0)),
    };
    let height = if round { height } else { height.max(room(150.0, &[Font::BODY, Font::CAPTION])) };
    let radius = if round { width / 2.0 } else { Radius::SURFACE };
    let sending = message.state == SendState::Sending;
    let (pressed, home) = (message.clone(), home_of(&message));
    rsx! {
        Button {
            class: "veil",
            corner_radius: radius,
            on_click: move |_| open(&pressed),
            Border {
                with(move |cover| motion::lives(cover, home.clone())),
                width,
                height,
                corner_radius: radius,
                clip_to_bounds: true,
                background: color(i.part),
                Grid {
                    if let Some(tiny) = tiny {
                        Picture { source: Some(PictureKey::new(&tiny, 0)), fit: Fit::Cover, radius: Corners::uniform(radius) }
                    }
                    Border { corner_radius: radius, background: color(0x8C10161D) }
                    StackPanel {
                        spacing: 7.0,
                        margin: 10.0,
                        horizontal_alignment: HorizontalAlignment::Center,
                        vertical_alignment: VerticalAlignment::Center,
                        if sending {
                            TransferMark { progress: Some(0.0), icon: icons::UP, size: 46.0 }
                        } else {
                            Decorator { horizontal_alignment: HorizontalAlignment::Center, LastsMark { lasts, size: 46.0, surface: 0x66000000, ink: 0xFFFFFFFF } }
                        }
                        { strong(what, Font::BODY, 0xFFFFFFFF).horizontal_alignment(HorizontalAlignment::Center) }
                        { words(hint, Font::CAPTION, 0xFFE3E8ED).text_alignment(TextAlignment::Center) }
                    }
                }
            }
        }
    }
}

/// Looks at the time once a second, as long as the clock is there.
fn count(left: Signal<Option<i64>>, at: (PeerId, MessageId)) {
    if left.is_alive() {
        // At its end it stays at nothing while the viewer closes.
        let now = client().time_left(at.0, at.1).or(left.get_untracked().map(|_| 0));
        left.set_if_changed(now);
        ferrogram_client::host::after(Duration::from_millis(500), move || count(left, at));
    }
}

/// In the viewer: starts the time when the picture is there, shows how much is left, and closes the
/// viewer at its end.
#[component(rerender)]
pub fn PassingClock(message: MessageRef, lasts: Lasts) -> Element {
    let at = (message.peer, message.id);
    let client = client();
    let file = match &message.media {
        Some(Media::Photo(photo)) => Some(photo.full.file.clone()),
        Some(Media::Document(document)) => Some(document.file.clone()),
        _ => None,
    };
    let here = file.as_ref().is_some_and(|file| client.file(file).with(|state| state.blob().is_some()));
    use_effect_with(here, move |here| {
        if *here {
            crate::common::client().opened(at.0, at.1);
        }
    });
    let there = use_memo(move || {
        crate::common::client().read(Part::MESSAGES, |store| {
            store.message(at.0, at.1).is_some_and(|message| matches!(message.media, Some(Media::Passing { .. })))
        })
    });
    use_effect_with(there.get(), move |there| {
        let mine = ui().viewing.with_untracked(|viewing| viewing.as_ref().is_some_and(|viewing| viewing.passes() == Some(at)));
        if !there && mine {
            ferrogram_client::host::after(Duration::ZERO, || ui().close_viewer());
        }
    });
    let left = use_signal(|| None::<i64>);
    use_hook(move || count(left, at));
    let text = match (left.get(), lasts) {
        (Some(seconds), _) => time::duration(seconds as f64),
        (None, Lasts::Once) => "Can be seen once".to_string(),
        (None, lasts) => lasts.label(),
    };
    rsx! {
        StackPanel {
            orientation: Orientation::Horizontal,
            spacing: 8.0,
            vertical_alignment: VerticalAlignment::Center,
            margin: (0.0, 0.0, 8.0, 0.0),
            LastsMark { lasts, size: 24.0, surface: 0, ink: 0xFFF3F6F9 }
            { strong(text, Font::BODY, 0xFFF3F6F9) }
        }
    }
}

/// The choice of how long a photo or a video is there, where something is sent.
#[component(rerender)]
pub fn LastsChoice(chosen: Signal<Option<Lasts>>) -> Element {
    let p = theme().palette();
    let now = chosen.get();
    let choices = [None].into_iter().chain(Lasts::CHOICES.map(Some));
    let chips: Vec<Element> = choices
        .map(|lasts| {
            let on = lasts == now;
            let text = lasts.map_or_else(|| "Always".to_string(), |lasts| lasts.label().replace(" seconds", " s"));
            rsx! {
                Button {
                    key: text.clone(),
                    class: "veil",
                    corner_radius: 15.0,
                    margin: (0.0, 0.0, 6.0, 6.0),
                    on_click: move |_| chosen.set(lasts),
                    Border {
                        background: color(if on { p.accent_fill } else { p.accent_subtle }),
                        corner_radius: 15.0,
                        padding: (12.0, 6.0),
                        { strong(text, Font::CAPTION + 0.5, if on { p.text_on_accent } else { p.accent_light }) }
                    }
                }
            }
        })
        .collect();
    rsx! {
        StackPanel {
            spacing: 6.0,
            { line("Can be seen", Font::CAPTION, p.text_secondary) }
            WrapPanel { { in_order(chips) } }
        }
    }
}

/// Whether something that passes can be sent to a chat: only to one person.
pub fn can_pass(peer: PeerId) -> bool {
    let client = client();
    let store = client.store.borrow();
    store.chats.get(&peer).is_some_and(|chat| chat.kind == ferrogram_core::ChatKind::Private)
}

/// The switch beside a recording: whether it can be heard only once.
#[component(rerender)]
pub fn OnceSwitch(on: Signal<bool>) -> Element {
    let p = theme().palette();
    let now = on.get();
    rsx! {
        Button {
            class: "veil",
            width: 36.0,
            height: 36.0,
            corner_radius: 18.0,
            ToolTip.tip: if now { "Can be played once" } else { "Let it be played only once" },
            AutomationProperties.name: if now { "Can be played once" } else { "Let it be played only once" },
            on_click: move |_| on.update(|on| *on = !*on),
            LastsMark { lasts: Lasts::Once, size: 24.0, surface: if now { p.accent_fill } else { 0 }, ink: if now { p.text_on_accent } else { p.text_secondary } }
        }
    }
}
