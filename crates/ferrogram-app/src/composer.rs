//! Where messages are written: the input, what is answered, files, emoji, voice and the buttons
//! of bots.

use crate::bubble::press_button;
use crate::common::*;
use crate::media::StickerPart;
use crate::message_list::show_end;
use crate::mini_app::MenuPageButton;
use crate::offers::{BotOffers, LinkOffer};
use crate::passing::{can_pass, OnceSwitch};
use crate::round::{self, can_film, Filming, Step};
use crate::ui::Writing;
use ferrogram_client::host::{after, Recording};
use ferrogram_controls::reading::room;
use ferrogram_core::text::{byte_offset, utf16_len};
use ferrogram_core::{emoji, BotCommand, Keyboard, Lasts, StickerSet};
use ferroui_base::input::KeyModifiers;
use std::cell::{Cell, RefCell};
use std::time::Duration;

/// What the lower edge of a chat offers.
#[derive(Clone, Debug, PartialEq)]
enum Ending {
    Write { hint: String },
    Join,
    /// A channel the user only reads.
    Reader { muted: bool },
    Start,
    Unblock,
    Closed(String),
}

fn ending(store: &Store, key: ThreadKey, now: i64) -> Ending {
    let Some(chat) = store.chats.get(&key.peer) else { return Ending::Closed(String::new()) };
    if let (true, Some(user)) = (key.peer.is_user(), store.users.get(&key.peer.bare())) {
        if user.is_blocked || store.blocked.contains(&user.id) {
            return Ending::Unblock;
        }
        if user.is_deleted {
            return Ending::Closed("This account was deleted.".into());
        }
        let empty = store.thread(key).is_some_and(|thread| thread.messages.is_empty() && !thread.loading && thread.loaded);
        if user.is_bot && empty {
            return Ending::Start;
        }
    }
    let may_write = chat.can_send_in(key);
    if chat.left && !key.peer.is_user() && !may_write {
        return Ending::Join;
    }
    if !may_write {
        return match chat.is_broadcast() {
            true => Ending::Reader { muted: chat.is_muted(now) },
            false if key.from.is_some() => Ending::Closed("Messages that were saved from this chat".into()),
            false => Ending::Closed("You can't send messages in this group.".into()),
        };
    }
    if let Some(topic) = chat.topics.iter().find(|topic| Some(topic.id) == key.topic) {
        if topic.closed && !chat.creator && chat.admin.is_none() {
            return Ending::Closed("This topic is closed.".into());
        }
    }
    let hint = match key.topic {
        _ if chat.is_broadcast() => "Broadcast a message",
        Some(_) if !chat.forum => "Write a comment",
        _ => "Write a message",
    };
    Ending::Write { hint: hint.into() }
}

#[component(rerender)]
pub fn Composer(thread: ThreadKey) -> Element {
    let p = theme().palette();
    let ending = use_memo(move || {
        let now = client().minute.get();
        let waits = ui().starts.with(|starts| starts.contains_key(&thread.peer));
        client().read(Part::CHATS.and(Part::MESSAGES).and(Part::ACCOUNT), |store| match ending(store, thread, now) {
            Ending::Write { .. } if waits => Ending::Start,
            ending => ending,
        })
    });
    let peer = thread.peer;
    let wide = |text: &str, press: Act| {
        rsx! {
            Border {
                background: color(p.composer_bg),
                border_brush: color(p.divider),
                border_thickness: (0.0, 1.0, 0.0, 0.0),
                Button {
                    class: "row",
                    height: room(50.0, &[Font::BODY]),
                    corner_radius: 0.0,
                    on_click: move |_| press(),
                    { strong(text, Font::BODY, p.accent_light).horizontal_alignment(HorizontalAlignment::Center) }
                }
            }
        }
    };
    match ending.get() {
        Ending::Write { hint } => rsx! { Writer { thread, hint } },
        Ending::Join => wide("Join", act(move || client().join(peer))),
        Ending::Reader { muted } => wide(if muted { "Unmute" } else { "Mute" }, act(move || {
            client().mute(peer, if muted { 0 } else { ferrogram_core::FOREVER });
        })),
        Ending::Start => wide("Start", act(move || {
            let mut start = String::new();
            ui().starts.update(|starts| start = starts.remove(&peer).unwrap_or_default());
            client().start_bot(peer.bare(), &start);
        })),
        Ending::Unblock => wide("Unblock", act(move || client().block(peer, false))),
        Ending::Closed(text) => rsx! {
            Border {
                background: color(p.composer_bg),
                border_brush: color(p.divider),
                border_thickness: (0.0, 1.0, 0.0, 0.0),
                height: room(50.0, &[Font::BODY]),
                { line(text, Font::BODY, p.text_secondary).horizontal_alignment(HorizontalAlignment::Center) }
            }
        },
    }
}

/// Something that can be completed while it is typed.
#[derive(Clone, Debug, PartialEq)]
enum Offer {
    Command(BotCommand),
    Person(PeerId, String),
    Emoji(String, String),
}

/// The word at the caret, and where it starts. The input counts in UTF-16 units.
fn word_at(text: &str, caret: usize) -> (usize, &str) {
    let caret = byte_offset(text, caret);
    let start = text[..caret].rfind(|c: char| c.is_whitespace()).map_or(0, |at| {
        at + text[at..].chars().next().map_or(1, char::len_utf8)
    });
    (start, &text[start..caret])
}

fn find_offers(store: &Store, thread: ThreadKey, text: &str, caret: usize) -> Vec<Offer> {
    let (start, word) = word_at(text, caret);
    let Some(chat) = store.chats.get(&thread.peer) else { return Vec::new() };
    if let (Some(rest), 0) = (word.strip_prefix('/'), start) {
        let wanted = rest.to_lowercase();
        let bot = store.users.get(&thread.peer.bare()).filter(|_| thread.peer.is_user());
        let commands = bot.map_or(&chat.commands, |bot| if bot.commands.is_empty() { &chat.commands } else { &bot.commands });
        return commands.iter().filter(|known| known.command.starts_with(&wanted)).take(30).cloned().map(Offer::Command).collect();
    }
    if let (Some(rest), true) = (word.strip_prefix('@'), chat.is_group()) {
        let wanted = rest.to_lowercase();
        return chat
            .members
            .iter()
            .filter_map(|member| store.users.get(&member.user))
            .filter(|user| {
                user.username.to_lowercase().starts_with(&wanted)
                    || user.name().to_lowercase().split_whitespace().any(|part| part.starts_with(&wanted))
            })
            .take(20)
            .map(|user| Offer::Person(PeerId::user(user.id), user.name()))
            .collect();
    }
    if let Some(rest) = word.strip_prefix(':').filter(|rest| rest.chars().count() >= 2 && rest.chars().all(char::is_alphabetic)) {
        return emoji::search(rest, 8).into_iter().map(|emoji| Offer::Emoji(emoji.text.to_string(), emoji.name.to_string())).collect();
    }
    Vec::new()
}

/// What the writer shares with its parts.
#[derive(Clone, Copy)]
struct Pen {
    thread: ThreadKey,
    input: NodeRef<TextBox>,
    writing: Signal<Writing>,
    caret: Signal<usize>,
    /// The place in the offers.
    at: Signal<usize>,
    recording: Signal<Option<(f64, f64)>>,
    /// What is recorded can be heard only once.
    once: Signal<bool>,
    picker: Signal<bool>,
    /// What the picker shows, and what is looked for in it.
    tab: Signal<PickerTab>,
    query: Signal<String>,
}

ferroui_base::ferro_thread_local! {
    static PENS: RefCell<Vec<Pen>> = const { RefCell::new(Vec::new()) };
    /// The chat a voice message is recorded for.
    static RECORDING: Cell<Option<ThreadKey>> = const { Cell::new(None) };
}

/// Starts a voice or a video message in a chat that is open, sends it or throws it away, for the checks.
pub fn record_in(thread: ThreadKey, what: &str) -> bool {
    let Some(pen) = PENS.with(|pens| pens.borrow().iter().find(|pen| pen.thread == thread).copied()) else { return false };
    match what {
        "start" => record(pen),
        "video" if can_film() => round::begin(thread),
        "send" => finish_recording(pen, true),
        "cancel" => finish_recording(pen, false),
        _ => return false,
    }
    true
}

/// The input of a chat that is seen.
pub fn input_of(thread: ThreadKey) -> Option<Ref<TextBox>> {
    let pen = PENS.with(|pens| pens.borrow().iter().find(|pen| pen.thread == thread).copied())?;
    pen.input.get().filter(|input| input.is_effectively_visible())
}

/// The chat an input belongs to.
pub fn thread_of(input: &Ref<TextBox>) -> Option<ThreadKey> {
    PENS.with(|pens| pens.borrow().iter().find(|pen| pen.input.get().is_some_and(|known| known.ptr_eq(input))).map(|pen| pen.thread))
}

/// Opens the emoji, stickers or GIFs of a chat, with what is looked for after a colon.
pub fn open_picker(thread: ThreadKey, what: &str) -> bool {
    let Some(pen) = PENS.with(|pens| pens.borrow().iter().find(|pen| pen.thread == thread).copied()) else { return false };
    let (tab, query) = what.split_once(':').unwrap_or((what, ""));
    pen.tab.set(match tab {
        "stickers" => PickerTab::Stickers,
        "gifs" => PickerTab::Gifs,
        _ => PickerTab::Emoji,
    });
    pen.query.set(query.to_string());
    pen.picker.set(tab != "off");
    true
}

impl PartialEq for Pen {
    fn eq(&self, other: &Self) -> bool {
        self.thread == other.thread
    }
}

/// Whether an input takes the focus by itself. A keyboard on the screen would cover the messages.
pub fn types_at_once() -> bool {
    !ui().is_phone() && !host().has_screen_keyboard()
}

impl Pen {
    /// The answer is on its way.
    fn forget_reply(&self) {
        if self.writing.is_alive() {
            self.writing.update(|writing| {
                writing.reply = None;
                writing.quote.clear();
            });
        }
    }

    fn text(&self) -> String {
        self.writing.with_untracked(|writing| writing.text.clone())
    }

    /// Changes the text from outside of the input and puts the caret.
    fn put(&self, text: String, caret: usize) {
        self.writing.update(|writing| {
            writing.text = text.clone();
        });
        if let Some(input) = self.input.get() {
            input.set_text(Some(&text));
            input.set_caret_index(caret as i32);
            input.focus();
        }
        self.caret.set(caret);
    }

    /// Answers the message above or below the one that is answered now. Below the newest one it is none.
    fn reply_beside(&self, up: bool) {
        let now = self.writing.with_untracked(|writing| writing.reply.as_ref().map(|message| message.id));
        let next = {
            let client = client();
            let store = client.store.borrow();
            let Some(thread) = store.thread(self.thread) else { return };
            let mut messages = thread.messages.values().filter(|message| message.id.server_id().is_some() && message.service.is_none());
            match (now, up) {
                (None, true) => messages.next_back().cloned(),
                (None, false) => return,
                (Some(now), true) => match messages.rfind(|message| message.id < now) {
                    Some(message) => Some(message.clone()),
                    None => return,
                },
                (Some(now), false) => messages.find(|message| message.id > now).cloned(),
            }
        };
        match next {
            Some(message) => {
                ui().reply_to(self.thread, &message, String::new());
                ui().open_message(self.thread, message.id);
            }
            None => self.writing.update(|writing| {
                writing.reply = None;
                writing.quote.clear();
            }),
        }
    }

    fn insert(&self, part: &str) {
        let text = self.text();
        let (from, to) = self.selection(&text).unwrap_or((text.len(), text.len()));
        let caret = utf16_len(&text[..from]) + utf16_len(part);
        self.put(format!("{}{part}{}", &text[..from], &text[to..]), caret);
    }

    /// The selected part of the text, as byte positions.
    fn selection(&self, text: &str) -> Option<(usize, usize)> {
        let input = self.input.get()?;
        let (a, b) = (input.selection_start().max(0) as usize, input.selection_end().max(0) as usize);
        Some((byte_offset(text, a.min(b)), byte_offset(text, a.max(b))))
    }

    /// Puts marks around the selection, or around the caret.
    fn wrap(&self, open: &str, close: &str) {
        let text = self.text();
        let Some((from, to)) = self.selection(&text) else { return };
        let (before, inside, after) = (&text[..from], &text[from..to], &text[to..]);
        let mut caret = utf16_len(before) + utf16_len(open);
        if !inside.is_empty() {
            caret += utf16_len(inside) + utf16_len(close);
        }
        self.put(format!("{before}{open}{inside}{close}{after}"), caret);
    }

    fn accept(&self, offer: &Offer) {
        let text = self.text();
        let caret = self.caret.get_untracked();
        let (start, word) = word_at(&text, caret);
        let end = start + word.len();
        let part = match offer {
            Offer::Command(command) => {
                // A command needs nothing more: it is sent at once.
                let bot = self.thread.peer.is_user();
                if bot {
                    self.clear();
                    client().send_text(self.thread, &format!("/{}", command.command), SendOptions::default());
                    return show_end(self.thread);
                }
                format!("/{} ", command.command)
            }
            Offer::Person(peer, name) => {
                let username = client().store.borrow().users.get(&peer.bare()).map(|user| user.username.clone()).unwrap_or_default();
                match username.is_empty() {
                    false => format!("@{username} "),
                    true => format!("[{}](tg://user?id={}) ", name.split(' ').next().unwrap_or(name), peer.bare()),
                }
            }
            Offer::Emoji(emoji, _) => emoji.clone(),
        };
        let next = format!("{}{part}{}", &text[..start], &text[end..]);
        let caret = utf16_len(&text[..start]) + utf16_len(&part);
        self.put(next, caret);
    }

    fn clear(&self) {
        self.writing.set(Writing { version: self.writing.with_untracked(|writing| writing.version) + 1, ..Writing::default() });
        self.caret.set(0);
    }

    fn options(&self) -> SendOptions {
        self.writing.with_untracked(|writing| SendOptions {
            reply_to: writing.reply.as_ref().map(|message| message.id),
            quote: writing.quote.clone(),
            no_link_preview: writing.no_link_preview,
            ..SendOptions::default()
        })
    }

    fn send(&self, silent: bool, schedule: Option<i64>) {
        let writing = self.writing.get_untracked();
        let text = writing.text.trim().to_string();
        if let Some(edited) = &writing.edit {
            if text.is_empty() && edited.media.is_none() {
                return crate::bubble::ask_delete(edited.peer, vec![edited.id]);
            }
            client().edit(edited.peer, edited.id, &text);
            self.clear();
            return;
        }
        if text.is_empty() {
            return;
        }
        let single = text.chars().count() <= 3 && matches!(text.as_str(), "\u{1f3b2}" | "\u{1f3af}" | "\u{1f3c0}" | "\u{26bd}" | "\u{1f3b3}" | "\u{1f3b0}");
        let options = SendOptions { silent, schedule, ..self.options() };
        match single {
            true => client().send_dice(self.thread, &text, options),
            false => client().send_text(self.thread, &text, options),
        }
        self.clear();
        client().save_draft(self.thread, "", None);
        show_end(self.thread);
    }
}

/// Empties the input of a chat after a dialog has sent what was in it.
pub fn forget_draft(thread: ThreadKey) {
    ui().writing(thread).update(|writing| *writing = Writing { version: writing.version + 1, ..Writing::default() });
    client().save_draft(thread, "", None);
    show_end(thread);
}

/// Opens the dialog that sends files.
pub fn take_files(thread: ThreadKey, files: Vec<ferrogram_client::host::PickedFile>, as_files: bool) {
    if !files.is_empty() {
        ui().show(Dialog::Files { key: thread, files, as_files });
    }
}

fn attach_menu(thread: ThreadKey) -> Vec<Entry> {
    let pick = move |kind: PickKind| {
        host().pick_files(kind, true, Box::new(move |files| take_files(thread, files, kind == PickKind::Any)));
    };
    let polls = client().store.borrow().chats.get(&thread.peer).is_some_and(|chat| chat.is_group() || chat.is_broadcast() || chat.kind == ChatKind::Bot);
    let broadcast = client().store.borrow().chats.get(&thread.peer).is_some_and(|chat| chat.is_broadcast());
    let mut entries = vec![
        entry(icons::PICTURE, "Photo or video", move || pick(PickKind::Media)),
        entry(icons::FILE, "File", move || pick(PickKind::Any)),
    ];
    if polls {
        entries.push(entry(icons::POLL, "Poll", move || ui().show(Dialog::Poll(thread))));
    }
    if !broadcast {
        entries.push(entry(icons::CHECKLIST, "Checklist", move || ui().show(Dialog::Checklist(thread))));
    }
    if can_film() {
        entries.push(entry(icons::FILM, "Video message", move || {
            ui().films.set_if_changed(true);
            round::begin(thread);
        }));
    }
    entries.push(entry(icons::PERSON, "Contact", move || ui().show(Dialog::Contact(thread))));
    entries.push(entry(icons::PLACE, "Location", move || ui().show(Dialog::Location(thread))));
    entries.extend(crate::menu_apps::attach_entries(thread.peer));
    entries
}

#[component(rerender)]
fn Writer(thread: ThreadKey, hint: String) -> Element {
    let pen = use_hook(|| {
        let pen = Pen {
            thread,
            input: NodeRef::new(),
            writing: ui().writing(thread),
            caret: signal(0),
            at: signal(0),
            recording: signal(None),
            once: signal(false),
            picker: signal(false),
            tab: signal(PickerTab::Emoji),
            query: signal(String::new()),
        };
        PENS.with(|pens| pens.borrow_mut().push(pen));
        // What is being written is kept when the chat is left, and the microphone is turned off.
        on_cleanup(move || {
            PENS.with(|pens| {
                let mut pens = pens.borrow_mut();
                if let Some(at) = pens.iter().position(|open| open.recording == pen.recording) {
                    pens.remove(at);
                }
            });
            if RECORDING.get() == Some(thread) {
                RECORDING.set(None);
                host().record_stop(false, Box::new(|_| {}));
            }
            if pen.writing.is_alive() {
                let (text, reply, edit) = pen.writing.with_untracked(|w| (w.text.clone(), w.reply.as_ref().map(|m| m.id), w.edit.is_some()));
                if !edit {
                    after(Duration::ZERO, move || client().save_draft(thread, &text, reply));
                }
            }
        });
        pen
    });
    let p = theme().palette();
    let filming = use_memo(move || films_in(thread).is_some());
    let recording = pen.recording.with(Option::is_some) || filming.get();
    rsx! {
        Border {
            background: color(p.composer_bg),
            border_brush: color(p.divider),
            border_thickness: (0.0, 1.0, 0.0, 0.0),
            StackPanel {
                Offers { pen }
                BotOffers { thread: pen.thread, writing: pen.writing }
                AboveInput { pen }
                LinkOffer { writing: pen.writing }
                if recording {
                    RecordingBar { pen }
                } else {
                    InputRow { pen, hint }
                }
                if pen.picker.get() {
                    Picker { pen }
                } else {
                    ReplyKeyboard { thread }
                }
            }
        }
    }
}

/// The message that is answered or changed.
#[component(rerender)]
fn AboveInput(pen: Pen) -> Element {
    let p = theme().palette();
    let shown = use_memo(move || {
        pen.writing.with(|writing| {
            let message = writing.edit.as_ref().or(writing.reply.as_ref())?;
            let editing = writing.edit.is_some();
            let text = if writing.quote.is_empty() { message.summary() } else { format!("\u{201c}{}\u{201d}", writing.quote) };
            Some((editing, message.peer, message.key(), message.id, text))
        })
    });
    let Some((editing, peer, key, id, text)) = shown.get() else { return border().into_element() };
    let sender = client().read(Part::CHATS, |store| store.message(peer, id).map(|message| store.sender_name(&message)).unwrap_or_default());
    let title = if editing { "Edit message".to_string() } else { format!("Reply to {sender}") };
    let close = act(move || {
        pen.writing.update(|writing| {
            if writing.edit.take().is_some() {
                writing.text.clear();
                writing.version += 1;
            }
            writing.reply = None;
            writing.quote.clear();
        });
    });
    rsx! {
        Grid {
            column_definitions: "Auto,*,Auto",
            with(|bar| motion::comes_and_goes(bar, Way::Rise)),
            margin: (14.0, 8.0, 8.0, 0.0),
            height: room(40.0, &[Font::BODY, Font::CAPTION]),
            Icon { path: if editing { icons::EDIT } else { icons::REPLY }, size: 21.0, color: p.accent }
            Button {
                Grid.column: 1,
                class: "veil",
                margin: (12.0, 0.0),
                horizontal_alignment: HorizontalAlignment::Stretch,
                horizontal_content_alignment: HorizontalAlignment::Stretch,
                on_click: move |_| ui().open_message(key, id),
                Border {
                    border_brush: color(p.accent),
                    border_thickness: (2.5, 0.0, 0.0, 0.0),
                    padding: (10.0, 0.0),
                    StackPanel {
                        spacing: 2.0,
                        { strong(title, Font::CAPTION + 0.5, p.accent_light).horizontal_alignment(HorizontalAlignment::Left) }
                        { line(text, Font::BODY - 0.5, p.text_secondary).horizontal_alignment(HorizontalAlignment::Left) }
                    }
                }
            }
            Decorator { Grid.column: 2, IconButton { icon: icons::CLOSE, tip: "Cancel", glyph_size: 17.0, press: close } }
        }
    }
}

/// Completes commands, names and emoji.
#[component(rerender)]
fn Offers(pen: Pen) -> Element {
    let p = theme().palette();
    let list = use_memo(move || {
        let caret = pen.caret.get();
        let text = pen.writing.with(|writing| writing.text.clone());
        client().read(Part::CHATS, |store| find_offers(store, pen.thread, &text, caret))
    });
    let list = list.get();
    if list.is_empty() {
        return border().into_element();
    }
    let at = pen.at.get().min(list.len() - 1);
    let rows: Vec<Element> = list
        .into_iter()
        .enumerate()
        .map(|(index, offer)| {
            let (first, second, peer) = match &offer {
                Offer::Command(command) => (format!("/{}", command.command), command.description.clone(), None),
                Offer::Person(peer, name) => {
                    let username = client().store.borrow().users.get(&peer.bare()).map(|user| user.username.clone()).unwrap_or_default();
                    (name.clone(), if username.is_empty() { String::new() } else { format!("@{username}") }, Some(*peer))
                }
                Offer::Emoji(emoji, name) => (emoji.clone(), name.clone(), None),
            };
            rsx! {
                Button {
                    // The picture belongs to who is offered, and not to the place in the list.
                    key: format!("{index}:{first}:{second}"),
                    class: "row",
                    height: room(38.0, &[Font::BODY]),
                    corner_radius: Radius::CONTROL,
                    background: color(if index == at { p.accent_subtle } else { 0 }),
                    on_click: move |_| pen.accept(&offer),
                    StackPanel {
                        orientation: Orientation::Horizontal,
                        spacing: 10.0,
                        margin: (10.0, 0.0),
                        if let Some(peer) = peer {
                            PeerFace { peer, size: 26.0 }
                        }
                        { strong(first, Font::BODY, p.text_primary) }
                        { line(second, Font::CAPTION + 0.5, p.text_secondary) }
                    }
                }
            }
        })
        .collect();
    rsx! {
        ScrollViewer {
            with(|offers| motion::comes_and_goes(offers, Way::Rise)),
            max_height: 230.0,
            horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
            StackPanel { margin: 6.0, { in_order(rows) } }
        }
    }
}

#[component(rerender)]
fn InputRow(pen: Pen, hint: String) -> Element {
    let (empty, editing) = {
        let state = use_memo(move || pen.writing.with(|writing| (writing.text.trim().is_empty(), writing.edit.is_some())));
        state.get()
    };
    let size = client().settings.with(|settings| settings.text_size as f64);
    let bot = use_memo(move || {
        client().read(Part::CHATS, |store| {
            let chat = store.chats.get(&pen.thread.peer);
            let user = store.users.get(&pen.thread.peer.bare()).filter(|_| pen.thread.peer.is_user());
            chat.is_some_and(|chat| !chat.commands.is_empty()) || user.is_some_and(|user| !user.commands.is_empty())
        })
    });
    let page = use_memo(move || {
        client().read(Part::CHATS, |store| {
            store.users.get(&pen.thread.peer.bare()).filter(|_| pen.thread.peer.is_user()).and_then(|user| user.menu.clone())
        })
    });
    let version = use_memo(move || pen.writing.with(|writing| writing.version));
    // Text that came from elsewhere, such as a message to edit, goes into the input.
    use_effect_with(version.get(), move |_| {
        if let Some(input) = pen.input.get() {
            let text = pen.text();
            let end = utf16_len(&text);
            if input.text().unwrap_or_default() != text {
                input.set_text(Some(&text));
                input.set_caret_index(end as i32);
                pen.caret.set_if_changed(end);
            }
            if version.get_untracked() > 0 && types_at_once() {
                input.focus();
            }
        }
    });
    let input = text_box()
        .class("bare")
        .node_ref(pen.input)
        .text(pen.text())
        .placeholder_text(hint)
        .accepts_return(true)
        .text_wrapping(TextWrapping::Wrap)
        .font_size(size)
        .min_height(38.0)
        .max_height(210.0)
        .padding((0.0, 9.0))
        .vertical_alignment(VerticalAlignment::Center)
        .vertical_content_alignment(VerticalAlignment::Center)
        .on_text_changed(move |_| {
            let Some(input) = pen.input.get() else { return };
            let text = input.text().unwrap_or_default();
            if pen.writing.with_untracked(|writing| writing.text != text) {
                if !text.is_empty() {
                    client().writing(pen.thread);
                }
                pen.writing.update(|writing| writing.text = text);
            }
            pen.caret.set_if_changed(input.caret_index().max(0) as usize);
            pen.at.set_if_changed(0);
        })
        .on_got_focus(move |_| {
            if ui().is_phone() {
                pen.picker.set_if_changed(false);
            }
            if let Some(input) = pen.input.get() {
                // A phone has a button for that, and Enter starts a line.
                let sends = client().settings.with_untracked(|settings| settings.enter_sends) && !ui().is_phone();
                crate::keyboard::enter_sends(&input, sends);
            }
        })
        .with(move |input| {
            // Keys are looked at before the input uses them.
            let _ = input.add_handler_with(
                ferroui_base::input::InputElement::key_down_event(),
                move |_: &ferroui_base::interactivity::Interactive, e: &ferroui_base::input::KeyEventArgs| key_down(pen, e),
                ferroui_base::interactivity::RoutingStrategies::TUNNEL,
                false,
            );
            if types_at_once() {
                focus_soon(input);
            }
        });
    let send_button: NodeRef<Border> = use_hook(NodeRef::new);
    let speaker = use_memo(move || {
        client().read(Part::CHATS, |store| {
            let chat = store.chats.get(&pen.thread.peer).filter(|chat| chat.send_as.len() > 1)?;
            Some(chat.writes_as.unwrap_or_else(|| store.self_peer()))
        })
    });
    let films = can_film() && (ui().films.get() || !host().can_record());
    let records = empty && !editing && (films || host().can_record());
    let picker = pen.picker.get();
    rsx! {
        Grid {
            column_definitions: "Auto,Auto,*,Auto,Auto",
            margin: (8.0, 5.0),
            StackPanel {
                orientation: Orientation::Horizontal,
                vertical_alignment: VerticalAlignment::Bottom,
                margin: (0.0, 1.0),
                if let Some(speaker) = speaker.get() {
                    SpeakerButton { key: speaker.0, peer: pen.thread.peer, speaker }
                }
                MenuButton {
                    icon: icons::ATTACH,
                    tip: "Attach",
                    size: 38.0,
                    above: true,
                    entries: Rc::new(move || attach_menu(pen.thread)) as Rc<dyn Fn() -> Vec<Entry>>,
                }
            }
            if let Some(menu) = page.get().filter(|_| empty && !editing) {
                Decorator {
                    Grid.column: 1,
                    vertical_alignment: VerticalAlignment::Bottom,
                    margin: (2.0, 4.0),
                    MenuPageButton { peer: pen.thread.peer, menu, narrow: ui().is_phone() }
                }
            } else if bot.get() && empty {
                Decorator {
                    Grid.column: 1,
                    vertical_alignment: VerticalAlignment::Bottom,
                    margin: (0.0, 1.0),
                    IconButton { icon: icons::HASH, tip: "Commands", size: 38.0, press: act(move || pen.put("/".into(), 1)) }
                }
            }
            { input.grid_column(2).margin((8.0, 0.0)) }
            Decorator {
                Grid.column: 3,
                vertical_alignment: VerticalAlignment::Bottom,
                margin: (0.0, 1.0),
                IconButton {
                    icon: if picker { icons::KEYBOARD } else { icons::SMILE },
                    tip: "Emoji, stickers and GIFs",
                    size: 38.0,
                    active: picker,
                    press: act(move || pen.picker.update(|open| *open = !*open)),
                }
            }
            Border {
                Grid.column: 4,
                node_ref(send_button),
                vertical_alignment: VerticalAlignment::Bottom,
                margin: (2.0, 1.0, 0.0, 1.0),
                on_context_requested: move |e| {
                    e.set_handled(true);
                    if let Some(button) = send_button.get().filter(|_| records && can_film() && host().can_record()) {
                        // It goes on with what was chosen last.
                        let choose = move |films: bool| {
                            ui().films.set_if_changed(films);
                            record(pen);
                        };
                        show_menu(&button.upcast(), false, vec![
                            entry(icons::MICROPHONE, "Record voice message", move || choose(false)),
                            entry(icons::FILM, "Record video message", move || choose(true)),
                        ]);
                        return;
                    }
                    if empty || editing {
                        return;
                    }
                    if let Some(button) = send_button.get() {
                        let mut entries = vec![
                            entry(icons::BELL_OFF, "Send without sound", move || pen.send(true, None)),
                            entry(icons::CLOCK, "Schedule message", move || {
                                ui().show(Dialog::Schedule { key: pen.thread, text: pen.text() });
                            }),
                        ];
                        // Effects are for two.
                        if pen.thread.peer.is_user() && pen.thread.peer != client().store.borrow().self_peer() {
                            entries.push(entry(icons::STAR, "Send with an effect", move || {
                                ui().show(Dialog::Effect { key: pen.thread, text: pen.text() });
                            }));
                        }
                        show_menu(&button.upcast(), false, entries);
                    }
                },
                // One button, whose icon changes with what it does.
                IconButton {
                    icon: if records { if films { icons::FILM } else { icons::MICROPHONE } } else if editing { icons::CHECK } else { icons::SEND },
                    tip: match (records, films) {
                        (true, true) => "Record video message (right-click for voice)",
                        (true, false) if can_film() => "Record voice message (right-click for video)",
                        (true, false) => "Record voice message",
                        _ if editing => "Save",
                        _ => "Send (right-click for options)",
                    },
                    size: 38.0,
                    glyph_size: if records { 20.0 } else { 22.0 },
                    active: !empty || editing,
                    press: act(move || if records { record(pen) } else { pen.send(false, None) }),
                }
            }
        }
    }
}

/// Who the user writes as in a group, and a way to change it.
#[component(rerender)]
fn SpeakerButton(peer: PeerId, speaker: PeerId) -> Element {
    let place: NodeRef<Border> = use_hook(NodeRef::new);
    let choose = move || {
        let (me, list) = {
            let client = client();
            let store = client.store.borrow();
            let names = |who: &PeerId| (*who, store.peer_name(*who));
            (store.self_peer(), store.chats.get(&peer).map(|chat| chat.send_as.iter().map(names).collect::<Vec<_>>()).unwrap_or_default())
        };
        let entries = list
            .into_iter()
            .map(|(who, name)| {
                let name = if who == me { format!("{name} (you)") } else { name };
                check(name, who == speaker, move || client().write_as(peer, who))
            })
            .collect();
        if let Some(place) = place.get() {
            show_menu(&place.upcast(), true, entries);
        }
    };
    rsx! {
        Border {
            node_ref(place),
            vertical_alignment: VerticalAlignment::Center,
            margin: (4.0, 0.0, 2.0, 0.0),
            Button {
                class: "plain",
                width: 32.0,
                height: 32.0,
                min_width: 0.0,
                min_height: 0.0,
                padding: 0.0,
                corner_radius: 16.0,
                ToolTip.tip: "Choose who you write as",
                AutomationProperties.name: "Choose who you write as",
                on_click: move |_| choose(),
                PeerFace { peer: speaker, size: 30.0, own: true }
            }
        }
    }
}

fn key_down(pen: Pen, e: &ferroui_base::input::KeyEventArgs) {
    let modifiers = e.key_modifiers;
    let control = modifiers.contains(KeyModifiers::CONTROL) || modifiers.contains(KeyModifiers::META);
    let shift = modifiers.contains(KeyModifiers::SHIFT);
    if modifiers.contains(KeyModifiers::ALT) && matches!(e.key, KeyName::Up | KeyName::Down) {
        // These lead to the other chats.
        return;
    }
    let list = untrack(|| {
        let text = pen.text();
        client().store.borrow().chats.get(&pen.thread.peer)?;
        Some(find_offers(&client().store.borrow(), pen.thread, &text, pen.caret.get()))
    })
    .unwrap_or_default();
    let choosing = !list.is_empty();
    let handled = match e.key {
        KeyName::Up if choosing => {
            pen.at.update(|at| *at = at.checked_sub(1).unwrap_or(list.len() - 1));
            true
        }
        KeyName::Down if choosing => {
            pen.at.update(|at| *at = (*at + 1) % list.len());
            true
        }
        KeyName::Tab | KeyName::Enter if choosing && !shift && !control => {
            pen.accept(&list[pen.at.get_untracked().min(list.len() - 1)]);
            true
        }
        KeyName::Enter => {
            if sends(e.key_modifiers) {
                pen.send(false, None);
                true
            } else {
                false
            }
        }
        KeyName::Escape => {
            if pen.picker.get_untracked() {
                pen.picker.set(false);
                true
            } else if pen.writing.with_untracked(|writing| writing.edit.is_some() || writing.reply.is_some()) {
                pen.writing.update(|writing| {
                    if writing.edit.take().is_some() {
                        writing.text.clear();
                        writing.version += 1;
                    }
                    writing.reply = None;
                    writing.quote.clear();
                });
                true
            } else {
                false
            }
        }
        KeyName::Up if !control && pen.text().is_empty() => {
            let last = {
                let client = client();
                let store = client.store.borrow();
                store.thread(pen.thread).and_then(|thread| {
                    thread.messages.values().rev().take(30).find(|message| message.outgoing && client.can_edit(message)).cloned()
                })
            };
            if let Some(last) = last {
                ui().edit(pen.thread, &last);
                true
            } else {
                false
            }
        }
        KeyName::End if !shift && (control || pen.text().is_empty()) => {
            crate::message_list::show_end(pen.thread);
            true
        }
        KeyName::PageUp | KeyName::PageDown => crate::message_list::turn_page(pen.thread, e.key == KeyName::PageUp),
        // With Command these go through the text, where there is one.
        KeyName::Up | KeyName::Down if modifiers.contains(KeyModifiers::CONTROL) || (control && pen.text().is_empty()) => {
            pen.reply_beside(e.key == KeyName::Up);
            true
        }
        KeyName::B if control => {
            pen.wrap("**", "**");
            true
        }
        KeyName::I if control => {
            pen.wrap("__", "__");
            true
        }
        KeyName::M if control && shift => {
            pen.wrap("`", "`");
            true
        }
        KeyName::X if control && shift => {
            pen.wrap("~~", "~~");
            true
        }
        KeyName::P if control && shift => {
            pen.wrap("||", "||");
            true
        }
        KeyName::K if control && shift => {
            pen.wrap("[", "](https://)");
            true
        }
        _ => false,
    };
    if handled {
        e.set_handled(true);
    }
}

// ---- Voice and video messages ---------------------------------------------------------------

/// The video message that is made in a chat.
fn films_in(thread: ThreadKey) -> Option<Filming> {
    ui().filming.get().filter(|filming| filming.thread == thread)
}

fn record(pen: Pen) {
    pen.once.set_if_changed(false);
    if can_film() && (ui().films.get_untracked() || !host().can_record()) {
        return round::begin(pen.thread);
    }
    ui().stop_playing();
    RECORDING.set(Some(pen.thread));
    pen.recording.set(Some((0.0, 0.0)));
    host().record_start(
        Box::new(move |seconds, level| {
            if pen.recording.is_alive() && pen.recording.with_untracked(Option::is_some) {
                pen.recording.set(Some((seconds, level)));
            }
        }),
        Box::new(move |error| {
            RECORDING.set(None);
            if pen.recording.is_alive() {
                pen.recording.set(None);
            }
            client().complain(error);
        }),
    );
}

fn finish_recording(pen: Pen, keep: bool) {
    let options = SendOptions { lasts: pen.once.get_untracked().then_some(Lasts::Once), ..pen.options() };
    if untrack(|| films_in(pen.thread)).is_some() {
        if !keep {
            return round::cancel();
        }
        return round::finish(move |film| {
            client().send_round(pen.thread, film.file, film.still, options);
            pen.forget_reply();
            show_end(pen.thread);
        });
    }
    let sent = Rc::new(Cell::new(false));
    RECORDING.set(None);
    host().record_stop(keep, Box::new(move |recording: Option<Recording>| {
        if sent.replace(true) {
            return;
        }
        if let Some(recording) = recording.filter(|recording| keep && recording.duration > 0.4) {
            client().send_voice(pen.thread, recording, options);
            pen.forget_reply();
            show_end(pen.thread);
        }
    }));
    pen.recording.set(None);
}

#[component(rerender)]
fn RecordingBar(pen: Pen) -> Element {
    let p = theme().palette();
    let film = films_in(pen.thread);
    let (seconds, level) = pen.recording.get().unwrap_or_default();
    let seconds = film.map_or(seconds, |film| f64::from(film.seconds));
    let dot = 10.0 + level.clamp(0.0, 1.0) * 10.0;
    let text = match film.map(|film| film.step) {
        Some(Step::Opening) => "Turning the camera on",
        None | Some(Step::Running) if ui().is_phone() => "Recording",
        None => "Recording voice message",
        Some(Step::Running) => "Recording video message",
        Some(Step::Full) => "This is as long as it can be",
    };
    rsx! {
        Grid {
            with(|bar| motion::arrives(bar, Way::Fade)),
            column_definitions: "Auto,Auto,*,Auto,Auto,Auto",
            margin: (8.0, 5.0),
            height: room(40.0, &[Font::BODY]),
            Border {
                width: 38.0,
                if film.is_none_or(|film| film.step != Step::Full) {
                    Border { with(|point| motion::breathes(point)), width: dot, height: dot, corner_radius: dot / 2.0, background: color(p.danger), horizontal_alignment: HorizontalAlignment::Center, vertical_alignment: VerticalAlignment::Center }
                }
            }
            { strong(time::duration(seconds), Font::BODY, p.text_primary).grid_column(1).margin((6.0, 0.0)) }
            { line(text, Font::CAPTION + 0.5, p.text_secondary).grid_column(2).margin((8.0, 0.0)) }
            if can_pass(pen.thread.peer) {
                Decorator { Grid.column: 3, vertical_alignment: VerticalAlignment::Center, OnceSwitch { on: pen.once } }
            }
            Decorator {
                Grid.column: 4,
                WordButton { text: "Cancel", look: "link", press: act(move || finish_recording(pen, false)) }
            }
            Decorator {
                Grid.column: 5,
                margin: (6.0, 0.0, 0.0, 0.0),
                IconButton { icon: icons::SEND, tip: "Send", size: 38.0, glyph_size: 22.0, active: true, press: act(move || finish_recording(pen, true)) }
            }
        }
    }
}

// ---- The keyboard of a bot ------------------------------------------------------------------

#[component(rerender)]
fn ReplyKeyboard(thread: ThreadKey) -> Element {
    let p = theme().palette();
    let keyboard = use_memo(move || {
        client().read(Part::MESSAGES, |store| {
            let known = store.thread(thread)?;
            let message = known.messages.values().rev().find(|message| {
                !message.outgoing && matches!(message.keyboard, Some(Keyboard::Reply { .. } | Keyboard::Hide))
            })?;
            let Some(Keyboard::Reply { rows, one_time, .. }) = &message.keyboard else { return None };
            let used = *one_time && known.messages.range(message.id..).any(|(_, later)| later.outgoing);
            (!used).then(|| (message.clone(), rows.clone()))
        })
    });
    let hidden = use_signal(|| None::<MessageId>);
    let Some((message, rows)) = keyboard.get() else { return border().into_element() };
    let id = message.id;
    if hidden.get() == Some(id) {
        return rsx! {
            Decorator {
                horizontal_alignment: HorizontalAlignment::Center,
                margin: (0.0, 0.0, 0.0, 6.0),
                WordButton { text: "Show bot keyboard", icon: icons::KEYBOARD, look: "link", press: act(move || hidden.set(None)) }
            }
        };
    }
    let rows: Vec<Element> = rows
        .into_iter()
        .map(|row| {
            let count = row.len() as i32;
            let buttons: Vec<Element> = row
                .into_iter()
                .map(|button| {
                    let message = message.clone();
                    let text = button.text.clone();
                    rsx! {
                        Button {
                            class: "soft",
                            min_height: 38.0,
                            corner_radius: Radius::CONTROL,
                            horizontal_alignment: HorizontalAlignment::Stretch,
                            on_click: move |_| press_button(thread, Some(&message), &button),
                            { strong(text, Font::BODY - 0.5, p.accent_light) }
                        }
                    }
                })
                .collect();
            uniform_grid().rows(1).columns(count).column_spacing(5.0).children(in_order(buttons)).into_element()
        })
        .collect();
    rsx! {
        ScrollViewer {
            with(|keys| motion::comes_and_goes(keys, Way::Rise)),
            max_height: 220.0,
            horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
            StackPanel {
                margin: (10.0, 0.0, 10.0, 10.0),
                spacing: 5.0,
                { in_order(rows) }
                WordButton { text: "Hide keyboard", look: "link", press: act(move || hidden.set(Some(id))) }
            }
        }
    }
}

// ---- Emoji, stickers, GIFs ------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PickerTab {
    Emoji,
    Stickers,
    Gifs,
}

#[component(rerender)]
fn Picker(pen: Pen) -> Element {
    let p = theme().palette();
    let (tab, query) = (pen.tab, pen.query);
    use_hook(|| client().load_stickers());
    let now = tab.get();
    // A phone has no room for the search beside the tabs.
    let phone = ui().is_phone();
    let tabs: Vec<Element> = [(PickerTab::Emoji, icons::SMILE, "Emoji"), (PickerTab::Stickers, icons::STICKER, "Stickers"), (PickerTab::Gifs, icons::GIF, "GIFs")]
        .into_iter()
        .map(|(kind, icon, word)| {
            rsx! {
                Button {
                    key: word,
                    class: "plain",
                    corner_radius: 15.0,
                    padding: (12.0, 5.0),
                    background: color(if now == kind { p.accent_subtle } else { 0 }),
                    on_click: move |_| {
                        if tab.get_untracked() != kind {
                            query.set(String::new());
                            tab.set(kind);
                        }
                    },
                    StackPanel {
                        orientation: Orientation::Horizontal,
                        spacing: 7.0,
                        Icon { path: icon, size: 17.0, color: if now == kind { p.accent } else { p.text_secondary } }
                        { strong(word, Font::CAPTION + 0.5, if now == kind { p.accent_light } else { p.text_secondary }) }
                    }
                }
            }
        })
        .collect();
    rsx! {
        Border {
            with(|picker| motion::comes_and_goes(picker, Way::Rise)),
            height: if phone { 332.0 } else { 300.0 },
            border_brush: color(p.divider),
            border_thickness: (0.0, 1.0, 0.0, 0.0),
            Grid {
                row_definitions: "Auto,*",
                Grid {
                    column_definitions: if phone { "*" } else { "Auto,*" },
                    row_definitions: "Auto,Auto",
                    margin: (10.0, 8.0, 12.0, 6.0),
                    StackPanel {
                        orientation: Orientation::Horizontal,
                        spacing: 4.0,
                        horizontal_alignment: if phone { HorizontalAlignment::Center } else { HorizontalAlignment::Left },
                        { in_order(tabs) }
                    }
                    if now != PickerTab::Gifs {
                        Decorator {
                            Grid.column: if phone { 0 } else { 1 },
                            Grid.row: if phone { 1 } else { 0 },
                            max_width: if phone { f64::INFINITY } else { 300.0 },
                            margin: if phone { (0.0, 8.0, 0.0, 0.0) } else { (12.0, 0.0, 0.0, 0.0) },
                            horizontal_alignment: HorizontalAlignment::Stretch,
                            SearchField { key: (now == PickerTab::Emoji) as i32, value: query, hint: if now == PickerTab::Emoji { "Search emoji" } else { "Search stickers" } }
                        }
                    }
                }
                Decorator {
                    Grid.row: 1,
                    if now == PickerTab::Emoji {
                        EmojiPage { query, pick: Pick(Rc::new(move |emoji| {
                            client().set(|settings| settings.use_emoji(emoji));
                            pen.insert(emoji);
                        })) }
                    } else if now == PickerTab::Stickers {
                        if query.with(|query| query.trim().is_empty()) {
                            StickerPage { pen }
                        } else {
                            FoundStickers { pen, query }
                        }
                    } else {
                        GifPage { pen }
                    }
                }
            }
        }
    }
}

/// What a press on an emoji does.
#[derive(Clone)]
pub struct Pick(pub Rc<dyn Fn(&str)>);

impl PartialEq for Pick {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

/// All emoji in their groups, or the ones a search finds.
#[component(rerender)]
pub fn EmojiPage(query: Signal<String>, pick: Pick) -> Element {
    const CELL: f64 = 40.0;
    let p = theme().palette();
    let width = use_signal(|| 360.0_f64);
    let recent = client().settings.with(|settings| settings.recent_emoji.clone());
    let words = query.get();
    let columns = ((width.get() - 24.0) / CELL).floor().max(4.0) as usize;
    let wide = ((width.get() - 20.0) / columns as f64).floor().clamp(CELL, CELL * 1.5);
    // The rows: a title, or emoji side by side.
    let mut rows: Vec<Result<&'static str, Vec<String>>> = Vec::new();
    let mut add = |title: &'static str, list: Vec<String>| {
        if !list.is_empty() {
            rows.push(Ok(title));
            rows.extend(list.chunks(columns).map(|part| Err(part.to_vec())));
        }
    };
    if words.trim().is_empty() {
        add("Recently used", recent);
        for group in emoji::groups().iter() {
            add(group.title, group.emoji.iter().map(|emoji| emoji.text.to_string()).collect());
        }
    } else {
        add("Search results", emoji::search(&words, 120).into_iter().map(|emoji| emoji.text.to_string()).collect());
    }
    if rows.is_empty() {
        return rsx! { Empty { icon: icons::SMILE, title: "No emoji found" } };
    }
    let count = rows.len();
    let row = RowMaker(Rc::new(move |index| {
        let element = match &rows[index] {
            Ok(title) => strong(*title, Font::CAPTION, p.text_secondary).margin((14.0, 0.0)).into_element(),
            Err(list) => {
                let cells: Vec<Element> = list
                    .iter()
                    .map(|emoji| {
                        let (pick, text) = (pick.clone(), emoji.clone());
                        rsx! {
                            Button {
                                class: "plain",
                                width: wide,
                                height: CELL,
                                min_width: 0.0,
                                min_height: 0.0,
                                padding: 0.0,
                                corner_radius: Radius::CONTROL,
                                on_click: move |_| (pick.0)(&text),
                                { line(emoji.clone(), 24.0, p.text_primary).horizontal_alignment(HorizontalAlignment::Center) }
                            }
                        }
                    })
                    .collect();
                stack_panel().orientation(Orientation::Horizontal).margin((10.0, 0.0)).children(in_order(cells)).into_element()
            }
        };
        (Key::from(format!("{columns}:{wide}:{index}")), element)
    }));
    rsx! {
        Border {
            on_size_changed: move |e| width.set_if_changed(e.new_size().width),
            Rows { count, row_height: CELL, row, end_space: 8.0 }
        }
    }
}

fn send_document(pen: Pen, document: &Document) {
    client().send_document(pen.thread, document, pen.options());
    pen.writing.update(|writing| {
        writing.reply = None;
        writing.quote.clear();
    });
    if ui().is_phone() {
        pen.picker.set(false);
    }
    show_end(pen.thread);
}

#[component(rerender)]
fn StickerPage(pen: Pen) -> Element {
    const CELL: f64 = 84.0;
    let p = theme().palette();
    let scroll: NodeRef<ferroui_controls::ScrollViewer> = use_hook(NodeRef::new);
    let width = use_signal(|| 360.0_f64);
    let (favorites, recent, sets) =
        client().read(Part::ACCOUNT, |store| (store.favorite_stickers.clone(), store.recent_stickers.clone(), store.sticker_sets.clone()));
    let columns = ((width.get() - 20.0) / CELL).floor().max(3.0) as usize;
    let wide = ((width.get() - 20.0) / columns as f64).floor().clamp(CELL, CELL * 1.3);
    for set in sets.iter().filter(|set| !set.loaded).take(6) {
        client().load_sticker_set(set.id, set.access_hash, |_, _| {});
    }
    enum Line {
        Title(String),
        Stickers(Vec<Document>),
    }
    let mut rows: Vec<Line> = Vec::new();
    let mut add = |title: &str, list: &[Document]| {
        if !list.is_empty() {
            rows.push(Line::Title(title.to_string()));
            rows.extend(list.chunks(columns).map(|part| Line::Stickers(part.to_vec())));
        }
    };
    add("Favorites", &favorites);
    add("Recently used", &recent);
    for set in &sets {
        add(&set.title, &set.stickers);
    }
    if rows.is_empty() {
        return rsx! {
            Empty {
                icon: icons::STICKER,
                title: "No stickers yet",
                text: "Press a sticker in a chat to add its set.",
            }
        };
    }
    let children: Vec<Element> = rows
        .into_iter()
        .map(|row| match row {
            Line::Title(title) => strong(title, Font::CAPTION, p.text_secondary).margin((8.0, 8.0, 8.0, 4.0)).into_element(),
            Line::Stickers(list) => {
                let cells: Vec<Element> = list
                    .into_iter()
                    .map(|document| {
                        let (sticker, kept) = (document.clone(), document.clone());
                        rsx! {
                            Button {
                                key: document.id,
                                class: "plain",
                                AutomationProperties.name: document.spoken(),
                                on_context_requested: move |e| {
                                    e.set_handled(true);
                                    if let Some(scroll) = scroll.get() {
                                        show_menu(&scroll.upcast(), true, vec![crate::bubble::favorite_entry(&kept)]);
                                    }
                                },
                                width: wide,
                                height: wide,
                                padding: 0.0,
                                corner_radius: Radius::SURFACE,
                                on_click: move |_| send_document(pen, &sticker),
                                StickerPart { document: document.clone(), size: wide - 14.0 }
                            }
                        }
                    })
                    .collect();
                stack_panel().orientation(Orientation::Horizontal).children(in_order(cells)).into_element()
            }
        })
        .collect();
    rsx! {
        ScrollViewer {
            node_ref(scroll),
            horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
            on_size_changed: move |e| width.set_if_changed(e.new_size().width),
            StackPanel {
                margin: (10.0, 0.0, 10.0, 10.0),
                { in_order(children) }
                PopularSets {}
            }
        }
    }
}

/// A set that can be added, with its first stickers.
#[component(rerender)]
fn SetRow(set: StickerSet) -> Element {
    let p = theme().palette();
    let (id, hash) = (set.id, set.access_hash);
    let installed = client().read(Part::ACCOUNT, |store| store.sticker_sets.iter().any(|known| known.id == id));
    let first: Vec<Element> = set
        .stickers
        .iter()
        .take(5)
        .map(|document| rsx! { Decorator { key: document.id, margin: (0.0, 0.0, 6.0, 0.0), StickerPart { document: document.clone(), size: 52.0 } } })
        .collect();
    let count = set.count.max(set.stickers.len() as i32);
    let title = set.title.clone();
    rsx! {
        Button {
            class: "row",
            corner_radius: Radius::SURFACE,
            on_click: move |_| ui().show(Dialog::Stickers { id, access_hash: hash }),
            Grid {
                column_definitions: "*,Auto",
                row_definitions: "Auto,Auto",
                margin: (8.0, 8.0),
                StackPanel {
                    spacing: 2.0,
                    { strong(title, Font::BODY, p.text_primary).horizontal_alignment(HorizontalAlignment::Left) }
                    { line(format!("{count} stickers"), Font::CAPTION, p.text_secondary).horizontal_alignment(HorizontalAlignment::Left) }
                }
                Decorator {
                    Grid.column: 1,
                    WordButton {
                        text: if installed { "Added" } else { "Add" },
                        look: if installed { "plain" } else { "soft" },
                        enabled: !installed,
                        press: act(move || {
                            // The whole set comes before it is added.
                            client().load_sticker_set(id, hash, |set, installed| {
                                if !installed {
                                    client().install_sticker_set(&set, true);
                                }
                            });
                        }),
                    }
                }
                StackPanel { Grid.row: 1, Grid.column_span: 2, orientation: Orientation::Horizontal, margin: (0.0, 8.0, 0.0, 0.0), { in_order(first) } }
            }
        }
    }
}

/// The sets many people use, below the ones of the user.
#[component(rerender)]
fn PopularSets() -> Element {
    let p = theme().palette();
    let sets = use_signal(Vec::<StickerSet>::new);
    use_hook(move || {
        client().find_sticker_sets("", move |found| {
            if sets.is_alive() {
                sets.set(found);
            }
        });
    });
    let own: Vec<i64> = client().read(Part::ACCOUNT, |store| store.sticker_sets.iter().map(|set| set.id).collect());
    let rows: Vec<Element> = sets
        .get()
        .into_iter()
        .filter(|set| !own.contains(&set.id))
        .take(12)
        .map(|set| rsx! { SetRow { key: set.id, set } })
        .collect();
    if rows.is_empty() {
        return border().into_element();
    }
    rsx! {
        StackPanel {
            { strong("Popular now", Font::CAPTION, p.text_secondary).margin((8.0, 14.0, 8.0, 4.0)) }
            { in_order(rows) }
        }
    }
}

/// What a search finds: the stickers of an emoji, or sets by their names.
#[component(rerender)]
fn FoundStickers(pen: Pen, query: Signal<String>) -> Element {
    let found = use_signal(|| None::<(Vec<Document>, Vec<StickerSet>)>);
    use_effect_with(query.get(), move |words: &String| {
        let words = words.trim().to_string();
        after(Duration::from_millis(300), move || {
            let current = |query: Signal<String>, words: &str| query.is_alive() && query.with_untracked(|now| now.trim() == words);
            if !found.is_alive() || !current(query, &words) {
                return;
            }
            let asked = words.clone();
            let take = move |stickers: Vec<Document>, sets: Vec<StickerSet>| {
                if found.is_alive() && current(query, &asked) {
                    found.set(Some((stickers, sets)));
                }
            };
            match ferrogram_core::text::only_emoji(&words, 1) {
                Some(_) => client().stickers_of(&words, move |stickers| take(stickers, Vec::new())),
                None => client().find_sticker_sets(&words, move |sets| take(Vec::new(), sets)),
            }
        });
    });
    let Some((stickers, sets)) = found.get() else { return rsx! { Spinner {} } };
    if stickers.is_empty() && sets.is_empty() {
        return rsx! { Empty { icon: icons::STICKER, title: "No stickers found", text: "Try another word, or an emoji." } };
    }
    let cells: Vec<Element> = stickers
        .into_iter()
        .map(|document| {
            let sticker = document.clone();
            rsx! {
                Button {
                    key: document.id,
                    class: "plain",
                    AutomationProperties.name: document.spoken(),
                    width: 84.0,
                    height: 84.0,
                    padding: 0.0,
                    corner_radius: Radius::SURFACE,
                    on_click: move |_| send_document(pen, &sticker),
                    StickerPart { document, size: 70.0 }
                }
            }
        })
        .collect();
    let rows: Vec<Element> = sets.into_iter().map(|set| rsx! { SetRow { key: set.id, set } }).collect();
    rsx! {
        ScrollViewer {
            horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
            StackPanel {
                margin: (10.0, 0.0, 10.0, 10.0),
                WrapPanel { { in_order(cells) } }
                { in_order(rows) }
            }
        }
    }
}

#[component(rerender)]
fn GifPage(pen: Pen) -> Element {
    let gifs = client().read(Part::ACCOUNT, |store| store.saved_gifs.clone());
    if gifs.is_empty() {
        return rsx! {
            Empty { icon: icons::GIF, title: "No saved GIFs", text: "Right-click or hold a GIF in a chat to save it here." }
        };
    }
    let cells: Vec<Element> = gifs
        .into_iter()
        .map(|document| {
            let gif = document.clone();
            let picture = document.thumb.as_ref().and_then(|thumb| ready(&thumb.file, 260));
            let tiny = document.thumb.as_ref().and_then(|thumb| thumb.tiny.as_ref()).map(|tiny| PictureKey::new(tiny, 0));
            let shape = if document.height > 0 { document.width as f64 / document.height as f64 } else { 1.4 };
            rsx! {
                Button {
                    key: document.id,
                    class: "veil",
                    AutomationProperties.name: "GIF",
                    width: (shape * 110.0).clamp(80.0, 220.0),
                    height: 110.0,
                    corner_radius: Radius::CONTROL,
                    on_click: move |_| send_document(pen, &gif),
                    on_context_requested: {
                        let gif = document.clone();
                        move |e| {
                            e.set_handled(true);
                            client().save_gif(&gif, false);
                        }
                    },
                    Picture { source: picture, small: tiny, radius: CornerRadius::uniform(Radius::CONTROL) }
                }
            }
        })
        .collect();
    rsx! {
        ScrollViewer {
            horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
            WrapPanel { margin: (12.0, 0.0, 12.0, 12.0), item_spacing: 5.0, line_spacing: 5.0, { in_order(cells) } }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferrogram_core::Member;

    #[test]
    fn the_word_at_the_caret_is_found() {
        assert_eq!(word_at("hello @ada there", 10), (6, "@ada"));
        assert_eq!(word_at("/start", 6), (0, "/start"));
        assert_eq!(word_at("zwei W\u{f6}rter", 7), (5, "W\u{f6}"));
        assert_eq!(word_at("", 0), (0, ""));
    }

    #[test]
    fn names_and_commands_are_offered() {
        let mut store = Store::default();
        let peer = PeerId::channel(5);
        store.upsert_user(User { id: 7, first_name: "Ada".into(), username: "ada".into(), access_hash: 1, ..User::default() });
        let mut chat = Chat::new(peer, ChatKind::Supergroup, "Group");
        chat.members.push(Member {
            user: 7,
            role: ferrogram_core::MemberRole::Member,
            title: String::new(),
            joined: 0,
            rights: Default::default(),
        });
        chat.commands.push(BotCommand { command: "help".into(), description: "Helps".into() });
        store.upsert_chat(chat, false);
        let key = ThreadKey::chat(peer);
        assert!(matches!(&find_offers(&store, key, "hi @a", 5)[..], [Offer::Person(..)]));
        assert!(matches!(&find_offers(&store, key, "/he", 3)[..], [Offer::Command(_)]));
        assert!(find_offers(&store, key, "say /he", 7).is_empty());
        assert!(!find_offers(&store, key, ":smile", 6).is_empty());
    }
}
