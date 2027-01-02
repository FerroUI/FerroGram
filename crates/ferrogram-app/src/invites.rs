//! The invite links of a group or a channel, and the people who ask to join it.

use crate::common::*;
use crate::dialogs::{close, Sheet};
use ferrogram_client::InviteRules;
use ferrogram_controls::reading::room;
use ferrogram_controls::QrCode;
use ferrogram_core::{InviteLink, JoinRequest};
use ferrogram_mtproto::encode_qr;

fn back() -> Option<Act> {
    Some(act(|| ui().pop_right()))
}

/// What is said about a link below its name.
fn usage(link: &InviteLink, now: i64) -> String {
    let mut parts = vec![match link.used {
        0 => "nobody joined yet".to_string(),
        used => format!("{used} joined"),
    }];
    if link.waiting > 0 {
        parts.push(format!("{} waiting", link.waiting));
    }
    if link.revoked {
        return parts.swap_remove(0);
    }
    if link.limit > 0 {
        parts.push(match link.limit - link.used {
            ..=0 => "used up".to_string(),
            left => format!("{left} left"),
        });
    }
    if link.expires > 0 {
        parts.push(match link.expires - now {
            ..=0 => "expired".to_string(),
            left if left < 3600 => format!("ends in {} min", (left / 60).max(1)),
            left if left < 86_400 => format!("ends in {} h", (left + 1800) / 3600),
            left => format!("ends in {} d", (left + 43_200) / 86_400),
        });
    }
    if link.approval && link.waiting == 0 {
        parts.push("needs approval".to_string());
    }
    parts.join(", ")
}

/// A link without what every link begins with.
fn short(link: &str) -> String {
    link.trim_start_matches("https://").to_string()
}

fn link_menu(peer: PeerId, link: &InviteLink) -> Vec<Entry> {
    let address = link.link.clone();
    let of = move || address.clone();
    if link.revoked {
        return vec![danger(icons::TRASH, "Delete link", move || client().delete_invite(peer, &of()))];
    }
    let (copied, shared, drawn, changed, ended) = (of(), of(), of(), of(), of());
    let mut entries = vec![
        entry(icons::COPY, "Copy link", move || client().copy(&copied, "The link")),
        entry(icons::FORWARD, "Share link", move || ui().show(Dialog::Share(shared.clone()))),
        entry(icons::QR, "QR code", move || ui().show(Dialog::Code(drawn.clone()))),
    ];
    if !link.permanent {
        entries.push(entry(icons::EDIT, "Edit link", move || ui().show(Dialog::Link { peer, link: Some(changed.clone()) })));
    }
    let text = if link.permanent {
        "The current invite link will stop working and a new one will be created."
    } else {
        "Nobody will be able to join with this link any more."
    };
    entries.push(danger(icons::BLOCK, "Revoke link", move || {
        let ended = ended.clone();
        ui().ask("Revoke this link?", text, "Revoke", true, move || client().revoke_invite(peer, &ended));
    }));
    entries
}

#[component(rerender)]
fn InviteRow(peer: PeerId, link: InviteLink) -> Element {
    let p = theme().palette();
    let over = link.is_over(client().minute.get());
    let title = if link.title.is_empty() { short(&link.link) } else { link.title.clone() };
    let below = usage(&link, client().minute.get());
    let row: NodeRef<ferroui_controls::Button> = use_hook(NodeRef::new);
    let open = act(move || {
        if let Some(row) = row.get() {
            show_menu(&row.upcast(), true, link_menu(peer, &link));
        }
    });
    let held = open.clone();
    rsx! {
        Button {
            node_ref(row),
            class: "row",
            corner_radius: 0.0,
            min_height: 58.0,
            on_click: move |_| open(),
            on_context_requested: move |e| {
                e.set_handled(true);
                held();
            },
            Grid {
                column_definitions: "Auto,*,Auto",
                margin: (14.0, 6.0),
                Border {
                    width: 36.0,
                    height: room(36.0, &[Font::BODY]),
                    corner_radius: 18.0,
                    background: color(if over { p.badge_muted_bg } else { p.accent_fill }),
                    Icon { path: icons::LINK, size: 18.0, color: if over { p.badge_text } else { p.text_on_accent } }
                }
                StackPanel {
                    Grid.column: 1,
                    margin: (12.0, 0.0, 8.0, 0.0),
                    spacing: 2.0,
                    vertical_alignment: VerticalAlignment::Center,
                    { line(title, Font::BODY, p.text_primary).horizontal_alignment(HorizontalAlignment::Left) }
                    { line(below, Font::CAPTION, p.text_secondary).horizontal_alignment(HorizontalAlignment::Left) }
                }
                Decorator { Grid.column: 2, Icon { path: icons::MORE, size: 18.0, color: p.text_tertiary } }
            }
        }
    }
}

#[component(rerender)]
pub fn LinksPage(peer: PeerId) -> Element {
    use_hook(move || {
        client().load_invites(peer);
        client().load_requests(peer);
    });
    let (links, waiting, public) = client().read(Part::CHATS, |store| {
        let chat = store.chats.get(&peer);
        let mut links = store.invites.get(&peer).cloned().unwrap_or_default();
        let main = chat.map(|chat| chat.invite_link.clone()).unwrap_or_default();
        if !main.is_empty() && !links.iter().any(|link| link.link == main) {
            links.insert(0, InviteLink { link: main, permanent: true, ..InviteLink::default() });
        }
        let public = chat.filter(|chat| !chat.username.is_empty()).map(|chat| format!("https://t.me/{}", chat.username));
        (links, chat.map_or(0, |chat| chat.join_requests), public)
    });
    let (revoked, good): (Vec<InviteLink>, Vec<InviteLink>) = links.into_iter().partition(|link| link.revoked);
    let (main, other): (Vec<InviteLink>, Vec<InviteLink>) = good.into_iter().partition(|link| link.permanent);
    let main = main.into_iter().next();
    let rows = |links: &[InviteLink]| -> Vec<Element> {
        links.iter().map(|link| rsx! { InviteRow { key: link.link.clone(), peer, link: link.clone() } }).collect()
    };
    let (other, old) = (rows(&other), rows(&revoked));
    let (has_other, has_old) = (!other.is_empty(), !old.is_empty());
    let add = act(move || ui().show(Dialog::Link { peer, link: None }));
    rsx! {
        Page {
            title: "Invite links",
            back: back(),
            end: Some(rsx! { IconButton { icon: icons::PLUS, tip: "Create a link", press: add.clone() } }),
            StackPanel {
                if waiting > 0 {
                    Card {
                        LinkRow {
                            icon: icons::PERSON_ADD,
                            title: "Join requests",
                            value: waiting.to_string(),
                            leads: true,
                            press: act(move || ui().push_right(RightPage::Requests(peer))),
                        }
                    }
                }
                if let Some(link) = main {
                    MainLink { key: link.link.clone(), peer, link, public }
                }
                Card {
                    title: "Additional links",
                    note: "A link can have a name, an end, a number of uses, or ask you about each new member.",
                    StackPanel {
                        if has_other {
                            StackPanel { { in_order(other) } }
                        }
                        LinkRow { icon: icons::PLUS, title: "Create a new link", press: add }
                    }
                }
                if has_old {
                    Card {
                        title: "Revoked links",
                        StackPanel {
                            StackPanel { { in_order(old) } }
                            LinkRow {
                                icon: icons::TRASH,
                                title: "Delete all revoked links",
                                danger: true,
                                press: act(move || {
                                    let revoked: Vec<String> = revoked.iter().map(|link| link.link.clone()).collect();
                                    ui().ask("Delete revoked links?", "They will be removed from this list.", "Delete", true, move || {
                                        for link in &revoked {
                                            client().delete_invite(peer, link);
                                        }
                                    });
                                }),
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The link that is always there, large enough to copy and share at once.
#[component(rerender)]
fn MainLink(peer: PeerId, link: InviteLink, public: Option<String>) -> Element {
    let p = theme().palette();
    let address = public.clone().unwrap_or_else(|| link.link.clone());
    let below = usage(&link, client().minute.get());
    let (copied, pressed, shared) = (address.clone(), address.clone(), address.clone());
    let menu: Rc<dyn Fn() -> Vec<Entry>> = {
        let link = link.clone();
        Rc::new(move || link_menu(peer, &link))
    };
    rsx! {
        Card {
            title: if public.is_some() { "Public link" } else { "Main link" },
            StackPanel {
                margin: 12.0,
                spacing: 10.0,
                Border {
                    background: color(p.input_bg),
                    corner_radius: Radius::SURFACE,
                    border_thickness: p.field_line(),
                    border_brush: color(p.field_edge),
                    Grid {
                        column_definitions: "*,Auto",
                        height: room(44.0, &[Font::BODY]),
                        Button {
                            class: "row",
                            corner_radius: Radius::SURFACE,
                            ToolTip.tip: "Copy",
                            on_click: move |_| client().copy(&pressed, "The link"),
                            { line(short(&address), Font::BODY, p.text_primary).margin((14.0, 0.0, 4.0, 0.0)) }
                        }
                        Decorator { Grid.column: 1, margin: (0.0, 0.0, 4.0, 0.0), MenuButton { entries: menu } }
                    }
                }
                UniformGrid {
                    rows: 1,
                    columns: 2,
                    column_spacing: 8.0,
                    WordButton { text: "Copy", icon: icons::COPY, wide: true, press: act(move || client().copy(&copied, "The link")) }
                    WordButton { text: "Share", icon: icons::FORWARD, wide: true, press: act(move || ui().show(Dialog::Share(shared.clone()))) }
                }
                if public.is_none() {
                    { line(below, Font::CAPTION, p.text_secondary).horizontal_alignment(HorizontalAlignment::Center) }
                }
            }
        }
    }
}

// ---- Requests -------------------------------------------------------------------------------

#[component(rerender)]
pub fn RequestsPage(peer: PeerId) -> Element {
    use_hook(move || client().load_requests(peer));
    let requests = client().read(Part::CHATS, |store| store.requests.get(&peer).cloned());
    let loading = requests.is_none();
    let requests = requests.unwrap_or_default();
    let empty = requests.is_empty();
    let rows: Vec<Element> = requests.into_iter().map(|request| rsx! { RequestRow { key: request.user, peer, request } }).collect();
    rsx! {
        Grid {
            row_definitions: "Auto,*",
            PageHead { title: "Join requests", back: back() }
            Decorator {
                Grid.row: 1,
                if loading {
                    Spinner {}
                } else if empty {
                    Empty { icon: icons::PERSON_ADD, title: "No join requests", text: "People who ask to join with a link that needs approval are listed here." }
                } else {
                    ScrollViewer {
                        horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                        StackPanel { margin: (12.0, 4.0, 12.0, 12.0), { in_order(rows) } }
                    }
                }
            }
        }
    }
}

#[component(rerender)]
fn RequestRow(peer: PeerId, request: JoinRequest) -> Element {
    let p = theme().palette();
    let user = request.user;
    let who = PeerId::user(user);
    let (name, channel) = client().read(Part::CHATS, |store| {
        (store.peer_name(who), store.chats.get(&peer).is_some_and(Chat::is_broadcast))
    });
    let when = time::list_time(request.date, client().minute.get());
    let answer = move |agree: bool, name: String| {
        act(move || {
            client().answer_request(peer, user, agree);
            if agree {
                client().say(format!("{name} can take part now."));
            }
        })
    };
    rsx! {
        Card {
            Grid {
                column_definitions: "Auto,*,Auto",
                margin: 12.0,
                Button {
                    class: "row",
                    corner_radius: 22.0,
                    vertical_alignment: VerticalAlignment::Top,
                    ToolTip.tip: "Open the chat",
                    AutomationProperties.name: "Open the chat",
                    on_click: move |_| ui().open_peer(who),
                    PeerFace { peer: who, size: 44.0, marks: false, own: false }
                }
                StackPanel {
                    Grid.column: 1,
                    margin: (12.0, 2.0, 8.0, 0.0),
                    spacing: 3.0,
                    { strong(name.clone(), Font::BODY, p.text_primary).horizontal_alignment(HorizontalAlignment::Left) }
                    if !request.about.is_empty() {
                        { words(request.about.clone(), Font::BODY - 0.5, p.text_secondary) }
                    }
                    StackPanel {
                        orientation: Orientation::Horizontal,
                        spacing: 6.0,
                        margin: (0.0, 6.0, 0.0, 0.0),
                        WordButton { text: if channel { "Add to channel" } else { "Add to group" }, press: answer(true, name.clone()) }
                        WordButton { text: "Dismiss", look: "link", press: answer(false, name) }
                    }
                }
                { line(when, Font::CAPTION, p.text_secondary).grid_column(2).vertical_alignment(VerticalAlignment::Top).margin((0.0, 4.0, 0.0, 0.0)) }
            }
        }
    }
}

/// The people who ask to join, at the top of the chat for those who may let them in.
#[component(rerender)]
pub fn RequestsBar(peer: PeerId) -> Element {
    let p = theme().palette();
    let count = client().read(Part::CHATS, |store| {
        store.chats.get(&peer).filter(|chat| chat.can_manage_links()).map_or(0, |chat| chat.join_requests)
    });
    let hidden = ui().unasked.with(|hidden| hidden.get(&peer) == Some(&count));
    if count == 0 || hidden {
        return border().into_element();
    }
    let text = if count == 1 { "1 join request".to_string() } else { format!("{count} join requests") };
    rsx! {
        Border {
            background: color(p.header_bg),
            border_brush: color(p.divider),
            border_thickness: (0.0, 0.0, 0.0, 1.0),
            Grid {
                column_definitions: "*,Auto",
                height: room(42.0, &[Font::BODY]),
                Button {
                    class: "row",
                    corner_radius: 0.0,
                    on_click: move |_| ui().show_right(vec![RightPage::Info(peer), RightPage::Requests(peer)]),
                    StackPanel {
                        orientation: Orientation::Horizontal,
                        spacing: 10.0,
                        margin: (14.0, 0.0),
                        Icon { path: icons::PERSON_ADD, size: 18.0, color: p.accent_light }
                        { strong(text, Font::BODY - 0.5, p.accent_light) }
                    }
                }
                Decorator {
                    Grid.column: 1,
                    margin: (0.0, 0.0, 8.0, 0.0),
                    IconButton {
                        icon: icons::CLOSE,
                        tip: "Hide",
                        size: 32.0,
                        glyph_size: 16.0,
                        press: act(move || ui().unasked.update(|hidden| { hidden.insert(peer, count); })),
                    }
                }
            }
        }
    }
}

// ---- Dialogs --------------------------------------------------------------------------------

/// A few values of which one is chosen, side by side.
#[component(rerender)]
fn Choices(title: &'static str, options: Vec<(i64, String)>, chosen: Signal<i64>) -> Element {
    let p = theme().palette();
    let cells: Vec<Element> = options
        .into_iter()
        .map(|(value, text)| {
            let on = chosen.get() == value;
            rsx! {
                Button {
                    key: value,
                    class: if on { "main" } else { "soft" },
                    corner_radius: 15.0,
                    padding: (12.0, 5.0),
                    min_height: 30.0,
                    on_click: move |_| chosen.set(value),
                    { line(text, Font::BODY - 0.5, if on { p.text_on_accent } else { p.accent_light }) }
                }
            }
        })
        .collect();
    rsx! {
        StackPanel {
            spacing: 7.0,
            { strong(title, Font::CAPTION, p.accent_light).horizontal_alignment(HorizontalAlignment::Left) }
            WrapPanel { item_spacing: 6.0, line_spacing: 6.0, { in_order(cells) } }
        }
    }
}

#[component(rerender)]
pub fn LinkDialog(peer: PeerId, link: Option<String>) -> Element {
    /// The end stays as it is.
    const SAME: i64 = -1;
    let known = use_hook(|| {
        let client = client();
        let store = client.store.borrow();
        store.invites.get(&peer).and_then(|links| links.iter().find(|one| Some(&one.link) == link.as_ref())).cloned()
    });
    let old = known.clone().unwrap_or_default();
    let title = use_signal(|| old.title.clone());
    let end = use_signal(|| if old.expires > 0 { SAME } else { 0 });
    let limit = use_signal(|| old.limit as i64);
    let approval = use_signal(|| old.approval);
    let mut ends = vec![(0, "Never".to_string()), (3600, "1 hour".into()), (86_400, "1 day".into()), (604_800, "1 week".into())];
    if old.expires > 0 {
        ends.insert(0, (SAME, time::short(old.expires, time::now())));
    }
    let mut limits = vec![(0, "Any number".to_string()), (1, "1".into()), (10, "10".into()), (100, "100".into())];
    if !limits.iter().any(|(count, _)| *count == old.limit as i64) {
        limits.insert(1, (old.limit as i64, old.limit.to_string()));
    }
    let new = known.is_none();
    let asks = approval.get();
    let save = {
        let (link, expires) = (link.clone(), old.expires);
        act(move || {
            let expires = match end.get_untracked() {
                0 => 0,
                SAME => expires,
                seconds => time::now() + seconds,
            };
            let rules = InviteRules {
                title: title.get_untracked().trim().to_string(),
                expires,
                limit: limit.get_untracked() as i32,
                approval: approval.get_untracked(),
            };
            client().save_invite(peer, link.clone(), rules);
            close();
        })
    };
    rsx! {
        Sheet {
            title: if new { "New invite link" } else { "Edit link" },
            yes: Some((if new { "Create" } else { "Save" }.to_string(), save)),
            StackPanel {
                spacing: 16.0,
                Field { value: title, label: "Name (only administrators see it)", hint: "Optional", most: 32 }
                Choices { title: "Ends after", options: ends, chosen: end }
                if !asks {
                    Choices { title: "How many can use it", options: limits, chosen: limit }
                }
                Decorator {
                    margin: (-14.0, -6.0),
                    SwitchRow {
                        title: "Approve new members",
                        below: "People who use the link wait until an administrator agrees",
                        on: asks,
                        change: Rc::new(move |on| approval.set(on)) as Rc<dyn Fn(bool)>,
                    }
                }
            }
        }
    }
}

/// An address as a picture that a phone can read.
#[component(rerender)]
pub fn CodeDialog(link: String) -> Element {
    let p = theme().palette();
    let matrix = encode_qr(link.as_bytes()).ok();
    let copied = link.clone();
    rsx! {
        Sheet {
            title: "QR code",
            no: "Close",
            yes: Some(("Copy link".to_string(), act(move || {
                client().copy(&copied, "The link");
                close();
            }))),
            StackPanel {
                spacing: 12.0,
                Border {
                    width: 236.0,
                    height: 236.0,
                    corner_radius: 18.0,
                    background: color(0xFFFFFFFF),
                    border_brush: color(p.border_subtle),
                    border_thickness: 1.0,
                    horizontal_alignment: HorizontalAlignment::Center,
                    QrCode { matrix, size: 212.0, accent: 0xFF12171D }
                }
                { line(short(&link), Font::BODY, p.text_secondary).horizontal_alignment(HorizontalAlignment::Center) }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_says_how_it_is_used() {
        let link = InviteLink { used: 6, limit: 10, expires: 1000 + 3 * 86_400, ..InviteLink::default() };
        assert_eq!("6 joined, 4 left, ends in 3 d", usage(&link, 1000));
        assert_eq!("6 joined, used up", usage(&InviteLink { limit: 6, expires: 0, ..link.clone() }, 1000));
        assert_eq!("6 joined", usage(&InviteLink { revoked: true, ..link }, 1000));
        let asks = InviteLink { approval: true, ..InviteLink::default() };
        assert_eq!("nobody joined yet, needs approval", usage(&asks, 1000));
        assert_eq!("nobody joined yet, 2 waiting", usage(&InviteLink { waiting: 2, ..asks }, 1000));
    }
}
