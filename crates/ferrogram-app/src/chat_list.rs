//! The list of chats: the page of the left panel, its rows and what a search finds.

use crate::activity::new_story;
use crate::common::*;
use crate::notifications::mute_entry;
use crate::people::{PeerAction, PeerRow};
use crate::shell::FolderTabs;
use crate::shared_folders::FolderNews;
use crate::sponsored::SponsoredPeerRow;
use ferrogram_client::SearchResult;
use ferrogram_controls::reading::{room, scaled};
use ferrogram_core::{NotifyPlace, Presence, SendState, FOLDER_ALL, FOLDER_ARCHIVE};
use std::time::Duration;

const ROW: f64 = 70.0;
const ROW_TEXT: [f64; 2] = [Font::BODY, Font::BODY - 0.5];

/// What a row shows. A row draws itself again only when this changes.
#[derive(Clone, Debug, PartialEq)]
struct RowLook {
    title: String,
    kind: &'static str,
    verified: bool,
    beside: Option<NameMark>,
    muted: bool,
    pinned: bool,
    time: String,
    /// Sent, and read by somebody.
    sent: Option<bool>,
    failed: bool,
    /// Who wrote the message, or that it is a draft.
    who: String,
    draft: bool,
    text: String,
    typing: bool,
    small: Option<PictureKey>,
    unread: i32,
    mark: bool,
    mentions: bool,
    reactions: bool,
}

fn row_look(store: &Store, peer: PeerId, folder: i32, now: i64) -> Option<RowLook> {
    let chat = store.chats.get(&peer)?;
    let message = chat.top_message.as_ref();
    let typing = store.typing_text(chat);
    let draft = chat.draft.as_ref().filter(|draft| !draft.body.text.trim().is_empty());
    let (who, text) = match (&typing, draft, message) {
        (Some(typing), _, _) => (String::new(), typing.clone()),
        (None, Some(draft), _) => ("Draft".to_string(), draft.body.text.replace('\n', " ")),
        (None, None, Some(message)) => {
            let who = match message.service.is_some() || peer == store.self_peer() {
                true => String::new(),
                false if message.outgoing => "You".to_string(),
                false if chat.is_group() => {
                    store.sender_name(message).split(' ').next().unwrap_or_default().to_string()
                }
                false => String::new(),
            };
            (who, message.summary())
        }
        (None, None, None) => (String::new(), String::new()),
    };
    let small = message
        .filter(|_| typing.is_none() && draft.is_none())
        .and_then(|message| message.photo())
        .and_then(|photo| {
            let bytes = photo.preview.tiny.as_ref().or(photo.preview.file.bytes())?;
            (!photo.spoiler).then(|| PictureKey::new(bytes, 64))
        });
    Some(RowLook {
        title: store.title(peer),
        kind: match chat.kind {
            ChatKind::Channel => icons::CHANNEL,
            ChatKind::Group | ChatKind::Supergroup if chat.forum => icons::HASH,
            ChatKind::Group | ChatKind::Supergroup => icons::GROUP,
            _ => "",
        },
        verified: chat.verified || store.users.get(&peer.bare()).is_some_and(|user| peer.is_user() && user.is_verified),
        beside: store.name_mark(peer),
        muted: chat.is_muted(now),
        pinned: store.is_pinned_in(chat, folder),
        time: match draft.map(|draft| draft.date).max(message.map(|message| message.date)) {
            Some(date) if date > 0 => time::list_time(date, now),
            _ => String::new(),
        },
        sent: message.filter(|message| {
            message.outgoing && message.state == SendState::Sent && !chat.is_broadcast() && message.service.is_none() && draft.is_none()
        })
        .map(|message| message.id.server_id().is_some_and(|id| id <= chat.read_outbox_max)),
        failed: message.is_some_and(|message| message.state == SendState::Failed),
        draft: draft.is_some() && typing.is_none(),
        who,
        text,
        typing: typing.is_some(),
        small,
        unread: chat.unread,
        mark: chat.unread_mark,
        mentions: chat.unread_mentions > 0,
        reactions: chat.unread_reactions > 0,
    })
}

#[component(rerender)]
pub fn ChatRow(peer: PeerId, folder: i32) -> Element {
    let look = use_memo(move || {
        let now = client().minute.get();
        client().read(Part::CHATS.and(Part::MESSAGES), |store| row_look(store, peer, folder, now))
    });
    let active = use_memo(move || ui().current().is_some_and(|key| key.peer == peer));
    let row: NodeRef<ferroui_controls::Button> = use_hook(NodeRef::new);
    // What is new since the row was made comes in; what was there then is just there.
    let known = use_hook(|| Rc::new(std::cell::Cell::new(false)));
    let fresh = known.replace(true);
    let Some(look) = look.get() else { return border().into_element() };
    let active = active.get();
    let p = theme().palette();
    let (ink, second, faint) = match active {
        true => (p.text_on_accent, with_alpha(p.text_on_accent, 0xDB), with_alpha(p.text_on_accent, 0xB8)),
        false => (p.text_primary, p.text_secondary, p.text_tertiary),
    };
    let lively = if active { ink } else { p.accent_light };
    let text_ink = if look.typing { lively } else { second };

    rsx! {
        Button {
            node_ref(row),
            with(move |row| crate::taking::opens_for_files(row, peer)),
            class: if active { "main" } else { "row" },
            padding: 0.0,
            min_height: 0.0,
            height: room(ROW, &ROW_TEXT) - 2.0,
            margin: (6.0, 1.0),
            corner_radius: Radius::SURFACE,
            horizontal_alignment: HorizontalAlignment::Stretch,
            horizontal_content_alignment: HorizontalAlignment::Stretch,
            vertical_content_alignment: VerticalAlignment::Stretch,
            on_click: move |_| open_row(peer),
            on_context_requested: move |e| {
                e.set_handled(true);
                if let Some(row) = row.get() {
                    show_menu(&row.upcast(), true, chat_menu(peer, folder));
                }
            },
            Grid {
                column_definitions: "Auto,*",
                margin: (10.0, 0.0),
                Decorator {
                    with(move |face| {
                        motion::lives(face, format!("row:{}", peer.0));
                        motion::lands(face, format!("chat:{}", peer.0), None);
                    }),
                    PeerFace { peer, size: 50.0, marks: true, behind: if active { p.accent_fill } else { p.sidebar_bg } }
                }
                Grid {
                    Grid.column: 1,
                    row_definitions: "Auto,Auto",
                    row_spacing: 4.0,
                    margin: (12.0, 0.0, 0.0, 0.0),
                    vertical_alignment: VerticalAlignment::Center,
                    Grid {
                        column_definitions: "Auto,*,Auto",
                        height: room(20.0, &[Font::BODY]),
                        if !look.kind.is_empty() {
                            Decorator { margin: (0.0, 0.0, 5.0, 0.0), Icon { path: look.kind, size: 15.0, color: second } }
                        }
                        Grid {
                            Grid.column: 1,
                            column_definitions: "Auto,Auto,Auto,*",
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 4.0,
                                { strong(look.title.clone(), Font::BODY, ink).max_width(if look.beside.is_some() { 172.0 } else { 190.0 } - (scaled(Font::SMALL) - Font::SMALL) * 6.0) }
                                if let Some(mark) = look.beside {
                                    crate::media::MarkOfName { mark, size: 14.0, ink: lively }
                                }
                            }
                            if look.verified {
                                Decorator { Grid.column: 1, margin: (4.0, 0.0, 0.0, 0.0), Icon { path: icons::SHIELD, size: 14.0, color: lively } }
                            }
                            if look.muted {
                                Decorator { Grid.column: 2, margin: (4.0, 0.0, 0.0, 0.0), Icon { path: icons::MUTED, size: 14.0, color: faint } }
                            }
                        }
                        StackPanel {
                            Grid.column: 2,
                            orientation: Orientation::Horizontal,
                            spacing: 3.0,
                            margin: (6.0, 0.0, 0.0, 0.0),
                            if look.failed {
                                Icon { path: icons::WARNING, size: 15.0, color: if active { ink } else { p.danger } }
                            } else if let Some(read) = look.sent {
                                Icon { path: if read { icons::CHECK_TWICE } else { icons::CHECK }, size: 16.0, color: lively }
                            }
                            { line(look.time.clone(), Font::SMALL, second) }
                        }
                    }
                    Grid {
                        Grid.row: 1,
                        column_definitions: "Auto,Auto,*,Auto",
                        height: room(20.0, &[Font::BODY]),
                        if !look.who.is_empty() {
                            {
                                line(format!("{}: ", look.who), Font::BODY - 0.5, match (look.draft, active) {
                                    (true, false) => p.danger,
                                    _ => ink,
                                })
                                .max_width(110.0)
                            }
                        }
                        if let Some(small) = look.small.clone() {
                            Border {
                                Grid.column: 1,
                                width: 18.0,
                                height: 18.0,
                                margin: (0.0, 0.0, 5.0, 0.0),
                                Picture { source: Some(small), radius: CornerRadius::uniform(3.0) }
                            }
                        }
                        if look.typing {
                            Decorator { Grid.column: 1, margin: (1.0, 2.0, 7.0, 0.0), TypingDots { ink: text_ink } }
                        }
                        { line(look.text.clone(), Font::BODY - 0.5, text_ink).grid_column(2) }
                        StackPanel {
                            Grid.column: 3,
                            orientation: Orientation::Horizontal,
                            spacing: 4.0,
                            margin: (8.0, 0.0, 0.0, 0.0),
                            if look.mentions {
                                Badge { text: "@", inverted: active, fresh }
                            }
                            if look.reactions {
                                Badge { text: "\u{2665}", inverted: active, fresh }
                            }
                            if look.unread > 0 {
                                Badge { text: time::compact_count(look.unread), muted: look.muted, inverted: active, fresh }
                            } else if look.mark {
                                Badge { text: " ", muted: look.muted, inverted: active }
                            } else if look.pinned {
                                Icon { path: icons::PIN, size: 15.0, color: faint }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn open_row(peer: PeerId) {
    // On a phone the chat takes the place of the list.
    if ui().is_phone() {
        motion::departs(&format!("chat:{}", peer.0), &format!("row:{}", peer.0));
    }
    ui().open_chat(ThreadKey::chat(peer));
}

/// The actions on a chat in the list.
pub fn chat_menu(peer: PeerId, folder: i32) -> Vec<Entry> {
    let now = time::now();
    let client = client();
    let store = client.store.borrow();
    let Some(chat) = store.chats.get(&peer) else { return Vec::new() };
    let pinned = store.is_pinned_in(chat, folder);
    let (archived, unread) = (chat.archived, chat.has_unread() || chat.unread_mentions + chat.unread_reactions > 0);
    let mut entries = Vec::new();
    if !ui().is_phone() {
        entries.push(entry(icons::OPEN, "Open in new tab", move || ui().open_in_tab(ThreadKey::chat(peer))));
        entries.push(Entry::Line);
    }
    entries.push(entry(icons::PIN, if pinned { "Unpin" } else { "Pin to the top" }, move || {
        crate::common::client().pin_chat(peer, folder, !pinned);
    }));
    if pinned && folder == FOLDER_ALL {
        let list = store.chat_list(folder, now);
        let count = list.iter().filter(|peer| store.chats.get(peer).is_some_and(|chat| store.is_pinned_in(chat, folder))).count();
        if let Some(at) = list.iter().position(|known| *known == peer) {
            if at > 0 {
                entries.push(entry(icons::UP, "Move up", move || crate::common::client().move_pinned(peer, at - 1)));
            }
            if at + 1 < count {
                entries.push(entry(icons::DOWN, "Move down", move || crate::common::client().move_pinned(peer, at + 1)));
            }
        }
    }
    if peer != store.self_peer() {
        let place = NotifyPlace::Chat(peer);
        entries.push(mute_entry(place, move || ui().push_left(LeftPage::Settings(Section::NoticesOf(place)))));
    }
    entries.push(entry(
        if unread { icons::CHECK_TWICE } else { icons::CHAT },
        if unread { "Mark as read" } else { "Mark as unread" },
        move || crate::common::client().mark_unread(peer, !unread),
    ));
    if peer != store.self_peer() {
        entries.push(entry(icons::ARCHIVE, if archived { "Unarchive" } else { "Archive" }, move || {
            crate::common::client().archive(peer, !archived)
        }));
    }
    if !store.folders.is_empty() {
        let folders = store
            .folders
            .iter()
            .map(|folder| {
                let member = folder.include.contains(&peer) || folder.pinned.contains(&peer);
                let id = folder.id;
                check(folder.title.clone(), member, move || crate::common::client().set_in_folder(peer, id, !member))
            })
            .collect();
        entries.push(Entry::More { icon: icons::FOLDER, text: "Folders".into(), entries: folders });
    }
    entries.push(Entry::Line);
    drop(store);
    entries.extend(removal_entries(peer));
    entries
}

/// Clearing, leaving and deleting, each after a question.
pub fn removal_entries(peer: PeerId) -> Vec<Entry> {
    let client = client();
    let store = client.store.borrow();
    let Some(chat) = store.chats.get(&peer) else { return Vec::new() };
    let title = store.title(peer);
    let mut entries = Vec::new();
    if !chat.is_broadcast() {
        let title = title.clone();
        let for_all = (peer.is_user() && peer != store.self_peer()).then(|| format!("Also delete for {title}"));
        entries.push(danger(icons::TRASH, "Clear history", move || {
            let text = format!("All messages of \u{201c}{title}\u{201d} will be deleted. This cannot be undone.");
            ui().ask_with("Clear history", &text, "Clear", for_all.clone(), move |all| {
                crate::common::client().clear_history(peer, all)
            });
        }));
    }
    if chat.kind != ChatKind::Saved {
        let (word, question) = match chat.kind {
            ChatKind::Channel => ("Leave channel", "You will no longer receive its posts."),
            ChatKind::Group | ChatKind::Supergroup => ("Leave group", "You will no longer receive its messages."),
            _ => ("Delete chat", "The chat and its messages will be deleted. This cannot be undone."),
        };
        let for_all = peer.is_user().then(|| format!("Also delete for {title}"));
        let icon = if peer.is_user() { icons::TRASH } else { icons::EXIT };
        entries.push(danger(icon, word, move || {
            let yes = if peer.is_user() { "Delete" } else { "Leave" };
            ui().ask_with(word, question, yes, for_all.clone(), move |all| {
                crate::common::client().delete_chat(peer, all);
                if untrack(|| ui().current()).is_some_and(|key| key.peer == peer) {
                    ui().close_chat();
                }
            });
        }));
    }
    entries
}

// ---- The page -------------------------------------------------------------------------------

/// The chats of a folder, or what a search finds.
#[component(rerender)]
pub fn ChatsPage() -> Element {
    let query = ui().query;
    let has_query = query.with(|query| !query.trim().is_empty());
    let phone = ui().is_phone();
    let input: NodeRef<TextBox> = use_hook(NodeRef::new);
    let first = use_hook(|| ui().searches.get_untracked());
    use_effect_with(ui().searches.get(), move |count: &u32| {
        if *count != first {
            if let Some(input) = input.get() {
                focus_soon(&input);
            }
        }
    });
    let folder = ui().folder.get();
    // Another folder comes from its side: the folders are beside each other on a phone, and below
    // each other on the rail.
    let list: NodeRef<ferroui_controls::Decorator> = use_hook(NodeRef::new);
    let last = use_hook(|| Rc::new(std::cell::Cell::new(folder)));
    let before = last.replace(folder);
    if let Some(list) = list.get().filter(|_| before != folder) {
        let place = |id: i32| crate::shell::folders().iter().position(|(known, ..)| *known == id);
        motion::arrives_now(&list, match (untrack(|| place(folder) > place(before)), phone) {
            (true, true) => Way::Right,
            (false, true) => Way::Left,
            (true, false) => Way::Up,
            (false, false) => Way::Drop,
        });
    }
    let title = match folder {
        // A phone names the folders above the chats.
        id if id == FOLDER_ALL || phone && id != FOLDER_ARCHIVE => "Chats".to_string(),
        id => client().read(Part::ACCOUNT, |store| {
            store.folders.iter().find(|folder| folder.id == id).map_or("Chats".into(), |folder| folder.title.clone())
        }),
    };
    rsx! {
        Grid {
            row_definitions: "Auto,Auto,Auto,Auto,*",
            ChatsHead { title, phone }
            Decorator {
                Grid.row: 1,
                margin: (12.0, 0.0, 12.0, 8.0),
                SearchField { value: query, hint: "Search", input_ref: Some(input) }
            }
            if phone && !has_query {
                Decorator { Grid.row: 2, FolderTabs {} }
            }
            if folder > 0 && !has_query {
                Decorator { Grid.row: 3, FolderNews { folder } }
            }
            Decorator {
                Grid.row: 4,
                node_ref(list),
                if has_query {
                    SearchPage { query }
                } else {
                    ChatRows { key: folder, folder }
                }
            }
        }
    }
}

#[component(rerender)]
fn ChatsHead(title: String, phone: bool) -> Element {
    let p = theme().palette();
    let status = use_memo(|| {
        let client = client();
        match (client.mode.get(), client.link.get(), client.updating.get()) {
            (Mode::Live, ferrogram_client::LinkState::Online, false) | (Mode::Demo | Mode::Login, _, _) => "",
            (_, ferrogram_client::LinkState::Online, true) => "Updating...",
            _ => "Connecting...",
        }
    });
    let status = status.get();
    rsx! {
        Grid {
            height: room(54.0, &[Font::HEADING]),
            column_definitions: "Auto,*,Auto",
            margin: (10.0, 0.0, 8.0, 0.0),
            if phone {
                IconButton { icon: icons::MENU, tip: "Menu", size: 40.0, press: act(|| ui().menu.set(true)) }
            }
            StackPanel {
                Grid.column: 1,
                orientation: Orientation::Horizontal,
                spacing: 8.0,
                margin: (8.0, 0.0),
                if !status.is_empty() {
                    Spinner { size: 16.0 }
                }
                {
                    strong(if status.is_empty() { title } else { status.to_string() }, Font::HEADING - 1.0, p.text_primary)
                        .max_width(240.0)
                }
            }
            StackPanel {
                Grid.column: 2,
                orientation: Orientation::Horizontal,
                MenuButton { icon: icons::EDIT, tip: "New chat", entries: Rc::new(new_chat_menu) as Rc<dyn Fn() -> Vec<Entry>> }
                if !phone {
                    PanelButtons { left: true }
                }
            }
        }
    }
}

fn new_chat_menu() -> Vec<Entry> {
    vec![
        entry(icons::GROUP, "New group", || ui().push_left(LeftPage::NewGroup)),
        entry(icons::CHANNEL, "New channel", || ui().push_left(LeftPage::NewChannel { broadcast: true })),
        entry(icons::PERSON_ADD, "New contact", || ui().show(Dialog::NewContact)),
        entry(icons::PEOPLE, "Contacts", || ui().push_left(LeftPage::Contacts)),
    ]
}

/// The buttons that pin a panel, leave it at the edge or hide it.
#[component(rerender)]
pub fn PanelButtons(left: bool) -> Element {
    let place = if left { ui().chats_place() } else { ui().info_place() };
    let pinned = place == PanelPlace::Pinned;
    let set = move |place: PanelPlace| if left { ui().place_chats(place) } else { ui().place_info(place) };
    let narrow = !left && ui().size.with(|size| size.0 < crate::ui::NARROW);
    rsx! {
        StackPanel {
            orientation: Orientation::Horizontal,
            if !narrow {
                IconButton {
                    icon: icons::PIN,
                    tip: if pinned { "Unpin this panel" } else { "Pin this panel beside the chat" },
                    active: pinned,
                    press: act(move || set(if pinned { PanelPlace::AutoHide } else { PanelPlace::Pinned })),
                }
            }
            IconButton {
                icon: if left { icons::PANEL_LEFT } else { icons::CLOSE },
                tip: if left { "Hide this panel" } else { "Close" },
                glyph_size: if left { 20.0 } else { 18.0 },
                press: act(move || match (left, place) {
                    (true, _) => set(PanelPlace::Hidden),
                    (false, _) => ui().close_info(),
                }),
            }
        }
    }
}

/// The chats of one folder. It is made once for a folder, so another one needs another key.
#[component(rerender)]
pub fn ChatRows(folder: i32) -> Element {
    let peers = use_memo(move || {
        let now = client().minute.get();
        client().read(Part::CHATS.and(Part::ACCOUNT), |store| store.chat_list(folder, now))
    });
    let loading = use_memo(|| client().read(Part::CHATS, |store| store.list_loading && store.chats.is_empty()));
    let peers = peers.get();
    if peers.is_empty() {
        return if loading.get() {
            rsx! { Spinner {} }
        } else {
            let (title, text) = match folder {
                FOLDER_ALL => ("No chats yet", "Search for people and groups above, or start a new chat."),
                FOLDER_ARCHIVE => ("The archive is empty", "Archived chats appear here."),
                _ => ("This folder is empty", "Right-click or hold a chat to add it, or edit the folder in Settings."),
            };
            rsx! { Empty { icon: if folder == FOLDER_ARCHIVE { icons::ARCHIVE } else { icons::CHAT }, title, text } }
        };
    }
    let count = peers.len();
    let row = RowMaker(Rc::new(move |index| {
        let peer = peers[index];
        (Key::from(peer.0), rsx! { ChatRow { peer, folder } })
    }));
    rsx! {
        Rows {
            count,
            row_height: room(ROW, &ROW_TEXT),
            row,
            above: (folder == FOLDER_ALL).then(|| rsx! { AboveChats {} }),
            end_space: 8.0,
        }
    }
}

/// The stories and the archive, above the chats.
#[component(rerender)]
fn AboveChats() -> Element {
    let p = theme().palette();
    let stories = use_memo(|| {
        client().read(Part::ACCOUNT, |store| {
            store.stories.iter().filter(|stories| !stories.stories.is_empty()).map(|stories| stories.peer).collect::<Vec<_>>()
        })
    });
    let archive = use_memo(|| {
        let now = client().minute.get();
        client().read(Part::CHATS, |store| {
            let chats = store.chat_list(FOLDER_ARCHIVE, now);
            let names: Vec<String> = chats.iter().take(3).map(|peer| store.title(*peer)).collect();
            (chats.len(), names.join(", "), store.folder_unread(FOLDER_ARCHIVE, now).0)
        })
    });
    let stories = stories.get();
    let own = client().read(Part::CHATS, |store| stories.contains(&store.self_peer()));
    let (archived, names, unread) = archive.get();
    rsx! {
        StackPanel {
            if !stories.is_empty() {
                ScrollViewer {
                    horizontal_scroll_bar_visibility: ScrollBarVisibility::Hidden,
                    vertical_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                    StackPanel {
                        orientation: Orientation::Horizontal,
                        margin: (10.0, 2.0, 10.0, 8.0),
                        spacing: 4.0,
                        if !own {
                            NewStoryButton {}
                        }
                        for peer in stories {
                            StoryButton { key: peer.0, peer }
                        }
                    }
                }
            }
            if archived > 0 {
                Button {
                    class: "row",
                    height: room(48.0, &[Font::BODY]),
                    margin: (6.0, 1.0),
                    corner_radius: Radius::SURFACE,
                    on_click: |_| ui().push_left(LeftPage::Archive),
                    Grid {
                        column_definitions: "Auto,Auto,*,Auto",
                        margin: (10.0, 0.0),
                        Border { width: 50.0, Icon { path: icons::ARCHIVE, size: 22.0, color: p.text_secondary } }
                        { strong("Archive", Font::BODY, p.text_primary).grid_column(1).margin((12.0, 0.0, 8.0, 0.0)) }
                        { line(names, Font::CAPTION, p.text_secondary).grid_column(2) }
                        if unread > 0 {
                            Decorator { Grid.column: 3, margin: (8.0, 0.0, 0.0, 0.0), Badge { text: unread.to_string(), muted: true } }
                        }
                    }
                }
            }
        }
    }
}

/// The width of a small name below a picture.
fn wide(usual: f64) -> f64 {
    (usual * scaled(Font::SMALL) / Font::SMALL).min(92.0)
}

/// Posts the first story.
#[component(rerender)]
fn NewStoryButton() -> Element {
    let p = theme().palette();
    rsx! {
        Button {
            class: "plain",
            width: wide(66.0),
            height: room(78.0, &[Font::SMALL]),
            corner_radius: Radius::SURFACE,
            ToolTip.tip: "New story",
            AutomationProperties.name: "New story",
            on_click: |_| new_story(),
            StackPanel {
                spacing: 5.0,
                Border {
                    width: 52.0,
                    height: 52.0,
                    corner_radius: 26.0,
                    background: color(p.accent_subtle),
                    Icon { path: icons::PLUS, size: 22.0, color: p.accent }
                }
                { line("My story", Font::SMALL, p.text_secondary).horizontal_alignment(HorizontalAlignment::Center).max_width(wide(66.0) - 4.0) }
            }
        }
    }
}

#[component(rerender)]
fn StoryButton(peer: PeerId) -> Element {
    let p = theme().palette();
    let name = client().read(Part::CHATS, |store| {
        if peer == store.self_peer() {
            return "My story".to_string();
        }
        store.peer_name(peer).split(' ').next().unwrap_or_default().to_string()
    });
    rsx! {
        Button {
            class: "plain",
            width: wide(66.0),
            height: room(78.0, &[Font::SMALL]),
            corner_radius: Radius::SURFACE,
            ToolTip.tip: "View stories",
            AutomationProperties.name: format!("View stories: {name}"),
            on_click: move |_| ui().open_story(peer, &format!("ring:{}", peer.0)),
            StackPanel {
                spacing: 5.0,
                Decorator {
                    horizontal_alignment: HorizontalAlignment::Center,
                    with(move |ring| motion::lives(ring, format!("ring:{}", peer.0))),
                    PeerFace { peer, size: 52.0, marks: true, own: true }
                }
                { line(name, Font::SMALL, p.text_secondary).horizontal_alignment(HorizontalAlignment::Center).max_width(wide(66.0) - 4.0) }
            }
        }
    }
}

#[component(rerender)]
pub fn ArchivePage() -> Element {
    rsx! {
        Grid {
            row_definitions: "Auto,*",
            PageHead { title: "Archive", back: Some(act(|| ui().pop_left())) }
            Decorator { Grid.row: 1, ChatRows { folder: FOLDER_ARCHIVE } }
        }
    }
}

// ---- Search ---------------------------------------------------------------------------------

#[component(rerender)]
fn SearchPage(query: Signal<String>) -> Element {
    // Nothing until the first answer.
    let found = use_signal(|| None::<SearchResult>);
    let turn = use_hook(|| Rc::new(std::cell::Cell::new(0_u32)));
    let asked = turn.clone();
    use_effect_with(query.get(), move |text: &String| {
        let text = text.clone();
        let turn = asked.clone();
        turn.set(turn.get() + 1);
        let mine = turn.get();
        // A pause in the typing starts the search.
        ferrogram_client::host::after(Duration::from_millis(220), move || {
            if turn.get() != mine || !found.is_alive() {
                return;
            }
            client().search_everywhere(&text, move |result| {
                if turn.get() == mine && found.is_alive() {
                    found.set(Some(result));
                }
            });
        });
    });
    let p = theme().palette();
    let Some(result) = found.get() else { return rsx! { Spinner {} } };
    let nothing = result.peers.is_empty() && result.sponsored.is_empty() && result.global.is_empty() && result.messages.is_empty();
    if nothing {
        return if result.loading {
            rsx! { Spinner {} }
        } else {
            rsx! { Empty { icon: icons::SEARCH, title: "Nothing found", text: "Try a name, a username or a word from a message." } }
        };
    }
    let text = query.get();
    let total = result.total.max(result.messages.len() as i32);
    rsx! {
        ScrollViewer {
            horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
            vertical_scroll_bar_visibility: ScrollBarVisibility::Auto,
            StackPanel {
                margin: (6.0, 0.0, 6.0, 16.0),
                if !result.peers.is_empty() {
                    { strong("Chats and contacts", Font::CAPTION, p.accent_light).margin((10.0, 6.0)) }
                    for peer in result.peers.iter().take(30).copied() {
                        PeerRow { key: peer.0, peer, press: PeerAction(Rc::new(|peer| ui().open_peer(peer))) }
                    }
                }
                for found in result.sponsored.iter().cloned() {
                    SponsoredPeerRow { key: format!("ad{}", found.peer.0), found }
                }
                if !result.global.is_empty() {
                    { strong("Global search", Font::CAPTION, p.accent_light).margin((10.0, 10.0, 10.0, 6.0)) }
                    for peer in result.global.iter().take(20).copied() {
                        PeerRow { key: peer.0, peer, press: PeerAction(Rc::new(|peer| ui().open_peer(peer))) }
                    }
                }
                if !result.messages.is_empty() {
                    {
                        strong(format!("{} {}", time::grouped(total), if total == 1 { "message" } else { "messages" }), Font::CAPTION, p.accent_light)
                            .margin((10.0, 10.0, 10.0, 6.0))
                    }
                    for message in result.messages.iter().take(60).cloned() {
                        FoundMessage { key: format!("{}:{}", message.peer.0, message.id.0), message, text: text.clone(), named: true }
                    }
                }
            }
        }
    }
}

/// A message that a search found.
#[component(rerender)]
pub fn FoundMessage(message: MessageRef, text: String, #[prop(default = false)] named: bool) -> Element {
    let p = theme().palette();
    let now = client().minute.get();
    let (chat, sender) = client().read(Part::CHATS, |store| (store.title(message.peer), store.sender_name(&message)));
    let title = if named { chat } else { sender.clone() };
    let peer = if named { message.peer } else { message.sender.unwrap_or(message.peer) };
    let excerpt = excerpt(&message.summary(), &text);
    let excerpt = match named && !message.peer.is_user() && !sender.is_empty() {
        true => format!("{sender}: {excerpt}"),
        false => excerpt,
    };
    let (key, id) = (message.key(), message.id);
    rsx! {
        Button {
            class: "row",
            height: room(60.0, &[Font::BODY, Font::BODY]),
            corner_radius: Radius::SURFACE,
            on_click: move |_| ui().open_message(key, id),
            Grid {
                column_definitions: "Auto,*,Auto",
                margin: (10.0, 0.0),
                PeerFace { peer, size: 42.0 }
                StackPanel {
                    Grid.column: 1,
                    margin: (12.0, 0.0, 8.0, 0.0),
                    spacing: 3.0,
                    vertical_alignment: VerticalAlignment::Center,
                    { strong(title, Font::BODY, p.text_primary) }
                    { line(excerpt, Font::CAPTION + 0.5, p.text_secondary) }
                }
                {
                    line(time::list_time(message.date, now), Font::SMALL, p.text_secondary)
                        .grid_column(2)
                        .vertical_alignment(VerticalAlignment::Top)
                        .margin((0.0, 11.0, 0.0, 0.0))
                }
            }
        }
    }
}

/// The part of a long text around what was searched for.
fn excerpt(text: &str, query: &str) -> String {
    let lower = text.to_lowercase();
    let at = lower.find(&query.trim().to_lowercase()).unwrap_or(0);
    let before = lower[..at].chars().count();
    if before <= 24 {
        return text.to_string();
    }
    let start = text.char_indices().nth(before - 14).map_or(0, |(index, _)| index);
    format!("\u{2026}{}", &text[start..])
}

/// How long ago somebody was here, for sorting.
pub fn seen_rank(user: &User, now: i64) -> i64 {
    match user.presence {
        _ if user.is_online(now) => i64::MAX,
        Presence::Online { until } => until,
        Presence::Offline { was_online } => was_online,
        Presence::Recently => now - 86_400,
        Presence::LastWeek => now - 7 * 86_400,
        Presence::LastMonth => now - 30 * 86_400,
        Presence::Hidden => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::excerpt;

    #[test]
    fn an_excerpt_shows_the_word_that_was_found() {
        assert_eq!(excerpt("short text", "text"), "short text");
        let long = "a very long message whose interesting word is far behind";
        let part = excerpt(long, "Interesting");
        assert!(part.starts_with('\u{2026}') && part.contains("interesting"), "{part}");
        assert_eq!(excerpt("nothing here", "missing"), "nothing here");
    }
}
