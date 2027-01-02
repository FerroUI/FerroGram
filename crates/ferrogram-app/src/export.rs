//! The dialog that writes a chat down.

use crate::common::*;
use crate::dialogs::{close, Sheet};
use ferrogram_client::ExportStep;
use ferrogram_core::export::ExportWishes;

const SIZES: [(&str, i64); 4] = [("10 MB", 10 << 20), ("50 MB", 50 << 20), ("200 MB", 200 << 20), ("500 MB", 500 << 20)];
const TIMES: [(&str, i64); 4] = [("Everything", 0), ("Last year", 365), ("Last month", 30), ("Last week", 7)];

/// A few words next to each other, one of which is chosen.
#[component(rerender, always)]
fn Chips(title: &'static str, texts: Vec<&'static str>, chosen: usize, choose: Rc<dyn Fn(usize)>) -> Element {
    let p = theme().palette();
    let chips: Vec<Element> = texts
        .into_iter()
        .enumerate()
        .map(|(at, text)| {
            let (on, choose) = (at == chosen, choose.clone());
            rsx! {
                Button {
                    key: text,
                    class: "veil",
                    corner_radius: 15.0,
                    margin: (0.0, 0.0, 6.0, 6.0),
                    on_click: move |_| choose(at),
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
            { line(title, Font::CAPTION, p.text_secondary) }
            WrapPanel { { in_order(chips) } }
        }
    }
}

#[component(rerender)]
pub fn ExportDialog(peer: PeerId) -> Element {
    let wishes = use_signal(ExportWishes::default);
    let days = use_signal(|| 0i64);
    // One at a time: the one that is under way comes first.
    let export = client().export.get();
    let whose = export.as_ref().map_or(peer, |export| export.peer);
    let name = client().read(Part::CHATS, |store| store.title(whose));
    match export.map(|export| export.step) {
        None => rsx! { Wishes { peer, wishes, days } },
        Some(ExportStep::Messages { done, of }) => {
            let text = if of == 0 { "Reading the messages\u{2026}".to_string() } else { format!("{} of {} messages", time::grouped(done as i32), time::grouped(of as i32)) };
            rsx! { Progress { name, text, part: part_of(done, of) } }
        }
        Some(ExportStep::Files { done, of }) => {
            rsx! { Progress { name, text: format!("{} of {} files", time::grouped(done as i32), time::grouped(of as i32)), part: part_of(done, of) } }
        }
        Some(ExportStep::Ready { archive, messages, files, missing, .. }) => {
            rsx! { Finished { name, messages, files, missing, size: archive.0.len() as i64 } }
        }
        Some(ExportStep::Failed(text)) => rsx! { Stopped { text } },
    }
}

fn part_of(done: usize, of: usize) -> f64 {
    if of == 0 { 0.0 } else { (done as f64 / of as f64).clamp(0.0, 1.0) }
}

#[component(rerender)]
fn Wishes(peer: PeerId, wishes: Signal<ExportWishes>, days: Signal<i64>) -> Element {
    let p = theme().palette();
    let (now, span) = (wishes.get(), days.get());
    type Kind = (&'static str, fn(&mut ExportWishes) -> &mut bool);
    let kinds: [Kind; 5] = [
        ("Photos", |wishes| &mut wishes.photos),
        ("Videos", |wishes| &mut wishes.videos),
        ("Voice and video messages", |wishes| &mut wishes.voice),
        ("Stickers and GIFs", |wishes| &mut wishes.stickers),
        ("Files and music", |wishes| &mut wishes.files),
    ];
    let files = kinds.iter().any(|(_, of)| *of(&mut { now }));
    let boxes: Vec<Element> = kinds
        .into_iter()
        .map(|(text, of)| {
            rsx! {
                CheckBox {
                    key: text,
                    is_checked: *of(&mut { now }),
                    on_is_checked_changed: move |_| wishes.update(|wishes| { let on = of(wishes); *on = !*on; }),
                    { line(text, Font::BODY, p.text_primary) }
                }
            }
        })
        .collect();
    let start = act(move || {
        let days = days.get_untracked();
        let since = (days > 0).then(|| time::now() - days * 86_400);
        client().start_export(peer, ExportWishes { since, ..wishes.get_untracked() }, act(move || {
            // It may have gone on behind other things.
            if untrack(|| ui().dialog.get()).is_none() {
                ui().show(Dialog::Export(peer));
            }
        }));
    });
    let form: Rc<dyn Fn(usize)> = Rc::new(move |at| wishes.update(|wishes| wishes.pages = at == 0));
    let span_to: Rc<dyn Fn(usize)> = Rc::new(move |at| days.set(TIMES[at].1));
    let size_to: Rc<dyn Fn(usize)> = Rc::new(move |at| wishes.update(|wishes| wishes.largest = SIZES[at].1));
    rsx! {
        Sheet {
            title: "Export the chat",
            yes: Some(("Export".to_string(), start)),
            StackPanel {
                spacing: 12.0,
                { words("The chat is written into an archive that is kept on this device.", Font::BODY, p.text_secondary) }
                Chips { title: "As", texts: vec!["Pages to read", "Data (JSON)"], chosen: if now.pages { 0 } else { 1 }, choose: form }
                Chips { title: "From", texts: TIMES.map(|(text, _)| text).to_vec(), chosen: TIMES.iter().position(|(_, days)| *days == span).unwrap_or(0), choose: span_to }
                StackPanel {
                    spacing: 2.0,
                    { line("With", Font::CAPTION, p.text_secondary) }
                    { in_order(boxes) }
                }
                if files {
                    Chips { title: "Each up to", texts: SIZES.map(|(text, _)| text).to_vec(), chosen: SIZES.iter().position(|(_, size)| *size == now.largest).unwrap_or(0), choose: size_to }
                }
            }
        }
    }
}

#[component(rerender)]
fn Progress(name: String, text: String, part: f64) -> Element {
    let p = theme().palette();
    let stop = act(|| {
        client().stop_export();
        close();
    });
    rsx! {
        Sheet {
            title: format!("Exporting {name}"),
            extra: Some(rsx! { WordButton { text: "Stop", look: "plain", press: stop } }),
            no: "Hide",
            StackPanel {
                spacing: 12.0,
                ProgressBar { value: part * 100.0, height: 4.0, AutomationProperties.name: "Progress of the export" }
                { words(text, Font::BODY, p.text_primary) }
                { words("You can use FerroGram meanwhile. Keep it open until this is done.", Font::CAPTION, p.text_secondary) }
            }
        }
    }
}

#[component(rerender)]
fn Finished(name: String, messages: usize, files: usize, missing: usize, size: i64) -> Element {
    let p = theme().palette();
    let some = |count: usize, one: &str| format!("{} {one}{}", time::grouped(count as i32), if count == 1 { "" } else { "s" });
    let mut text = format!("{} and {} are ready, {} in all.", some(messages, "message"), some(files, "file"), time::file_size(size));
    if missing > 0 {
        text += &format!(" {} could not be taken along: too large, or no longer there.", some(missing, "file"));
    }
    let discard = act(|| {
        client().stop_export();
        close();
    });
    let save = act(|| {
        client().save_export();
        close();
    });
    rsx! {
        Sheet {
            title: format!("{name} is exported"),
            yes: Some(("Save".to_string(), save)),
            no: "Later",
            extra: Some(rsx! { WordButton { text: "Discard", look: "plain", press: discard } }),
            { words(text, Font::BODY, p.text_primary) }
        }
    }
}

#[component(rerender)]
fn Stopped(text: String) -> Element {
    let p = theme().palette();
    rsx! {
        Sheet {
            title: "The export has stopped",
            yes: Some(("Try again".to_string(), act(|| client().stop_export()))),
            { words(text, Font::BODY, p.text_primary) }
        }
    }
}
