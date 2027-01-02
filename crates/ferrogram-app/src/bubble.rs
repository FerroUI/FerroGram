//! One message in a chat: its bubble, its menu and its buttons.

use crate::common::*;
use crate::media::{inks, is_bare, is_wide, save_document, AlbumPart, LargePictures, MediaPart, ReactionFace};
use crate::effects::{EffectMark, Shown};
use ferrogram_client::WebAppDoor;
use ferrogram_controls::reading::room;
use ferrogram_controls::{clear_selection, selected_text};
use ferrogram_core::{
    emoji, ButtonAction, Keyboard, KeyboardButton, Reaction, ReactionKind, ReplyInfo, RichText, SendState,
};

/// What a row of a chat needs to know about the chat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChatLook {
    pub key: ThreadKey,
    /// Messages carry the name and the picture of their sender.
    pub names: bool,
    pub broadcast: bool,
    pub can_send: bool,
    pub can_pin: bool,
    pub can_delete: bool,
    pub protected: bool,
    /// The widest a message can be.
    pub most: f64,
    pub phone: bool,
}

/// What stands at the end of a message: when it was sent, and whether it arrived.
#[derive(Clone, Debug, PartialEq)]
struct Meta {
    text: String,
    views: String,
    edited: bool,
    pinned: bool,
    silent: bool,
    /// The state of an own message: waiting, sent, read or failed.
    state: Option<SendState>,
    read: bool,
    effect: Option<Shown>,
}

impl Meta {
    fn of(message: &Message, read: bool, broadcast: bool) -> Self {
        let edited = message.edited.is_some();
        let mut text = time::clock(message.date);
        if !message.signature.is_empty() {
            text = format!("{}, {text}", message.signature);
        }
        Self {
            text,
            views: if message.views > 0 { time::compact_count(message.views) } else { String::new() },
            edited,
            pinned: message.pinned,
            silent: message.silent && message.outgoing && !broadcast,
            state: (message.outgoing && !message.scheduled).then_some(message.state),
            read,
            effect: (message.effect != 0).then_some(Shown { effect: message.effect, peer: message.peer, id: message.id, outgoing: message.outgoing }),
        }
    }

    /// The room it needs after the last word of the text.
    fn width(&self) -> f64 {
        let mut width = self.text.chars().count() as f64 * 6.3 + 12.0;
        if self.edited {
            width += 38.0;
        }
        if !self.views.is_empty() {
            width += self.views.chars().count() as f64 * 6.3 + 20.0;
        }
        width += if self.effect.is_some() { 20.0 } else { 0.0 };
        width += if self.pinned { 15.0 } else { 0.0 } + if self.silent { 15.0 } else { 0.0 };
        width + if self.state.is_some() { 19.0 } else { 0.0 }
    }
}

#[component(rerender)]
fn MetaPart(meta: Meta, ink: u32, accent: u32, danger: u32, #[prop(default = false)] pill: bool) -> Element {
    // The clock becomes a tick, and the tick two.
    let mark: NodeRef<ferroui_controls::Decorator> = use_hook(NodeRef::new);
    let last = use_hook(|| Rc::new(std::cell::Cell::new((meta.state, meta.read))));
    if last.replace((meta.state, meta.read)) != (meta.state, meta.read) {
        if let Some(mark) = mark.get() {
            motion::changes(&mark);
        }
    }
    let takes = meta.effect.is_some();
    let row = rsx! {
        StackPanel {
            orientation: Orientation::Horizontal,
            spacing: 3.0,
            horizontal_alignment: HorizontalAlignment::Right,
            vertical_alignment: VerticalAlignment::Bottom,
            // Only the mark of an effect takes presses.
            is_hit_test_visible: meta.effect.is_some(),
            if let Some(shown) = meta.effect {
                EffectMark { shown }
            }
            if meta.pinned {
                Icon { path: icons::PIN, size: 12.0, color: ink }
            }
            if meta.silent {
                Icon { path: icons::BELL_OFF, size: 12.0, color: ink }
            }
            if !meta.views.is_empty() {
                Icon { path: icons::EYE, size: 14.0, color: ink }
                { line(meta.views.clone(), Font::SMALL, ink).margin((0.0, 0.0, 4.0, 0.0)) }
            }
            if meta.edited {
                { line("edited", Font::SMALL, ink).margin((0.0, 0.0, 1.0, 0.0)) }
            }
            { line(meta.text.clone(), Font::SMALL, ink) }
            if let Some(state) = meta.state {
                Decorator {
                    node_ref(mark),
                    Icon {
                        path: match state {
                            SendState::Sending => icons::CLOCK,
                            SendState::Failed => icons::WARNING,
                            SendState::Sent if meta.read => icons::CHECK_TWICE,
                            SendState::Sent => icons::CHECK,
                        },
                        size: if state == SendState::Sending { 12.0 } else { 16.0 },
                        color: if state == SendState::Failed { danger } else { accent },
                    }
                }
            }
        }
    };
    if !pill {
        return row;
    }
    rsx! {
        Border {
            background: color(0x80000000),
            corner_radius: 10.0,
            padding: (7.0, 2.0),
            margin: 7.0,
            is_hit_test_visible: takes,
            horizontal_alignment: HorizontalAlignment::Right,
            vertical_alignment: VerticalAlignment::Bottom,
            { row }
        }
    }
}

/// The message that is answered, above the answer. A press goes to it.
#[component(rerender)]
fn ReplyPart(peer: PeerId, thread: ThreadKey, reply: ReplyInfo, outgoing: bool, #[prop(default = false)] bare: bool) -> Element {
    let theme = theme();
    let mut i = inks(theme, outgoing);
    let (from, id) = (reply.peer.unwrap_or(peer), reply.message);
    let (sender, excerpt, tint, small) = client().read(Part::CHATS.and(Part::MESSAGES), |store| {
        let known = store.message(from, id);
        let sender = match &known {
            Some(message) => store.sender_name(message),
            None => reply.sender.clone(),
        };
        let excerpt = match (&known, reply.quote.is_empty()) {
            (_, false) => reply.quote.clone(),
            (Some(message), true) => message.summary(),
            (None, true) => reply.excerpt.clone(),
        };
        let tint = known.as_ref().and_then(|message| message.sender).map(|sender| store.peer_color(sender));
        let small = known.as_ref().and_then(|message| message.photo()).filter(|photo| !photo.spoiler).and_then(|photo| {
            photo.preview.tiny.as_ref().or(photo.preview.file.bytes()).map(|bytes| PictureKey::new(bytes, 80))
        });
        (sender, excerpt, tint, small)
    });
    let mut ink = match (outgoing, tint) {
        (false, Some(tint)) => theme.peer(tint),
        _ => i.accent,
    };
    if bare {
        let p = theme.palette();
        (i.part, i.text, ink) = (p.service_bg, p.service_text, p.service_text);
    }
    let sender = if sender.is_empty() { "Message".to_string() } else { sender };
    let excerpt = if excerpt.is_empty() { "View message".to_string() } else { excerpt.replace('\n', " ") };
    let quoted = !reply.quote.is_empty();
    let shift = if small.is_some() { 8.0 } else { 0.0 };
    rsx! {
        Button {
            class: "veil",
            corner_radius: Radius::MICRO + 2.0,
            horizontal_alignment: HorizontalAlignment::Stretch,
            horizontal_content_alignment: HorizontalAlignment::Stretch,
            on_click: move |_| ui().open_message(if from == thread.peer { thread } else { ThreadKey::chat(from) }, id),
            Border {
                background: color(i.part),
                border_brush: color(ink),
                border_thickness: (3.0, 0.0, 0.0, 0.0),
                corner_radius: Radius::MICRO + 2.0,
                padding: (8.0, 4.0, 10.0, 5.0),
                Grid {
                    column_definitions: "Auto,*",
                    if let Some(small) = small {
                        Decorator { width: 34.0, height: 34.0, Picture { source: Some(small), radius: CornerRadius::uniform(4.0) } }
                    }
                    StackPanel {
                        Grid.column: 1,
                        margin: (shift, 0.0, 0.0, 0.0),
                        spacing: 1.0,
                        { strong(sender, Font::CAPTION + 0.5, ink).horizontal_alignment(HorizontalAlignment::Left) }
                        if quoted {
                            { words(excerpt, Font::BODY - 0.5, i.text).max_lines(4).text_trimming(<dyn TextTrimming>::word_ellipsis()) }
                        } else {
                            { line(excerpt, Font::BODY - 0.5, i.text).horizontal_alignment(HorizontalAlignment::Left) }
                        }
                    }
                }
            }
        }
    }
}

/// The reactions of a message. A press adds or removes the own one.
#[component(rerender)]
fn ReactionsPart(
    peer: PeerId,
    id: MessageId,
    reactions: Vec<Reaction>,
    outgoing: bool,
    #[prop(default = false)] bare: bool,
    /// The message was here before its first reaction.
    #[prop(default = false)] late: bool,
) -> Element {
    let seen = use_hook(|| Rc::new(std::cell::Cell::new(late)));
    let fresh = seen.replace(true);
    let chips: Vec<Element> = reactions
        .into_iter()
        .map(|reaction| {
            let key = format!("{:?}", reaction.kind);
            rsx! { ReactionChip { key: key, peer, id, reaction, outgoing, bare, fresh } }
        })
        .collect();
    wrap_panel().item_spacing(5.0).line_spacing(5.0).children(chips).into_element()
}

/// A reaction and how many gave it. A `fresh` one is new, and a number that grows beats.
#[component(rerender)]
fn ReactionChip(peer: PeerId, id: MessageId, reaction: Reaction, outgoing: bool, bare: bool, fresh: bool) -> Element {
    let theme = theme();
    let p = theme.palette();
    let i = inks(theme, outgoing);
    let (surface, ink) = match (reaction.chosen, bare) {
        (true, _) => (i.fill, i.on_fill),
        (false, true) => (p.service_bg, p.service_text),
        (false, false) => (i.part, i.accent),
    };
    let (kind, face) = (reaction.kind.clone(), reaction.kind);
    let mark: NodeRef<ferroui_controls::Decorator> = use_hook(NodeRef::new);
    let chip: NodeRef<ferroui_controls::Button> = use_hook(NodeRef::new);
    let own = use_hook(move || peer == PeerId::user(client().me()));
    let name = client().read(Part::ACCOUNT, |store| store.saved_tags.iter().find(|tag| own && tag.kind == kind).map(|tag| tag.title.clone()));
    let text = if own { name.unwrap_or_default() } else { time::compact_count(reaction.count) };
    let unnamed = text.is_empty();
    let last = use_hook(|| Rc::new(std::cell::Cell::new(reaction.count)));
    if last.replace(reaction.count) < reaction.count {
        if let Some(mark) = mark.get() {
            motion::beats(&mark);
        }
    }
    rsx! {
        Button {
            class: "veil",
            corner_radius: 13.0,
            with(move |chip| {
                if fresh {
                    motion::arrives_once(chip, Way::Joy);
                }
            }),
            node_ref(chip),
            on_click: move |_| {
                // In Saved Messages it is a tag, which leads to all the messages that have it.
                if let (true, Some(chip)) = (own, chip.get()) {
                    return show_menu(&chip.upcast(), false, crate::saved::tag_menu(peer, id, kind.clone()));
                }
                crate::system::feel(ferroui_controls::HapticFeedbackType::Confirm);
                client().react(peer, id, kind.clone());
            },
            on_context_requested: move |e| {
                e.set_handled(true);
                if !own {
                    ui().show(Dialog::Reactions { peer, id });
                }
            },
            Border {
                background: color(surface),
                corner_radius: room(26.0, &[Font::CAPTION]) / 2.0,
                height: room(26.0, &[Font::CAPTION]),
                padding: (8.0, 0.0, 9.0, 0.0),
                StackPanel {
                    orientation: Orientation::Horizontal,
                    spacing: 5.0,
                    Decorator { node_ref(mark), ReactionFace { kind: face, size: 15.0, ink } }
                    { strong(text, Font::CAPTION, ink).is_visible(!unnamed) }
                }
            }
        }
    }
}

/// The buttons a bot put below its message.
#[component(rerender)]
fn KeyboardPart(message: MessageRef, rows: Vec<Vec<KeyboardButton>>) -> Element {
    let p = theme().palette();
    let rows: Vec<Element> = rows
        .into_iter()
        .map(|row| {
            let count = row.len() as i32;
            let buttons: Vec<Element> = row
                .into_iter()
                .map(|button| {
                    let mark = match &button.action {
                        ButtonAction::Url(_) => icons::OPEN,
                        ButtonAction::Copy(_) => icons::COPY,
                        ButtonAction::SwitchInline { .. } => icons::FORWARD,
                        ButtonAction::WebApp { .. } => icons::DEVICES,
                        ButtonAction::Game => icons::PLAY,
                        _ => "",
                    };
                    let (message, action) = (message.clone(), button.clone());
                    rsx! {
                        Button {
                            class: "veil",
                            corner_radius: Radius::CONTROL,
                            horizontal_alignment: HorizontalAlignment::Stretch,
                            horizontal_content_alignment: HorizontalAlignment::Stretch,
                            on_click: move |_| press_button(message.key(), Some(&message), &action),
                            Border {
                                background: color(p.service_bg),
                                corner_radius: Radius::CONTROL,
                                min_height: 36.0,
                                padding: (10.0, 6.0),
                                Grid {
                                    { strong(button.text.clone(), Font::BODY - 0.5, p.service_text).horizontal_alignment(HorizontalAlignment::Center) }
                                    if !mark.is_empty() {
                                        Decorator {
                                            horizontal_alignment: HorizontalAlignment::Right,
                                            vertical_alignment: VerticalAlignment::Top,
                                            margin: (0.0, -2.0, -5.0, 0.0),
                                            Icon { path: mark, size: 11.0, color: p.service_text }
                                        }
                                    }
                                }
                            }
                        }
                    }
                })
                .collect();
            uniform_grid().rows(1).columns(count).column_spacing(4.0).children(in_order(buttons)).into_element()
        })
        .collect();
    stack_panel().spacing(4.0).margin((0.0, 4.0, 0.0, 0.0)).children(in_order(rows)).into_element()
}

/// Does what a button of a bot asks for.
pub fn press_button(key: ThreadKey, message: Option<&MessageRef>, button: &KeyboardButton) {
    let client = client();
    match &button.action {
        ButtonAction::Url(url) => {
            crate::links::follow_hidden(url, "");
        }
        ButtonAction::Callback(data) => {
            if let Some(message) = message {
                client.press_callback(message.peer, message.id, data.clone(), |link| crate::links::follow_hidden(link, ""));
            }
        }
        ButtonAction::SwitchInline { query, same_chat } => {
            let bot = message
                .map(|message| message.sender.unwrap_or(message.peer))
                .and_then(|peer| client.store.borrow().users.get(&peer.bare()).map(|user| user.username.clone()))
                .unwrap_or_default();
            let text = format!("@{bot} {query}");
            if *same_chat {
                ui().writing(key).update(|writing| {
                    writing.text = text;
                    writing.version += 1;
                });
            } else {
                ui().show(Dialog::Share(text));
            }
        }
        ButtonAction::Copy(text) => client.copy(text, "The text"),
        ButtonAction::Text => client.send_text(key, &button.text, SendOptions::default()),
        ButtonAction::RequestPhone => {
            let me = client.me();
            ui().ask("Share your phone number?", "The bot will receive your name and your phone number.", "Share", false, move || {
                crate::common::client().send_contact(key, me, SendOptions::default());
            });
        }
        ButtonAction::RequestLocation => ui().show(Dialog::Location(key)),
        ButtonAction::RequestPoll => ui().show(Dialog::Poll(key)),
        ButtonAction::WebApp { url, keyboard } => {
            let bot = message.and_then(|message| message.sender.filter(|sender| sender.is_user())).unwrap_or(key.peer);
            let door = match keyboard {
                true => WebAppDoor::Keyboard { url: url.clone(), text: button.text.clone() },
                false => WebAppDoor::Message { url: url.clone() },
            };
            crate::mini_app::open_button(key.peer, bot.bare(), door);
        }
        ButtonAction::Game => {
            if let Some(message) = message {
                crate::mini_app::play(message);
            }
        }
        ButtonAction::Buy => client.complain("Payments are not supported in this app."),
        ButtonAction::Unsupported => client.complain("This button is not supported yet."),
    }
}

// ---- The bubble -----------------------------------------------------------------------------

/// A message, or the pictures of an album.
#[component(rerender)]
pub fn MessageRow(messages: Vec<MessageRef>, first: bool, last: bool, look: ChatLook) -> Element {
    let theme = theme();
    let p = theme.palette();
    let Some(head) = messages.first().cloned() else { return border().into_element() };
    let (key, id, outgoing) = (look.key, head.id, head.outgoing && !look.broadcast);
    let ids: Rc<[MessageId]> = messages.iter().map(|message| message.id).collect();
    let (chosen_ids, lit_ids) = (ids.clone(), ids.clone());
    let selecting = use_memo(move || ui().selected.with(|selected| selected.as_ref().is_some_and(|(at, _)| *at == key)));
    let chosen = use_memo(move || {
        ui().selected.with(|selected| {
            selected.as_ref().is_some_and(|(at, selected)| *at == key && chosen_ids.iter().all(|id| selected.contains(id)))
        })
    });
    let lit = use_memo(move || {
        ui().lit.with(|lit| lit.as_ref().is_some_and(|(at, id)| *at == key && lit_ids.contains(id)))
    });
    let hover = use_signal(|| false);
    let row: NodeRef<Border> = use_hook(NodeRef::new);
    let (selecting, chosen) = (selecting.get(), chosen.get());
    let face = look.names && !outgoing;
    let sender = head.sender;
    // The circles push what lies at the left aside.
    let (beside, body): (NodeRef<Border>, NodeRef<StackPanel>) = use_hook(|| (NodeRef::new(), NodeRef::new()));
    let chose = use_hook(|| Rc::new(std::cell::Cell::new(selecting)));
    let turned = chose.replace(selecting) != selecting;
    if turned && !outgoing {
        let from = if selecting { -36.0 } else { 36.0 };
        if let Some(body) = body.get() {
            motion::moved_from(&body, from, 0.0);
        }
        if let Some(beside) = beside.get() {
            motion::moved_from(&beside, from, 0.0);
        }
    }
    let narrow = look.most - if face { 44.0 } else { 0.0 } - if selecting { 36.0 } else { 0.0 };

    let for_menu = messages.clone();
    let open_menu = move |at_pointer: bool| {
        if let Some(row) = row.get() {
            show_menu(&row.upcast(), at_pointer, message_menu(&for_menu, look));
        }
    };
    let open_menu = Rc::new(open_menu);
    let (menu, tools_menu) = (open_menu.clone(), open_menu);
    let (reply, all) = (head.clone(), ids.clone());
    let (side, above) = (if look.phone { 8.0 } else { 16.0 }, if first { 5.0 } else { 1.0 });

    rsx! {
        Border {
            node_ref(row),
            background: color(if chosen { with_alpha(p.accent, 0x2E) } else { 0x00000000 }),
            transitions: transitions([transition(Border::background_property(), motion::BLINK)]),
            padding: (side, above, side, 1.0),
            on_pointer_entered: move |e| {
                if e.pointer().type_() == ferroui_base::input::PointerType::Mouse {
                    hover.set_if_changed(true);
                }
            },
            on_pointer_exited: move |_| {
                if hover.is_alive() {
                    hover.set_if_changed(false);
                }
            },
            on_context_requested: move |e| {
                if !e.handled() {
                    e.set_handled(true);
                    menu(true);
                }
            },
            on_tapped: move |e| {
                if untrack(|| ui().selected.with(|selected| selected.as_ref().is_some_and(|(at, _)| *at == key))) {
                    e.set_handled(true);
                    for id in all.iter() {
                        ui().toggle_selected(key, *id);
                    }
                }
            },
            on_double_tapped: move |e| {
                if look.can_send && !e.handled() && id.server_id().is_some() && selected_text().is_none() {
                    ui().reply_to(key, &reply, String::new());
                }
            },
            Grid {
                column_definitions: "Auto,Auto,*",
                if lit.get() {
                    Border {
                        Grid.column_span: 3,
                        margin: (-side, -above, -side, -1.0),
                        is_hit_test_visible: false,
                        background: color(with_alpha(p.accent, 0x3A)),
                        with(|light| motion::lights_up(light)),
                    }
                }
                if selecting {
                    Decorator {
                        margin: (2.0, 0.0, 12.0, 6.0),
                        vertical_alignment: VerticalAlignment::Bottom,
                        with(move |mark| {
                            if turned {
                                motion::arrives_once(mark, Way::Mark);
                            }
                        }),
                        CheckMark { on: chosen, size: 22.0 }
                    }
                }
                if face {
                    Border {
                        Grid.column: 1,
                        node_ref(beside),
                        width: 44.0,
                        vertical_alignment: VerticalAlignment::Bottom,
                        horizontal_alignment: HorizontalAlignment::Left,
                        if last {
                            SenderFace { message: head.clone() }
                        }
                    }
                }
                StackPanel {
                    Grid.column: 2,
                    node_ref(body),
                    orientation: Orientation::Horizontal,
                    spacing: 4.0,
                    horizontal_alignment: if outgoing { HorizontalAlignment::Right } else { HorizontalAlignment::Left },
                    if outgoing && !look.phone {
                        HoverTools { shown: hover, message: head.clone(), look, menu: act({ let menu = tools_menu.clone(); move || menu(false) }) }
                    }
                    BubbleBody { messages: messages.clone(), first, last, look, most: narrow, sender }
                    if !outgoing && !look.phone {
                        HoverTools { shown: hover, message: head.clone(), look, menu: act({ let menu = tools_menu.clone(); move || menu(false) }) }
                    }
                }
            }
        }
    }
}

/// The picture of the sender beside the last message of a run.
#[component(rerender)]
fn SenderFace(message: MessageRef) -> Element {
    let Some(sender) = message.sender else {
        let face = Face { initials: ferrogram_core::initials(&message.sender_name), color: 5, icon: None, photo: None };
        return rsx! { Avatar { face, size: 34.0, theme: theme() } };
    };
    rsx! {
        Button {
            class: "veil",
            corner_radius: 17.0,
            AutomationProperties.name: client().chat_title(sender),
            on_click: move |_| ui().show_person(sender),
            PeerFace { peer: sender, size: 34.0 }
        }
    }
}

/// Small buttons that appear beside the message under the pointer.
#[component(rerender)]
fn HoverTools(shown: Signal<bool>, message: MessageRef, look: ChatLook, menu: Act) -> Element {
    let p = theme().palette();
    let shown = shown.get() && message.id.server_id().is_some();
    let key = look.key;
    rsx! {
        Border {
            vertical_alignment: VerticalAlignment::Bottom,
            margin: (6.0, 0.0),
            corner_radius: 14.0,
            background: color(p.service_bg),
            with(|tools| motion::comes_and_goes(tools, Way::Fade)),
            is_visible: shown,
            StackPanel {
                orientation: Orientation::Horizontal,
                if shown && look.can_send {
                    IconButton {
                        icon: icons::REPLY,
                        tip: "Reply",
                        size: 28.0,
                        glyph_size: 16.0,
                        tint: p.service_text,
                        press: act({ let message = message.clone(); move || ui().reply_to(key, &message, String::new()) }),
                    }
                }
                if shown {
                    IconButton { icon: icons::MORE, tip: "More", size: 28.0, glyph_size: 16.0, tint: p.service_text, press: menu }
                }
            }
        }
    }
}

#[component(rerender)]
fn BubbleBody(
    messages: Vec<MessageRef>,
    first: bool,
    last: bool,
    look: ChatLook,
    most: f64,
    #[prop(default = None)] sender: Option<PeerId>,
) -> Element {
    let theme = theme();
    let p = theme.palette();
    let size = client().settings.with(|settings| settings.text_size as f64);
    let find = ui().found.get();
    let Some(head) = messages.first().cloned() else { return border().into_element() };
    let known = use_hook(|| Rc::new(std::cell::Cell::new(false)));
    let late = known.replace(true);
    let outgoing = head.outgoing && !look.broadcast;
    let album = messages.len() > 1;
    // The text of an album belongs to one of its pictures, and so do the reactions.
    let speaker = messages.iter().find(|message| !message.body.text.is_empty()).unwrap_or(&head).clone();
    let end = messages.last().cloned().unwrap_or_else(|| head.clone());
    let reactions = messages.iter().find(|message| !message.reactions.is_empty()).map(|message| (message.id, message.reactions.clone()));
    let translated = client().read(Part::TRANSLATIONS, |store| store.translations.get(&(speaker.peer, speaker.id)).cloned());
    let in_translation = translated.is_some();
    let body: RichText = translated.unwrap_or_else(|| speaker.body.clone());
    let i = inks(theme, outgoing);
    let peer = look.key.peer;
    let read = use_memo(move || {
        client().read(Part::CHATS, |store| store.chats.get(&peer).map_or(0, |chat| chat.read_outbox_max))
    });
    let read = end.id.server_id().is_some_and(|id| id <= read.get());
    let meta = Meta::of(&end, read, look.broadcast);

    let has_text = !body.text.is_empty();
    let big = match has_text && head.media.is_none() && head.reply.is_none() && head.forward.is_none() {
        true => ferrogram_core::text::only_emoji(&body.text, 3),
        false => None,
    };
    let bare = (is_bare(&head) && !has_text || big.is_some()) && !album;
    let page = match &speaker.media {
        Some(Media::WebPage(_)) => true,
        _ => false,
    };
    let wide = album || is_wide(&head);
    let has_media = head.media.is_some() && !page;
    let names = first && look.names && !outgoing;
    let (name, tint, title) = client().read(Part::CHATS, |store| {
        let title = store
            .chats
            .get(&peer)
            .and_then(|chat| chat.members.iter().find(|member| Some(PeerId::user(member.user)) == sender))
            .map(|member| member.badge())
            .unwrap_or_default();
        (store.sender_name(&head), sender.map_or(5, |sender| store.peer_color(sender)), title)
    });
    let forward = head.forward.clone();
    let reply = head.reply.clone();
    let has_head = names && !name.is_empty() && !bare || forward.is_some() || !head.via_bot.is_empty() || reply.is_some();
    let keyboard = match &end.keyboard {
        Some(Keyboard::Inline(rows)) if !rows.is_empty() => Some(rows.clone()),
        _ => None,
    };

    const ROUND: f64 = 16.0;
    let (near_top, near_bottom) = (if first { ROUND } else { 6.0 }, if last { 5.0 } else { 6.0 });
    let corners = match outgoing {
        true => CornerRadius::new(ROUND, near_top, near_bottom, ROUND),
        false => CornerRadius::new(near_top, ROUND, ROUND, near_bottom),
    };
    let above = has_head && !bare;
    let below = has_text || reactions.is_some() || end.comments.is_some();
    let media_corners = CornerRadius::new(
        if above { 4.0 } else { corners.top_left },
        if above { 4.0 } else { corners.top_right },
        if below { 4.0 } else { corners.bottom_right },
        if below { 4.0 } else { corners.bottom_left },
    );
    let inner = if wide { most.min(430.0) } else { most - 22.0 };
    let media_width = if wide { inner } else { most - 22.0 };
    let meta_ink = if outgoing { p.meta_out } else { p.meta_in };
    let meta_accent = i.accent;
    let pill = wide && !below;
    let meta_in_text = has_text && reactions.is_none() && !page && !bare;
    let meta_own_line = !meta_in_text && !pill && !bare;

    let mut parts: Vec<Element> = Vec::new();
    let edge = |element: Element, top: f64, bottom: f64| border().padding((11.0, top, 11.0, bottom)).child(element).into_element();

    if names && !name.is_empty() && !bare {
        let ink = theme.peer(tint);
        parts.push(edge(
            rsx! {
                Grid {
                    column_definitions: "*,Auto",
                    Button {
                        class: "veil",
                        horizontal_alignment: HorizontalAlignment::Left,
                        on_click: move |_| {
                            if let Some(sender) = sender {
                                ui().show_person(sender);
                            }
                        },
                        { strong(name, Font::BODY - 0.5, ink) }
                    }
                    { line(title, Font::SMALL, i.second).grid_column(1).margin((12.0, 0.0, 0.0, 0.0)) }
                }
            },
            7.0,
            0.0,
        ));
    }
    if let Some(forward) = forward {
        let (from, at) = (forward.peer, forward.message);
        let text = if forward.name.is_empty() { "somebody".to_string() } else { forward.name.clone() };
        let (ink, quiet) = if bare { (p.service_text, p.service_text) } else { (i.accent, i.second) };
        let part = rsx! {
            Button {
                class: "veil",
                horizontal_alignment: HorizontalAlignment::Left,
                on_click: move |_| match (from, at) {
                    (Some(peer), Some(id)) if !peer.is_user() => ui().open_message(ThreadKey::chat(peer), id),
                    (Some(peer), _) => ui().show_person(peer),
                    _ => client().say("This user has hidden their account."),
                },
                StackPanel {
                    { line("Forwarded from", Font::CAPTION, quiet).horizontal_alignment(HorizontalAlignment::Left) }
                    { strong(text, Font::BODY - 0.5, ink).horizontal_alignment(HorizontalAlignment::Left) }
                }
            }
        };
        parts.push(edge(part, if parts.is_empty() { 7.0 } else { 2.0 }, 0.0));
    }
    if !head.via_bot.is_empty() {
        let bot = format!("@{}", head.via_bot.trim_start_matches('@'));
        let part = rsx! {
            Button {
                class: "veil",
                horizontal_alignment: HorizontalAlignment::Left,
                on_click: {
                    let bot = bot.clone();
                    move |_| ui().follow(&format!("https://t.me/{}", bot.trim_start_matches('@')))
                },
                { line(format!("via {bot}"), Font::CAPTION, i.accent) }
            }
        };
        parts.push(edge(part, if parts.is_empty() { 7.0 } else { 1.0 }, 0.0));
    }
    if let Some(reply) = reply.clone() {
        let part = rsx! { ReplyPart { peer, thread: look.key, reply, outgoing, bare } };
        let top = if parts.is_empty() { 8.0 } else { 4.0 };
        parts.push(border().padding((8.0, top, 8.0, 0.0)).child(part).into_element());
    }

    if has_media {
        let media = match album {
            true => rsx! { AlbumPart { messages: messages.clone(), width: media_width - 4.0, radius: if below || above { 4.0 } else { ROUND - 2.0 } } },
            false => rsx! { MediaPart { message: head.clone(), most: media_width - if wide { 4.0 } else { 0.0 }, corners: media_corners } },
        };
        let media = match pill {
            true => rsx! {
                Grid {
                    { media }
                    MetaPart { meta: meta.clone(), ink: 0xFFFFFFFF, accent: 0xFFFFFFFF, danger: 0xFFFF8A80, pill: true }
                }
            },
            false => media,
        };
        parts.push(match wide {
            true => border().padding((2.0, if above { 6.0 } else { 2.0 }, 2.0, 2.0)).child(media).into_element(),
            false => border().padding((9.0, if above { 4.0 } else { 7.0 }, 9.0, if has_text { 0.0 } else { 2.0 })).child(media).into_element(),
        });
    }

    if let Some(count) = big {
        let scale = match count {
            1 => 64.0,
            2 => 52.0,
            _ => 44.0,
        };
        parts.push(match body.only_pictures(3) {
            Some(ids) => rsx! { LargePictures { ids, size: scale * 1.7 } },
            None => line(body.text.trim(), scale, p.text_primary).margin((4.0, 0.0)).into_element(),
        });
    } else if has_text {
        let mut text_look = TextLook::bubble(theme, size, outgoing);
        if meta_in_text {
            text_look.reserve = (meta.width(), 15.0);
        }
        let text = rsx! { FormattedText { body: body.clone(), look: text_look, find } };
        let text = match meta_in_text {
            true => rsx! {
                Grid {
                    { text }
                    Decorator {
                        horizontal_alignment: HorizontalAlignment::Right,
                        vertical_alignment: VerticalAlignment::Bottom,
                        margin: (0.0, 0.0, -2.0, -3.0),
                        MetaPart { meta: meta.clone(), ink: meta_ink, accent: meta_accent, danger: p.danger }
                    }
                }
            },
            false => text,
        };
        if in_translation {
            let (peer, id) = (speaker.peer, speaker.id);
            let note = rsx! {
                Button {
                    class: "veil",
                    horizontal_alignment: HorizontalAlignment::Left,
                    ToolTip.tip: "Show original",
                    on_click: move |_| client().translate(peer, id, false),
                    { line("Translated", Font::CAPTION, i.accent) }
                }
            };
            parts.push(edge(note, if parts.is_empty() { 7.0 } else { 4.0 }, 0.0));
        }
        parts.push(edge(text, if parts.is_empty() { 7.0 } else { 4.0 }, if meta_in_text { 7.0 } else { 2.0 }));
    }
    if page {
        parts.push(edge(rsx! { MediaPart { message: speaker.clone(), most: media_width, corners: media_corners } }, 0.0, 2.0));
    }

    let mut foot: Vec<Element> = Vec::new();
    if let Some((id, reactions)) = reactions {
        let part = rsx! { ReactionsPart { late, peer, id, reactions, outgoing, bare } };
        match bare {
            true => foot.push(border().margin((0.0, 5.0, 0.0, 0.0)).child(part).into_element()),
            false => parts.push(edge(
                rsx! {
                    Grid {
                        column_definitions: "*,Auto",
                        { part }
                        Decorator {
                            Grid.column: 1,
                            margin: (12.0, 0.0, -2.0, -1.0),
                            vertical_alignment: VerticalAlignment::Bottom,
                            MetaPart { meta: meta.clone(), ink: meta_ink, accent: meta_accent, danger: p.danger }
                        }
                    }
                },
                5.0,
                7.0,
            )),
        }
    } else if meta_own_line {
        parts.push(edge(
            rsx! { MetaPart { meta: meta.clone(), ink: meta_ink, accent: meta_accent, danger: p.danger } },
            0.0,
            5.0,
        ));
    }
    if let (Some(count), false) = (end.comments, bare) {
        let id = end.id;
        let text = match count {
            0 => "Leave a comment".to_string(),
            1 => "1 comment".to_string(),
            count => format!("{} comments", time::grouped(count)),
        };
        parts.push(rsx! {
            Button {
                class: "row",
                corner_radius: (4.0, 4.0, corners.bottom_right, corners.bottom_left),
                height: room(38.0, &[Font::BODY]),
                margin: (0.0, 2.0, 0.0, 0.0),
                border_thickness: (0.0, 1.0, 0.0, 0.0),
                border_brush: color(i.part),
                on_click: move |_| client().open_comments(peer, id, |key| ui().open_chat(key)),
                Grid {
                    column_definitions: "Auto,*,Auto",
                    margin: (11.0, 0.0),
                    Icon { path: icons::COMMENT, size: 18.0, color: i.accent }
                    { strong(text, Font::BODY - 0.5, i.accent).grid_column(1).margin((9.0, 0.0)) }
                    Decorator { Grid.column: 2, Icon { path: icons::RIGHT, size: 15.0, color: i.accent } }
                }
            }
        });
    }

    let content = stack_panel().children(in_order(parts));
    let bubble = if bare {
        let time_pill = rsx! {
            Border {
                background: color(p.service_bg),
                corner_radius: 10.0,
                padding: (7.0, 2.0),
                margin: (0.0, 2.0, 0.0, 0.0),
                horizontal_alignment: if outgoing { HorizontalAlignment::Right } else { HorizontalAlignment::Left },
                MetaPart { meta: meta.clone(), ink: p.service_text, accent: p.service_text, danger: p.danger }
            }
        };
        content.child(time_pill).into_element()
    } else {
        rsx! {
            Grid {
                Surface { fill: if outgoing { p.bubble_out_bg } else { p.bubble_in_bg }, shadow: p.bubble_shadow, edge: p.bubble_edge, corners }
                { content }
            }
        }
    };
    foot.insert(0, bubble);
    if let Some(rows) = keyboard {
        foot.push(rsx! { KeyboardPart { message: end.clone(), rows } });
    }
    if end.state == SendState::Failed {
        let (peer, ids) = (end.peer, messages.iter().map(|message| message.id).collect::<Vec<_>>());
        foot.push(rsx! {
            StackPanel {
                orientation: Orientation::Horizontal,
                horizontal_alignment: HorizontalAlignment::Right,
                spacing: 6.0,
                margin: (0.0, 3.0, 0.0, 3.0),
                { line("Not sent.", Font::CAPTION, p.danger) }
                WordButton {
                    text: "Send again",
                    look: "link",
                    press: act(move || ids.iter().for_each(|id| client().send_again(peer, *id))),
                }
            }
        });
    }
    let limit = if wide && !page { inner } else { most };
    stack_panel()
        .max_width(limit)
        .min_width(if bare { 0.0 } else { 60.0 })
        .horizontal_alignment(if outgoing { HorizontalAlignment::Right } else { HorizontalAlignment::Left })
        .children(in_order(foot))
        .into_element()
}

// ---- The other rows -------------------------------------------------------------------------

/// A text on a small surface in the middle: the day, or something that happened in the chat.
#[component(rerender)]
pub fn NotePart(text: String, #[prop(default = None)] press: Option<Act>) -> Element {
    let p = theme().palette();
    let label = words(text, Font::CAPTION, p.service_text)
        .font_weight(FontWeight::SemiBold)
        .text_alignment(TextAlignment::Center);
    let pill = border()
        .background(color(p.service_bg))
        .corner_radius(13.0)
        .padding((11.0, 4.0))
        .max_width(430.0)
        .horizontal_alignment(HorizontalAlignment::Center)
        .child(label);
    match press {
        Some(press) => rsx! {
            Button {
                class: "veil",
                corner_radius: 13.0,
                margin: (16.0, 5.0),
                horizontal_alignment: HorizontalAlignment::Center,
                on_click: move |_| press(),
                { pill }
            }
        },
        None => pill.margin((16.0, 5.0)).into_element(),
    }
}

/// Something that happened in the chat. Messages about a pinned message lead to it.
#[component(rerender)]
pub fn ServiceRow(message: MessageRef, look: ChatLook) -> Element {
    let text = message.service.clone().unwrap_or_default();
    let key = look.key;
    let press = message.reply.as_ref().map(|reply| {
        let id = reply.message;
        act(move || ui().open_message(key, id))
    });
    let row: NodeRef<Border> = use_hook(NodeRef::new);
    let target = message.clone();
    rsx! {
        Border {
            node_ref(row),
            background: color(0),
            on_context_requested: move |e| {
                e.set_handled(true);
                let (peer, id) = (target.peer, target.id);
                if let Some(row) = row.get() {
                    show_menu(&row.upcast(), true, vec![danger(icons::TRASH, "Delete", move || ask_delete(peer, vec![id]))]);
                }
            },
            StackPanel {
                NotePart { text, press }
                if let Some(backdrop) = message.backdrop.clone() {
                    crate::backdrop::BackdropNews { message: message.clone(), backdrop }
                }
            }
        }
    }
}

#[component(rerender)]
pub fn UnreadRow() -> Element {
    let p = theme().palette();
    rsx! {
        Border {
            margin: (16.0, 8.0),
            height: room(28.0, &[Font::CAPTION]),
            corner_radius: Radius::CONTROL,
            background: color(p.service_bg),
            { strong("New messages", Font::CAPTION, p.service_text).horizontal_alignment(HorizontalAlignment::Center).vertical_alignment(VerticalAlignment::Center) }
        }
    }
}

// ---- The menu -------------------------------------------------------------------------------

/// Asks, and deletes messages for the user or for everybody.
pub fn ask_delete(peer: PeerId, ids: Vec<MessageId>) {
    let client = client();
    let (for_all, name, own) = {
        let store = client.store.borrow();
        let all = ids.iter().filter_map(|id| store.message(peer, *id)).all(|message| client.can_delete_for_all(&message));
        (all, store.peer_name(peer), peer == store.self_peer())
    };
    let (title, text) = match ids.len() {
        1 => ("Delete message".to_string(), "This cannot be undone.".to_string()),
        count => (format!("Delete {count} messages"), "This cannot be undone.".to_string()),
    };
    let always_all = peer.is_channel() || own;
    let option = (for_all && !always_all).then(|| match peer.is_user() {
        true => format!("Also delete for {name}"),
        false => "Delete for everyone".to_string(),
    });
    ui().ask_with(&title, &text, "Delete", option, move |all| {
        crate::common::client().delete(peer, &ids, all || always_all);
        ui().selected.set(None);
    });
}

/// The quick reactions above the menu of a message.
fn reaction_row(peer: PeerId, id: MessageId, p: Palette) -> Element {
    let chosen: Vec<ReactionKind> = client()
        .store
        .borrow()
        .message(peer, id)
        .map(|message| message.reactions.iter().filter(|known| known.chosen).map(|known| known.kind.clone()).collect())
        .unwrap_or_default();
    let button = move |text: &'static str| {
        let on = chosen.contains(&ReactionKind::emoji(text));
        rsx! {
            Button {
                class: "plain",
                width: 34.0,
                height: 34.0,
                min_width: 0.0,
                min_height: 0.0,
                padding: 0.0,
                corner_radius: 17.0,
                background: color(if on { p.accent_subtle } else { 0 }),
                on_click: move |e| {
                    e.set_handled(true);
                    close_menu();
                    crate::system::feel(ferroui_controls::HapticFeedbackType::Confirm);
                    client().react(peer, id, ReactionKind::emoji(text));
                },
                { line(text, 20.0, p.text_primary).horizontal_alignment(HorizontalAlignment::Center) }
            }
        }
    };
    let quick: Vec<Element> = quick_reactions(peer).into_iter().take(7).map(button).collect();
    stack_panel().orientation(Orientation::Horizontal).spacing(1.0).children(in_order(quick)).into_element()
}

/// The reactions to offer first in a chat, of those it allows.
fn quick_reactions(peer: PeerId) -> Vec<&'static str> {
    let client = client();
    let store = client.store.borrow();
    let allowed = store.chats.get(&peer).map(|chat| &chat.reactions);
    let may = |text: &&&'static str| allowed.is_none_or(|allowed| allowed.allows(&ReactionKind::emoji(text)));
    let mut found: Vec<&'static str> = emoji::QUICK_REACTIONS.iter().filter(may).copied().collect();
    for text in emoji::REACTIONS.iter().filter(may) {
        if !found.iter().any(|known| ReactionKind::emoji(known) == ReactionKind::emoji(text)) {
            found.push(text);
        }
    }
    found
}

/// All that can be done with a message.
pub fn message_menu(messages: &[MessageRef], look: ChatLook) -> Vec<Entry> {
    let Some(message) = messages.first().cloned() else { return Vec::new() };
    let client = client();
    // What is known now can be newer than what the row shows.
    let message = client.store.borrow().message(message.peer, message.id).unwrap_or(message);
    let speaker = messages.iter().find(|message| !message.body.text.is_empty()).cloned().unwrap_or(message.clone());
    let (key, peer, id) = (look.key, message.peer, message.id);
    let ids: Vec<MessageId> = messages.iter().map(|message| message.id).collect();
    let sent = id.server_id().is_some() && message.state == SendState::Sent;
    let p = ui().theme.get_untracked().palette();
    let mut entries = Vec::new();

    if message.scheduled {
        entries.push(entry(icons::SEND, "Send now", move || crate::common::client().send_scheduled_now(peer, id)));
        if !speaker.body.text.is_empty() {
            let body = speaker.body.clone();
            entries.push(entry(icons::COPY, "Copy text", move || copy_text(&body)));
        }
        entries.push(danger(icons::TRASH, "Delete", move || crate::common::client().delete_scheduled(peer, id)));
        return entries;
    }
    if !sent {
        if message.state == SendState::Failed {
            let again = ids.clone();
            entries.push(entry(icons::REFRESH, "Send again", move || {
                again.iter().for_each(|id| crate::common::client().send_again(peer, *id))
            }));
        }
        if !speaker.body.text.is_empty() {
            let body = speaker.body.clone();
            entries.push(entry(icons::COPY, "Copy text", move || copy_text(&body)));
        }
        entries.push(danger(icons::TRASH, "Delete", move || crate::common::client().delete(peer, &ids, true)));
        return entries;
    }

    if !quick_reactions(peer).is_empty() {
        entries.push(Entry::Own(Rc::new(move || reaction_row(peer, id, p))));
        entries.push(Entry::Line);
    }
    entries.extend(crate::links::entries());
    let marked = selected_text().filter(|text| !text.trim().is_empty());
    if let Some(marked) = marked.clone() {
        entries.push(entry(icons::COPY, "Copy selected text", move || {
            crate::common::client().copy(&marked, "The selection");
            clear_selection();
        }));
    }
    if look.can_send {
        let target = message.clone();
        entries.push(entry(icons::REPLY, "Reply", move || ui().reply_to(key, &target, String::new())));
        if let Some(marked) = marked.filter(|marked| speaker.body.text.contains(marked.trim())) {
            let target = speaker.clone();
            entries.push(entry(icons::REPLY, "Quote and reply", move || {
                ui().reply_to(key, &target, marked.trim().to_string());
                clear_selection();
            }));
        }
    }
    if client.can_edit(&speaker) {
        let target = speaker.clone();
        entries.push(entry(icons::EDIT, "Edit", move || ui().edit(key, &target)));
    }
    let protected = look.protected || message.protected;
    if !speaker.body.text.is_empty() && !protected {
        let body = speaker.body.clone();
        entries.push(entry(icons::COPY, "Copy text", move || copy_text(&body)));
    }
    if !speaker.body.text.is_empty() {
        let (from, text) = (speaker.peer, speaker.id);
        let shown = client.store.borrow().translations.contains_key(&(from, text));
        entries.push(entry(icons::LANGUAGE, if shown { "Show original" } else { "Translate" }, move || {
            crate::common::client().translate(from, text, !shown);
        }));
    }
    spoken_entries(&message, protected, &mut entries);
    if let Some(link) = client.message_link(peer, id) {
        entries.push(entry(icons::LINK, "Copy link", move || crate::common::client().copy(&link, "The link")));
    }
    let counted = sent && message.views > 0 && client.store.borrow().chats.get(&peer).is_some_and(|chat| chat.has_stats && chat.is_broadcast());
    if counted {
        entries.push(entry(icons::POLL, "Statistics", move || ui().show_right(vec![RightPage::Info(peer), RightPage::Statistics(StatsOf::Post(peer, id))])));
    }
    if !protected {
        media_entries(messages, &mut entries);
    }
    if !protected && crate::system::can_share() {
        entries.extend(share_entry(&message, &speaker, client.message_link(peer, id)));
    }
    if !protected {
        let chosen = ids.clone();
        entries.push(entry(icons::FORWARD, "Forward", move || {
            ui().show(Dialog::Forward { from: peer, messages: chosen.clone() });
        }));
    }
    if look.can_pin {
        let pinned = message.pinned;
        entries.push(entry(icons::PIN, if pinned { "Unpin" } else { "Pin" }, move || {
            if pinned {
                crate::common::client().pin(peer, id, false, true);
            } else {
                let option = (!peer.is_user()).then(|| "Notify all members".to_string());
                let text = "This message will be shown at the top of the chat.";
                let run = move |notify: bool| crate::common::client().pin(peer, id, true, !notify);
                ui().show(Dialog::Ask(crate::ui::Question {
                    title: "Pin message".into(),
                    text: text.into(),
                    yes: "Pin".into(),
                    danger: false,
                    option,
                    run: Rc::new(run),
                }));
            }
        }));
    }
    if let Some(Media::Poll(poll)) = &message.media {
        if message.outgoing && !poll.closed {
            entries.push(entry(icons::POLL, "Stop poll", move || {
                let text = "Nobody will be able to vote anymore.";
                ui().ask("Stop poll", text, "Stop", false, move || crate::common::client().close_poll(peer, id));
            }));
        }
    }
    if messages.iter().any(|message| !message.reactions.is_empty()) {
        entries.push(entry(icons::SMILE, "Who reacted", move || ui().show(Dialog::Reactions { peer, id })));
    }
    if client.can_see_readers(&message) {
        entries.push(entry(icons::EYE, "Seen by", move || ui().show(Dialog::Readers { peer, id })));
    }
    let chosen = ids.clone();
    entries.push(entry(icons::SELECT, "Select", move || {
        chosen.iter().for_each(|id| ui().toggle_selected(key, *id));
    }));
    let may_delete = message.outgoing || peer.is_user() || look.can_delete || !peer.is_channel();
    if may_delete {
        entries.push(Entry::Line);
        entries.push(danger(icons::TRASH, "Delete", move || ask_delete(peer, ids.clone())));
    }
    entries
}

fn copy_text(body: &RichText) {
    client().copy(&body.text, "The text");
}

/// Keeps a sticker at hand, or no longer.
pub fn favorite_entry(document: &Document) -> Entry {
    let favorite = client().is_favorite_sticker(document.id);
    let text = if favorite { "Remove from favorites" } else { "Add to favorites" };
    let document = document.clone();
    entry(icons::STAR, text, move || client().favor_sticker(&document, !favorite))
}

/// What can be done with the file of a message.
/// Gives a message to another application: its text, its link, and its photo when that is loaded.
fn share_entry(message: &MessageRef, speaker: &MessageRef, link: Option<String>) -> Option<Entry> {
    let picture = match &message.media {
        Some(Media::Photo(photo)) => match client().file(&photo.full.file).get_untracked() {
            ferrogram_client::FileState::Ready(blob) => Some(blob.0),
            _ => None,
        },
        _ => None,
    };
    let text = speaker.body.text.clone();
    if text.is_empty() && link.is_none() && picture.is_none() {
        return None;
    }
    let title = crate::ui::title_of(ThreadKey::chat(message.peer));
    Some(entry(icons::OPEN, "Share...", move || {
        crate::system::share(crate::system::Shared { title: title.clone(), text: text.clone(), link: link.clone(), picture: picture.clone() });
    }))
}

/// What can be done with the words of a voice or video message.
fn spoken_entries(message: &MessageRef, protected: bool, entries: &mut Vec<Entry>) {
    let client = client();
    if !client.can_write_out(message) {
        return;
    }
    let (peer, id) = (message.peer, message.id);
    let spoken = client.store.borrow().spoken.get(&(peer, id)).filter(|spoken| spoken.shown).cloned();
    let shown = spoken.is_some();
    entries.push(entry(icons::WORDS, if shown { "Hide the text" } else { "Show as text" }, move || {
        crate::common::client().write_out(peer, id, !shown);
    }));
    let Some(spoken) = spoken.filter(|spoken| !spoken.pending && !spoken.text.is_empty()) else { return };
    if !protected {
        let text = spoken.text.clone();
        entries.push(entry(icons::COPY, "Copy the text", move || crate::common::client().copy(&text, "The text")));
    }
    if !spoken.rated {
        entries.push(entry(icons::LIKE, "The text is right", move || crate::common::client().rate_spoken(peer, id, true)));
        entries.push(entry(icons::DISLIKE, "The text is wrong", move || crate::common::client().rate_spoken(peer, id, false)));
    }
}

fn media_entries(messages: &[MessageRef], entries: &mut Vec<Entry>) {
    for message in messages.iter().take(1) {
        let origin = Some((message.peer, message.id));
        match &message.media {
            Some(Media::Photo(photo)) => {
                let document = Document::of_photo(photo, format!("photo_{}.jpg", message.id.0));
                entries.push(entry(icons::DOWNLOAD, "Save photo", move || save_document(&document, origin)));
            }
            Some(Media::Document(document)) => match &document.kind {
                DocumentKind::Sticker { set_id, set_hash, .. } if *set_id != 0 => {
                    let (id, access_hash) = (*set_id, *set_hash);
                    entries.push(entry(icons::STICKER, "View sticker set", move || ui().show(Dialog::Stickers { id, access_hash })));
                    entries.push(favorite_entry(document));
                }
                DocumentKind::Sticker { .. } => {}
                kind => {
                    if *kind == DocumentKind::Gif {
                        let document = document.clone();
                        entries.push(entry(icons::GIF, "Save to GIFs", move || client().save_gif(&document, true)));
                    }
                    let document = document.clone();
                    entries.push(entry(icons::DOWNLOAD, "Save as...", move || save_document(&document, origin)));
                }
            },
            Some(Media::Location { latitude, longitude, .. }) => {
                let place = format!("{latitude}, {longitude}");
                entries.push(entry(icons::COPY, "Copy coordinates", move || client().copy(&place, "The place")));
            }
            Some(Media::Contact { phone, first_name, last_name, .. }) => {
                let (phone, first, last) = (phone.clone(), first_name.clone(), last_name.clone());
                let number = phone.clone();
                entries.push(entry(icons::COPY, "Copy phone number", move || client().copy(&number, "The phone number")));
                entries.push(entry(icons::PERSON_ADD, "Add to contacts", move || {
                    client().add_contact_by_phone(&phone, &first, &last, |peer| ui().show_person(peer));
                }));
            }
            _ => {}
        }
    }
}
