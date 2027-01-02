//! Saved Messages by the chats they come from, and the tags that mark them.

use crate::common::*;
use crate::dialogs::{close, Sheet};
use ferrogram_client::TAG_NAME;
use ferrogram_controls::reading::room;
use ferrogram_core::{ReactionKind, SavedTag, HIDDEN_AUTHOR};

/// The chats that messages were saved from.
#[component(rerender)]
pub fn SavedList(me: PeerId) -> Element {
    use_hook(|| client().load_saved_chats(false));
    let now = client().minute.get();
    let (chats, complete) = client().read(Part::CHATS, |store| (store.saved_list(), store.saved_complete));
    let scroller: NodeRef<ferroui_controls::ScrollViewer> = use_hook(NodeRef::new);
    if chats.is_empty() {
        return match complete {
            true => rsx! { Empty { icon: icons::BOOKMARK, title: "Nothing saved yet", text: "What you forward to Saved Messages is sorted here by the chat it comes from." } },
            false => rsx! { Spinner {} },
        };
    }
    let p = theme().palette();
    let rows: Vec<Element> = chats
        .into_iter()
        .map(|chat| {
            let date = chat.top.as_ref().map(|top| time::list_time(top.date, now)).unwrap_or_default();
            let text = chat.top.as_ref().map(|top| top.summary()).unwrap_or_default();
            rsx! { SavedRow { key: chat.peer.0, me, from: chat.peer, text, date, pinned: chat.pinned } }
        })
        .collect();
    rsx! {
        ScrollViewer {
            node_ref(scroller),
            horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
            on_scroll_changed: move |_| {
                if scroller.get().is_some_and(|list| list.offset().y + list.viewport().height > list.extent().height - 400.0) {
                    client().load_saved_chats(true);
                }
            },
            Border {
                background: color(p.surface_elevated),
                corner_radius: Radius::DIALOG,
                margin: 14.0,
                padding: 6.0,
                max_width: 760.0,
                vertical_alignment: VerticalAlignment::Top,
                StackPanel { spacing: 1.0, { rows } }
            }
        }
    }
}

#[component(rerender)]
fn SavedRow(me: PeerId, from: PeerId, text: String, date: String, pinned: bool) -> Element {
    let p = theme().palette();
    let row: NodeRef<ferroui_controls::Button> = use_hook(NodeRef::new);
    let title = client().read(Part::CHATS, |store| store.saved_title(from));
    rsx! {
        Button {
            node_ref(row),
            class: "row",
            height: room(64.0, &[Font::BODY, Font::CAPTION]),
            corner_radius: Radius::SURFACE,
            on_click: move |_| ui().open_chat(ThreadKey::saved(me, from)),
            on_context_requested: move |e| {
                e.set_handled(true);
                if let Some(row) = row.get() {
                    show_menu(&row.upcast(), true, saved_menu(me, from, pinned));
                }
            },
            Grid {
                column_definitions: "Auto,*,Auto",
                margin: (12.0, 0.0),
                PeerFace { peer: from, size: 42.0 }
                StackPanel {
                    Grid.column: 1,
                    margin: (13.0, 0.0),
                    spacing: 3.0,
                    vertical_alignment: VerticalAlignment::Center,
                    { strong(title, Font::BODY + 0.5, p.text_primary).horizontal_alignment(HorizontalAlignment::Left) }
                    { line(text, Font::BODY - 0.5, p.text_secondary).horizontal_alignment(HorizontalAlignment::Left) }
                }
                StackPanel {
                    Grid.column: 2,
                    spacing: 6.0,
                    vertical_alignment: VerticalAlignment::Center,
                    { line(date, Font::SMALL, p.text_secondary).horizontal_alignment(HorizontalAlignment::Right) }
                    Decorator { horizontal_alignment: HorizontalAlignment::Right, height: 15.0, Icon { path: if pinned { icons::PIN } else { "" }, size: 15.0, color: p.text_tertiary } }
                }
            }
        }
    }
}

/// Whether there is a chat behind what was saved from it.
pub fn has_chat(me: PeerId, from: PeerId) -> bool {
    from != me && from != HIDDEN_AUTHOR
}

pub fn saved_menu(me: PeerId, from: PeerId, pinned: bool) -> Vec<Entry> {
    let mut entries = vec![entry(icons::PIN, if pinned { "Unpin" } else { "Pin" }, move || client().pin_saved_chat(from, !pinned))];
    if !ui().is_phone() {
        entries.push(entry(icons::OPEN, "Open in new tab", move || ui().open_in_tab(ThreadKey::saved(me, from))));
    }
    if has_chat(me, from) {
        entries.push(entry(icons::CHAT, "Go to the chat", move || ui().open_peer(from)));
    }
    entries.push(Entry::Line);
    entries.push(danger(icons::TRASH, "Delete", move || ask_delete_saved(me, from)));
    entries
}

pub fn ask_delete_saved(me: PeerId, from: PeerId) {
    let title = client().store.borrow().saved_title(from);
    let text = format!("Everything that was saved from \u{201c}{title}\u{201d} will be deleted. The chat itself stays as it is.");
    ui().ask("Delete saved messages", &text, "Delete", true, move || {
        client().delete_saved_chat(from);
        if untrack(|| ui().current()) == Some(ThreadKey::saved(me, from)) {
            ui().leave_chat();
        }
    });
}

// ---- Tags -----------------------------------------------------------------------------------

/// What a tag of a saved message offers.
pub fn tag_menu(peer: PeerId, id: MessageId, kind: ReactionKind) -> Vec<Entry> {
    let (shown, named, removed) = (kind.clone(), kind.clone(), kind);
    vec![
        entry(icons::SEARCH, "Messages with this tag", move || {
            ui().tagged.set(Some(shown.clone()));
            ui().searching.set(Some(untrack(|| ui().current()).unwrap_or(ThreadKey::chat(peer))));
        }),
        entry(icons::EDIT, "Name the tag", move || ui().show(Dialog::Tag(named.clone()))),
        entry(icons::CLOSE, "Remove the tag", move || client().react(peer, id, removed.clone())),
    ]
}

/// The tags below the search in Saved Messages. One of them can be chosen.
#[component(rerender)]
pub fn TagRow() -> Element {
    use_hook(|| client().load_saved_tags());
    let p = theme().palette();
    let tags = client().read(Part::ACCOUNT, |store| store.saved_tags.clone());
    let chosen = ui().tagged.get();
    let chips: Vec<Element> = tags
        .into_iter()
        .map(|tag| {
            let on = chosen.as_ref() == Some(&tag.kind);
            rsx! { TagChip { key: format!("{:?}", tag.kind), tag, on } }
        })
        .collect();
    let empty = chips.is_empty();
    rsx! {
        Border {
            is_visible: !empty,
            border_brush: color(p.divider),
            border_thickness: (0.0, 1.0, 0.0, 0.0),
            ScrollViewer {
                horizontal_scroll_bar_visibility: ScrollBarVisibility::Hidden,
                vertical_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                StackPanel { orientation: Orientation::Horizontal, spacing: 6.0, margin: (12.0, 7.0), { chips } }
            }
        }
    }
}

#[component(rerender)]
fn TagChip(tag: SavedTag, on: bool) -> Element {
    let p = theme().palette();
    let chip: NodeRef<ferroui_controls::Button> = use_hook(NodeRef::new);
    let (pressed, named) = (tag.kind.clone(), tag.kind.clone());
    let (surface, ink) = if on { (p.accent_fill, p.text_on_accent) } else { (p.input_bg, p.text_primary) };
    let text = if tag.title.is_empty() { time::compact_count(tag.count) } else { format!("{}  {}", tag.title, time::compact_count(tag.count)) };
    let height = room(28.0, &[Font::CAPTION]);
    rsx! {
        Button {
            node_ref(chip),
            class: "veil",
            corner_radius: height / 2.0,
            AutomationProperties.name: format!("Tag {}", if tag.title.is_empty() { emoji_of(&tag.kind) } else { tag.title.clone() }),
            on_click: move |_| ui().tagged.set(if on { None } else { Some(pressed.clone()) }),
            on_context_requested: move |e| {
                e.set_handled(true);
                let named = named.clone();
                if let Some(chip) = chip.get() {
                    show_menu(&chip.upcast(), false, vec![entry(icons::EDIT, "Name the tag", move || ui().show(Dialog::Tag(named.clone())))]);
                }
            },
            Border {
                background: color(surface),
                corner_radius: height / 2.0,
                height: height,
                padding: (9.0, 0.0, 11.0, 0.0),
                StackPanel {
                    orientation: Orientation::Horizontal,
                    spacing: 6.0,
                    crate::media::ReactionFace { kind: tag.kind.clone(), size: 15.0, ink }
                    { strong(text, Font::CAPTION, ink) }
                }
            }
        }
    }
}

fn emoji_of(kind: &ReactionKind) -> String {
    match kind {
        ReactionKind::Emoji(text) => text.clone(),
        _ => "sticker".into(),
    }
}

/// The name of a tag, which is at most a word or two.
#[component(rerender)]
pub fn TagDialog(kind: ReactionKind) -> Element {
    let name = {
        let kind = kind.clone();
        use_signal(move || {
            let client = client();
            let store = client.store.borrow();
            store.saved_tags.iter().find(|tag| tag.kind == kind).map(|tag| tag.title.clone()).unwrap_or_default()
        })
    };
    let save = act(move || {
        client().name_tag(kind.clone(), &name.get_untracked());
        close();
    });
    rsx! {
        Sheet {
            title: "Name the tag",
            yes: Some(("Save".to_string(), save.clone())),
            Field { value: name, label: "Name", hint: "Ideas", focus: true, most: TAG_NAME as i32, enter: Some(save) }
        }
    }
}
