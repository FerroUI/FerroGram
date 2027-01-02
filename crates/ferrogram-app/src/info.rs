//! The right panel: who or what a chat is, what is shared in it, its members and its settings.

use crate::chat_list::removal_entries;
use crate::common::*;
use crate::invites::{LinksPage, RequestsPage};
use crate::media::{picture_size, FilePart, SoundPart};
use crate::notifications::{mute_entries, state_words, PlacePage};
use crate::people::{PeerAction, PeerMenu, PeerRow, PeoplePicker, PhotoButton};
use ferrogram_client::host::PickedFile;
use ferrogram_client::{MediaKind, SearchResult};
use ferrogram_controls::reading::room;
use ferrogram_core::{emoji, presence_text, AdminRights, Member, MemberRole, NotifyPlace, PreviewKind, ReactionKind, Restrictions};

/// The page of the right panel that is in front.
#[component(rerender)]
pub fn InfoPanel() -> Element {
    let page = ui().right.with(|pages| (pages.last().copied(), pages.len()));
    let holder: NodeRef<ferroui_controls::Decorator> = use_hook(NodeRef::new);
    let last = use_hook(|| Rc::new(std::cell::Cell::new(page)));
    let before = last.replace(page);
    let (Some(page), depth) = page else {
        return rsx! {
            Empty { icon: icons::INFO, title: "Nothing to show", text: "Open a chat to see its details." }
        };
    };
    if let Some(holder) = holder.get().filter(|_| before.0 != Some(page)) {
        motion::arrives_now(&holder, turn(before.1, depth));
    }
    let content = match page {
        RightPage::Info(peer) => rsx! { InfoPage { key: format!("i{}", peer.0), peer, depth } },
        RightPage::Shared(peer, kind) => rsx! { SharedPage { key: format!("s{}:{}", peer.0, kind.label()), peer, kind } },
        RightPage::Members(peer) => rsx! { MembersPage { key: format!("m{}", peer.0), peer } },
        RightPage::AddMembers(peer) => rsx! { AddMembersPage { key: format!("a{}", peer.0), peer } },
        RightPage::Edit(peer) => rsx! { EditPage { key: format!("e{}", peer.0), peer } },
        RightPage::Permissions(peer) => rsx! { PermissionsPage { key: format!("p{}", peer.0), peer } },
        RightPage::Reactions(peer) => rsx! { ReactionsPage { key: format!("h{}", peer.0), peer } },
        RightPage::Links(peer) => rsx! { LinksPage { key: format!("l{}", peer.0), peer } },
        RightPage::Stories(peer) => rsx! { crate::kept_stories::StoriesPage { key: format!("k{}", peer.0), peer } },
        RightPage::Album(peer, album) => rsx! { crate::kept_stories::StoriesPage { key: format!("k{}:{album}", peer.0), peer, album: Some(album) } },
        RightPage::Similar(peer) => rsx! { crate::similar::SimilarPage { key: format!("v{}", peer.0), peer } },
        RightPage::Statistics(of) => rsx! { crate::statistics::StatisticsPage { key: format!("t{of:?}"), of } },
        RightPage::Requests(peer) => rsx! { RequestsPage { key: format!("r{}", peer.0), peer } },
        RightPage::Notify(peer, topic) => {
            let place = NotifyPlace::of(ThreadKey::part(peer, topic));
            rsx! { PlacePage { key: format!("n{place:?}"), place } }
        }
        RightPage::Member(peer, user) => rsx! { MemberPage { key: format!("u{}:{user}", peer.0), peer, user } },
    };
    rsx! { Decorator { node_ref(holder), { content } } }
}

pub fn back() -> Option<Act> {
    Some(act(|| ui().pop_right()))
}

/// What a chat is, in one value that changes when something shown changes.
#[derive(Clone, Debug, Default, PartialEq)]
struct Profile {
    name: String,
    status: String,
    lively: bool,
    about: String,
    phone: String,
    username: String,
    link: String,
    user: bool,
    bot: bool,
    own: bool,
    group: bool,
    broadcast: bool,
    left: bool,
    forum: bool,
    contact: bool,
    blocked: bool,
    muted: bool,
    /// Whether and how the chat notifies, in a few words.
    notices: String,
    verified: bool,
    beside: Option<NameMark>,
    can_edit: bool,
    can_invite: bool,
    members: i32,
    known_members: Vec<PeerId>,
    linked: Option<PeerId>,
    has_photo: bool,
    auto_delete: i32,
    scam: bool,
    /// A bot with a page of its own.
    page: bool,
    /// There are stories that stay.
    stories: bool,
    has_stats: bool,
    /// A bot with an app for the menus.
    menu_app: bool,
    /// A bot that can be added to groups.
    joins: bool,
    /// The user may appoint the administrators of a channel.
    posts: bool,
}

fn profile(store: &Store, peer: PeerId, now: i64) -> Profile {
    let mut profile = Profile { name: store.peer_name(peer), ..Profile::default() };
    profile.has_photo = store.peer_photo(peer).is_some();
    if peer.is_user() {
        profile.user = true;
        profile.own = peer.bare() == store.me;
        if let Some(user) = store.users.get(&peer.bare()) {
            profile.status = if user.is_bot { "bot".into() } else { presence_text(user, now) };
            profile.lively = user.is_online(now);
            profile.about = user.bio.clone();
            profile.phone = user.phone.clone();
            profile.username = user.username.clone();
            profile.bot = user.is_bot;
            profile.page = user.has_page;
            profile.menu_app = user.has_menu_app;
            profile.joins = user.is_bot && !user.stays_out && !user.is_support;
            let appoints = |chat: &Chat| chat.creator || chat.admin.is_some_and(|rights| rights.add_admins);
            profile.posts = profile.joins && store.chats.values().any(|chat| chat.is_broadcast() && !chat.left && appoints(chat));
            profile.contact = user.is_contact || store.contacts.contains(&user.id);
            profile.blocked = user.is_blocked || store.blocked.contains(&peer.bare());
            profile.verified = user.is_verified;
            profile.scam = user.is_scam;
        }
    }
    profile.beside = store.name_mark(peer).filter(|_| !profile.own);
    profile.notices = state_words(&store.notify_in(NotifyPlace::Chat(peer)), now);
    if let Some(chat) = store.chats.get(&peer) {
        profile.muted = chat.is_muted(now);
        profile.stories = chat.kept_stories;
        profile.has_stats = chat.has_stats;
        profile.auto_delete = chat.auto_delete;
        if !profile.user {
            (profile.status, profile.lively) = store.status_line(chat, now);
            profile.about = chat.about.clone();
            profile.username = chat.username.clone();
            profile.link = chat.invite_link.clone();
            profile.group = chat.is_group();
            profile.broadcast = chat.is_broadcast();
            profile.left = chat.left;
            profile.forum = chat.forum;
            profile.verified = chat.verified;
            profile.scam = chat.scam;
            profile.can_edit = chat.creator || chat.admin.is_some_and(|rights| rights.change_info);
            profile.can_invite = chat.can_invite() && !chat.left;
            profile.members = chat.member_count.max(chat.members.len() as i32);
            profile.known_members = chat.members.iter().take(5).map(|member| PeerId::user(member.user)).collect();
            profile.linked = chat.linked_chat;
        } else if profile.about.is_empty() {
            profile.about = chat.about.clone();
        }
    }
    profile
}

/// A line of the profile: an icon, a value and what it is. A press copies it.
#[component(rerender)]
fn FactRow(icon: &'static str, value: String, what: &'static str, #[prop(default = None)] press: Option<Act>) -> Element {
    let p = theme().palette();
    let copied = value.clone();
    rsx! {
        Button {
            class: "row",
            corner_radius: 0.0,
            min_height: 54.0,
            ToolTip.tip: "Copy",
            on_click: move |_| match &press {
                Some(press) => press(),
                None => client().copy(&copied, what),
            },
            Grid {
                column_definitions: "Auto,*",
                margin: (14.0, 8.0),
                Icon { path: icon, size: 20.0, color: p.text_secondary }
                StackPanel {
                    Grid.column: 1,
                    margin: (16.0, 0.0, 0.0, 0.0),
                    spacing: 2.0,
                    { words(value, Font::BODY, p.text_primary) }
                    { line(what, Font::CAPTION, p.text_secondary).horizontal_alignment(HorizontalAlignment::Left) }
                }
            }
        }
    }
}

/// A square action below the name.
#[component(rerender)]
fn Tile(icon: &'static str, text: &'static str, press: Act) -> Element {
    let p = theme().palette();
    rsx! {
        Button {
            class: "plain",
            background: color(p.card_bg),
            corner_radius: Radius::SURFACE,
            horizontal_alignment: HorizontalAlignment::Stretch,
            padding: (4.0, 8.0),
            on_click: move |_| press(),
            StackPanel {
                spacing: 4.0,
                Icon { path: icon, size: 20.0, color: p.accent }
                { line(text, Font::CAPTION, p.accent_light).horizontal_alignment(HorizontalAlignment::Center) }
            }
        }
    }
}

#[component(rerender)]
fn InfoPage(peer: PeerId, depth: usize) -> Element {
    let p = theme().palette();
    use_hook(move || client().load_profile(peer));
    let shown = use_memo(move || {
        let now = client().minute.get();
        client().read(Part::CHATS.and(Part::ACCOUNT), |store| profile(store, peer, now))
    });
    let common = use_signal(Vec::<PeerId>::new);
    use_hook(move || {
        if peer.is_user() && peer.bare() != client().me() {
            client().common_chats(peer.bare(), move |list| {
                if common.is_alive() {
                    common.set(list);
                }
            });
        }
    });
    let shown = shown.get();
    let title = match (shown.user, shown.bot, shown.broadcast) {
        (true, true, _) => "Bot",
        (true, ..) => "Profile",
        (_, _, true) => "Channel",
        _ => "Group",
    };
    let phone = ui().is_phone();
    let tile_target: NodeRef<ferroui_controls::StackPanel> = use_hook(NodeRef::new);
    let more = act(move || {
        if let Some(target) = tile_target.get() {
            show_menu(&target.upcast(), false, more_entries(peer));
        }
    });
    let mut tiles: Vec<Element> = Vec::new();
    let in_front = ui().current().is_some_and(|key| key.peer == peer);
    if !in_front {
        tiles.push(rsx! { Tile { icon: icons::CHAT, text: "Message", press: act(move || ui().open_peer(peer)) } });
    }
    if shown.page {
        let open = move || crate::mini_app::open_button(peer, peer.bare(), ferrogram_client::WebAppDoor::Main { start: String::new() });
        tiles.push(rsx! { Tile { icon: icons::DEVICES, text: "Open app", press: act(open) } });
    }
    if shown.left && !shown.user {
        tiles.push(rsx! { Tile { icon: icons::PLUS, text: "Join", press: act(move || client().join(peer)) } });
    }
    if !shown.own {
        let muted = shown.muted;
        tiles.push(rsx! {
            Tile {
                icon: if muted { icons::BELL } else { icons::BELL_OFF },
                text: if muted { "Unmute" } else { "Mute" },
                press: act(move || {
                    if muted {
                        return client().mute(peer, 0);
                    }
                    if let Some(target) = tile_target.get() {
                        show_menu(&target.upcast(), false, mute_entries(NotifyPlace::Chat(peer)));
                    }
                }),
            }
        });
    }
    if in_front {
        tiles.push(rsx! {
            Tile {
                icon: icons::SEARCH,
                text: "Search",
                press: act(move || {
                    if let Some(key) = untrack(|| ui().current()) {
                        if ui().is_phone() {
                            ui().close_info();
                        }
                        ui().searching.set(Some(key));
                    }
                }),
            }
        });
    }
    tiles.push(rsx! { Tile { icon: icons::MORE, text: "More", press: more } });
    let tile_count = tiles.len() as i32;

    let photo = act(move || ui().view_profile(peer));
    let until = shown.notices.contains(' ');
    let public = match shown.username.is_empty() {
        true => String::new(),
        false => format!("https://t.me/{}", shown.username),
    };
    let can_edit = shown.can_edit;
    let edit = match (shown.user, shown.contact) {
        (true, true) => Some(act(move || ui().show(Dialog::EditContact(peer.bare())))),
        (false, _) if can_edit => Some(act(move || ui().push_right(RightPage::Edit(peer)))),
        _ => None,
    };
    let end = rsx! {
        StackPanel {
            orientation: Orientation::Horizontal,
            if let Some(edit) = edit {
                IconButton { icon: icons::EDIT, tip: "Edit", press: edit }
            }
            if !phone {
                crate::chat_list::PanelButtons { left: false }
            }
        }
    };
    let common = common.get();
    let known = shown.known_members.clone();
    let linked = shown.linked;
    rsx! {
        Page {
            title,
            back: if depth > 1 || phone { back() } else { None },
            end: Some(end),
            StackPanel {
                StackPanel {
                    spacing: 3.0,
                    margin: (0.0, 2.0, 0.0, 14.0),
                    Button {
                        class: "veil",
                        AutomationProperties.name: "Profile photo",
                        corner_radius: 50.0,
                        horizontal_alignment: HorizontalAlignment::Center,
                        is_hit_test_visible: shown.has_photo,
                        focusable: shown.has_photo,
                        on_click: move |_| photo(),
                        Decorator {
                            with(move |face| {
                                motion::lives(face, format!("info:{}", peer.0));
                                motion::lands(face, format!("profile:{}", peer.0), None);
                                motion::recedes(face);
                            }),
                            PeerFace { peer, size: 100.0, own: shown.own }
                        }
                    }
                    StackPanel {
                        orientation: Orientation::Horizontal,
                        spacing: 6.0,
                        margin: (0.0, 10.0, 0.0, 0.0),
                        horizontal_alignment: HorizontalAlignment::Center,
                        { strong(shown.name.clone(), Font::HEADING - 1.0, p.text_primary).max_width(260.0) }
                        if let Some(mark) = shown.beside {
                            crate::media::MarkOfName { mark, size: 18.0, ink: p.accent }
                        }
                        if shown.verified {
                            Icon { path: icons::SHIELD, size: 17.0, color: p.accent }
                        }
                        if shown.scam {
                            { strong("SCAM", Font::SMALL, p.danger) }
                        }
                    }
                    {
                        line(shown.status.clone(), Font::BODY - 0.5, if shown.lively { p.accent_light } else { p.text_secondary })
                            .horizontal_alignment(HorizontalAlignment::Center)
                    }
                }
                StackPanel {
                    node_ref(tile_target),
                    margin: (0.0, 0.0, 0.0, 14.0),
                    UniformGrid { rows: 1, columns: tile_count, column_spacing: 8.0, { in_order(tiles) } }
                }
                if shown.user && !shown.own && !shown.contact && !shown.bot {
                    Decorator {
                        margin: (0.0, 0.0, 0.0, 14.0),
                        WordButton {
                            text: "Add to contacts",
                            icon: icons::PERSON_ADD,
                            look: "soft",
                            wide: true,
                            press: act(move || ui().show(Dialog::EditContact(peer.bare()))),
                        }
                    }
                }
                if !(shown.phone.is_empty() && shown.about.is_empty() && public.is_empty() && shown.link.is_empty()) {
                    Card {
                        StackPanel {
                            if !shown.phone.is_empty() {
                                FactRow { icon: icons::PHONE, value: format!("+{}", shown.phone.trim_start_matches('+')), what: "Phone number" }
                            }
                            if !shown.about.is_empty() {
                                AboutRow { text: shown.about.clone(), user: shown.user }
                            }
                            if !shown.username.is_empty() {
                                FactRow { icon: icons::LINK, value: if shown.user { format!("@{}", shown.username) } else { public.clone() }, what: if shown.user { "Username" } else { "Public link" } }
                            }
                            if !shown.link.is_empty() && shown.username.is_empty() {
                                FactRow { icon: icons::LINK, value: shown.link.clone(), what: "Invite link" }
                            }
                        }
                    }
                }
                if shown.auto_delete > 0 {
                    Card {
                        LinkRow {
                            icon: icons::CLOCK,
                            title: "Auto-delete messages",
                            value: period(shown.auto_delete),
                            press: act(move || ui().show(Dialog::AutoDelete(peer))),
                        }
                    }
                }
                if !shown.own {
                    Card {
                        LinkRow {
                            icon: if shown.muted { icons::BELL_OFF } else { icons::BELL },
                            title: "Notifications",
                            // How long it is muted needs a line of its own.
                            value: if until { String::new() } else { shown.notices.clone() },
                            below: if until { shown.notices.clone() } else { String::new() },
                            leads: true,
                            press: act(move || ui().push_right(RightPage::Notify(peer, None))),
                        }
                    }
                }
                if shown.menu_app {
                    crate::menu_apps::MenuAppRow { peer }
                }
                if shown.joins {
                    Card {
                        StackPanel {
                            LinkRow { icon: icons::GROUP, title: "Add to a group", leads: true, press: act(move || bring_bot(peer, false)) }
                            if shown.posts {
                                LinkRow { icon: icons::CHANNEL, title: "Add to a channel", leads: true, press: act(move || bring_bot(peer, true)) }
                            }
                        }
                    }
                }
                SharedRows { peer, stories: shown.stories }
                if shown.broadcast || shown.bot {
                    crate::similar::SimilarRow { peer, bot: shown.bot }
                }
                if shown.group || (shown.broadcast && can_edit) {
                    Card {
                        StackPanel {
                            LinkRow {
                                icon: icons::PEOPLE,
                                title: if shown.broadcast { "Subscribers" } else { "Members" },
                                value: time::grouped(shown.members),
                                leads: true,
                                press: act(move || ui().push_right(RightPage::Members(peer))),
                            }
                            for member in known {
                                PeerRow { key: member.0, peer: member, own: true, press: PeerAction(Rc::new(move |member| open_member(peer, member))) }
                            }
                            if shown.can_invite {
                                LinkRow {
                                    icon: icons::PERSON_ADD,
                                    title: "Add members",
                                    press: act(move || ui().push_right(RightPage::AddMembers(peer))),
                                }
                            }
                        }
                    }
                }
                if shown.has_stats {
                    Card {
                        LinkRow { icon: icons::POLL, title: "Statistics", leads: true, press: act(move || ui().push_right(RightPage::Statistics(StatsOf::Chat(peer)))) }
                    }
                }
                if let Some(linked) = linked {
                    Card {
                        title: if shown.broadcast { "Discussion" } else { "Channel" },
                        PeerRow { peer: linked, press: PeerAction(Rc::new(|peer| ui().open_peer(peer))) }
                    }
                }
                if !common.is_empty() {
                    Card {
                        title: "Groups in common",
                        StackPanel {
                            for chat in common {
                                PeerRow { key: chat.0, peer: chat, press: PeerAction(Rc::new(|peer| ui().open_peer(peer))) }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The description, with its links.
#[component(rerender)]
fn AboutRow(text: String, user: bool) -> Element {
    let theme = theme();
    let p = theme.palette();
    let mut body = ferrogram_core::RichText::plain(text);
    ferrogram_core::text::detect_links(&mut body);
    rsx! {
        Grid {
            column_definitions: "Auto,*",
            margin: (14.0, 9.0),
            Decorator { vertical_alignment: VerticalAlignment::Top, margin: (0.0, 2.0, 0.0, 0.0), Icon { path: icons::INFO, size: 20.0, color: p.text_secondary } }
            StackPanel {
                Grid.column: 1,
                margin: (16.0, 0.0, 0.0, 0.0),
                spacing: 2.0,
                FormattedText { body, look: TextLook::plain(theme, Font::BODY), find: String::new() }
                { line(if user { "Bio" } else { "Description" }, Font::CAPTION, p.text_secondary).horizontal_alignment(HorizontalAlignment::Left) }
            }
        }
    }
}

pub fn period(seconds: i32) -> String {
    match seconds {
        0 => "Never".into(),
        86_400 => "After 1 day".into(),
        604_800 => "After 1 week".into(),
        2_592_000..=2_678_400 => "After 1 month".into(),
        seconds if seconds % 86_400 == 0 => format!("After {} days", seconds / 86_400),
        seconds if seconds >= 3600 => format!("After {} hours", seconds / 3600),
        seconds => format!("After {} minutes", seconds / 60),
    }
}

/// Adds a bot to a group or a channel that is chosen. In a channel it is always an administrator.
fn bring_bot(bot: PeerId, channel: bool) {
    let rights = channel.then(|| AdminRights { post_messages: true, edit_messages: true, delete_messages: true, ..AdminRights::default() });
    crate::choose::add_bot(ferrogram_client::BotGuest { bot, start: String::new(), rights, channel });
}

fn more_entries(peer: PeerId) -> Vec<Entry> {
    let shown = profile(&client().store.borrow(), peer, time::now());
    let mut entries = Vec::new();
    if !shown.username.is_empty() {
        let link = format!("https://t.me/{}", shown.username);
        let shared = link.clone();
        entries.push(entry(icons::FORWARD, "Share link", move || ui().show(Dialog::Share(shared.clone()))));
        if crate::system::can_share() {
            let given = link.clone();
            entries.push(entry(icons::OPEN, "Share with another app", move || {
            crate::system::share(crate::system::Shared { title: "FerroGram".into(), link: Some(given.clone()), ..Default::default() });
        }));
        }
        let drawn = link.clone();
        entries.push(entry(icons::LINK, "Copy link", move || client().copy(&link, "The link")));
        entries.push(entry(icons::QR, "QR code", move || ui().show(Dialog::Code(drawn.clone()))));
    }
    if shown.user && !shown.own {
        let (first, last) = {
            let client = client();
            let store = client.store.borrow();
            store.users.get(&peer.bare()).map(|user| (user.first_name.clone(), user.last_name.clone())).unwrap_or_default()
        };
        if shown.contact {
            let name = format!("{first} {last}").trim().to_string();
            entries.push(entry(icons::EDIT, "Edit contact", move || ui().show(Dialog::EditContact(peer.bare()))));
            entries.push(danger(icons::TRASH, "Delete contact", move || {
                let text = format!("{name} will be removed from your contacts. Your chat will be kept.");
                ui().ask("Delete contact", &text, "Delete", true, move || client().delete_contact(peer.bare()));
            }));
        }
        let blocked = shown.blocked;
        entries.push(danger(icons::BLOCK, if blocked { "Unblock" } else { "Block" }, move || client().block(peer, !blocked)));
    }
    if !shown.own && (!shown.user || shown.bot) {
        entries.push(entry(icons::WARNING, "Report", move || ui().show(Dialog::Report(peer))));
    }
    if !shown.user && shown.group {
        entries.push(entry(icons::SHIELD, "Permissions", move || ui().push_right(RightPage::Permissions(peer))));
    }
    if shown.can_edit && peer.is_channel() {
        entries.push(entry(icons::CLOCK, "Recent actions", move || ui().show(Dialog::Actions(peer))));
    }
    if !shown.own {
        entries.push(Entry::Line);
    }
    entries.extend(removal_entries(peer));
    entries
}

// ---- What is shared -------------------------------------------------------------------------

fn kind_icon(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Media => icons::PICTURE,
        MediaKind::Files => icons::FILE,
        MediaKind::Links => icons::LINK,
        MediaKind::Music => icons::SPEAKER,
        MediaKind::Voice => icons::MICROPHONE,
        MediaKind::Gifs => icons::GIF,
    }
}

#[component(rerender)]
fn SharedRows(peer: PeerId, stories: bool) -> Element {
    rsx! {
        Card {
            StackPanel {
                if stories {
                    LinkRow { icon: icons::CAMERA, title: "Stories", leads: true, press: act(move || ui().push_right(RightPage::Stories(peer))) }
                }
                for kind in MediaKind::ALL {
                    LinkRow {
                        key: kind.label(),
                        icon: kind_icon(kind),
                        title: kind.label(),
                        leads: true,
                        press: act(move || ui().push_right(RightPage::Shared(peer, kind))),
                    }
                }
            }
        }
    }
}

#[component(rerender)]
fn SharedPage(peer: PeerId, kind: MediaKind) -> Element {
    let p = theme().palette();
    let width = use_signal(|| 320.0_f64);
    let found = use_signal(|| SearchResult { loading: true, ..SearchResult::default() });
    let busy = use_hook(|| Rc::new(std::cell::Cell::new(false)));
    let load = {
        let busy = busy.clone();
        move || {
            if busy.replace(true) {
                return;
            }
            let (last, count, total) = found.with_untracked(|f| (f.messages.last().map(|m| m.id), f.messages.len() as i32, f.total));
            if count > 0 && count >= total {
                return;
            }
            let busy = busy.clone();
            client().shared_media(peer, kind, last, move |result| {
                busy.set(false);
                if found.is_alive() {
                    found.update(|found| {
                        found.loading = false;
                        found.total = result.total;
                        found.messages.extend(result.messages);
                    });
                }
            });
        }
    };
    let first = load.clone();
    use_hook(move || first());
    let list = use_hook(NodeRef::new);
    let result = found.get();
    let content = match (result.messages.is_empty(), result.loading) {
        (true, true) => rsx! { Spinner {} },
        (true, false) => {
            let text = format!("{} shared in this chat will appear here.", kind.label());
            rsx! { Empty { icon: kind_icon(kind), title: "Nothing shared yet", text } }
        }
        _ => match kind {
            MediaKind::Media | MediaKind::Gifs => {
                let columns = ((width.get() - 16.0) / 110.0).floor().clamp(3.0, 8.0) as usize;
                let side = ((width.get() - 16.0) / columns as f64).floor() - 3.0;
                let messages = Rc::new(result.messages);
                let count = messages.len().div_ceil(columns);
                let row = RowMaker(Rc::new(move |index| {
                    let cells: Vec<Element> = messages
                        .iter()
                        .skip(index * columns)
                        .take(columns)
                        .map(|message| rsx! { SharedCell { key: message.id.0, message: message.clone(), side } })
                        .collect();
                    let row = stack_panel().orientation(Orientation::Horizontal).spacing(3.0).margin((8.0, 0.0, 8.0, 3.0)).children(in_order(cells));
                    (Key::from(format!("{columns}:{index}")), row.into_element())
                }));
                let more = load.clone();
                rsx! { Rows { count, row_height: side + 3.0, row, near_end: Some(Rc::new(more) as Rc<dyn Fn()>), end_space: 8.0 } }
            }
            _ => {
                let more = load.clone();
                let scroller: NodeRef<ferroui_controls::ScrollViewer> = list;
                let rows: Vec<Element> = result
                    .messages
                    .into_iter()
                    .map(|message| rsx! { SharedRow { key: message.id.0, message } })
                    .collect();
                rsx! {
                    ScrollViewer {
                        node_ref(scroller),
                        horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                        on_scroll_changed: move |_| {
                            let near = |list: &Ref<ferroui_controls::ScrollViewer>| list.offset().y + list.viewport().height > list.extent().height - 400.0;
                            if scroller.get().as_ref().is_some_and(near) {
                                more();
                            }
                        },
                        StackPanel { margin: (8.0, 0.0, 8.0, 16.0), spacing: 2.0, { in_order(rows) } }
                    }
                }
            }
        },
    };
    let total = if result.total > 0 { time::grouped(result.total) } else { String::new() };
    rsx! {
        Grid {
            row_definitions: "Auto,*",
            on_size_changed: move |e| width.set_if_changed(e.new_size().width),
            PageHead { title: kind.label(), back: back(), end: Some(line(total, Font::CAPTION, p.text_secondary).margin((0.0, 0.0, 10.0, 0.0)).into_element()) }
            Decorator { Grid.row: 1, { content } }
        }
    }
}

/// The title and the address of what a message links to.
#[component(rerender)]
fn SharedLink(message: MessageRef) -> Element {
    let p = theme().palette();
    let links = message.body.links();
    let (title, about) = match &message.media {
        Some(Media::WebPage(page)) => (if page.title.is_empty() { page.site_name.clone() } else { page.title.clone() }, page.description.clone()),
        _ => (String::new(), String::new()),
    };
    let first = links.first().cloned().unwrap_or_default();
    let host = first.trim_start_matches("https://").trim_start_matches("http://").split('/').next().unwrap_or_default().to_string();
    let title = if title.is_empty() { host } else { title };
    let addresses: Vec<Element> = links
        .into_iter()
        .map(|link| {
            let target = link.clone();
            rsx! {
                Button {
                    class: "link",
                    horizontal_alignment: HorizontalAlignment::Left,
                    on_click: move |_| ui().follow(&target),
                    { line(link, Font::CAPTION + 0.5, p.accent_light) }
                }
            }
        })
        .collect();
    rsx! {
        Grid {
            column_definitions: "Auto,*",
            margin: (2.0, 4.0),
            Border {
                width: 44.0,
                height: 44.0,
                corner_radius: 22.0,
                background: color(p.accent_subtle),
                vertical_alignment: VerticalAlignment::Top,
                Icon { path: icons::LINK, size: 21.0, color: p.accent }
            }
            StackPanel {
                Grid.column: 1,
                margin: (12.0, 1.0, 0.0, 0.0),
                spacing: 2.0,
                { strong(title, Font::BODY, p.text_primary).horizontal_alignment(HorizontalAlignment::Left) }
                if !about.is_empty() {
                    { words(about, Font::CAPTION + 0.5, p.text_secondary).max_lines(2) }
                }
                { in_order(addresses) }
            }
        }
    }
}

/// A picture in the grid of shared media.
#[component(rerender)]
fn SharedCell(message: MessageRef, side: f64) -> Element {
    let (picture, video) = match &message.media {
        Some(Media::Photo(photo)) => (Some(photo.preview.clone()), None),
        Some(Media::Document(document)) => (document.thumb.clone(), Some(time::duration(document.duration))),
        _ => (None, None),
    };
    let source = picture.as_ref().and_then(|picture| ready(&picture.file, (side * 2.0) as u32));
    let tiny = picture.as_ref().and_then(|picture| picture.tiny.as_ref()).map(|tiny| PictureKey::new(tiny, 0));
    let pressed = message.clone();
    let target: NodeRef<ferroui_controls::Button> = use_hook(NodeRef::new);
    rsx! {
        Button {
            node_ref(target),
            class: "veil",
            width: side,
            height: side,
            corner_radius: Radius::MICRO,
            on_click: move |_| ui().view(&pressed),
            on_context_requested: {
                let (key, id) = (message.key(), message.id);
                move |e| {
                    e.set_handled(true);
                    if let Some(target) = target.get() {
                        show_menu(&target.upcast(), true, vec![entry(icons::CHAT, "Show in chat", move || ui().open_message(key, id))]);
                    }
                }
            },
            Grid {
                Picture { source, small: tiny, radius: CornerRadius::uniform(Radius::MICRO) }
                if let Some(video) = video {
                    Border {
                        horizontal_alignment: HorizontalAlignment::Left,
                        vertical_alignment: VerticalAlignment::Bottom,
                        margin: 5.0,
                        padding: (5.0, 1.0),
                        corner_radius: 8.0,
                        background: color(0x99000000),
                        { strong(video, Font::SMALL, 0xFFFFFFFF) }
                    }
                }
            }
        }
    }
}

/// A file, a link or a sound in the list of what is shared.
#[component(rerender)]
fn SharedRow(message: MessageRef) -> Element {
    let p = theme().palette();
    let (key, id) = (message.key(), message.id);
    let content = match &message.media {
        Some(Media::Document(document)) if crate::ui::is_sound(&message) => {
            rsx! { SoundPart { message: message.clone(), document: document.clone(), outgoing: false } }
        }
        Some(Media::Document(document)) => rsx! { FilePart { message: message.clone(), document: document.clone(), outgoing: false } },
        _ => rsx! { SharedLink { message: message.clone() } },
    };
    let sender = client().read(Part::CHATS, |store| store.sender_name(&message));
    let target: NodeRef<Border> = use_hook(NodeRef::new);
    let _ = (PreviewKind::None, picture_size);
    rsx! {
        Border {
            node_ref(target),
            background: color(0),
            padding: (4.0, 3.0),
            on_context_requested: move |e| {
                e.set_handled(true);
                if let Some(target) = target.get() {
                    show_menu(&target.upcast(), true, vec![entry(icons::CHAT, "Show in chat", move || ui().open_message(key, id))]);
                }
            },
            StackPanel {
                { content }
                { line(format!("{sender} \u{00b7} {}", time::full(message.date)), Font::SMALL, p.text_tertiary).margin((62.0, 0.0, 0.0, 4.0)) }
            }
        }
    }
}

// ---- Members --------------------------------------------------------------------------------

fn open_member(peer: PeerId, member: PeerId) {
    let manages = {
        let client = client();
        let store = client.store.borrow();
        store.chats.get(&peer).is_some_and(|chat| chat.creator || chat.admin.is_some()) && member.bare() != store.me
    };
    ui().push_right(if manages { RightPage::Member(peer, member.bare()) } else { RightPage::Info(member) });
    client().load_profile(member);
}

fn member_menu(peer: PeerId, member: PeerId) -> Vec<Entry> {
    let (may_ban, may_promote, role, name, me) = {
        let client = client();
        let store = client.store.borrow();
        let Some(chat) = store.chats.get(&peer) else { return Vec::new() };
        let role = chat.members.iter().find(|known| known.user == member.bare()).map_or(MemberRole::Member, |known| known.role);
        (
            chat.creator || chat.admin.is_some_and(|rights| rights.ban_users),
            chat.creator || chat.admin.is_some_and(|rights| rights.add_admins),
            role,
            store.peer_name(member),
            store.me,
        )
    };
    let user = member.bare();
    let mut entries = vec![
        entry(icons::CHAT, "Send message", move || ui().open_peer(member)),
        entry(icons::PERSON, "Profile", move || ui().push_right(RightPage::Info(member))),
    ];
    if user == me || role == MemberRole::Owner {
        return entries;
    }
    if may_promote || may_ban {
        entries.push(entry(icons::SHIELD, "Edit admin rights", move || ui().push_right(RightPage::Member(peer, user))));
    }
    if may_ban {
        let (one, two) = (name.clone(), name);
        entries.push(Entry::Line);
        entries.push(danger(icons::EXIT, "Remove", move || {
            let text = format!("{one} will be removed but can rejoin with an invite link.");
            ui().ask("Remove member", &text, "Remove", true, move || client().remove_member(peer, user, false));
        }));
        entries.push(danger(icons::BLOCK, "Remove and ban", move || {
            let text = format!("{two} will be removed and won't be able to rejoin.");
            ui().ask("Ban member", &text, "Ban", true, move || client().remove_member(peer, user, true));
        }));
    }
    entries
}

#[component(rerender)]
fn MembersPage(peer: PeerId) -> Element {
    let p = theme().palette();
    let query = use_signal(String::new);
    use_effect_with(query.get(), move |text: &String| {
        let text = text.trim().to_string();
        ferrogram_client::host::after(std::time::Duration::from_millis(250), move || {
            if query.is_alive() && query.with_untracked(|query| query.trim() == text) {
                client().load_members(peer, &text, 0);
            }
        });
    });
    let words = query.with(|query| query.trim().to_lowercase());
    let now = client().minute.get();
    let (members, total, can_invite) = client().read(Part::CHATS, |store| {
        let Some(chat) = store.chats.get(&peer) else { return (Vec::new(), 0, false) };
        let mut list: Vec<(u8, i64, Member)> = chat
            .members
            .iter()
            .filter(|member| {
                let user = store.users.get(&member.user);
                words.is_empty()
                    || user.is_some_and(|user| {
                        user.name().to_lowercase().split_whitespace().any(|part| part.starts_with(&words))
                            || user.username.to_lowercase().starts_with(&words)
                    })
            })
            .map(|member| {
                let rank = match member.role {
                    MemberRole::Owner => 0,
                    MemberRole::Admin => 1,
                    _ => 2,
                };
                let seen = store.users.get(&member.user).map_or(0, |user| crate::chat_list::seen_rank(user, now));
                (rank, -seen, member.clone())
            })
            .collect();
        list.sort_by_key(|(rank, seen, member)| (*rank, *seen, member.user));
        (list.into_iter().map(|(_, _, member)| member).collect::<Vec<_>>(), chat.member_count, chat.can_invite())
    });
    let (count, empty, known) = (members.len(), members.is_empty(), members.len() as i32);
    let members = Rc::new(members);
    let row = RowMaker(Rc::new(move |index| {
        let member = &members[index];
        let who = PeerId::user(member.user);
        let press = PeerAction(Rc::new(move |member| open_member(peer, member)));
        let menu = Some(PeerMenu(Rc::new(move |member| member_menu(peer, member))));
        (Key::from(who.0), rsx! { Border { padding: (6.0, 1.0), PeerRow { peer: who, own: true, press, menu, end: member.badge() } } })
    }));
    let more: Rc<dyn Fn()> = Rc::new(move || {
        if known < total && query.with_untracked(|query| query.trim().is_empty()) {
            client().load_members(peer, "", known);
        }
    });
    rsx! {
        Grid {
            row_definitions: "Auto,Auto,*",
            PageHead {
                title: "Members",
                back: back(),
                end: can_invite.then(|| rsx! {
                    IconButton { icon: icons::PERSON_ADD, tip: "Add members", press: act(move || ui().push_right(RightPage::AddMembers(peer))) }
                }),
            }
            Decorator { Grid.row: 1, margin: (12.0, 0.0, 12.0, 8.0), SearchField { value: query, hint: "Search members" } }
            Decorator {
                Grid.row: 2,
                if empty {
                    { line("No members", Font::BODY, p.text_secondary).horizontal_alignment(HorizontalAlignment::Center) }
                } else {
                    Rows { count, row_height: room(56.0, &[Font::BODY, Font::CAPTION]), row, near_end: Some(more), end_space: 8.0 }
                }
            }
        }
    }
}

#[component(rerender)]
fn AddMembersPage(peer: PeerId) -> Element {
    let chosen = use_signal(Vec::<PeerId>::new);
    let without: Vec<PeerId> = client().read(Part::CHATS, |store| {
        store.chats.get(&peer).map(|chat| chat.members.iter().map(|member| PeerId::user(member.user)).collect()).unwrap_or_default()
    });
    let count = chosen.with(Vec::len);
    rsx! {
        Grid {
            row_definitions: "Auto,*",
            PageHead { title: "Add members", back: back() }
            Decorator { Grid.row: 1, PeoplePicker { chosen, without } }
            Decorator {
                Grid.row: 1,
                vertical_alignment: VerticalAlignment::Bottom,
                horizontal_alignment: HorizontalAlignment::Right,
                margin: 16.0,
                WordButton {
                    text: if count > 1 { format!("Add {count} people") } else { "Add".to_string() },
                    enabled: count > 0,
                    press: act(move || {
                        let users: Vec<i64> = chosen.with_untracked(|chosen| chosen.iter().map(|peer| peer.bare()).collect());
                        client().add_members(peer, &users);
                        ui().pop_right();
                    }),
                }
            }
        }
    }
}

/// The rights of an administrator, and the limits of a member.
#[component(rerender)]
fn MemberPage(peer: PeerId, user: i64) -> Element {
    let p = theme().palette();
    let who = PeerId::user(user);
    let known = client().read(Part::CHATS, |store| {
        let chat = store.chats.get(&peer)?;
        let member = chat.members.iter().find(|member| member.user == user).cloned().unwrap_or(Member {
            user,
            role: MemberRole::Member,
            title: String::new(),
            joined: 0,
            rights: AdminRights::default(),
        });
        let may_promote = chat.creator || chat.admin.is_some_and(|rights| rights.add_admins);
        let may_ban = chat.creator || chat.admin.is_some_and(|rights| rights.ban_users);
        Some((member, may_promote, may_ban, chat.is_broadcast(), chat.forum))
    });
    let rights = use_signal(|| match &known {
        Some((member, ..)) if member.role == MemberRole::Admin => member.rights,
        _ => AdminRights { add_admins: false, ..AdminRights::ALL },
    });
    let title = use_signal(|| known.as_ref().map(|(member, ..)| member.title.clone()).unwrap_or_default());
    let limits = use_signal(Restrictions::default);
    let Some((member, may_promote, may_ban, broadcast, forum)) = known else { return border().into_element() };
    let admin = member.role == MemberRole::Admin;
    let name = client().read(Part::CHATS, |store| store.peer_name(who));
    let owner = member.role == MemberRole::Owner;

    let now = rights.get();
    type Change = fn(&mut AdminRights, bool);
    let all: Vec<(&'static str, bool, Change, bool)> = vec![
        ("Change group info", now.change_info, |r, on| r.change_info = on, true),
        ("Post messages", now.post_messages, |r, on| r.post_messages = on, broadcast),
        ("Edit messages of others", now.edit_messages, |r, on| r.edit_messages = on, broadcast),
        ("Delete messages of others", now.delete_messages, |r, on| r.delete_messages = on, true),
        ("Ban members", now.ban_users, |r, on| r.ban_users = on, !broadcast),
        ("Add members", now.invite_users, |r, on| r.invite_users = on, true),
        ("Pin messages", now.pin_messages, |r, on| r.pin_messages = on, !broadcast),
        ("Manage topics", now.manage_topics, |r, on| r.manage_topics = on, forum),
        ("Manage calls", now.manage_call, |r, on| r.manage_call = on, true),
        ("Add new admins", now.add_admins, |r, on| r.add_admins = on, true),
    ];
    let right_rows: Vec<Element> = all
        .into_iter()
        .filter(|(.., here)| *here)
        .map(|(title, on, change, _)| {
            rsx! {
                SwitchRow {
                    key: title,
                    title,
                    on,
                    change: Rc::new(move |on| rights.update(|rights| change(rights, on))) as Rc<dyn Fn(bool)>,
                }
            }
        })
        .collect();
    let limit_rows = restriction_rows(limits);
    rsx! {
        Page {
            title: "Member",
            back: back(),
            StackPanel {
                Card {
                    PeerRow { peer: who, own: true, press: PeerAction(Rc::new(|who| ui().push_right(RightPage::Info(who)))), end: member.badge() }
                }
                if owner {
                    { words(format!("{name} is the owner and has all rights."), Font::BODY, p.text_secondary).margin((12.0, 0.0)) }
                }
                if may_promote && !owner {
                    Card { title: if admin { "What can this admin do?" } else { "What can this admin do?" }, StackPanel { { in_order(right_rows) } } }
                    Decorator { margin: (0.0, 0.0, 0.0, 10.0), Field { value: title, label: "Custom title", hint: "admin", most: 16 } }
                    Decorator {
                        margin: (0.0, 0.0, 0.0, 14.0),
                        WordButton {
                            text: if admin { "Save" } else { "Promote to admin" },
                            wide: true,
                            press: act(move || {
                                client().set_admin(peer, user, rights.get_untracked(), title.get_untracked().trim());
                                ui().pop_right();
                            }),
                        }
                    }
                    if admin {
                        Decorator {
                            margin: (0.0, 0.0, 0.0, 14.0),
                            WordButton {
                                text: "Dismiss admin",
                                look: "danger",
                                wide: true,
                                press: act(move || {
                                    client().set_admin(peer, user, AdminRights::default(), "");
                                    ui().pop_right();
                                }),
                            }
                        }
                    }
                }
                if may_ban && !owner && !admin && !broadcast {
                    Card { title: "What can this member do?", StackPanel { { limit_rows } } }
                    WordButton {
                        text: "Save",
                        look: "soft",
                        wide: true,
                        press: act(move || {
                            client().restrict_member(peer, user, limits.get_untracked());
                            ui().pop_right();
                        }),
                    }
                }
            }
        }
    }
}

/// What members may do, as switches that are on when it is allowed.
fn restriction_rows(limits: Signal<Restrictions>) -> Vec<Element> {
    let now = limits.get();
    type Change = fn(&mut Restrictions, bool);
    let all: [(&'static str, bool, Change); 8] = [
        ("Send messages", now.send_messages, |r, on| r.send_messages = on),
        ("Send media", now.send_media, |r, on| r.send_media = on),
        ("Send stickers and GIFs", now.send_stickers, |r, on| r.send_stickers = on),
        ("Send polls", now.send_polls, |r, on| r.send_polls = on),
        ("Embed links", now.embed_links, |r, on| r.embed_links = on),
        ("Add members", now.invite_users, |r, on| r.invite_users = on),
        ("Pin messages", now.pin_messages, |r, on| r.pin_messages = on),
        ("Change group info", now.change_info, |r, on| r.change_info = on),
    ];
    all.into_iter()
        .map(|(title, limited, change)| {
            rsx! {
                SwitchRow {
                    key: title,
                    title,
                    on: !limited,
                    change: Rc::new(move |on: bool| limits.update(|limits| change(limits, !on))) as Rc<dyn Fn(bool)>,
                }
            }
        })
        .collect()
}

// ---- Settings of a chat ---------------------------------------------------------------------

#[component(rerender)]
fn PermissionsPage(peer: PeerId) -> Element {
    let p = theme().palette();
    let (start, slow, may) = client().read(Part::CHATS, |store| {
        store.chats.get(&peer).map_or((Restrictions::default(), 0, false), |chat| {
            (chat.default_restrictions, chat.slow_mode, chat.creator || chat.admin.is_some_and(|rights| rights.ban_users))
        })
    });
    let limits = use_signal(|| start);
    let pause = use_signal(|| slow);
    let rows = restriction_rows(limits);
    const PAUSES: [(i32, &str); 7] =
        [(0, "Off"), (10, "10 seconds"), (30, "30 seconds"), (60, "1 minute"), (300, "5 minutes"), (900, "15 minutes"), (3600, "1 hour")];
    let pauses: Vec<Element> = PAUSES
        .into_iter()
        .map(|(seconds, title)| rsx! { ChoiceRow { key: title, title, chosen: pause.get() == seconds, press: act(move || pause.set(seconds)) } })
        .collect();
    rsx! {
        Page {
            title: "Permissions",
            back: back(),
            StackPanel {
                is_enabled: may,
                Card { title: "What can members do?", StackPanel { { in_order(rows) } } }
                Card {
                    title: "Slow mode",
                    note: "Members can send one message per this interval.",
                    StackPanel { { in_order(pauses) } }
                }
                if may {
                    WordButton {
                        text: "Save",
                        wide: true,
                        press: act(move || {
                            client().set_permissions(peer, limits.get_untracked());
                            if pause.get_untracked() != slow {
                                client().set_slow_mode(peer, pause.get_untracked());
                            }
                            ui().pop_right();
                        }),
                    }
                } else {
                    { words("Only admins can change these settings.", Font::BODY, p.text_secondary).margin((12.0, 0.0)) }
                }
            }
        }
    }
}

/// What can be switched for a chat, with its name and what it does.
fn group_switches(chat: &Chat) -> Vec<(GroupSwitch, &'static str, &'static str)> {
    let mut switches = Vec::new();
    if chat.is_broadcast() {
        switches.push((GroupSwitch::Signatures, "Sign messages", "Posts show the name of the admin who wrote them"));
        return switches;
    }
    let (public, linked) = (!chat.username.is_empty(), chat.linked_chat.is_some());
    if chat.creator {
        switches.push((GroupSwitch::Topics, "Topics", "The group is divided into topics"));
    }
    // Everybody can read a public group, and the one of a channel, from the start.
    if !public && !linked {
        switches.push((GroupSwitch::HiddenHistory, "Hide earlier messages", "New members don't see what was written before they joined"));
    }
    if linked {
        switches.push((GroupSwitch::JoinToSend, "Only members can comment", "People have to join before they can write"));
    }
    if public && (!linked || chat.join_to_send) {
        switches.push((GroupSwitch::JoinByRequest, "Approve new members", "An admin has to let in who wants to join"));
    }
    switches
}

/// The reactions people can use in a chat.
#[component(rerender)]
fn ReactionsPage(peer: PeerId) -> Element {
    let p = theme().palette();
    let start = client().read(Part::CHATS, |store| store.chats.get(&peer).map(|chat| chat.reactions.clone()).unwrap_or_default());
    let mode = use_signal(|| match &start {
        AllowedReactions::All => 0,
        AllowedReactions::Some(_) => 1,
        AllowedReactions::None => 2,
    });
    let chosen = use_signal(|| match &start {
        AllowedReactions::Some(kinds) => kinds.clone(),
        _ => emoji::QUICK_REACTIONS.iter().map(|text| ReactionKind::emoji(text)).collect::<Vec<_>>(),
    });
    let choices: Vec<Element> = ["All reactions", "Some reactions", "No reactions"]
        .into_iter()
        .enumerate()
        .map(|(at, title)| rsx! { ChoiceRow { key: title, title, chosen: mode.get() == at, press: act(move || mode.set(at)) } })
        .collect();
    let marked = chosen.get();
    let count = marked.len();
    let faces: Vec<Element> = emoji::REACTIONS
        .iter()
        .map(|text| {
            let kind = ReactionKind::emoji(text);
            let on = marked.contains(&kind);
            rsx! {
                Button {
                    key: *text,
                    class: "plain",
                    width: 44.0,
                    height: 44.0,
                    min_width: 0.0,
                    min_height: 0.0,
                    padding: 0.0,
                    corner_radius: 12.0,
                    background: color(if on { p.accent_subtle } else { 0 }),
                    border_brush: color(if on { p.accent } else { 0 }),
                    border_thickness: 1.5,
                    on_click: move |_| chosen.update(|chosen| match chosen.iter().position(|known| *known == kind) {
                        Some(at) => { chosen.remove(at); }
                        None => chosen.push(kind.clone()),
                    }),
                    { line(*text, 23.0, p.text_primary).horizontal_alignment(HorizontalAlignment::Center) }
                }
            }
        })
        .collect();
    rsx! {
        Page {
            title: "Reactions",
            back: back(),
            StackPanel {
                Card { note: "What members can react with to messages.", StackPanel { { in_order(choices) } } }
                if mode.get() == 1 {
                    Card {
                        title: "Allowed reactions",
                        WrapPanel { margin: (10.0, 8.0), { in_order(faces) } }
                    }
                }
                WordButton {
                    text: "Save",
                    wide: true,
                    enabled: mode.get() != 1 || count > 0,
                    press: act(move || {
                        let allowed = match mode.get_untracked() {
                            0 => AllowedReactions::All,
                            1 => AllowedReactions::Some(chosen.get_untracked()),
                            _ => AllowedReactions::None,
                        };
                        client().set_allowed_reactions(peer, allowed);
                        ui().pop_right();
                    }),
                }
            }
        }
    }
}

#[component(rerender)]
fn EditPage(peer: PeerId) -> Element {
    let known = client().read(Part::CHATS, |store| store.chats.get(&peer).cloned());
    let title = use_signal(|| known.as_ref().map(|chat| chat.title.clone()).unwrap_or_default());
    let about = use_signal(|| known.as_ref().map(|chat| chat.about.clone()).unwrap_or_default());
    let username = use_signal(|| known.as_ref().map(|chat| chat.username.clone()).unwrap_or_default());
    let photo = use_signal(|| None::<PickedFile>);
    let Some(chat) = known else { return border().into_element() };
    let (group, creator, has_photo) = (chat.is_group(), chat.creator, chat.photo.is_some());
    let before = (chat.title.clone(), chat.about.clone(), chat.username.clone());
    let look = face(peer);
    let manages = creator || chat.admin.is_some_and(|rights| rights.change_info);
    let allowed = match &chat.reactions {
        AllowedReactions::All => "All",
        AllowedReactions::Some(_) => "Some",
        AllowedReactions::None => "Off",
    };
    let discussion = match chat.linked_chat {
        Some(linked) => client().chat_title(linked),
        None => "Add a group".to_string(),
    };
    let switches: Vec<Element> = group_switches(&chat)
        .into_iter()
        .map(|(what, title, below)| {
            rsx! {
                SwitchRow {
                    key: title,
                    title,
                    below,
                    on: what.of(&chat),
                    change: Rc::new(move |on| client().set_group_switch(peer, what, on)) as Rc<dyn Fn(bool)>,
                }
            }
        })
        .collect();
    rsx! {
        Page {
            title: if group { "Edit group" } else { "Edit channel" },
            back: back(),
            StackPanel {
                spacing: 14.0,
                PhotoButton { file: photo, face: Some(look) }
                if has_photo {
                    Decorator {
                        horizontal_alignment: HorizontalAlignment::Center,
                        WordButton { text: "Remove photo", look: "link", press: act(move || client().set_chat_photo(peer, None)) }
                    }
                }
                Field { value: title, label: "Name", most: 128 }
                Field { value: about, label: "Description", tall: true, most: 255 }
                if creator {
                    Field { value: username, label: "Public link (leave empty for private)", hint: "name", most: 32 }
                }
                WordButton {
                    text: "Save",
                    wide: true,
                    enabled: title.with(|title| !title.trim().is_empty()),
                    press: act(move || {
                        let (name, text, public) = (title.get_untracked().trim().to_string(), about.get_untracked().trim().to_string(), username.get_untracked().trim().trim_start_matches('@').to_string());
                        if (&name, &text) != (&before.0, &before.1) {
                            client().edit_chat_info(peer, &name, &text);
                        }
                        if public != before.2 {
                            client().set_chat_username(peer, &public);
                        }
                        if let Some(photo) = photo.get_untracked() {
                            client().set_chat_photo(peer, Some(photo));
                        }
                        ui().pop_right();
                    }),
                }
                Card {
                    StackPanel {
                        if group {
                            LinkRow { icon: icons::SHIELD, title: "Permissions", leads: true, press: act(move || ui().push_right(RightPage::Permissions(peer))) }
                        }
                        LinkRow { icon: icons::PEOPLE, title: "Members", leads: true, press: act(move || ui().push_right(RightPage::Members(peer))) }
                        if manages {
                            LinkRow { icon: icons::HEART, title: "Reactions", value: allowed, leads: true, press: act(move || ui().push_right(RightPage::Reactions(peer))) }
                        }
                        if manages && !group {
                            LinkRow { icon: icons::COMMENT, title: "Discussion", value: discussion, leads: true, press: act(move || ui().show(Dialog::Discussion(peer))) }
                        }
                        if peer.is_channel() {
                            LinkRow { icon: icons::INFO, title: "Recent actions", leads: true, press: act(move || ui().show(Dialog::Actions(peer))) }
                        }
                        LinkRow {
                            icon: icons::CLOCK,
                            title: "Auto-delete messages",
                            value: period(chat.auto_delete),
                            press: act(move || ui().show(Dialog::AutoDelete(peer))),
                        }
                        if chat.can_manage_links() {
                            LinkRow { icon: icons::LINK, title: "Invite links", leads: true, press: act(move || ui().push_right(RightPage::Links(peer))) }
                            if chat.join_requests > 0 {
                                LinkRow {
                                    icon: icons::PERSON_ADD,
                                    title: "Join requests",
                                    value: chat.join_requests.to_string(),
                                    leads: true,
                                    press: act(move || ui().push_right(RightPage::Requests(peer))),
                                }
                            }
                        }
                    }
                }
                if manages && !switches.is_empty() {
                    Card { StackPanel { { in_order(switches) } } }
                }
                if creator {
                    Card {
                        SwitchRow {
                            title: "Restrict saving content",
                            below: "Members can't copy, save or forward what is written here",
                            on: chat.protected,
                            change: Rc::new(move |on| client().protect(peer, on)) as Rc<dyn Fn(bool)>,
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_says_what_the_chat_is() {
        let mut store = Store::default();
        store.upsert_user(User { id: 9, first_name: "Ada".into(), phone: "1555".into(), access_hash: 1, is_contact: true, ..User::default() });
        let shown = profile(&store, PeerId::user(9), 1_000_000);
        assert!(shown.user && shown.contact && !shown.own && shown.name == "Ada" && shown.phone == "1555");
    }

    #[test]
    fn periods_are_words() {
        assert_eq!(period(86_400), "After 1 day");
        assert_eq!(period(3 * 86_400), "After 3 days");
        assert_eq!(period(0), "Never");
    }
}
