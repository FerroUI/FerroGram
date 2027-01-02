//! Stories that stay: those of a profile, and the archive of the user.

use crate::common::*;
use ferrogram_core::{Shelf, Story};

/// The stories somebody keeps on the profile.
#[component(rerender)]
pub fn StoriesPage(peer: PeerId) -> Element {
    let p = theme().palette();
    let count = client().read(Part::ACCOUNT, |store| store.shelves.get(&(peer, Shelf::Profile)).map_or(0, |shelf| shelf.count));
    let total = if count > 0 { time::grouped(count) } else { String::new() };
    rsx! {
        Grid {
            row_definitions: "Auto,*",
            PageHead { title: "Stories", back: crate::info::back(), end: Some(line(total, Font::CAPTION, p.text_secondary).margin((0.0, 0.0, 10.0, 0.0)).into_element()) }
            Decorator { Grid.row: 1, StoryWall { peer, shelf: Shelf::Profile } }
        }
    }
}

/// Those of the user, on the profile and in the archive.
#[component(rerender)]
pub fn OwnStoriesPage() -> Element {
    let shelf = use_signal(|| Shelf::Profile);
    let now = shelf.get();
    let peer = PeerId::user(client().me());
    let choices: Vec<Element> = [(Shelf::Profile, "On my profile"), (Shelf::Archive, "Archive")]
        .into_iter()
        .map(|(known, text)| {
            rsx! { WordButton { key: text, text, look: if known == now { "main" } else { "soft" }, press: act(move || shelf.set(known)) } }
        })
        .collect();
    rsx! {
        Grid {
            row_definitions: "Auto,Auto,*",
            PageHead {
                title: "My stories",
                back: Some(act(|| ui().pop_left())),
                end: Some(rsx! { IconButton { icon: icons::PLUS, tip: "New story", size: 40.0, press: act(crate::activity::new_story) } }),
            }
            StackPanel { Grid.row: 1, orientation: Orientation::Horizontal, spacing: 8.0, margin: (14.0, 2.0, 14.0, 12.0), { in_order(choices) } }
            Decorator { Grid.row: 2, StoryWall { key: format!("{now:?}"), peer, shelf: now } }
        }
    }
}

#[component(rerender)]
fn StoryWall(peer: PeerId, shelf: Shelf) -> Element {
    use_hook(move || client().load_shelf(peer, shelf, false));
    let width = use_signal(|| 300.0_f64);
    let found = client().read(Part::ACCOUNT, |store| store.shelves.get(&(peer, shelf)).cloned());
    let content = match found {
        None => rsx! { Spinner {} },
        Some(found) if found.stories.is_empty() && !found.complete => rsx! { Spinner {} },
        Some(found) if found.stories.is_empty() => match shelf {
            Shelf::Archive => rsx! { Empty { icon: icons::ARCHIVE, title: "No stories yet", text: "What you post is kept here after its time, and only you can see it." } },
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
    let marked = mine && kept && shelf == Shelf::Archive;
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
                if let (true, Some(cell)) = (mine, cell.get()) {
                    show_menu(&cell.upcast(), true, own_story_menu(id, kept));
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
                        ToolTip.tip: "On your profile",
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

fn own_story_menu(id: i32, kept: bool) -> Vec<Entry> {
    vec![
        entry(icons::PIN, if kept { "Take off my profile" } else { "Keep on my profile" }, move || client().keep_story(id, !kept)),
        entry(icons::EYE, "Who has seen it", move || ui().show(Dialog::StoryViewers(id))),
        Entry::Line,
        danger(icons::TRASH, "Delete", move || ask_delete(id)),
    ]
}

pub fn ask_delete(id: i32) {
    ui().ask("Delete this story?", "It will disappear for everyone, and from your archive.", "Delete", true, move || client().delete_story(id));
}
