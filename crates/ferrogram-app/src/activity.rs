//! Who did what: the readers of a message, the viewers of a story, the recent actions of
//! administrators, and the dialog that posts a story.

use crate::bubble::{ChatLook, MessageRow};
use crate::media::ReactionFace;
use crate::common::*;
use crate::dialogs::{close, Sheet};
use crate::people::{PeerAction, PeerRow};
use ferrogram_client::host::PickedFile;
use ferrogram_client::StoryViewer;
use ferrogram_controls::reading::room;
use ferrogram_core::{Audience, Blob, LogEntry};

fn to_person() -> PeerAction {
    PeerAction(Rc::new(|who| {
        close();
        ui().story.set(None);
        ui().show_person(who);
    }))
}

/// Who has read a message.
#[component(rerender)]
pub fn ReadersDialog(peer: PeerId, id: MessageId) -> Element {
    let p = theme().palette();
    let list = use_signal(|| None::<Vec<(PeerId, i64)>>);
    use_hook(move || {
        client().readers(peer, id, move |found| {
            if list.is_alive() {
                list.set(Some(found));
            }
        });
    });
    let Some(found) = list.get() else {
        return rsx! { Sheet { title: "Seen by", no: "Close", Decorator { height: 160.0, Spinner {} } } };
    };
    let empty = found.is_empty();
    let title = match found.len() {
        0 | 1 => "Seen by".to_string(),
        count => format!("Seen by {count}"),
    };
    let rows: Vec<Element> = found
        .into_iter()
        .map(|(who, date)| {
            let below = if date == 0 { "The time is hidden".to_string() } else { time::full(date) };
            rsx! { PeerRow { key: who.0, peer: who, own: true, below: Some(below), press: to_person() } }
        })
        .collect();
    rsx! {
        Sheet {
            title,
            no: "Close",
            if empty {
                { words("Nobody has read this message yet.", Font::BODY, p.text_secondary) }
            } else {
                StackPanel { margin: (-10.0, 0.0), { in_order(rows) } }
            }
        }
    }
}

/// Who has seen a story of the user.
#[component(rerender)]
pub fn StoryViewersDialog(id: i32) -> Element {
    let p = theme().palette();
    let list = use_signal(|| None::<Vec<StoryViewer>>);
    use_hook(move || {
        client().story_viewers(id, move |found| {
            if list.is_alive() {
                list.set(Some(found));
            }
        });
    });
    let Some(found) = list.get() else {
        return rsx! { Sheet { title: "Views", no: "Close", Decorator { height: 160.0, Spinner {} } } };
    };
    let empty = found.is_empty();
    let rows: Vec<Element> = found
        .into_iter()
        .map(|viewer| {
            rsx! {
                Grid {
                    key: viewer.user,
                    PeerRow { peer: PeerId::user(viewer.user), own: true, below: Some(time::full(viewer.date)), press: to_person() }
                    if let Some(kind) = viewer.reaction {
                        Decorator {
                            horizontal_alignment: HorizontalAlignment::Right,
                            margin: (0.0, 0.0, 14.0, 0.0),
                            is_hit_test_visible: false,
                            ReactionFace { kind, size: 20.0, ink: p.text_primary }
                        }
                    }
                }
            }
        })
        .collect();
    rsx! {
        Sheet {
            title: "Views",
            no: "Close",
            if empty {
                { words("Nobody has seen this story yet, or the list is no longer available.", Font::BODY, p.text_secondary) }
            } else {
                StackPanel { margin: (-10.0, 0.0), { in_order(rows) } }
            }
        }
    }
}

// ---- Recent actions -------------------------------------------------------------------------

/// What the administrators of a group or a channel did lately.
#[component(rerender)]
pub fn ActionsDialog(peer: PeerId) -> Element {
    let p = theme().palette();
    let list = use_signal(|| None::<Vec<LogEntry>>);
    let more = use_signal(|| false);
    let load = move || {
        let before = list.with_untracked(|list| list.as_ref().and_then(|list| list.last()).map_or(0, |entry| entry.id));
        client().recent_actions(peer, before, move |found| {
            if list.is_alive() {
                more.set(found.len() >= 50);
                list.update(|list| list.get_or_insert_with(Vec::new).extend(found));
            }
        });
    };
    use_hook(load);
    let Some(found) = list.get() else {
        return rsx! { Sheet { title: "Recent actions", no: "Close", Decorator { height: 200.0, Spinner {} } } };
    };
    let look = ChatLook {
        key: ThreadKey::chat(peer),
        names: false,
        broadcast: false,
        can_send: false,
        can_pin: false,
        can_delete: false,
        protected: true,
        most: 300.0,
        phone: true,
    };
    let empty = found.is_empty();
    let rows: Vec<Element> = found
        .into_iter()
        .map(|entry| {
            let who = PeerId::user(entry.user);
            let name = client().store.borrow().peer_name(who);
            let message = entry.message.clone();
            let look = look.clone();
            rsx! {
                StackPanel {
                    key: entry.id,
                    spacing: 6.0,
                    Grid {
                        column_definitions: "Auto,*",
                        Button {
                            class: "veil",
                            AutomationProperties.name: client().chat_title(who),
                            corner_radius: 17.0,
                            vertical_alignment: VerticalAlignment::Top,
                            on_click: move |_| (to_person().0)(who),
                            PeerFace { peer: who, size: 34.0, own: true }
                        }
                        StackPanel {
                            Grid.column: 1,
                            margin: (12.0, 0.0, 0.0, 0.0),
                            spacing: 2.0,
                            { words(format!("{name} {}", entry.text), Font::BODY, p.text_primary) }
                            { line(time::full(entry.date), Font::CAPTION, p.text_secondary) }
                        }
                    }
                    if let Some(message) = message {
                        Border {
                            margin: (46.0, 2.0, 0.0, 0.0),
                            padding: (4.0, 6.0),
                            corner_radius: Radius::SURFACE,
                            background: color(p.wallpaper_top),
                            MessageRow { messages: vec![message], first: true, last: true, look }
                        }
                    }
                }
            }
        })
        .collect();
    rsx! {
        Sheet {
            title: "Recent actions",
            no: "Close",
            if empty {
                { words("Nothing happened in the last 48 hours.", Font::BODY, p.text_secondary) }
            } else {
                StackPanel {
                    spacing: 16.0,
                    { in_order(rows) }
                    if more.get() {
                        WordButton { text: "Show more", look: "soft", wide: true, press: act(load) }
                    }
                }
            }
        }
    }
}

// ---- A new story ----------------------------------------------------------------------------

/// Lets the user choose a picture or a video for a story.
pub fn new_story() {
    host().pick_files(
        PickKind::Media,
        false,
        Box::new(|files| {
            if let Some(file) = files.into_iter().next() {
                ui().show(Dialog::Story(file));
            }
        }),
    );
}

#[component(rerender)]
pub fn StoryDialog(file: PickedFile) -> Element {
    let p = theme().palette();
    let caption = use_signal(String::new);
    let audience = use_signal(|| Audience::Contacts);
    let hours = use_signal(|| 24);
    let keep = use_signal(|| false);
    let now = audience.get();
    let picture = file.mime.starts_with("image/").then(|| PictureKey::new(&Blob(file.bytes.clone()), 640));
    let name = file.name.clone();
    let size = time::file_size(file.bytes.len() as i64);
    let post = act(move || {
        close();
        client().post_story(file.clone(), caption.get_untracked().trim(), audience.get_untracked(), hours.get_untracked(), keep.get_untracked());
    });
    let whom: Vec<Element> = Audience::ALL
        .into_iter()
        .map(|known| rsx! { ChoiceRow { key: known.label(), title: known.label(), chosen: now == known, press: act(move || audience.set(known)) } })
        .collect();
    let time = hours.get();
    let times: Vec<Element> = [6, 12, 24, 48]
        .into_iter()
        .map(|count| {
            rsx! {
                WordButton {
                    key: count as i64,
                    text: format!("{count} h"),
                    look: if count == time { "main" } else { "soft" },
                    press: act(move || hours.set(count)),
                }
            }
        })
        .collect();
    rsx! {
        Sheet {
            title: "New story",
            yes: Some(("Post".to_string(), post)),
            StackPanel {
                spacing: 14.0,
                if picture.is_some() {
                    Border {
                        width: 150.0,
                        height: 266.0,
                        horizontal_alignment: HorizontalAlignment::Center,
                        corner_radius: Radius::SURFACE,
                        background: color(0xFF161D26),
                        Picture { source: picture, fit: Fit::Contain, radius: CornerRadius::uniform(Radius::SURFACE) }
                    }
                } else {
                    Grid {
                        column_definitions: "Auto,*",
                        Border {
                            width: 52.0,
                            height: room(52.0, &[Font::BODY, Font::CAPTION]),
                            corner_radius: Radius::CONTROL,
                            background: color(p.accent_subtle),
                            Icon { path: icons::PLAY, size: 22.0, color: p.accent }
                        }
                        StackPanel {
                            Grid.column: 1,
                            margin: (12.0, 0.0),
                            spacing: 2.0,
                            vertical_alignment: VerticalAlignment::Center,
                            { line(name, Font::BODY, p.text_primary) }
                            { line(size, Font::CAPTION, p.text_secondary) }
                        }
                    }
                }
                Field { value: caption, hint: "Add a caption", tall: true, most: 2048 }
                Card { title: "Who can see it", StackPanel { { in_order(whom) } } }
                Card {
                    SwitchRow { title: "Keep on my profile", below: "It stays there after its time", on: keep.get(), change: Rc::new(move |on| keep.set(on)) as Rc<dyn Fn(bool)> }
                }
                StackPanel {
                    spacing: 8.0,
                    { strong("Visible for", Font::CAPTION + 0.5, p.accent_light) }
                    StackPanel { orientation: Orientation::Horizontal, spacing: 8.0, { in_order(times) } }
                }
            }
        }
    }
}
