//! Stories that stay: those of a profile, and the archive of the user.

use crate::common::*;
use crate::dialogs::{close, Sheet};
use ferrogram_controls::reading::room;
use ferrogram_core::{Shelf, Story};

/// The stories somebody keeps on the profile.
#[component(rerender)]
pub fn StoriesPage(peer: PeerId, #[prop(default = None)] album: Option<i32>) -> Element {
    let p = theme().palette();
    let chosen = use_signal(move || album);
    let shelf = chosen.get().map_or(Shelf::Profile, Shelf::Album);
    let count = client().read(Part::ACCOUNT, |store| store.shelves.get(&(peer, shelf)).map_or(0, |shelf| shelf.count));
    let total = if count > 0 { time::grouped(count) } else { String::new() };
    rsx! {
        Grid {
            row_definitions: "Auto,Auto,*",
            PageHead { title: "Stories", back: crate::info::back(), end: Some(line(total, Font::CAPTION, p.text_secondary).margin((0.0, 0.0, 10.0, 0.0)).into_element()) }
            Decorator { Grid.row: 1, AlbumRow { peer, chosen } }
            Decorator { Grid.row: 2, StoryWall { key: format!("{shelf:?}"), peer, shelf } }
        }
    }
}

/// Those of the user, on the profile and in the archive.
#[component(rerender)]
pub fn OwnStoriesPage() -> Element {
    let archive = use_signal(|| false);
    let chosen = use_signal(|| None::<i32>);
    let old = archive.get();
    let shelf = match chosen.get() {
        _ if old => Shelf::Archive,
        Some(album) => Shelf::Album(album),
        None => Shelf::Profile,
    };
    let peer = PeerId::user(client().me());
    let choices: Vec<Element> = [(false, "On my profile"), (true, "Archive")]
        .into_iter()
        .map(|(known, text)| {
            rsx! { WordButton { key: text, text, look: if known == old { "main" } else { "soft" }, press: act(move || archive.set(known)) } }
        })
        .collect();
    rsx! {
        Grid {
            row_definitions: "Auto,Auto,Auto,*",
            PageHead {
                title: "My stories",
                back: Some(act(|| ui().pop_left())),
                end: Some(rsx! { IconButton { icon: icons::PLUS, tip: "New story", size: 40.0, press: act(crate::activity::new_story) } }),
            }
            StackPanel { Grid.row: 1, orientation: Orientation::Horizontal, spacing: 8.0, margin: (14.0, 2.0, 14.0, 10.0), { in_order(choices) } }
            Decorator { Grid.row: 2, is_visible: !old, AlbumRow { peer, chosen } }
            Decorator { Grid.row: 3, StoryWall { key: format!("{shelf:?}"), peer, shelf } }
        }
    }
}

// ---- Albums ---------------------------------------------------------------------------------

/// The albums of a profile. One of them can be chosen, and the user can make more of their own.
#[component(rerender)]
fn AlbumRow(peer: PeerId, chosen: Signal<Option<i32>>) -> Element {
    use_hook(move || client().load_albums(peer));
    let albums = client().read(Part::ACCOUNT, |store| store.albums_of(peer).to_vec());
    let mine = peer == PeerId::user(client().me());
    let now = chosen.get().filter(|id| albums.iter().any(|album| album.id == *id));
    // One that is gone shows all stories again.
    use_effect_with((chosen.get(), now), move |(wanted, now)| {
        if wanted.is_some() && now.is_none() && client().read(Part::ACCOUNT, |store| store.story_albums.contains_key(&peer)) {
            chosen.set(None);
        }
    });
    let shown = mine || !albums.is_empty();
    let mut chips: Vec<Element> = std::iter::once((None, "All".to_string()))
        .chain(albums.into_iter().map(|album| (Some(album.id), album.title)))
        .map(|(id, title)| rsx! { AlbumChip { key: format!("{id:?}"), peer, id, title, on: id == now, mine, chosen } })
        .collect();
    if mine {
        chips.push(rsx! {
            IconButton { key: "new", icon: icons::PLUS, tip: "New album", size: 32.0, glyph_size: 16.0, press: act(|| ui().show(Dialog::Album { album: None, story: None })) }
        });
    }
    rsx! {
        ScrollViewer {
            is_visible: shown,
            horizontal_scroll_bar_visibility: ScrollBarVisibility::Hidden,
            vertical_scroll_bar_visibility: ScrollBarVisibility::Disabled,
            StackPanel { orientation: Orientation::Horizontal, spacing: 6.0, margin: (14.0, 0.0, 14.0, 10.0), { in_order(chips) } }
        }
    }
}

#[component(rerender)]
fn AlbumChip(peer: PeerId, id: Option<i32>, title: String, on: bool, mine: bool, chosen: Signal<Option<i32>>) -> Element {
    let p = theme().palette();
    let chip: NodeRef<ferroui_controls::Button> = use_hook(NodeRef::new);
    let (surface, ink) = if on { (p.accent_fill, p.text_on_accent) } else { (p.input_bg, p.text_primary) };
    let height = room(32.0, &[Font::CAPTION]);
    let menu = {
        let title = title.clone();
        move || {
            if let (Some(chip), Some(id)) = (chip.get(), id) {
                show_menu(&chip.upcast(), false, album_menu(peer, id, &title, mine));
            }
        }
    };
    let asked = menu.clone();
    rsx! {
        Button {
            node_ref(chip),
            class: "veil",
            corner_radius: height / 2.0,
            AutomationProperties.name: if id.is_some() { format!("Album {title}") } else { "All stories".to_string() },
            // A press on the chosen one shows what can be done with it.
            on_click: move |_| if on { menu() } else { chosen.set(id) },
            on_context_requested: move |e| {
                e.set_handled(true);
                asked();
            },
            Border {
                background: color(surface),
                corner_radius: height / 2.0,
                height,
                padding: (13.0, 0.0),
                StackPanel {
                    orientation: Orientation::Horizontal,
                    spacing: 5.0,
                    { strong(title, Font::CAPTION, ink) }
                    if on && id.is_some() {
                        Icon { path: icons::DOWN, size: 12.0, color: ink }
                    }
                }
            }
        }
    }
}

/// The address of something on the profile of somebody with a public name.
fn address_on(peer: PeerId, what: &str) -> Option<String> {
    let client = client();
    let store = client.store.borrow();
    let name = match peer.is_user() {
        true => store.users.get(&peer.bare()).map(|user| user.username.clone()),
        false => store.chats.get(&peer).map(|chat| chat.username.clone()),
    };
    name.filter(|name| !name.is_empty()).map(|name| format!("https://t.me/{name}/{what}"))
}

/// The address of a story.
pub fn story_link(peer: PeerId, id: i32) -> Option<String> {
    address_on(peer, &format!("s/{id}"))
}

fn link_entries(link: Option<String>) -> Vec<Entry> {
    let Some(link) = link else { return Vec::new() };
    let shared = link.clone();
    vec![
        entry(icons::LINK, "Copy link", move || client().copy(&link, "The link")),
        entry(icons::FORWARD, "Share link", move || ui().show(Dialog::Share(shared.clone()))),
    ]
}

fn album_menu(peer: PeerId, id: i32, title: &str, mine: bool) -> Vec<Entry> {
    let mut entries = link_entries(address_on(peer, &format!("a/{id}")));
    if mine {
        let name = title.to_string();
        entries.push(entry(icons::EDIT, "Rename", move || ui().show(Dialog::Album { album: Some(id), story: None })));
        entries.push(entry(icons::LEFT, "Show before the others", move || client().move_album_first(id)));
        entries.push(Entry::Line);
        entries.push(danger(icons::TRASH, "Delete album", move || {
            let text = format!("\u{201c}{name}\u{201d} is removed. Its stories stay on your profile.");
            ui().ask("Delete this album?", &text, "Delete", true, move || client().delete_album(id));
        }));
    }
    entries
}

/// The name of an album.
#[component(rerender)]
pub fn AlbumDialog(album: Option<i32>, story: Option<i32>) -> Element {
    let name = use_signal(move || {
        let client = client();
        let store = client.store.borrow();
        store.albums_of(store.self_peer()).iter().find(|known| Some(known.id) == album).map(|known| known.title.clone()).unwrap_or_default()
    });
    let save = act(move || {
        let title = name.get_untracked();
        if title.trim().is_empty() {
            return;
        }
        match album {
            Some(album) => client().rename_album(album, &title),
            None => client().create_album(&title, story.into_iter().collect(), |_| {}),
        }
        close();
    });
    rsx! {
        Sheet {
            title: if album.is_some() { "Rename the album" } else { "New album" },
            yes: Some((if album.is_some() { "Save" } else { "Create" }.to_string(), save.clone())),
            enabled: !name.get().trim().is_empty(),
            Field { value: name, label: "Name", hint: "Holidays", focus: true, most: 12, enter: Some(save) }
        }
    }
}

// ---- The stories ----------------------------------------------------------------------------

#[component(rerender)]
fn StoryWall(peer: PeerId, shelf: Shelf) -> Element {
    use_hook(move || client().load_shelf(peer, shelf, false));
    let mine = peer == PeerId::user(client().me());
    let width = use_signal(|| 300.0_f64);
    let found = client().read(Part::ACCOUNT, |store| store.shelves.get(&(peer, shelf)).cloned());
    let content = match found {
        None => rsx! { Spinner {} },
        Some(found) if found.stories.is_empty() && !found.complete => rsx! { Spinner {} },
        Some(found) if found.stories.is_empty() => match shelf {
            Shelf::Archive => rsx! { Empty { icon: icons::ARCHIVE, title: "No stories yet", text: "What you post is kept here after its time, and only you can see it." } },
            Shelf::Album(_) => rsx! { Empty { icon: icons::FOLDER, title: "Nothing in this album", text: if mine { "Your stories are put in from their menu." } else { "" } } },
            _ => rsx! { Empty { icon: icons::CAMERA, title: "Nothing on the profile", text: "Stories that stay on a profile are shown here." } },
        },
        Some(found) => {
            let columns = ((width.get() - 16.0) / 118.0).floor().clamp(3.0, 6.0) as usize;
            let side = ((width.get() - 16.0) / columns as f64).floor() - 3.0;
            let height = (side * 1.5).round();
            let stories = Rc::new(found.stories);
            let count = stories.len().div_ceil(columns);
            let row = RowMaker(Rc::new(move |index| {
                let cells: Vec<Element> = stories
                    .iter()
                    .enumerate()
                    .skip(index * columns)
                    .take(columns)
                    .map(|(at, story)| rsx! { StoryCell { key: story.id as i64, peer, shelf, at, story: story.clone(), width: side, height } })
                    .collect();
                let row = stack_panel().orientation(Orientation::Horizontal).spacing(3.0).margin((8.0, 0.0, 8.0, 3.0)).children(in_order(cells));
                (Key::from(format!("{columns}:{index}")), row.into_element())
            }));
            let more = Rc::new(move || client().load_shelf(peer, shelf, true)) as Rc<dyn Fn()>;
            rsx! { Rows { count, row_height: height + 3.0, row, near_end: Some(more), end_space: 8.0 } }
        }
    };
    rsx! { Decorator { on_size_changed: move |e| width.set_if_changed(e.new_size().width), { content } } }
}

#[component(rerender)]
fn StoryCell(peer: PeerId, shelf: Shelf, at: usize, story: Story, width: f64, height: f64) -> Element {
    let (picture, length) = match &story.media {
        Some(Media::Photo(photo)) => (Some(photo.preview.clone()), None),
        Some(Media::Document(document)) => (document.thumb.clone(), Some(time::duration(document.duration))),
        _ => (None, None),
    };
    let source = picture.as_ref().and_then(|picture| ready(&picture.file, (height * 2.0) as u32));
    let tiny = picture.as_ref().and_then(|picture| picture.tiny.as_ref()).map(|tiny| PictureKey::new(tiny, 0));
    let cell: NodeRef<ferroui_controls::Button> = use_hook(NodeRef::new);
    let (id, kept) = (story.id, story.kept);
    let home = format!("kept:{}:{id}", peer.0);
    let lives = home.clone();
    let mine = peer == PeerId::user(client().me());
    let first = shelf == Shelf::Profile && client().read(Part::ACCOUNT, |store| store.shelves.get(&(peer, shelf)).is_some_and(|shelf| shelf.pins.contains(&id)));
    let marked = first || mine && kept && shelf == Shelf::Archive;
    let views = Some(story.views).filter(|&views| views > 0).map(time::compact_count);
    let date = time::list_time(story.date, client().minute.get());
    let name = match story.caption.text.is_empty() {
        true => format!("Story, {date}"),
        false => format!("{}, {date}", story.caption.text),
    };
    rsx! {
        Button {
            node_ref(cell),
            class: "veil",
            width,
            height,
            corner_radius: Radius::MICRO,
            AutomationProperties.name: name,
            with(move |cell| motion::lives(cell, lives.clone())),
            on_click: move |_| ui().open_story_at(crate::ui::StoryAt { peer, shelf, at }, &home),
            on_context_requested: move |e| {
                e.set_handled(true);
                let entries = if mine { own_story_menu(id, kept) } else { link_entries(story_link(peer, id)) };
                if let Some(cell) = cell.get().filter(|_| !entries.is_empty()) {
                    show_menu(&cell.upcast(), true, entries);
                }
            },
            Grid {
                Picture { source, small: tiny, radius: CornerRadius::uniform(Radius::MICRO) }
                if let Some(views) = views {
                    CellMark { icon: icons::EYE, text: views }
                }
                if let Some(length) = length {
                    Decorator { horizontal_alignment: HorizontalAlignment::Right, CellMark { icon: "", text: length } }
                }
                if marked {
                    Decorator {
                        horizontal_alignment: HorizontalAlignment::Right,
                        vertical_alignment: VerticalAlignment::Top,
                        ToolTip.tip: if first { "Stands first" } else { "On your profile" },
                        CellMark { icon: icons::PIN, text: "" }
                    }
                }
            }
        }
    }
}

/// A word over the corner of a picture.
#[component(rerender)]
fn CellMark(icon: &'static str, text: String) -> Element {
    let (has_icon, has_text) = (!icon.is_empty(), !text.is_empty());
    rsx! {
        Border {
            horizontal_alignment: HorizontalAlignment::Left,
            vertical_alignment: VerticalAlignment::Bottom,
            margin: 5.0,
            padding: (5.0, 1.0),
            min_height: 18.0,
            corner_radius: 9.0,
            background: color(0x99000000),
            StackPanel {
                orientation: Orientation::Horizontal,
                spacing: 4.0,
                if has_icon {
                    Icon { path: icon, size: 12.0, color: 0xFFFFFFFF }
                }
                if has_text {
                    { strong(text, Font::SMALL, 0xFFFFFFFF) }
                }
            }
        }
    }
}

/// What the user can do with a story of their own.
pub fn own_story_menu(id: i32, kept: bool) -> Vec<Entry> {
    let me = PeerId::user(client().me());
    let mut entries = vec![entry(icons::PIN, if kept { "Take off my profile" } else { "Keep on my profile" }, move || client().keep_story(id, !kept))];
    if kept {
        let (first, albums, inside) = {
            let client = client();
            let store = client.store.borrow();
            let first = store.shelves.get(&(me, Shelf::Profile)).is_some_and(|shelf| shelf.pins.contains(&id));
            (first, store.albums_of(me).to_vec(), store.story(me, id).map(|story| story.albums.clone()).unwrap_or_default())
        };
        entries.push(entry(icons::UP, if first { "No longer first" } else { "Show first on my profile" }, move || client().pin_story(id, !first)));
        let mut choices: Vec<Entry> = albums
            .into_iter()
            .map(|album| {
                let into = !inside.contains(&album.id);
                check(album.title, !into, move || client().put_in_album(album.id, id, into))
            })
            .collect();
        if !choices.is_empty() {
            choices.push(Entry::Line);
        }
        choices.push(entry(icons::PLUS, "New album", move || ui().show(Dialog::Album { album: None, story: Some(id) })));
        entries.push(Entry::More { icon: icons::FOLDER, text: "Albums".into(), entries: choices });
    }
    entries.push(entry(icons::EYE, "Who has seen it", move || ui().show(Dialog::StoryViewers(id))));
    entries.extend(link_entries(story_link(me, id)));
    entries.push(Entry::Line);
    entries.push(danger(icons::TRASH, "Delete", move || ask_delete(id)));
    entries
}

pub fn ask_delete(id: i32) {
    ui().ask("Delete this story?", "It will disappear for everyone, and from your archive.", "Delete", true, move || client().delete_story(id));
}
