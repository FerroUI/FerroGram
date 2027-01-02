//! What the composer shows above the input on its own: how a link will look, and what a bot offers
//! for the words after its name.

use crate::common::*;
use crate::media::StickerPart;
use crate::message_list::show_end;
use crate::ui::Writing;
use ferrogram_client::host::after;
use ferrogram_controls::reading::room;
use ferrogram_core::{text, InlineAnswer, InlineResult, WebPage};
use std::cell::Cell;
use std::time::Duration;

/// How the first link of the text will look. It can be taken off.
#[component(rerender)]
pub fn LinkOffer(writing: Signal<Writing>) -> Element {
    let p = theme().palette();
    let page = use_signal(|| None::<(String, WebPage)>);
    let link = use_memo(move || {
        writing.with(|writing| if writing.edit.is_some() { None } else { text::first_link(&writing.text) })
    });
    let off = use_memo(move || writing.with(|writing| writing.no_link_preview));
    use_effect_with(link.get(), move |link: &Option<String>| {
        let Some(wanted) = link.clone() else {
            page.set(None);
            if writing.with_untracked(|writing| writing.no_link_preview) {
                writing.update(|writing| writing.no_link_preview = false);
            }
            return;
        };
        if page.with_untracked(|page| page.as_ref().is_some_and(|(known, _)| *known == wanted)) {
            return;
        }
        // The address is asked for once it is written.
        after(Duration::from_millis(450), move || {
            if !link_is(writing, &wanted) {
                return;
            }
            let asked = wanted.clone();
            client().link_preview(&wanted, move |found| {
                if page.is_alive() && link_is(writing, &asked) {
                    page.set(found.map(|found| (asked, found)));
                }
            });
        });
    });
    let Some((_, known)) = page.get().filter(|_| !off.get() && link.get().is_some()) else { return border().into_element() };
    let title = [&known.title, &known.site_name, &known.display_url].into_iter().find(|text| !text.is_empty()).cloned().unwrap_or_default();
    let below = if known.description.is_empty() { known.display_url.clone() } else { known.description.clone() };
    let picture = known.photo.as_ref().and_then(|photo| ready(&photo.preview.file, 120));
    rsx! {
        Grid {
            column_definitions: "Auto,*,Auto",
            margin: (14.0, 8.0, 8.0, 0.0),
            height: room(40.0, &[Font::BODY, Font::CAPTION]),
            if picture.is_some() {
                Decorator { width: 38.0, height: 38.0, Picture { source: picture, radius: CornerRadius::uniform(6.0) } }
            } else {
                Icon { path: icons::LINK, size: 21.0, color: p.accent }
            }
            Border {
                Grid.column: 1,
                margin: (12.0, 0.0),
                border_brush: color(p.accent),
                border_thickness: (2.5, 0.0, 0.0, 0.0),
                padding: (10.0, 0.0),
                StackPanel {
                    spacing: 2.0,
                    { strong(title, Font::CAPTION + 0.5, p.accent_light).horizontal_alignment(HorizontalAlignment::Left) }
                    { line(below, Font::BODY - 0.5, p.text_secondary).horizontal_alignment(HorizontalAlignment::Left) }
                }
            }
            Decorator {
                Grid.column: 2,
                IconButton {
                    icon: icons::CLOSE,
                    tip: "Send without preview",
                    glyph_size: 17.0,
                    press: act(move || writing.update(|writing| writing.no_link_preview = true)),
                }
            }
        }
    }
}

fn link_is(writing: Signal<Writing>, link: &str) -> bool {
    writing.is_alive() && writing.with_untracked(|writing| text::first_link(&writing.text).as_deref() == Some(link))
}

// ---- Bots -----------------------------------------------------------------------------------

/// What the bot at the start of the text offers.
#[component(rerender)]
pub fn BotOffers(thread: ThreadKey, writing: Signal<Writing>) -> Element {
    let p = theme().palette();
    let shown = use_signal(|| None::<Result<InlineAnswer, String>>);
    let loading = use_signal(|| false);
    let turn = use_hook(|| Rc::new(Cell::new(0_u32)));
    let asked = use_memo(move || {
        let text = writing.with(|writing| if writing.edit.is_some() { String::new() } else { writing.text.clone() });
        // A name that is not known yet is looked up, and the answer changes the store.
        client().track(Part::CHATS);
        let found = client().inline_bot(&text);
        if found.is_none() {
            client().look_up_bot(&text);
        }
        found.map(|(bot, hint, words)| (bot, hint, words))
    });
    let counter = turn.clone();
    use_effect_with(asked.get().map(|(bot, _, words)| (bot, words)), move |asked: &Option<(i64, String)>| {
        counter.set(counter.get() + 1);
        let mine = counter.get();
        let Some((bot, words)) = asked.clone() else {
            shown.set(None);
            return;
        };
        loading.set(true);
        let turn = counter.clone();
        after(Duration::from_millis(350), move || {
            if turn.get() != mine || !shown.is_alive() {
                return;
            }
            client().ask_inline(thread.peer, bot, &words, "", move |answer| {
                if turn.get() == mine && shown.is_alive() {
                    loading.set(false);
                    shown.set(Some(answer));
                }
            });
        });
    });
    let more = Rc::new(move |bot: i64, words: String, from: String| {
        loading.set(true);
        let mine = turn.get();
        let turn = turn.clone();
        client().ask_inline(thread.peer, bot, &words, &from, move |answer| {
            if turn.get() != mine || !shown.is_alive() {
                return;
            }
            loading.set(false);
            if let Ok(next) = answer {
                shown.update(|shown| {
                    if let Some(Ok(known)) = shown {
                        known.query_id = next.query_id;
                        known.next = next.next;
                        known.results.extend(next.results);
                    }
                });
            }
        });
    });
    let Some((bot, hint, words_now)) = asked.get() else { return border().into_element() };
    let answer = match shown.get() {
        Some(Ok(answer)) if answer.bot == bot => answer,
        Some(Err(error)) => return rsx! { Decorator { margin: (16.0, 10.0), { line(error, Font::BODY - 0.5, p.text_secondary) } } },
        _ => {
            let text = if words_now.is_empty() && !hint.is_empty() { hint } else { "Searching".to_string() };
            return rsx! { Decorator { margin: (16.0, 10.0), { line(text, Font::BODY - 0.5, p.text_secondary) } } };
        }
    };
    let busy = loading.get();
    let none = answer.results.is_empty();
    let gallery = answer.gallery || answer.results.iter().all(|result| result.title.is_empty() && (result.photo.is_some() || result.document.is_some()));
    let cells: Vec<Element> = answer
        .results
        .iter()
        .map(|result| {
            let (answer, chosen) = (answer.clone(), result.clone());
            let press = act(move || {
                let options = writing.with_untracked(|writing| SendOptions {
                    reply_to: writing.reply.as_ref().map(|message| message.id),
                    quote: writing.quote.clone(),
                    ..SendOptions::default()
                });
                writing.update(|writing| *writing = Writing { version: writing.version + 1, ..Writing::default() });
                client().send_inline(thread, &answer, &chosen, options);
                show_end(thread);
            });
            match gallery {
                true => rsx! { GalleryCell { key: result.id.clone(), result: result.clone(), press } },
                false => rsx! { OfferRow { key: result.id.clone(), result: result.clone(), press } },
            }
        })
        .collect();
    let switch = answer.switch.clone().map(|(text, parameter)| {
        rsx! {
            Decorator {
                margin: (10.0, 8.0, 10.0, 0.0),
                WordButton {
                    text,
                    look: "soft",
                    wide: true,
                    press: act(move || {
                        ui().open_peer(PeerId::user(bot));
                        client().start_bot(bot, &parameter);
                    }),
                }
            }
        }
    });
    let next = (!answer.next.is_empty()).then(|| {
        let (from, words) = (answer.next.clone(), words_now.clone());
        rsx! {
            WordButton { text: "Show more", look: "link", enabled: !busy, press: act(move || more(bot, words.clone(), from.clone())) }
        }
    });
    rsx! {
        StackPanel {
            if let Some(switch) = switch {
                { switch }
            }
            ScrollViewer {
                max_height: 290.0,
                horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                StackPanel {
                    margin: 8.0,
                    if none {
                        { line("No results", Font::BODY - 0.5, p.text_secondary).margin((8.0, 4.0)) }
                    } else if gallery {
                        WrapPanel { item_spacing: 5.0, line_spacing: 5.0, { in_order(cells) } }
                    } else {
                        StackPanel { { in_order(cells) } }
                    }
                    if let Some(next) = next {
                        { next }
                    }
                }
            }
        }
    }
}

/// The picture of a result.
fn picture_of(result: &InlineResult, side: u32) -> (Option<PictureKey>, Option<PictureKey>, f64) {
    let tiny = |picture: &ferrogram_core::Picture| picture.tiny.as_ref().map(|tiny| PictureKey::new(tiny, 0));
    let shape = |width: i32, height: i32| if height > 0 { width as f64 / height as f64 } else { 1.4 };
    match (&result.photo, &result.document) {
        (Some(photo), _) => (ready(&photo.preview.file, side), tiny(&photo.preview), shape(photo.preview.width, photo.preview.height)),
        (_, Some(document)) => {
            let thumb = document.thumb.as_ref();
            (thumb.and_then(|thumb| ready(&thumb.file, side)), thumb.and_then(tiny), shape(document.width, document.height))
        }
        _ => (None, None, 1.0),
    }
}

#[component(rerender, always)]
fn GalleryCell(result: InlineResult, press: Act) -> Element {
    let (source, small, shape) = picture_of(&result, 260);
    let sticker = result.document.clone().filter(|document| matches!(document.kind, DocumentKind::Sticker { .. }));
    let spoken = match &result.document {
        _ if !result.title.is_empty() => result.title.clone(),
        Some(document) => document.spoken(),
        None => "Photo".to_string(),
    };
    let width = if sticker.is_some() { 96.0 } else { (shape * 110.0).clamp(80.0, 220.0) };
    let height = if sticker.is_some() { 96.0 } else { 110.0 };
    rsx! {
        Button {
            class: "veil",
            AutomationProperties.name: spoken,
            width,
            height,
            corner_radius: Radius::CONTROL,
            on_click: move |_| press(),
            if let Some(document) = sticker {
                StickerPart { document, size: 84.0 }
            } else {
                Picture { source, small, radius: CornerRadius::uniform(Radius::CONTROL) }
            }
        }
    }
}

#[component(rerender, always)]
fn OfferRow(result: InlineResult, press: Act) -> Element {
    let p = theme().palette();
    let (source, small, _) = picture_of(&result, 100);
    let pictured = source.is_some() || small.is_some();
    let title = if result.title.is_empty() { result.description.clone() } else { result.title.clone() };
    let below = if result.title.is_empty() { String::new() } else { result.description.clone() };
    let letter = title.chars().find(|ch| ch.is_alphanumeric()).map(|ch| ch.to_uppercase().to_string()).unwrap_or_default();
    rsx! {
        Button {
            class: "row",
            height: room(54.0, &[Font::BODY, Font::CAPTION]),
            corner_radius: Radius::SURFACE,
            on_click: move |_| press(),
            Grid {
                column_definitions: "Auto,*",
                margin: (8.0, 0.0),
                if pictured {
                    Decorator { width: 42.0, height: 42.0, Picture { source, small, radius: CornerRadius::uniform(Radius::CONTROL) } }
                } else {
                    Border {
                        width: 42.0,
                        height: 42.0,
                        corner_radius: Radius::CONTROL,
                        background: color(p.accent_subtle),
                        { strong(letter, Font::TITLE, p.accent_light).horizontal_alignment(HorizontalAlignment::Center).vertical_alignment(VerticalAlignment::Center) }
                    }
                }
                StackPanel {
                    Grid.column: 1,
                    margin: (12.0, 0.0, 4.0, 0.0),
                    spacing: 2.0,
                    vertical_alignment: VerticalAlignment::Center,
                    { strong(title, Font::BODY, p.text_primary).horizontal_alignment(HorizontalAlignment::Left) }
                    if !below.is_empty() {
                        { line(below, Font::CAPTION, p.text_secondary).horizontal_alignment(HorizontalAlignment::Left) }
                    }
                }
            }
        }
    }
}
