//! The window: the rail with the folders, the panels, the documents, and what lies above them.

use crate::chat_list::{ArchivePage, ChatsPage};
use crate::chat_view::ChatView;
use crate::common::*;
use crate::dialogs::Dialogs;
use crate::info::InfoPanel;
use crate::keyboard::ScreenKeys;
use crate::lock::LockPage;
use crate::login::LoginPage;
use crate::mini_app::MiniApps;
use crate::notifications::NewsBanner;
use crate::people::{ContactsPage, NewChannelPage, NewGroupPage};
use crate::settings::{FolderPage, SettingsPage};
use crate::swipe::SwipeArea;
use crate::ui::{parse_chat_id, Playing, PHONE};
use crate::viewer::{FilePreview, Stories, Viewer};
use ferrogram_client::host::host;
use ferrogram_controls::reading::{room, scaled};
use ferrogram_controls::Seek;
use ferrogram_core::{FOLDER_ALL, FOLDER_ARCHIVE};
use ferrogram_dock::{Documents, Dragged, Panel, Panels, Place, MAIN};
use ferroui_base::input::KeyModifiers;
use ferroui_base::interactivity::RoutingStrategies;
use std::cell::Cell;

const RAIL: f64 = 68.0;
const RAIL_TEXT: f64 = 10.5;

/// The rail is as wide as its words need.
fn rail_width() -> f64 {
    (RAIL * scaled(RAIL_TEXT) / RAIL_TEXT).min(104.0)
}

/// Everything in the window.
#[component]
pub fn Shell() -> Element {
    let size = ui().size;
    let mode = client().mode;
    let accounts = client().accounts;
    // Another account is another window: nothing of the one before is kept.
    let locked = memo(|_| client().is_locked());
    effect(move || {
        if locked.get() {
            untrack(crate::lock::clear_up);
        }
    });
    let account = memo(move |_| (mode.get() != Mode::Login).then(|| accounts.with(|accounts| accounts.active)));
    rsx! {
        Grid {
            row_definitions: "*,Auto",
            background: move || color(ui().theme.get().palette().window_bg),
            on_holding: |e| note_hold(e),
            on_size_changed: move |e| {
                let new = e.new_size();
                // A phone shows one page: the chat stays in front, not the details beside it.
                if new.width < PHONE && size.get_untracked().0 >= PHONE {
                    ui().right.set(Vec::new());
                }
                let grown = new.width >= PHONE && size.get_untracked().0 < PHONE;
                size.set_if_changed((new.width, new.height));
                if grown && untrack(|| ui().info_place()) == PanelPlace::Pinned {
                    ui().fill_info();
                }
            },
            with(|root| {
                crate::keyboard::follow_focus(root);
                let weak = root.downgrade();
                let listens = std::cell::Cell::new(false);
                root.attached_to_visual_tree(move |_| {
                    let Some(root) = weak.upgrade() else { return };
                    if let Some(window) = ferroui_controls::TopLevel::get_top_level(Some(&root)) {
                        crate::system::follow_window(&window);
                        // The window has the keys while nothing in it has the focus.
                        if !listens.replace(true) {
                            let pressed = ferroui_base::input::InputElement::key_down_event();
                            let _ = window.add_handler_with(pressed, |_, e| keys(e), RoutingStrategies::BUBBLE, false);
                            // Before the one that goes from one element to the next.
                            let _ = window.add_handler_with(pressed, |_, e| tab(e), RoutingStrategies::TUNNEL, false);
                        }
                    }
                })
                .detach();
            }),
            // It stays as it is behind the lock, and nothing of it is on the screen.
            Grid {
                is_visible: move || !locked.get(),
                { dynamic(move || match account.get() {
                    Some(slot) => {
                        crate::system::login_ended();
                        rsx! { Main { key: slot as i64 } }
                    }
                    None => rsx! { LoginPage { key: -1 } },
                }) }
                NewsBanner {}
                Dialogs {}
                crate::photo_editor::PhotoEditors {}
                Notices {}
            }
            { show(move || locked.get(), || rsx! { LockPage {} }) }
            ScreenKeys {}
        }
    }
}

/// The keys that work everywhere.
fn keys(e: &ferroui_base::input::KeyEventArgs) {
    if client().mode.get_untracked() == Mode::Login || client().is_locked_now() {
        return;
    }
    let command = e.key_modifiers.contains(KeyModifiers::CONTROL) || e.key_modifiers.contains(KeyModifiers::META);
    let ui = ui();
    match e.key {
        KeyName::Escape => {
            if ui.back() {
                e.set_handled(true);
            }
        }
        KeyName::F if command => {
            e.set_handled(true);
            find_in_chat();
        }
        KeyName::K if command => {
            e.set_handled(true);
            search_everywhere();
        }
        KeyName::OemComma if command => {
            e.set_handled(true);
            ui.push_left(LeftPage::Settings(Section::Main));
        }
        KeyName::Down | KeyName::Up if e.key_modifiers.contains(KeyModifiers::ALT) => {
            e.set_handled(true);
            next_chat(if e.key == KeyName::Down { 1 } else { -1 });
        }
        KeyName::V if command && !e.key_modifiers.contains(KeyModifiers::ALT) => {
            if let Some(input) = written_to(e) {
                e.set_handled(true);
                input.paste();
            }
        }
        KeyName::End if !covered() && crate::keyboard::written_in(e).is_none() => {
            if let Some(key) = untrack(|| ui.current()) {
                e.set_handled(true);
                crate::message_list::show_end(key);
            }
        }
        KeyName::PageUp | KeyName::PageDown if !command && !covered() => {
            if let Some(key) = untrack(|| ui.current()) {
                if crate::message_list::turn_page(key, e.key == KeyName::PageUp) {
                    e.set_handled(true);
                }
            }
        }
        KeyName::D0 if command && !covered() => {
            e.set_handled(true);
            ui.open_chat(ThreadKey::chat(PeerId::user(client().me())));
        }
        key if command && !covered() => {
            const PLACES: [KeyName; 9] =
                [KeyName::D1, KeyName::D2, KeyName::D3, KeyName::D4, KeyName::D5, KeyName::D6, KeyName::D7, KeyName::D8, KeyName::D9];
            let Some(at) = PLACES.iter().position(|place| *place == key) else { return };
            let folders = untrack(folders);
            // The last one is the archive, as the last of the rail.
            let found = if at == 8 { folders.last() } else { folders.get(at) };
            if let Some((id, ..)) = found {
                e.set_handled(true);
                open_folder(*id);
            }
        }
        // The text of the key comes after the key, and then the input has the focus.
        _ if !command && !e.key_modifiers.contains(KeyModifiers::ALT) && e.key_symbol.as_deref().is_some_and(writes) => {
            written_to(e);
        }
        _ => {}
    }
}

/// The next chat or the one before it, with Control and Tab.
fn tab(e: &ferroui_base::input::KeyEventArgs) {
    if e.key == KeyName::Tab && e.key_modifiers.contains(KeyModifiers::CONTROL) && client().mode.get_untracked() != Mode::Login && !covered() {
        e.set_handled(true);
        next_chat(if e.key_modifiers.contains(KeyModifiers::SHIFT) { -1 } else { 1 });
    }
}

/// Whether something lies over the chats.
fn covered() -> bool {
    let ui = ui();
    client().is_locked_now()
        || untrack(|| ui.dialog.with(Option::is_some) || ui.viewing.with(Option::is_some) || ui.story.with(Option::is_some) || ui.app.get().is_some())
        || crate::widgets::menu_is_open()
}

/// Whether a key writes something. A space presses what has the focus.
fn writes(symbol: &str) -> bool {
    !symbol.is_empty() && !symbol.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// The input of the chat in front, for what is typed where nothing takes text. It gets the focus.
fn written_to(e: &ferroui_base::input::KeyEventArgs) -> Option<Ref<TextBox>> {
    if covered() || crate::keyboard::written_in(e).is_some() {
        return None;
    }
    let input = crate::composer::input_of(untrack(|| ui().current())?)?;
    input.focus();
    Some(input)
}

pub fn find_in_chat() {
    if client().is_locked_now() {
        return;
    }
    if let Some(key) = untrack(|| ui().current()) {
        ui().searching.set(Some(key));
    }
}

pub fn search_everywhere() {
    if client().is_locked_now() {
        return;
    }
    let ui = ui();
    ui.left.set(vec![LeftPage::Chats]);
    if untrack(|| ui.chats_place()) != PanelPlace::Pinned {
        ui.left_open.set(true);
    }
    ui.searches.update(|count| *count += 1);
}

/// Opens the chat below or above the one in front.
pub fn next_chat(by: isize) {
    if client().is_locked_now() {
        return;
    }
    let ui = ui();
    let folder = ui.folder.get_untracked();
    let list = client().store.borrow().chat_list(folder, time::now());
    let at = untrack(|| ui.current()).and_then(|key| list.iter().position(|peer| *peer == key.peer));
    let to = at.map_or(0, |at| at as isize + by);
    if let Some(peer) = usize::try_from(to).ok().and_then(|to| list.get(to)) {
        ui.open_chat(ThreadKey::chat(*peer));
    }
}

/// The chats of somebody who is signed in.
#[component]
fn Main() -> Element {
    let documents = Documents::new(Rc::new(document_view));
    *ui().documents.borrow_mut() = Some(documents.clone());
    on_cleanup(|| {
        ui().documents.borrow_mut().take();
    });
    // The tab of the main document carries the name of its chat.
    {
        let documents = documents.clone();
        effect(move || {
            let chat = ui().chat.get();
            let title = chat.map_or("Chat".to_string(), crate::ui::title_of);
            documents.set_title(MAIN, &title);
        });
    }
    let phone = memo(|_| ui().is_phone());
    rsx! {
        Grid {
            {
                show_else(
                    move || phone.get(),
                    || rsx! { Phone {} },
                    move || {
                        let documents = documents.clone();
                        rsx! { Wide { documents } }
                    },
                )
            }
            Drawer {}
            Viewer {}
            Stories {}
            MiniApps {}
        }
    }
}

fn document_view(id: &str) -> Element {
    if id == MAIN {
        return rsx! { MainDocument {} };
    }
    // It may be moved to a window of its own, which is covered as well.
    crate::lock::veiled(match parse_chat_id(id) {
        Some(thread) => rsx! { ChatView { thread } },
        None => file_view(id),
    })
}

/// An article or a file.
fn file_view(id: &str) -> Element {
    match crate::article::address_of(id) {
        Some(_) => rsx! { crate::article::ArticlePage { key: id.to_string(), id: id.to_string() } },
        None => rsx! { FilePreview { key: id.to_string(), id: id.to_string() } },
    }
}

#[component(rerender)]
fn MainDocument() -> Element {
    match ui().chat.get() {
        Some(thread) => rsx! { ChatView { key: crate::ui::chat_id(thread), thread } },
        None => rsx! { NoChat {} },
    }
}

/// What the middle shows before a chat is chosen.
#[component(rerender)]
fn NoChat() -> Element {
    let theme = theme();
    let p = theme.palette();
    let hidden = ui().chats_place() == PanelPlace::Hidden;
    rsx! {
        Grid {
            ferrogram_controls::Wallpaper { theme, sparse: true }
            StackPanel {
                horizontal_alignment: HorizontalAlignment::Center,
                vertical_alignment: VerticalAlignment::Center,
                spacing: 12.0,
                Border {
                    background: color(p.service_bg),
                    corner_radius: 15.0,
                    padding: (14.0, 6.0),
                    { line("Select a chat to start messaging", Font::BODY, p.service_text) }
                }
                if hidden {
                    Decorator { horizontal_alignment: HorizontalAlignment::Center, WordButton { text: "Show chats", icon: icons::PANEL_LEFT, press: act(|| ui().place_chats(PanelPlace::Pinned)) } }
                }
            }
        }
    }
}

// ---- A wide window --------------------------------------------------------------------------

fn place_of(place: PanelPlace) -> Place {
    match place {
        PanelPlace::Pinned => Place::Pinned,
        PanelPlace::AutoHide => Place::Edge,
        PanelPlace::Hidden => Place::Hidden,
    }
}

#[component]
fn Wide(documents: Rc<Documents>) -> Element {
    let settings = client().settings;
    let left = Panel {
        place: memo(|_| place_of(ui().chats_place())),
        width: memo(move |_| settings.with(|settings| settings.chats_width)),
        least: 260.0,
        most: 520.0,
        open: ui().left_open,
        resized: Rc::new(|width| client().set(|settings| settings.chats_width = width)),
        view: Rc::new(|| rsx! { LeftPanel {} }),
        strip: Rc::new(|| rsx! { LeftStrip {} }),
    };
    let right = Panel {
        place: memo(|_| if ui().has_info() { place_of(ui().info_place()) } else { Place::Hidden }),
        width: memo(move |_| settings.with(|settings| settings.info_width)),
        least: 280.0,
        most: 460.0,
        open: ui().right_open,
        resized: Rc::new(|width| client().set(|settings| settings.info_width = width)),
        view: Rc::new(|| rsx! { InfoPanel {} }),
        strip: Rc::new(|| rsx! { RightStrip {} }),
    };
    // A pinned panel never stands empty.
    effect(|| {
        if ui().info_place() != PanelPlace::Hidden && ui().current().is_some() && ui().right.with(Vec::is_empty) {
            untrack(|| ui().fill_info());
        }
    });
    let (control, dragged) = (documents.control(), documents.dragged);
    let tabs = documents.clone();
    effect(move || tabs.set_accent(ui().theme.get().palette().accent));
    // What the host draws over the window would hide the places for the tab.
    let dragging = memo(move |_| dragged.with(Option::is_some));
    let counted = Cell::new(false);
    effect(move || {
        let now = dragging.get();
        if counted.replace(now) != now {
            ui().covered.update(|count| *count = if now { *count + 1 } else { count.saturating_sub(1) });
        }
    });
    let middle: Rc<dyn Fn() -> Element> = Rc::new(move || {
        let documents = Element::Existing(control.clone().upcast());
        rsx! {
            Grid {
                row_definitions: "Auto,*",
                // Until the documents are there, which is a moment after the window.
                background: move || color(ui().theme.get().palette().wallpaper_top),
                PlayerBar {}
                Decorator { Grid.row: 1, { documents } }
                Decorator { Grid.row: 1, is_hit_test_visible: false, DraggedTab { dragged } }
            }
        }
    });
    rsx! {
        Grid {
            column_definitions: "Auto,*",
            Rail {}
            Decorator { Grid.column: 1, Panels { theme: ui().theme, left, right, middle } }
        }
    }
}

/// The name of the tab that is dragged, beside the pointer.
#[component(rerender)]
fn DraggedTab(dragged: Signal<Option<Dragged>>) -> Element {
    // On the desktop a window of its own shows it.
    let Some(Dragged { title, at, room }) = dragged.get().filter(|_| cfg!(target_family = "wasm")) else { return rsx! { Border {} } };
    let p = theme().palette();
    // At the far edges it is on the other side of the pointer.
    let (left, above) = (at.x > room.width - 260.0, at.y > room.height - 60.0);
    let (x, right) = if left { (0.0, (room.width - at.x).max(0.0) + 12.0) } else { (at.x + 14.0, 0.0) };
    let (y, bottom) = if above { (0.0, (room.height - at.y).max(0.0) + 12.0) } else { (at.y + 16.0, 0.0) };
    rsx! {
        Border {
            horizontal_alignment: if left { HorizontalAlignment::Right } else { HorizontalAlignment::Left },
            vertical_alignment: if above { VerticalAlignment::Bottom } else { VerticalAlignment::Top },
            margin: (x, y, right, bottom),
            padding: (12.0, 7.0),
            corner_radius: Radius::CONTROL,
            background: color(p.surface_elevated),
            border_brush: color(p.accent),
            border_thickness: 1.0,
            { strong(title, Font::CAPTION, p.text_primary).max_width(220.0) }
        }
    }
}

/// The pages on the left: the chats, and what opens over them.
#[component(rerender)]
fn LeftPanel() -> Element {
    let p = theme().palette();
    let (page, depth) = ui().left.with(|pages| (pages.last().copied().unwrap_or(LeftPage::Chats), pages.len()));
    let holder: NodeRef<ferroui_controls::Decorator> = use_hook(NodeRef::new);
    let last = use_hook(|| Rc::new(Cell::new((page, depth))));
    let before = last.replace((page, depth));
    if let Some(holder) = holder.get().filter(|_| before.0 != page) {
        motion::arrives_now(&holder, turn(before.1, depth));
    }
    let content = match page {
        LeftPage::Chats => rsx! { ChatsPage { key: "chats" } },
        LeftPage::Archive => rsx! { ArchivePage { key: "archive" } },
        LeftPage::Contacts => rsx! { ContactsPage { key: "contacts" } },
        LeftPage::NewGroup => rsx! { NewGroupPage { key: "group" } },
        LeftPage::NewChannel { broadcast } => rsx! { NewChannelPage { key: format!("channel{broadcast}"), broadcast } },
        LeftPage::Settings(section) => rsx! { SettingsPage { key: format!("{section:?}"), section } },
        LeftPage::Folder(id) => rsx! { FolderPage { key: format!("folder{id}"), id } },
    };
    rsx! { Border { background: color(p.sidebar_bg), Decorator { node_ref(holder), { content } } } }
}

/// The chats as faces, at the edge.
#[component(rerender)]
fn LeftStrip() -> Element {
    let now = client().minute.get();
    let folder = ui().folder.get();
    let chats: Vec<(PeerId, i32, bool)> = client().read(Part::CHATS.and(Part::ACCOUNT), |store| {
        store
            .chat_list(folder, now)
            .into_iter()
            .take(30)
            .filter_map(|peer| store.chats.get(&peer).map(|chat| (peer, chat.unread, chat.is_muted(now))))
            .collect()
    });
    let front = ui().current().map(|key| key.peer);
    let p = theme().palette();
    let faces: Vec<Element> = chats
        .into_iter()
        .map(|(peer, unread, muted)| {
            let chosen = front == Some(peer);
            rsx! {
                Button {
                    key: peer.0,
                    class: "plain",
                    width: 42.0,
                    height: 42.0,
                    corner_radius: Radius::SURFACE,
                    background: color(if chosen { p.accent_subtle } else { 0 }),
                    ToolTip.tip: client().chat_title(peer),
                    AutomationProperties.name: client().chat_title(peer),
                    on_click: move |_| ui().open_chat(ThreadKey::chat(peer)),
                    Grid {
                        PeerFace { peer, size: 32.0, behind: p.sidebar_bg }
                        if unread > 0 {
                            Decorator {
                                horizontal_alignment: HorizontalAlignment::Right,
                                vertical_alignment: VerticalAlignment::Top,
                                margin: (0.0, -3.0, -5.0, 0.0),
                                Badge { text: if unread > 99 { "99+".to_string() } else { unread.to_string() }, muted }
                            }
                        }
                    }
                }
            }
        })
        .collect();
    rsx! {
        Grid {
            row_definitions: "Auto,*",
            Decorator { margin: (4.0, 9.0, 4.0, 6.0), IconButton { icon: icons::PANEL_LEFT, tip: "Open chats", press: act(|| ui().toggle_chats()) } }
            ScrollViewer {
                Grid.row: 1,
                vertical_scroll_bar_visibility: ScrollBarVisibility::Hidden,
                StackPanel { horizontal_alignment: HorizontalAlignment::Center, spacing: 2.0, { in_order(faces) } }
            }
        }
    }
}

/// The pages of the information, at the edge.
#[component(rerender)]
fn RightStrip() -> Element {
    // A file in front has no chat: the panel keeps showing the one it was opened from.
    let shown = ui().current().or(ui().chat.get()).map(|key| key.peer);
    let Some(peer) = shown.or_else(|| ui().right.with(|pages| pages.first().map(|page| page.peer()))) else {
        return border().into_element();
    };
    let group = client().read(Part::CHATS, |store| store.chats.get(&peer).is_some_and(Chat::is_group));
    let show = move |page: RightPage| {
        act(move || ui().show_right(if page == RightPage::Info(peer) { vec![page] } else { vec![RightPage::Info(peer), page] }))
    };
    use ferrogram_client::MediaKind;
    rsx! {
        StackPanel {
            margin: (4.0, 9.0),
            spacing: 2.0,
            IconButton { icon: icons::INFO, tip: "Information", press: show(RightPage::Info(peer)) }
            IconButton { icon: icons::PICTURE, tip: "Photos and videos", press: show(RightPage::Shared(peer, MediaKind::Media)) }
            IconButton { icon: icons::FILE, tip: "Files", press: show(RightPage::Shared(peer, MediaKind::Files)) }
            IconButton { icon: icons::LINK, tip: "Links", press: show(RightPage::Shared(peer, MediaKind::Links)) }
            if group {
                IconButton { icon: icons::PEOPLE, tip: "Members", press: show(RightPage::Members(peer)) }
            }
        }
    }
}

// ---- The rail -------------------------------------------------------------------------------

/// What the rail and the drawer list: all chats, the folders and the archive.
pub fn folders() -> Vec<(i32, &'static str, String, usize, bool)> {
    let now = client().minute.get();
    client().read(Part::CHATS.and(Part::ACCOUNT), |store| {
        let mut list = vec![(FOLDER_ALL, icons::CHAT, "All chats".to_string())];
        for folder in &store.folders {
            let icon = match () {
                _ if folder.channels && !folder.groups => icons::CHANNEL,
                _ if folder.bots && !folder.groups && !folder.contacts => icons::CODE,
                _ if folder.groups && !folder.contacts => icons::GROUP,
                _ if folder.contacts && !folder.groups => icons::PERSON,
                _ => icons::FOLDER,
            };
            list.push((folder.id, icon, folder.title.clone()));
        }
        if store.chats.values().any(|chat| chat.archived) {
            list.push((FOLDER_ARCHIVE, icons::ARCHIVE, "Archive".to_string()));
        }
        list.into_iter()
            .map(|(id, icon, title)| {
                let (count, loud) = store.folder_unread(id, now);
                (id, icon, title, count, loud)
            })
            .collect()
    })
}

pub fn open_folder(id: i32) {
    batch(|| {
        let ui = ui();
        ui.folder.set(id);
        ui.query.set(String::new());
        ui.left.set(vec![LeftPage::Chats]);
        ui.menu.set_if_changed(false);
        if untrack(|| ui.chats_place()) != PanelPlace::Pinned {
            ui.left_open.set_if_changed(true);
        }
    });
}

fn folder_menu(id: i32) -> Vec<Entry> {
    let mut entries = vec![entry(icons::CHECK_TWICE, "Mark all as read", move || {
        let list = client().store.borrow().chat_list(id, time::now());
        for peer in list {
            let unread = client().store.borrow().chats.get(&peer).is_some_and(|chat| chat.unread > 0 || chat.unread_mark);
            if unread {
                client().mark_unread(peer, false);
            }
        }
    })];
    if id > 0 {
        entries.push(entry(icons::EDIT, "Edit folder", move || ui().push_left(LeftPage::Folder(id))));
        if client().store.borrow().folders.iter().any(|folder| folder.id == id && folder.can_be_shared()) {
            entries.push(entry(icons::LINK, "Share folder", move || ui().show(Dialog::FolderLink { folder: id, url: String::new() })));
        }
    }
    entries.push(entry(icons::PLUS, "New folder", || ui().push_left(LeftPage::Folder(0))));
    entries
}

/// The folder before or after the one that is shown.
pub fn folder_beside(step: isize) -> Option<i32> {
    let list: Vec<i32> = client().store.borrow().folders.iter().map(|folder| folder.id).collect();
    let now = ui().folder.get_untracked();
    let all: Vec<i32> = std::iter::once(FOLDER_ALL).chain(list).collect();
    let at = all.iter().position(|id| *id == now)?;
    all.get(at.checked_add_signed(step)?).copied()
}

/// The folders above the chats, on a phone: there is no rail for them.
#[component(rerender)]
pub fn FolderTabs() -> Element {
    let now = ui().folder.get();
    let tabs: Vec<Element> = folders()
        .into_iter()
        .filter(|(id, ..)| *id != FOLDER_ARCHIVE)
        .map(|(id, _, title, count, loud)| rsx! { FolderTab { key: id as i64, id, title: if id == FOLDER_ALL { "All".to_string() } else { title }, chosen: now == id, count, loud } })
        .collect();
    if tabs.len() < 2 {
        return border().into_element();
    }
    rsx! {
        ScrollViewer {
            horizontal_scroll_bar_visibility: ScrollBarVisibility::Hidden,
            vertical_scroll_bar_visibility: ScrollBarVisibility::Disabled,
            StackPanel { orientation: Orientation::Horizontal, margin: (8.0, 0.0), { in_order(tabs) } }
        }
    }
}

#[component(rerender)]
fn FolderTab(id: i32, title: String, chosen: bool, count: usize, loud: bool) -> Element {
    let p = theme().palette();
    let target: NodeRef<ferroui_controls::Button> = use_hook(NodeRef::new);
    let shown = use_signal(|| ());
    use_effect_with(chosen, move |chosen: &bool| {
        if *chosen {
            // After the row was laid out.
            ferrogram_client::host::after(std::time::Duration::from_millis(30), move || {
                if let Some(target) = Some(target).filter(|_| shown.is_alive()).and_then(|target| target.get()) {
                    target.bring_into_view();
                }
            });
        }
    });
    rsx! {
        Button {
            node_ref(target),
            class: "plain",
            height: room(42.0, &[Font::BODY]),
            padding: (12.0, 0.0),
            corner_radius: Radius::SURFACE,
            on_click: move |_| open_folder(id),
            on_context_requested: move |e| {
                if let Some(target) = target.get() {
                    e.set_handled(true);
                    show_menu(&target.upcast(), true, folder_menu(id));
                }
            },
            Grid {
                StackPanel {
                    orientation: Orientation::Horizontal,
                    spacing: 6.0,
                    vertical_alignment: VerticalAlignment::Center,
                    { strong(title, Font::BODY, if chosen { p.accent_light } else { p.text_secondary }).max_width(180.0) }
                    if count > 0 {
                        Badge { text: if count > 99 { "99+".to_string() } else { count.to_string() }, muted: !loud && !chosen }
                    }
                }
                if chosen {
                    Border {
                        height: 3.0,
                        corner_radius: 1.5,
                        vertical_alignment: VerticalAlignment::Bottom,
                        background: color(p.accent_light),
                        with(|mark| motion::marks(mark, "folder tab")),
                    }
                }
            }
        }
    }
}

#[component(rerender)]
fn Rail() -> Element {
    let p = theme().palette();
    let now = ui().folder.get();
    let page = ui().left.with(|pages| pages.last().copied());
    let in_chats = page == Some(LeftPage::Chats);
    let passcode = client().has_passcode();
    let items: Vec<Element> = folders()
        .into_iter()
        .map(|(id, icon, title, count, loud)| rsx! { RailItem { key: id as i64, icon, title, chosen: in_chats && now == id, count, loud, press: act(move || open_folder(id)), folder: Some(id) } })
        .collect();
    rsx! {
        Border {
            width: rail_width(),
            background: color(p.rail_bg),
            Grid {
                row_definitions: "Auto,*,Auto",
                Decorator { margin: (0.0, 10.0, 0.0, 8.0), horizontal_alignment: HorizontalAlignment::Center, Account {} }
                ScrollViewer {
                    Grid.row: 1,
                    vertical_scroll_bar_visibility: ScrollBarVisibility::Hidden,
                    horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                    StackPanel { spacing: 2.0, { in_order(items) } }
                }
                StackPanel {
                    Grid.row: 2,
                    spacing: 2.0,
                    margin: (0.0, 6.0, 0.0, 10.0),
                    if passcode {
                        RailItem { icon: icons::LOCK, title: "Lock", chosen: false, press: act(|| client().lock()) }
                    }
                    RailItem { icon: icons::PEOPLE, title: "Contacts", chosen: page == Some(LeftPage::Contacts), press: act(|| ui().push_left(LeftPage::Contacts)) }
                    RailItem { icon: icons::SETTINGS, title: "Settings", chosen: matches!(page, Some(LeftPage::Settings(_))), press: act(|| ui().push_left(LeftPage::Settings(Section::Main))) }
                }
            }
        }
    }
}

#[component(rerender)]
fn RailItem(
    icon: &'static str,
    title: String,
    chosen: bool,
    press: Act,
    #[prop(default = 0)] count: usize,
    #[prop(default = false)] loud: bool,
    #[prop(default = None)] folder: Option<i32>,
) -> Element {
    let p = theme().palette();
    let ink = if chosen { p.accent_light } else { p.text_secondary };
    let target: NodeRef<ferroui_controls::Button> = use_hook(NodeRef::new);
    rsx! {
        Button {
            node_ref(target),
            class: "plain",
            width: rail_width() - 8.0,
            height: room(54.0, &[RAIL_TEXT]),
            corner_radius: Radius::SURFACE,
            padding: 0.0,
            horizontal_alignment: HorizontalAlignment::Center,
            horizontal_content_alignment: HorizontalAlignment::Stretch,
            background: color(if chosen { p.accent_subtle } else { 0 }),
            ToolTip.tip: title.clone(),
            AutomationProperties.name: title.clone(),
            on_click: move |_| press(),
            on_context_requested: move |e| {
                if let (Some(folder), Some(target)) = (folder, target.get()) {
                    e.set_handled(true);
                    show_menu(&target.upcast(), true, folder_menu(folder));
                }
            },
            Grid {
            if chosen {
                Border {
                    width: 3.0,
                    height: 20.0,
                    corner_radius: 1.5,
                    margin: (1.0, 0.0),
                    horizontal_alignment: HorizontalAlignment::Left,
                    vertical_alignment: VerticalAlignment::Center,
                    background: color(p.accent),
                    with(|mark| motion::marks(mark, "rail")),
                }
            }
            StackPanel {
                spacing: 3.0,
                vertical_alignment: VerticalAlignment::Center,
                Grid {
                    horizontal_alignment: HorizontalAlignment::Center,
                    Icon { path: icon, size: 22.0, color: ink }
                    if count > 0 {
                        Decorator {
                            horizontal_alignment: HorizontalAlignment::Center,
                            vertical_alignment: VerticalAlignment::Top,
                            margin: (room(26.0, &[Font::SMALL, Font::SMALL]), -7.0, 0.0, 0.0),
                            Badge { text: if count > 99 { "99+".to_string() } else { count.to_string() }, muted: !loud }
                        }
                    }
                }
                { line(title, RAIL_TEXT, ink).max_width(rail_width() - 14.0).horizontal_alignment(HorizontalAlignment::Center) }
            }
            }
        }
    }
}

/// The own picture, with the menu of the account.
#[component(rerender)]
fn Account() -> Element {
    let target: NodeRef<ferroui_controls::Button> = use_hook(NodeRef::new);
    let me = PeerId::user(client().me());
    rsx! {
        Button {
            node_ref(target),
            class: "veil",
            corner_radius: 22.0,
            ToolTip.tip: "Your account",
            AutomationProperties.name: "Your account",
            on_click: move |_| {
                if let Some(target) = target.get() {
                    show_menu(&target.upcast(), true, account_menu());
                }
            },
            PeerFace { peer: me, size: 40.0, own: true }
        }
    }
}

fn panel_menu(left: bool) -> Vec<Entry> {
    let now = client().settings.with_untracked(|settings| if left { settings.chats_panel } else { settings.info_panel });
    [(PanelPlace::Pinned, "Pinned"), (PanelPlace::AutoHide, "Auto-hide"), (PanelPlace::Hidden, "Hidden")]
        .into_iter()
        .map(|(place, title)| check(title, now == place, move || if left { ui().place_chats(place) } else { ui().place_info(place) }))
        .collect()
}

/// The accounts of this device, when there is more than the one that is open.
fn accounts() -> Vec<(u32, String, bool)> {
    client().accounts.with(|accounts| {
        let all = accounts.list.iter().map(|one| (one.slot, one.name.clone(), one.slot == accounts.active));
        if accounts.list.len() > 1 { all.collect() } else { Vec::new() }
    })
}

fn can_add_account() -> bool {
    client().accounts.with(|accounts| accounts.list.len() < ferrogram_client::MOST_ACCOUNTS)
}

fn account_menu() -> Vec<Entry> {
    let me = PeerId::user(client().me());
    let dark = ui().theme.get_untracked().dark;
    let mut entries: Vec<Entry> = untrack(accounts)
        .into_iter()
        .map(|(slot, name, open)| check(name, open, move || client().switch_account(slot)))
        .collect();
    if untrack(can_add_account) {
        let text = if client().is_demo() { "Log in to your account" } else { "Add account" };
        entries.push(entry(icons::PLUS, text, || client().add_account()));
    }
    entries.push(Entry::Line);
    entries.extend([
        entry(icons::BOOKMARK, "Saved Messages", move || ui().open_peer(me)),
        entry(icons::PERSON, "My profile", || ui().push_left(LeftPage::Settings(Section::Profile))),
        entry(icons::PEOPLE, "Contacts", || ui().push_left(LeftPage::Contacts)),
    ]);
    entries.extend(crate::menu_apps::main_apps().into_iter().map(|(name, open)| entry(icons::DEVICES, name, move || open())));
    entries.extend([
        Entry::Line,
        entry(icons::GROUP, "New group", || ui().push_left(LeftPage::NewGroup)),
        entry(icons::CHANNEL, "New channel", || ui().push_left(LeftPage::NewChannel { broadcast: true })),
        Entry::Line,
        Entry::More { icon: icons::PANEL_LEFT, text: "Chats panel".into(), entries: panel_menu(true) },
        Entry::More { icon: icons::PANEL_RIGHT, text: "Information panel".into(), entries: panel_menu(false) },
        entry(if dark { icons::SUN } else { icons::MOON }, if dark { "Light theme" } else { "Dark theme" }, move || {
            client().set(|settings| settings.theme = if dark { ferrogram_client::ThemeChoice::Light } else { ferrogram_client::ThemeChoice::Dark });
        }),
        entry(icons::SETTINGS, "Settings", || ui().push_left(LeftPage::Settings(Section::Main))),
    ]);
    if untrack(|| client().has_passcode()) {
        entries.push(entry(icons::LOCK, "Lock", || client().lock()));
    }
    entries
}

// ---- A phone --------------------------------------------------------------------------------

/// One page fills the window: the file, the information, the chat or the list.
#[component(rerender)]
fn Phone() -> Element {
    let p = theme().palette();
    let (file, chat) = (ui().file.get(), ui().chat.get());
    let info = ui().right.with(|pages| !pages.is_empty());
    let page = match (file, info, chat) {
        (Some(id), ..) => file_view(&id),
        (_, true, _) => rsx! { Border { key: "info", background: color(p.sidebar_bg), InfoPanel {} } },
        // Its messages take swipes themselves.
        (_, _, Some(thread)) => rsx! { ChatView { key: crate::ui::chat_id(thread), thread } },
        _ => rsx! { LeftPanel { key: "left" } },
    };
    let in_chat = ui().file.get().is_none() && !info && chat.is_some();
    // One page deeper comes from the right, over the whole width of it; the way back is shorter.
    let depth = match (ui().file.get().is_some(), info, chat.is_some()) {
        (true, ..) => 3_usize,
        (_, true, _) => 2,
        (_, _, true) => 1,
        _ => 0,
    };
    let holder: NodeRef<ferroui_controls::Decorator> = use_hook(NodeRef::new);
    let last = use_hook(|| Rc::new(Cell::new(depth)));
    let before = last.replace(depth);
    if let Some(holder) = holder.get().filter(|_| before != depth) {
        motion::arrives_now(&holder, if depth > before { Way::Page } else { Way::Left });
    }
    rsx! {
        Grid {
            row_definitions: "Auto,*",
            PlayerBar {}
            Decorator { Grid.row: 1, node_ref(holder), if in_chat { { page } } else { SwipeArea { { page } } } }
        }
    }
}

/// The menu that slides in from the side on a phone.
#[component(rerender)]
fn Drawer() -> Element {
    let p = theme().palette();
    let open = ui().menu.get() && ui().is_phone();
    if !open {
        return border().is_visible(false).into_element();
    }
    let (name, phone) = client().read(Part::CHATS, |store| {
        let user = store.self_user();
        (user.map(User::name).unwrap_or_default(), user.map(|user| format!("+{}", user.phone)).unwrap_or_default())
    });
    let me = PeerId::user(client().me());
    let now = ui().folder.get();
    let close = || ui().menu.set_if_changed(false);
    let lists: Vec<Element> = folders()
        .into_iter()
        .map(|(id, icon, title, count, _)| {
            rsx! { LinkRow { key: id as i64, icon, title, value: if count > 0 { count.to_string() } else if id == now { "\u{2713}".to_string() } else { String::new() }, press: act(move || open_folder(id)) } }
        })
        .collect();
    let known: Vec<Element> = accounts()
        .into_iter()
        .filter(|(.., open)| !open)
        .map(|(slot, name, _)| rsx! { LinkRow { key: slot as i64, icon: icons::PERSON, title: name, press: act(move || client().switch_account(slot)) } })
        .collect();
    let more = can_add_account();
    let apps: Vec<Element> = crate::menu_apps::main_apps()
        .into_iter()
        .map(|(title, open)| rsx! { LinkRow { key: title.clone(), icon: icons::DEVICES, title, press: act(move || { close(); open(); }) } })
        .collect();
    let dark = theme().dark;
    rsx! {
        Grid {
            with(|drawer| motion::leaves(drawer, Way::Fade)),
            Border { background: color(p.scrim), with(|veil| motion::arrives(veil, Way::Fade)), on_pointer_pressed: move |e| { e.set_handled(true); close(); } }
            Border {
                with(|panel| motion::arrives(panel, Way::FromLeft)),
                width: 288.0,
                horizontal_alignment: HorizontalAlignment::Left,
                background: color(p.sidebar_bg),
                box_shadow: shadow(8.0, 0.0, 30.0, color(0x44000000)),
                Grid {
                    row_definitions: "Auto,*",
                    Border {
                        background: color(p.accent_fill),
                        padding: (18.0, 22.0, 18.0, 14.0),
                        StackPanel {
                            spacing: 3.0,
                            Decorator { horizontal_alignment: HorizontalAlignment::Left, margin: (0.0, 0.0, 0.0, 8.0), PeerFace { peer: me, size: 58.0, own: true, behind: p.accent_fill } }
                            { strong(name, Font::TITLE, 0xFFFFFFFF).horizontal_alignment(HorizontalAlignment::Left) }
                            { line(phone, Font::CAPTION, 0xDDFFFFFF).horizontal_alignment(HorizontalAlignment::Left) }
                        }
                    }
                    ScrollViewer {
                        Grid.row: 1,
                        horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                        StackPanel {
                            margin: (0.0, 6.0),
                            { in_order(known) }
                            if more {
                                LinkRow { icon: icons::PLUS, title: if client().is_demo() { "Log in to your account" } else { "Add account" }, press: act(|| client().add_account()) }
                            }
                            Border { height: 1.0, margin: (0.0, 6.0), background: color(p.divider) }
                            { in_order(lists) }
                            Border { height: 1.0, margin: (0.0, 6.0), background: color(p.divider) }
                            LinkRow { icon: icons::BOOKMARK, title: "Saved Messages", press: act(move || { close(); ui().open_peer(me); }) }
                            LinkRow { icon: icons::PEOPLE, title: "Contacts", press: act(|| ui().push_left(LeftPage::Contacts)) }
                            { in_order(apps) }
                            LinkRow { icon: icons::GROUP, title: "New group", press: act(|| ui().push_left(LeftPage::NewGroup)) }
                            LinkRow { icon: icons::CHANNEL, title: "New channel", press: act(|| ui().push_left(LeftPage::NewChannel { broadcast: true })) }
                            LinkRow { icon: icons::SETTINGS, title: "Settings", press: act(|| ui().push_left(LeftPage::Settings(Section::Main))) }
                            SwitchRow {
                                title: "Dark theme",
                                icon: icons::MOON,
                                on: dark,
                                change: Rc::new(|on| client().set(|settings| settings.theme = if on { ferrogram_client::ThemeChoice::Dark } else { ferrogram_client::ThemeChoice::Light })) as Rc<dyn Fn(bool)>,
                            }
                            if client().has_passcode() {
                                LinkRow { icon: icons::LOCK, title: "Lock", press: act(|| client().lock()) }
                            }
                        }
                    }
                }
            }
        }
    }
}

// ---- Above everything -----------------------------------------------------------------------

/// What plays now, above the chats.
#[component(rerender)]
fn PlayerBar() -> Element {
    let p = theme().palette();
    let Some(Playing { message, state }) = ui().playing.get() else { return border().is_visible(false).into_element() };
    let Some(document) = message.document().cloned() else { return border().is_visible(false).into_element() };
    let voice = matches!(document.kind, DocumentKind::Voice { .. });
    let phone = ui().is_phone();
    let (title, second) = match &document.kind {
        DocumentKind::Audio { title, performer } => (if title.is_empty() { document.name.clone() } else { title.clone() }, performer.clone()),
        _ => (client().read(Part::CHATS, |store| store.sender_name(&message)), if phone { time::short(message.date, time::now()) } else { time::full(message.date) }),
    };
    let rate = client().settings.with(|settings| settings.voice_rate);
    let length = if state.duration > 0.0 { state.duration } else { document.duration };
    let part = if length > 0.0 { (state.position / length).clamp(0.0, 1.0) } else { 0.0 };
    let (again, shown) = (message.clone(), message.clone());
    rsx! {
        Border {
            height: room(48.0, &[Font::BODY, Font::CAPTION]),
            with(|bar| motion::comes_and_goes(bar, Way::Drop)),
            background: color(p.header_bg),
            border_brush: color(p.divider),
            border_thickness: (0.0, 0.0, 0.0, 1.0),
            Grid {
                row_definitions: "*,3",
                Grid {
                    column_definitions: "Auto,*,Auto",
                    margin: (8.0, 0.0),
                    IconButton { icon: if state.playing { icons::PAUSE } else { icons::PLAY }, tip: if state.playing { "Pause" } else { "Play" }, tint: p.accent, press: act(move || ui().play(&again)) }
                    Button {
                        Grid.column: 1,
                        class: "plain",
                        horizontal_alignment: HorizontalAlignment::Stretch,
                        horizontal_content_alignment: HorizontalAlignment::Stretch,
                        ToolTip.tip: "Show in chat",
                        on_click: move |_| if shown.peer.0 != 0 { ui().open_message(shown.key(), shown.id) },
                        // A phone has no room for both beside each other.
                        Grid {
                            column_definitions: if phone { "*" } else { "Auto,*" },
                            row_definitions: if phone { "Auto,Auto" } else { "Auto" },
                            { strong(title, Font::BODY - 0.5, p.text_primary).max_width(if phone { f64::INFINITY } else { 240.0 }).horizontal_alignment(HorizontalAlignment::Left) }
                            Decorator {
                                Grid.column: if phone { 0 } else { 1 },
                                Grid.row: if phone { 1 } else { 0 },
                                margin: (if phone { 0.0 } else { 8.0 }, 0.0, 8.0, 0.0),
                                { line(second, Font::CAPTION, p.text_secondary).horizontal_alignment(HorizontalAlignment::Left) }
                            }
                        }
                    }
                    StackPanel {
                        Grid.column: 2,
                        orientation: Orientation::Horizontal,
                        { line(format!("{} / {}", time::duration(state.position), time::duration(length)), Font::CAPTION, p.text_secondary).margin((0.0, 0.0, 6.0, 0.0)) }
                        if voice {
                            Button {
                                class: "plain",
                                height: 32.0,
                                corner_radius: 16.0,
                                padding: (10.0, 0.0),
                                ToolTip.tip: "Speed",
                                AutomationProperties.name: "Speed",
                                on_click: move |_| {
                                    let next = match rate {
                                        rate if rate < 1.25 => 1.5,
                                        rate if rate < 1.75 => 2.0,
                                        _ => 1.0,
                                    };
                                    client().set(|settings| settings.voice_rate = next);
                                    host().audio_rate(next);
                                },
                                { strong(format!("{rate}x"), Font::CAPTION, if rate > 1.0 { p.accent_light } else { p.text_secondary }) }
                            }
                        }
                        IconButton { icon: icons::CLOSE, tip: "Stop", glyph_size: 16.0, press: act(|| ui().stop_playing()) }
                    }
                }
                Decorator {
                    Grid.row: 1,
                    crate::media::ProgressLine { part, ink: p.accent, rest: p.divider, seek: Seek(Rc::new(move |part| host().audio_seek(part * length))) }
                }
            }
        }
    }
}

/// A short message at the bottom, which goes by itself.
#[component(rerender)]
fn Notices() -> Element {
    let p = theme().palette();
    let notice = client().notice.get();
    rsx! {
        Grid {
            horizontal_alignment: HorizontalAlignment::Center,
            vertical_alignment: VerticalAlignment::Bottom,
            if let Some(notice) = notice {
                Border {
                    key: notice.id as i64,
                    with(|notice| motion::comes_and_goes(notice, Way::Rise)),
                    margin: (16.0, 0.0, 16.0, 84.0),
                    max_width: 520.0,
                    padding: (16.0, 11.0),
                    corner_radius: Radius::SURFACE,
                    background: color(p.surface_elevated),
                    border_brush: color(p.border_strong),
                    border_thickness: 1.0,
                    box_shadow: shadow(0.0, 8.0, 26.0, color(0x44000000)),
                    Grid {
                        column_definitions: "Auto,*",
                        Icon {
                            path: if notice.error { icons::WARNING } else { icons::INFO },
                            size: 19.0,
                            color: if notice.error { p.warning } else { p.accent_light },
                        }
                        { words(notice.text, Font::BODY, p.text_primary).grid_column(1).margin((11.0, 0.0, 0.0, 0.0)) }
                    }
                }
            }
        }
    }
}
