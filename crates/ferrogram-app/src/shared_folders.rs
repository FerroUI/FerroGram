//! Folders that are shared by a link: making the links, adding such a folder, and leaving it.

use crate::common::*;
use crate::dialogs::{close, Sheet};
use crate::people::{PeerAction, PeerRow};
use ferrogram_client::FolderInvite;
use ferrogram_core::FolderLink;

/// Chats to choose from, and those that are chosen.
#[component(rerender)]
fn Chooser(chats: Vec<PeerId>, chosen: Signal<Vec<PeerId>>) -> Element {
    let now = chosen.get();
    let press = PeerAction(Rc::new(move |peer| {
        chosen.update(|chosen| match chosen.iter().position(|known| *known == peer) {
            Some(at) => {
                chosen.remove(at);
            }
            None => chosen.push(peer),
        })
    }));
    let rows: Vec<Element> = chats
        .into_iter()
        .map(|peer| rsx! { PeerRow { key: peer.0, peer, chosen: Some(now.contains(&peer)), press: press.clone() } })
        .collect();
    rsx! { Card { StackPanel { { in_order(rows) } } } }
}

/// The links to a folder, on its page.
#[component(rerender)]
pub fn FolderLinks(folder: i32) -> Element {
    use_hook(move || client().load_folder_links(folder));
    let (links, simple) = client().read(Part::ACCOUNT, |store| {
        let simple = store.folders.iter().find(|known| known.id == folder).is_some_and(|folder| folder.can_be_shared());
        (store.folder_links.get(&folder).cloned().unwrap_or_default(), simple)
    });
    let rows: Vec<Element> = links.into_iter().map(|link| rsx! { FolderLinkRow { key: link.url.clone(), folder, link } }).collect();
    let create = act(move || match simple {
        true => ui().show(Dialog::FolderLink { folder, url: String::new() }),
        false => client().complain("Only a folder of chosen chats can be shared, without kinds of chats and without exceptions."),
    });
    rsx! {
        Card {
            title: "Shared links",
            note: "Everybody with such a link can add the folder and join its chats.",
            StackPanel {
                { in_order(rows) }
                LinkRow { icon: icons::PLUS, title: "New link", press: create }
            }
        }
    }
}

#[component(rerender)]
fn FolderLinkRow(folder: i32, link: FolderLink) -> Element {
    let row: NodeRef<ferroui_controls::StackPanel> = use_hook(NodeRef::new);
    let title = if link.title.is_empty() { link.url.trim_start_matches("https://").to_string() } else { link.title.clone() };
    let chats = match link.peers.len() {
        1 => "1 chat".to_string(),
        count => format!("{count} chats"),
    };
    let url = link.url.clone();
    let press = act(move || {
        let (copied, edited, deleted) = (url.clone(), url.clone(), url.clone());
        let entries = vec![
            entry(icons::COPY, "Copy link", move || client().copy(&copied, "The link")),
            entry(icons::EDIT, "Edit", move || ui().show(Dialog::FolderLink { folder, url: edited.clone() })),
            danger(icons::TRASH, "Delete", move || {
                let url = deleted.clone();
                ui().ask("Delete this link?", "Nobody can add the folder with it any more. Those who did keep it.", "Delete", true, move || client().delete_folder_link(folder, &url));
            }),
        ];
        if let Some(row) = row.get() {
            show_menu(&row.upcast(), true, entries);
        }
    });
    rsx! { StackPanel { node_ref(row), LinkRow { icon: icons::LINK, title, value: chats, press } } }
}

/// Makes a link to a folder, or changes one.
#[component(rerender)]
pub fn FolderLinkDialog(folder: i32, url: String) -> Element {
    let p = theme().palette();
    let (chats, others) = use_hook(|| {
        let client = client();
        let store = client.store.borrow();
        let folder = store.folders.iter().find(|known| known.id == folder).cloned().unwrap_or_default();
        let all: Vec<PeerId> = folder.pinned.iter().chain(&folder.include).copied().collect();
        all.into_iter().partition::<Vec<PeerId>, _>(|&peer| store.can_share_in_folder(peer))
    });
    let start = use_hook(|| {
        let client = client();
        let store = client.store.borrow();
        store.folder_links.get(&folder).and_then(|links| links.iter().find(|link| link.url == url)).cloned()
    });
    let title = use_signal(|| start.as_ref().map(|link| link.title.clone()).unwrap_or_default());
    let chosen = use_signal(|| start.as_ref().map_or_else(|| chats.clone(), |link| link.peers.clone()));
    let fresh = url.is_empty();
    let save = act(move || {
        client().save_folder_link(folder, &url, &title.get_untracked(), chosen.get_untracked(), move |url| {
            close();
            if fresh {
                client().copy(&url, "The link");
            }
        });
    });
    let count = chosen.with(Vec::len);
    let left_out = match others.len() {
        0 => String::new(),
        1 => "One chat of the folder cannot be shared: it is private, or you may not invite people.".to_string(),
        count => format!("{count} chats of the folder cannot be shared: they are private, or you may not invite people."),
    };
    rsx! {
        Sheet {
            title: if fresh { "Share folder" } else { "Edit link" },
            yes: Some((if fresh { "Create link".to_string() } else { "Save".to_string() }, save)),
            enabled: count > 0,
            StackPanel {
                spacing: 12.0,
                Field { value: title, label: "Name of the link", hint: "Only you can see it", most: 32 }
                if chats.is_empty() {
                    { words("The folder has no chats that can be shared. Groups and channels can, when they are public or when you may invite people.", Font::BODY, p.text_secondary) }
                } else {
                    Chooser { chats: chats.clone(), chosen }
                }
                { words(left_out.clone(), Font::CAPTION, p.text_secondary).is_visible(!left_out.is_empty()) }
            }
        }
    }
}

/// The folder behind a link, and the chats it brings.
#[component(rerender)]
pub fn FolderInviteDialog(invite: FolderInvite) -> Element {
    let p = theme().palette();
    let chosen = use_signal(|| invite.fresh.clone());
    let count = chosen.with(Vec::len);
    let (known, nothing) = (invite.known, invite.fresh.is_empty());
    let text = match (known.is_some(), nothing) {
        (true, true) => "You have this folder with all of its chats.",
        (true, false) => "There are new chats in this folder.",
        (false, true) => "You are in all of its chats already.",
        (false, false) => "Choose the chats you want to join. They come with the folder.",
    };
    let yes = match (known.is_some(), nothing, count) {
        (true, true, _) => "Open folder".to_string(),
        (true, false, 1) => "Join 1 chat".to_string(),
        (true, false, _) => format!("Join {count} chats"),
        (false, ..) => "Add folder".to_string(),
    };
    let given = invite.clone();
    let add = act(move || {
        // The choice goes with the dialog.
        let wanted = chosen.get_untracked();
        close();
        match known.filter(|_| nothing) {
            Some(id) => crate::shell::open_folder(id),
            None => {
                // The list comes back, where the folder appears beside the others.
                ui().left.set(vec![LeftPage::Chats]);
                client().join_folder(&given, wanted);
            }
        }
    });
    let there: Vec<Element> = invite.there.iter().map(|&peer| rsx! { PeerRow { key: peer.0, peer, press: PeerAction(Rc::new(|_| {})) } }).collect();
    rsx! {
        Sheet {
            title: format!("Folder \u{201c}{}\u{201d}", invite.title),
            yes: Some((yes, add)),
            enabled: nothing || count > 0 || !there.is_empty(),
            StackPanel {
                spacing: 12.0,
                { words(text, Font::BODY, p.text_secondary) }
                if !nothing {
                    Chooser { chats: invite.fresh.clone(), chosen }
                }
                if !there.is_empty() {
                    Card { title: "You are in these already", StackPanel { { in_order(there) } } }
                }
            }
        }
    }
}

/// Removes a shared folder, and asks which of its chats go with it.
#[component(rerender)]
pub fn LeaveFolderDialog(folder: i32) -> Element {
    let p = theme().palette();
    let chats = use_hook(|| {
        let client = client();
        let store = client.store.borrow();
        let known = store.folders.iter().find(|known| known.id == folder).cloned().unwrap_or_default();
        known.include.into_iter().filter(|peer| !peer.is_user()).collect::<Vec<PeerId>>()
    });
    let chosen = use_signal(Vec::<PeerId>::new);
    use_hook(|| {
        client().folder_leftovers(folder, move |list| {
            if chosen.is_alive() {
                chosen.set(list);
            }
        });
    });
    let leave = act(move || {
        let gone = chosen.get_untracked();
        close();
        client().leave_folder(folder, gone);
        if ui().folder.get_untracked() == folder {
            ui().folder.set(0);
        }
        ui().pop_left();
    });
    let yes = match chosen.with(Vec::len) {
        0 => "Delete folder".to_string(),
        1 => "Delete and leave 1 chat".to_string(),
        count => format!("Delete and leave {count} chats"),
    };
    rsx! {
        Sheet {
            title: "Delete folder",
            danger: true,
            yes: Some((yes, leave)),
            StackPanel {
                spacing: 12.0,
                { words("The folder came by a link. Mark the chats that you want to leave with it, the others stay in your list.", Font::BODY, p.text_secondary) }
                if !chats.is_empty() {
                    Chooser { chats: chats.clone(), chosen }
                }
            }
        }
    }
}

/// Above the chats of a folder: new ones that its owner put in.
#[component(rerender)]
pub fn FolderNews(folder: i32) -> Element {
    use_effect_with(folder, |folder: &i32| client().look_for_folder_news(*folder));
    let p = theme().palette();
    let count = client().read(Part::ACCOUNT, |store| store.folder_news.get(&folder).map_or(0, Vec::len));
    let last = use_hook(|| Rc::new(std::cell::Cell::new(1)));
    if count > 0 {
        last.set(count);
    }
    let text = match last.get() {
        1 => "1 new chat in this folder".to_string(),
        count => format!("{count} new chats in this folder"),
    };
    rsx! {
        Border {
            is_visible: count > 0,
            with(|bar| motion::comes_and_goes(bar, Way::Drop)),
            background: color(p.accent_subtle),
            corner_radius: Radius::SURFACE,
            margin: (12.0, 0.0, 12.0, 8.0),
            padding: (12.0, 4.0, 4.0, 4.0),
            Grid {
                column_definitions: "*,Auto,Auto",
                { line(text, Font::CAPTION + 0.5, p.text_primary).horizontal_alignment(HorizontalAlignment::Left) }
                Decorator { Grid.column: 1, WordButton { text: "Join", look: "link", press: act(move || client().take_folder_news(folder, true)) } }
                Decorator { Grid.column: 2, IconButton { icon: icons::CLOSE, tip: "Leave them out", size: 32.0, glyph_size: 14.0, press: act(move || client().take_folder_news(folder, false)) } }
            }
        }
    }
}
