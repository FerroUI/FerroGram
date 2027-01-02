//! The bar at the top of a chat with somebody unknown, and the card with what is known about them.

use crate::common::*;
use crate::dialogs::Sheet;
use ferrogram_controls::reading::room;
use ferrogram_core::bar::{distance, BarKind, PeerBar};
use ferroui_controls::CheckBox;

fn bar_of(peer: PeerId) -> PeerBar {
    client().read(Part::CHATS, |store| {
        let blocked = peer.is_user() && store.users.get(&peer.bare()).is_some_and(|user| user.is_blocked);
        // The button that unblocks stands where messages are written.
        store.chats.get(&peer).filter(|_| !blocked).map(|chat| chat.bar.clone()).unwrap_or_default()
    })
}

/// Asks before a chat is reported as spam.
fn ask_report(peer: PeerId) {
    let option = if peer.is_user() { "Also delete the chat" } else { "Also leave the chat" };
    ui().ask_with(
        "Report spam",
        "Telegram looks at the chat, and limits accounts that send spam.",
        "Report",
        Some(option.into()),
        move |leave| {
            client().report_spam(peer, leave);
            if leave && untrack(|| ui().current()).is_some_and(|key| key.peer == peer) {
                ui().close_chat();
            }
        },
    );
}

fn ask_number(peer: PeerId, name: &str) {
    let phone = client().store.borrow().users.get(&client().me()).map(|user| user.phone.clone()).unwrap_or_default();
    let number = if phone.is_empty() { "your phone number".to_string() } else { format!("your phone number, +{phone}") };
    ui().ask_first("Share your phone number", &format!("{name} will see {number}."), "Share", None, move |_| {
        client().share_number(peer.bare())
    });
}

fn ask_dismiss(peer: PeerId, title: &str) {
    let text = format!("{title} can no longer read this chat or answer in it. Your other chats stay as they are.");
    ui().ask("Remove the bot?", &text, "Remove from this chat", true, move || client().dismiss_helper(peer));
}

/// A suggestion about a chat, until it is followed or hidden.
#[component(rerender)]
pub fn SuggestionBar(peer: PeerId) -> Element {
    let p = theme().palette();
    let now = bar_of(peer);
    // What is shown stays while it fades.
    let last = use_hook(|| Rc::new(std::cell::RefCell::new(None::<PeerBar>)));
    let kind = now.kind();
    if kind.is_some() {
        *last.borrow_mut() = Some(now);
    }
    let shown = last.borrow().clone();
    let Some((bar, what)) = shown.and_then(|bar| bar.kind().map(|kind| (bar, kind))) else { return border().into_element() };
    let name = client().read(Part::CHATS, |store| match store.users.get(&peer.bare()).filter(|_| peer.is_user()) {
        Some(user) if !user.first_name.is_empty() => user.first_name.clone(),
        _ => store.peer_name(peer),
    });
    let mut actions: Vec<(&'static str, String, u32, Act)> = Vec::new();
    let mut text = None;
    match what {
        BarKind::Helper => {
            let helper = bar.helper.clone().unwrap_or_default();
            let (paused, title) = (helper.paused, client().chat_title(PeerId::user(helper.bot)));
            text = Some(match (paused, helper.answers) {
                (true, _) => format!("{title} is paused in this chat."),
                (false, true) => format!("{title} answers here for you."),
                (false, false) => format!("{title} reads this chat for you."),
            });
            let (icon, word) = if paused { (icons::PLAY, "Go on") } else { (icons::PAUSE, "Pause") };
            actions.push((icon, word.into(), p.accent_light, act(move || client().pause_helper(peer, !paused))));
            if !helper.manage.is_empty() {
                actions.push((icons::SETTINGS, "Set up".into(), p.accent_light, act(move || ui().follow(&helper.manage))));
            }
            actions.push((icons::CLOSE, "Remove".into(), p.danger, act(move || ask_dismiss(peer, &title))));
        }
        BarKind::Stranger | BarKind::Add => {
            let add = act(move || ui().show(Dialog::EditContact(peer.bare())));
            let title = if what == BarKind::Add { format!("Add {name} to contacts") } else { "Add contact".into() };
            actions.push((icons::PERSON_ADD, title, p.accent_light, add));
            if what == BarKind::Stranger {
                actions.push((icons::BLOCK, "Block".into(), p.danger, act(move || ui().show(Dialog::Block(peer)))));
            }
        }
        BarKind::Report => actions.push((icons::WARNING, "Report spam".into(), p.danger, act(move || ask_report(peer)))),
        BarKind::ShareNumber => {
            let name = name.clone();
            actions.push((icons::PHONE, "Share my phone number".into(), p.accent_light, act(move || ask_number(peer, &name))));
        }
        BarKind::WrongPlace => {
            actions.push((icons::PLACE, "Report an unrelated place".into(), p.danger, act(move || client().report_place(peer))));
        }
        BarKind::Invite => actions.push((
            icons::PERSON_ADD,
            "Add members".into(),
            p.accent_light,
            act(move || ui().show_right(vec![RightPage::Info(peer), RightPage::AddMembers(peer)])),
        )),
        BarKind::Request => {
            let request = bar.request.clone().unwrap_or_default();
            let what = if request.channel { "channel" } else { "group" };
            let when = if request.date > 0 { format!(" on {}", time::day_title(request.date, time::now())) } else { String::new() };
            text = Some(format!("{name} manages the {what} \u{201c}{}\u{201d}, which you asked to join{when}.", request.title));
        }
    }
    if bar.auto_archived && what != BarKind::Helper {
        actions.push((icons::ARCHIVE, "Unarchive".into(), p.accent_light, act(move || client().keep_stranger(peer))));
    }
    if let Some(metres) = bar.distance.filter(|_| text.is_none()) {
        text = Some(format!("{name} is {} away from you.", distance(metres)));
    }
    let count = actions.len();
    let cells: Vec<Element> = actions
        .into_iter()
        .enumerate()
        .map(|(at, (icon, title, ink, press))| {
            rsx! {
                Button {
                    key: at as i64,
                    Grid.column: at as i32,
                    class: "row",
                    corner_radius: 0.0,
                    on_click: move |_| press(),
                    StackPanel {
                        orientation: Orientation::Horizontal,
                        horizontal_alignment: if count == 1 { HorizontalAlignment::Left } else { HorizontalAlignment::Center },
                        spacing: 8.0,
                        margin: (14.0, 0.0),
                        Icon { path: icon, size: 18.0, color: ink }
                        { strong(title, Font::BODY - 0.5, ink) }
                    }
                }
            }
        })
        .collect();
    let columns = vec!["*"; count.max(1)].join(",");
    rsx! {
        Border {
            is_visible: kind.is_some(),
            with(|bar| motion::comes_and_goes(bar, Way::Drop)),
            background: color(p.header_bg),
            border_brush: color(p.divider),
            border_thickness: (0.0, 0.0, 0.0, 1.0),
            Grid {
                column_definitions: "*,Auto",
                StackPanel {
                    if let Some(text) = text {
                        { words(text, Font::CAPTION, p.text_secondary).margin((14.0, 8.0, 8.0, if count > 0 { 2.0 } else { 9.0 })) }
                    }
                    if count > 0 {
                        Grid {
                            column_definitions: columns,
                            height: room(42.0, &[Font::BODY]),
                            { cells }
                        }
                    }
                }
                if what != BarKind::Helper {
                    Decorator {
                        Grid.column: 1,
                        margin: (4.0, 0.0, 8.0, 0.0),
                        vertical_alignment: VerticalAlignment::Center,
                        IconButton { icon: icons::CLOSE, tip: "Hide", size: 32.0, glyph_size: 16.0, press: act(move || client().hide_bar(peer)) }
                    }
                }
            }
        }
    }
}

/// What is known about somebody who wrote for the first time, above the first message.
#[component(rerender)]
pub fn StrangerCard(peer: PeerId) -> Element {
    let p = theme().palette();
    let now = client().minute.get();
    let (name, facts, common) = client().read(Part::CHATS, |store| {
        let chat = store.chats.get(&peer);
        let facts = chat.and_then(|chat| chat.bar.about.as_ref()).map(|about| about.facts(now)).unwrap_or_default();
        (store.peer_name(peer), facts, chat.map_or(0, |chat| chat.common_chats))
    });
    let groups = match common {
        0 => "None".to_string(),
        1 => "1 group".to_string(),
        count => format!("{count} groups"),
    };
    let rows: Vec<Element> = facts
        .into_iter()
        .chain([("Groups in common", groups)])
        .map(|(title, value)| {
            rsx! {
                Grid {
                    key: title,
                    column_definitions: "*,*",
                    { line(title, Font::CAPTION, p.text_secondary).horizontal_alignment(HorizontalAlignment::Right).margin((0.0, 0.0, 6.0, 0.0)) }
                    { strong(value, Font::CAPTION, p.text_primary).grid_column(1).horizontal_alignment(HorizontalAlignment::Left).margin((6.0, 0.0, 0.0, 0.0)) }
                }
            }
        })
        .collect();
    rsx! {
        Border {
            background: color(p.surface_elevated),
            corner_radius: Radius::SURFACE,
            padding: (18.0, 14.0),
            margin: (16.0, 10.0),
            width: 320.0,
            horizontal_alignment: HorizontalAlignment::Center,
            StackPanel {
                spacing: 5.0,
                { strong(name, Font::TITLE, p.text_primary).horizontal_alignment(HorizontalAlignment::Center) }
                { words("Not in your contacts", Font::CAPTION, p.text_secondary).text_alignment(TextAlignment::Center).margin((0.0, 0.0, 0.0, 5.0)) }
                { rows }
            }
        }
    }
}

/// Asks before somebody unknown is blocked.
#[component(rerender)]
pub fn BlockDialog(peer: PeerId) -> Element {
    let p = theme().palette();
    let name = client().read(Part::CHATS, |store| store.peer_name(peer));
    let (report, delete) = (use_signal(|| true), use_signal(|| true));
    let yes = act(move || {
        let (report, delete) = (report.get_untracked(), delete.get_untracked());
        ui().dialog.set(None);
        client().block_stranger(peer, report, delete);
        if delete && untrack(|| ui().current()).is_some_and(|key| key.peer == peer) {
            ui().close_chat();
        }
    });
    rsx! {
        Sheet {
            title: format!("Block {name}"),
            danger: true,
            yes: Some(("Block".to_string(), yes)),
            StackPanel {
                spacing: 12.0,
                { words(format!("{name} can no longer write to you or call you."), Font::BODY, p.text_secondary) }
                CheckBox {
                    is_checked: report.get(),
                    on_is_checked_changed: move |_| report.update(|on| *on = !*on),
                    { line("Report spam", Font::BODY, p.text_primary) }
                }
                CheckBox {
                    is_checked: delete.get(),
                    on_is_checked_changed: move |_| delete.update(|on| *on = !*on),
                    { line("Delete the chat", Font::BODY, p.text_primary) }
                }
            }
        }
    }
}
