//! Rows of people and chats, the contacts, and the pages that make groups and channels.

use crate::chat_list::seen_rank;
use crate::common::*;
use ferrogram_client::host::{host, PickKind, PickedFile};
use ferrogram_controls::reading::room;

/// What a press on the row of a peer does.
#[derive(Clone)]
pub struct PeerAction(pub Rc<dyn Fn(PeerId)>);

impl PartialEq for PeerAction {
    /// The actions of a list do the same for every row, so a row is not drawn again for them.
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

/// A person or a chat in a list.
#[component(rerender)]
pub fn PeerRow(
    peer: PeerId,
    press: PeerAction,
    #[prop(default = None)] below: Option<String>,
    #[prop(default = String::new())] end: String,
    #[prop(default = None)] chosen: Option<bool>,
    #[prop(default = None)] menu: Option<PeerMenu>,
    #[prop(default = false)] own: bool,
) -> Element {
    let shown = use_memo(move || {
        let now = client().minute.get();
        client().read(Part::CHATS, |store| {
            let name = if own { store.peer_name(peer) } else { store.title(peer) };
            let (status, lively) = match (store.chats.get(&peer), store.users.get(&peer.bare())) {
                _ if !own && peer == store.self_peer() => ("your cloud storage".to_string(), false),
                (_, Some(user)) if peer.is_user() => (ferrogram_core::presence_text(user, now), user.is_online(now)),
                (Some(chat), _) => store.status_line(chat, now),
                _ => (String::new(), false),
            };
            (name, status, lively)
        })
    });
    let (name, status, lively) = shown.get();
    let (status, lively) = match below {
        Some(below) => (below, false),
        None => (status, lively),
    };
    let p = theme().palette();
    let row: NodeRef<ferroui_controls::Button> = use_hook(NodeRef::new);
    rsx! {
        Button {
            node_ref(row),
            class: "row",
            height: room(54.0, &[Font::BODY, Font::CAPTION]),
            corner_radius: Radius::SURFACE,
            on_click: move |_| (press.0)(peer),
            on_context_requested: move |e| {
                if let (Some(menu), Some(row)) = (&menu, row.get()) {
                    e.set_handled(true);
                    let entries = (menu.0)(peer);
                    if !entries.is_empty() {
                        show_menu(&row.upcast(), true, entries);
                    }
                }
            },
            Grid {
                column_definitions: "Auto,Auto,*,Auto",
                margin: (10.0, 0.0),
                if let Some(chosen) = chosen {
                    Decorator { margin: (2.0, 0.0, 12.0, 0.0), CheckMark { on: chosen } }
                }
                Decorator { Grid.column: 1, PeerFace { peer, size: 40.0, marks: true, own: own && peer == client().store.borrow().self_peer() } }
                StackPanel {
                    Grid.column: 2,
                    margin: (12.0, 0.0, 8.0, 0.0),
                    spacing: 2.0,
                    vertical_alignment: VerticalAlignment::Center,
                    { strong(name, Font::BODY, p.text_primary) }
                    if !status.is_empty() {
                        { line(status, Font::CAPTION, if lively { p.accent_light } else { p.text_secondary }) }
                    }
                }
                { line(end, Font::CAPTION, p.text_secondary).grid_column(3) }
            }
        }
    }
}

/// Makes the menu of a row.
#[derive(Clone)]
pub struct PeerMenu(pub Rc<dyn Fn(PeerId) -> Vec<Entry>>);

impl PartialEq for PeerMenu {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

/// The contacts whose name matches, those who were here last first.
pub fn contacts(query: &str) -> Vec<PeerId> {
    let now = client().minute.get();
    let words = query.trim().to_lowercase();
    client().read(Part::CHATS.and(Part::ACCOUNT), |store| {
        let mut list: Vec<(i64, String, PeerId)> = store
            .contact_list()
            .into_iter()
            .filter_map(|id| {
                let user = store.users.get(&id)?;
                let name = user.name();
                let matches = words.is_empty()
                    || name.to_lowercase().split_whitespace().any(|part| part.starts_with(&words))
                    || name.to_lowercase().starts_with(&words)
                    || user.username.to_lowercase().starts_with(words.trim_start_matches('@'));
                (matches && !user.is_self).then(|| (-seen_rank(user, now), name.to_lowercase(), PeerId::user(id)))
            })
            .collect();
        list.sort();
        list.into_iter().map(|(_, _, peer)| peer).collect()
    })
}

fn contact_menu(peer: PeerId) -> Vec<Entry> {
    let name = client().chat_title(peer);
    vec![
        entry(icons::CHAT, "Send message", move || ui().open_peer(peer)),
        entry(icons::INFO, "View profile", move || {
            ui().open_peer(peer);
            ui().show_right(vec![RightPage::Info(peer)]);
        }),
        entry(icons::EDIT, "Edit contact", move || ui().show(Dialog::EditContact(peer.bare()))),
        Entry::Line,
        danger(icons::TRASH, "Delete contact", move || {
            let text = format!("{name} will be removed from your contacts. Your chat will be kept.");
            ui().ask("Delete contact", &text, "Delete", true, move || client().delete_contact(peer.bare()));
        }),
    ]
}

#[component(rerender)]
pub fn ContactsPage() -> Element {
    let query = use_signal(String::new);
    let list = use_memo(move || contacts(&query.get()));
    let list = list.get();
    let count = list.len();
    let empty = list.is_empty();
    let row = RowMaker(Rc::new(move |index| {
        let peer = list[index];
        let press = PeerAction(Rc::new(|peer| ui().open_peer(peer)));
        let menu = Some(PeerMenu(Rc::new(contact_menu)));
        (Key::from(peer.0), rsx! { Border { padding: (6.0, 1.0), PeerRow { peer, press, menu } } })
    }));
    rsx! {
        Grid {
            row_definitions: "Auto,Auto,*",
            PageHead {
                title: "Contacts",
                back: Some(act(|| ui().pop_left())),
                end: Some(rsx! {
                    IconButton { icon: icons::PERSON_ADD, tip: "New contact", press: act(|| ui().show(Dialog::NewContact)) }
                }),
            }
            Decorator { Grid.row: 1, margin: (12.0, 0.0, 12.0, 8.0), SearchField { value: query, hint: "Search contacts" } }
            Decorator {
                Grid.row: 2,
                if empty {
                    Empty { icon: icons::PEOPLE, title: "No contacts", text: "Add people by phone number or from their profile." }
                } else {
                    Rows { count, row_height: room(56.0, &[Font::BODY, Font::CAPTION]), row, end_space: 8.0 }
                }
            }
        }
    }
}

/// A search over contacts in which several can be chosen.
#[component(rerender)]
pub fn PeoplePicker(
    chosen: Signal<Vec<PeerId>>,
    #[prop(default = Vec::new())] without: Vec<PeerId>,
) -> Element {
    let p = theme().palette();
    let query = use_signal(String::new);
    let found = use_memo(move || contacts(&query.get()));
    let list: Vec<PeerId> = found.get().into_iter().filter(|peer| !without.contains(peer)).collect();
    let marked = chosen.get();
    let names: Vec<(PeerId, String)> = marked.iter().map(|peer| (*peer, client().chat_title(*peer))).collect();
    let (count, empty) = (list.len(), list.is_empty());
    let row = RowMaker(Rc::new(move |index| {
        let peer = list[index];
        let press = PeerAction(Rc::new(move |peer| {
            chosen.update(|chosen| match chosen.iter().position(|known| *known == peer) {
                Some(at) => {
                    chosen.remove(at);
                }
                None => chosen.push(peer),
            })
        }));
        let on = marked.contains(&peer);
        (Key::from(peer.0), rsx! { Border { padding: (6.0, 1.0), PeerRow { peer, press, chosen: Some(on) } } })
    }));
    rsx! {
        Grid {
            row_definitions: "Auto,Auto,*",
            Decorator { margin: (12.0, 0.0, 12.0, 8.0), SearchField { value: query, hint: "Search contacts" } }
            if !names.is_empty() {
                WrapPanel {
                    Grid.row: 1,
                    margin: (12.0, 0.0, 12.0, 8.0),
                    item_spacing: 6.0,
                    line_spacing: 6.0,
                    for person in names {
                        Button {
                            key: person.0.0,
                            class: "chip",
                            corner_radius: 14.0,
                            padding: (10.0, 4.0),
                            on_click: {
                                let peer = person.0;
                                move |_| chosen.update(|chosen| chosen.retain(|known| *known != peer))
                            },
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 6.0,
                                { line(person.1.clone(), Font::CAPTION, p.text_primary) }
                                Icon { path: icons::CLOSE, size: 12.0, color: p.text_secondary }
                            }
                        }
                    }
                }
            }
            Decorator {
                Grid.row: 2,
                if empty {
                    Empty { icon: icons::PEOPLE, title: "No results" }
                } else {
                    Rows { count, row_height: room(56.0, &[Font::BODY, Font::CAPTION]), row, end_space: 72.0 }
                }
            }
        }
    }
}

/// The picture of a new chat: a press chooses a file.
#[component(rerender)]
pub fn PhotoButton(
    file: Signal<Option<PickedFile>>,
    #[prop(default = 84.0)] size: f64,
    #[prop(default = None)] face: Option<Face>,
) -> Element {
    let p = theme().palette();
    let chosen = file.get().map(|file| PictureKey::new(&Blob(file.bytes), (size * 2.0) as u32));
    rsx! {
        Button {
            class: "veil",
            width: size,
            height: size,
            corner_radius: size / 2.0,
            horizontal_alignment: HorizontalAlignment::Center,
            ToolTip.tip: "Choose a photo",
            AutomationProperties.name: "Choose a photo",
            on_click: move |_| {
                host().pick_files(PickKind::Image, false, Box::new(move |files| {
                    if let Some(picked) = files.into_iter().next() {
                        crate::photo_editor::edit_face(picked, move |made| {
                            if file.is_alive() {
                                file.set(Some(made));
                            }
                        });
                    }
                }));
            },
            Grid {
                if let Some(chosen) = chosen {
                    Decorator {
                        width: size,
                        height: size,
                        Picture { source: Some(chosen), radius: CornerRadius::uniform(size / 2.0) }
                    }
                } else if let Some(face) = face {
                    Avatar { face, size, theme: theme() }
                } else {
                    Border {
                        width: size,
                        height: size,
                        corner_radius: size / 2.0,
                        background: color(p.accent_subtle),
                    }
                }
                Border {
                    width: 30.0,
                    height: room(30.0, &[Font::CAPTION]),
                    corner_radius: 15.0,
                    background: color(p.accent_fill),
                    border_brush: color(p.sidebar_bg),
                    border_thickness: 2.0,
                    horizontal_alignment: HorizontalAlignment::Right,
                    vertical_alignment: VerticalAlignment::Bottom,
                    Icon { path: icons::CAMERA, size: 15.0, color: 0xFFFFFFFF }
                }
            }
        }
    }
}

/// A new group: first the members, then the name.
#[component(rerender)]
pub fn NewGroupPage() -> Element {
    let chosen = use_signal(Vec::<PeerId>::new);
    let naming = use_signal(|| false);
    let title = use_signal(String::new);
    let photo = use_signal(|| None::<PickedFile>);
    let p = theme().palette();
    let count = chosen.with(Vec::len);
    if !naming.get() {
        return rsx! {
            Grid {
                row_definitions: "Auto,*",
                PageHead {
                    title: "New group",
                    back: Some(act(|| ui().pop_left())),
                    end: Some(line(format!("{count} chosen"), Font::CAPTION, p.text_secondary).margin((0.0, 0.0, 10.0, 0.0)).into_element()),
                }
                Decorator { Grid.row: 1, PeoplePicker { chosen } }
                Decorator {
                    Grid.row: 1,
                    vertical_alignment: VerticalAlignment::Bottom,
                    horizontal_alignment: HorizontalAlignment::Right,
                    margin: 16.0,
                    WordButton { text: "Next", enabled: count > 0, press: act(move || naming.set(true)) }
                }
            }
        };
    }
    let create = move || {
        let name = title.get_untracked().trim().to_string();
        if name.is_empty() {
            return;
        }
        let users: Vec<i64> = chosen.with_untracked(|chosen| chosen.iter().map(|peer| peer.bare()).collect());
        let photo = photo.get_untracked();
        client().create_group(&name, &users, move |peer| {
            if photo.is_some() {
                client().set_chat_photo(peer, photo);
            }
            ui().pop_left();
            ui().open_peer(peer);
        });
    };
    let members = chosen.get();
    rsx! {
        Page {
            title: "New group",
            back: Some(act(move || naming.set(false))),
            StackPanel {
                spacing: 16.0,
                PhotoButton { file: photo }
                Field { value: title, label: "Group name", focus: true, most: 128, enter: Some(act(create)) }
                WordButton { text: "Create group", wide: true, enabled: title.with(|title| !title.trim().is_empty()), press: act(create) }
                { strong(format!("{} {}", members.len(), if members.len() == 1 { "member" } else { "members" }), Font::CAPTION, p.accent_light) }
                StackPanel {
                    for peer in members {
                        PeerRow { key: peer.0, peer, press: PeerAction(Rc::new(|_| {})) }
                    }
                }
            }
        }
    }
}

#[component(rerender)]
pub fn NewChannelPage(broadcast: bool) -> Element {
    let title = use_signal(String::new);
    let about = use_signal(String::new);
    let photo = use_signal(|| None::<PickedFile>);
    let create = move || {
        let name = title.get_untracked().trim().to_string();
        if name.is_empty() {
            return;
        }
        let photo = photo.get_untracked();
        client().create_channel(&name, about.get_untracked().trim(), broadcast, move |peer| {
            if photo.is_some() {
                client().set_chat_photo(peer, photo);
            }
            ui().pop_left();
            ui().open_peer(peer);
        });
    };
    let p = theme().palette();
    rsx! {
        Page {
            title: "New channel",
            back: Some(act(|| ui().pop_left())),
            StackPanel {
                spacing: 16.0,
                PhotoButton { file: photo }
                Field { value: title, label: "Channel name", focus: true, most: 128 }
                Field { value: about, label: "Description", tall: true, most: 255 }
                WordButton { text: "Create channel", wide: true, enabled: title.with(|title| !title.trim().is_empty()), press: act(create) }
                {
                    words(
                        "Channels broadcast messages to an unlimited number of subscribers. Your channel stays private until you give it a public link.",
                        Font::CAPTION,
                        p.text_secondary,
                    )
                }
            }
        }
    }
}
