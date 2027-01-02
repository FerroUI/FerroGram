//! Places of the interface by name, for the checks that look at every one of them.

use crate::common::*;
use crate::ui::is_visual;
use ferrogram_client::{CodeKind, Contrast, LoginStep, MediaKind, ThemeChoice};
use ferrogram_core::{PreviewKind, FOLDER_ALL};
use std::fmt::Write;

/// Goes to a place, such as `chat:2`, `settings:Privacy` or `dialog:poll`. It tells whether there is
/// one of that name.
pub fn go(place: &str) -> bool {
    let (name, rest) = place.split_once(':').unwrap_or((place, ""));
    let ui = ui();
    let client = client();
    let current = untrack(|| ui.current());
    match name {
        "demo" => client.open_demo(),
        "sign-out" => client.sign_out(),
        "login" => {
            let step = match rest {
                "id" => LoginStep::Credentials,
                "qr" => LoginStep::Qr { link: "tg://login?token=AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA".into(), expires: time::now() + 30 },
                "phone" => LoginStep::Phone,
                "code" => LoginStep::Code { phone: "+1 555 0100".into(), kind: CodeKind::App, length: 5, again_at: time::now() + 90, can_resend: true },
                "password" => LoginStep::Password { hint: "the usual one".into(), can_recover: true },
                "recovery" => LoginStep::Recovery { email: "a***@example.com".into() },
                "name" => LoginStep::SignUp { phone: "+1 555 0100".into() },
                "bot" => LoginStep::Bot,
                _ => return false,
            };
            client.login.update(|login| {
                login.step = step;
                login.error.clear();
            });
        }
        // The connection alone, without an account and an API id.
        "connect" => client.choose_login(LoginStep::Qr { link: String::new(), expires: 0 }),
        "theme" => client.set(|settings| {
            settings.theme = match rest {
                "dark" => ThemeChoice::Dark,
                "light" => ThemeChoice::Light,
                _ => ThemeChoice::System,
            }
        }),
        "contrast" => client.set(|settings| {
            settings.contrast = match rest {
                "more" => Contrast::More,
                "usual" => Contrast::Usual,
                _ => Contrast::System,
            }
        }),
        "size" => client.set(|settings| settings.interface_size = rest.parse().unwrap_or(100)),
        "accent" => client.set(|settings| settings.accent = rest.parse().unwrap_or(0)),
        "chats" => {
            ui.left.set(vec![LeftPage::Chats]);
            if untrack(|| ui.is_phone()) {
                ui.close_chat();
            }
        }
        "chat" => {
            let list = client.store.borrow().chat_list(FOLDER_ALL, time::now());
            let found = match rest.parse::<usize>() {
                Ok(at) => list.get(at).copied(),
                Err(_) => list.into_iter().find(|peer| client.chat_title(*peer).eq_ignore_ascii_case(rest)),
            };
            let Some(peer) = found else { return false };
            ui.open_chat(ThreadKey::chat(peer));
        }
        "tab" => {
            let list = client.store.borrow().chat_list(FOLDER_ALL, time::now());
            let Some(peer) = rest.parse::<usize>().ok().and_then(|at| list.get(at).copied()) else { return false };
            ui.open_in_tab(ThreadKey::chat(peer));
        }
        "folder" => crate::shell::open_folder(rest.parse().unwrap_or(FOLDER_ALL)),
        "search" => {
            ui.left.set(vec![LeftPage::Chats]);
            ui.query.set(rest.to_string());
        }
        "find" => {
            let Some(key) = current else { return false };
            ui.found.set(rest.to_string());
            ui.searching.set(Some(key));
        }
        "contacts" => ui.push_left(LeftPage::Contacts),
        "lock" => client.lock(),
        "archive" => ui.push_left(LeftPage::Archive),
        "new-group" => ui.push_left(LeftPage::NewGroup),
        "new-channel" => ui.push_left(LeftPage::NewChannel { broadcast: true }),
        "edit-folder" => ui.push_left(LeftPage::Folder(rest.parse().unwrap_or(0))),
        "settings" => {
            let all = [
                Section::Main,
                Section::Profile,
                Section::Notifications,
                Section::Privacy,
                Section::Blocked,
                Section::Password,
                Section::Passcode,
                Section::Language,
                Section::Data,
                Section::Appearance,
                Section::Folders,
                Section::Sessions,
                Section::Sites,
                Section::Stickers,
                Section::Stories,
                Section::Keyboard,
                Section::Shortcuts,
                Section::About,
            ];
            let wanted = if rest.is_empty() { "Main" } else { rest };
            let Some(section) = all.into_iter().find(|section| format!("{section:?}").eq_ignore_ascii_case(wanted)) else { return false };
            ui.push_left(LeftPage::Settings(section));
        }
        "info" | "shared" | "members" | "edit" | "permissions" | "add-members" | "member" | "links" | "requests" | "reactions" | "similar" | "statistics" => {
            let Some(key) = current else { return false };
            let peer = key.peer;
            let page = match name {
                "shared" => {
                    let Some(kind) = MediaKind::ALL.into_iter().find(|kind| kind.label().eq_ignore_ascii_case(rest)) else { return false };
                    RightPage::Shared(peer, kind)
                }
                "members" => RightPage::Members(peer),
                "edit" => RightPage::Edit(peer),
                "permissions" => RightPage::Permissions(peer),
                "add-members" => RightPage::AddMembers(peer),
                "links" => RightPage::Links(peer),
                "similar" => RightPage::Similar(peer),
                // `statistics`, `statistics:0` of the first of the recent posts, or `statistics:story`.
                "statistics" => {
                    client.load_stats(StatsOf::Chat(peer));
                    let store = client.store.borrow();
                    let posts = store.stats.get(&StatsOf::Chat(peer)).map(|stats| stats.posts.clone()).unwrap_or_default();
                    let one = match rest {
                        "story" => posts.iter().find(|post| post.story),
                        at => at.parse::<usize>().ok().and_then(|at| posts.get(at)),
                    };
                    RightPage::Statistics(match one {
                        Some(post) if post.story => StatsOf::Story(peer, post.id),
                        Some(post) => StatsOf::Post(peer, MessageId::server(post.id)),
                        None => StatsOf::Chat(peer),
                    })
                }
                "requests" => RightPage::Requests(peer),
                "reactions" => RightPage::Reactions(peer),
                "member" => {
                    let member = client.store.borrow().chats.get(&peer).and_then(|chat| chat.members.get(rest.parse().unwrap_or(1)).map(|member| member.user));
                    let Some(member) = member else { return false };
                    RightPage::Member(peer, member)
                }
                _ => RightPage::Info(peer),
            };
            ui.show_right(if page == RightPage::Info(peer) { vec![page] } else { vec![RightPage::Info(peer), page] });
        }
        "panel" => {
            let Some((side, place)) = rest.split_once(':') else { return false };
            let place = match place {
                "pinned" => PanelPlace::Pinned,
                "edge" => PanelPlace::AutoHide,
                "hidden" => PanelPlace::Hidden,
                "open" if side == "left" => {
                    ui.left_open.set(true);
                    return true;
                }
                "open" => {
                    ui.fill_info();
                    ui.right_open.set(true);
                    return true;
                }
                _ => return false,
            };
            if side == "left" { ui.place_chats(place) } else { ui.place_info(place) }
        }
        "record" => return current.is_some_and(|key| crate::composer::record_in(key, rest)),
        "menu" => ui.menu.set(true),
        "keyboard" => match rest {
            "floating" | "docked" => crate::keyboard::turn(crate::keyboard::Switch::Floats, rest == "floating"),
            _ => client.set(|settings| settings.keyboard = rest == "on"),
        },
        "app" => {
            let Some(key) = current else { return false };
            crate::mini_app::open(key.peer, key.peer.bare(), ferrogram_client::WebAppDoor::Main { start: String::new() });
        }
        "back" => {
            ui.back();
        }
        "close" => while ui.back() {},
        "view" | "play" | "open" => {
            let Some(key) = current else { return false };
            let messages: Vec<MessageRef> =
                client.store.borrow().thread(key).map(|thread| thread.messages.values().cloned().collect()).unwrap_or_default();
            let video = rest == "video";
            let wanted = |message: &&MessageRef| match name {
                "view" if rest == "once" || rest == "seconds" => {
                    message.looked_into().is_some_and(|(_, lasts)| (lasts == ferrogram_core::Lasts::Once) == (rest == "once"))
                }
                "view" => is_visual(message) && message.document().is_some() == video,
                "play" => crate::ui::is_sound(message),
                _ => message.document().is_some_and(|document| document.extension() == rest && document.preview_kind() != PreviewKind::None),
            };
            let Some(message) = messages.iter().rev().find(wanted) else { return false };
            match (name, message.document()) {
                ("view", _) => ui.view(message),
                ("play", _) => ui.play(message),
                (_, Some(document)) => ui.open_document(document, Some(message)),
                _ => return false,
            }
        }
        "article" => ui.open_article(rest, ""),
        "story" => {
            let at: usize = rest.parse().unwrap_or(0);
            let whose = client.store.borrow().stories.get(at).map(|entry| entry.peer);
            let Some(whose) = whose else { return false };
            ui.open_story(whose, &format!("ring:{}", whose.0));
        }
        // The stories on a profile, and one of them.
        "stories" | "story-kept" => {
            let Some(key) = current else { return false };
            match rest.parse() {
                Ok(at) => ui.open_story_at(crate::ui::StoryAt { peer: key.peer, shelf: ferrogram_core::Shelf::Profile, at }, ""),
                _ => ui.show_right(vec![RightPage::Info(key.peer), RightPage::Stories(key.peer)]),
            }
        }
        "follow" => ui.follow(rest),
        "comments" => {
            let Some(key) = current else { return false };
            let post = client.store.borrow().thread(key).and_then(|thread| {
                thread.messages.values().rev().find(|message| message.comments.is_some()).map(|message| message.id)
            });
            let Some(id) = post else { return false };
            client.open_comments(key.peer, id, |key| crate::ui::ui().open_chat(key));
        }
        "translate" => {
            let Some(key) = current else { return false };
            let found = client.store.borrow().thread(key).and_then(|thread| {
                thread.messages.values().rev().find(|message| ferrogram_core::demo::translation(&message.body.text).is_some()).map(|message| message.id)
            });
            let Some(id) = found else { return false };
            client.translate(key.peer, id, rest != "off");
            ui.open_message(key, id);
        }
        // Saved Messages by their chats, or what was saved from one of them.
        "saved" => {
            let me = PeerId::user(client.me());
            client.set(|settings| settings.saved_by_chat = rest != "messages");
            client.load_saved_chats(false);
            let from = rest.parse::<usize>().ok().and_then(|at| client.store.borrow().saved_list().get(at).map(|chat| chat.peer));
            ui.open_chat(from.map_or(ThreadKey::chat(me), |from| ThreadKey::saved(me, from)));
        }
        "tag" => {
            let Some(key) = current else { return false };
            let tag = client.store.borrow().saved_tags.get(rest.parse().unwrap_or(0)).map(|tag| tag.kind.clone());
            ui.tagged.set(tag);
            ui.searching.set(Some(key));
        }
        // The newest voice or video message of the chat, as text.
        "spoken" => {
            let Some(key) = current else { return false };
            let found = client.store.borrow().thread(key).and_then(|thread| thread.messages.values().rev().find(|message| message.is_voice()).cloned());
            let Some(message) = found.filter(|message| client.can_write_out(message)) else { return false };
            client.write_out(key.peer, message.id, rest != "off");
            ui.open_message(key, message.id);
        }
        // The photo of the dialog that sends files, as a press on its button opens it.
        "photo" => {
            let art = ferrogram_core::art::landscape(if rest == "face" { 3 } else { 4 }, 1200, 800);
            let file = ferrogram_client::host::PickedFile {
                name: "evening.png".into(),
                mime: "image/png".into(),
                bytes: art.png.into(),
                width: art.width,
                height: art.height,
                duration: 0.0,
            };
            match rest {
                "face" => crate::photo_editor::edit_face(file, |_| {}),
                _ => crate::photo_editor::edit(file, |_| {}),
            }
        }
        "message" => {
            let Some(key) = current else { return false };
            let found = client.store.borrow().thread(key).and_then(|thread| {
                thread.messages.values().rev().find(|message| message.body.text.contains(rest)).map(|message| message.id)
            });
            let Some(id) = found else { return false };
            ui.open_message(key, id);
        }
        "mention" => {
            let Some(key) = current else { return false };
            client.next_unseen(key, ferrogram_client::Unseen::Mentions, move |id| crate::ui::ui().open_message(key, id));
        }
        "picker" => return current.is_some_and(|key| crate::composer::open_picker(key, rest)),
        "dialog" => {
            let Some(key) = current else { return false };
            let newest = client.store.borrow().thread(key).and_then(|thread| thread.messages.keys().next_back().copied());
            let dialog = match (rest, newest) {
                ("forward", Some(id)) => Dialog::Forward { from: key.peer, messages: vec![id] },
                ("reactions", Some(id)) => Dialog::Reactions { peer: key.peer, id },
                ("export", _) => Dialog::Export(key.peer),
                ("share", _) => Dialog::Share("https://ferroui.com".into()),
                ("files", _) => {
                    let file = |name: &str, mime: &str, size: usize| ferrogram_client::host::PickedFile {
                        name: name.into(),
                        mime: mime.into(),
                        bytes: vec![32_u8; size].into(),
                        width: 0,
                        height: 0,
                        duration: 0.0,
                    };
                    Dialog::Files { key, files: vec![file("notes.txt", "text/plain", 1800), file("report.pdf", "application/pdf", 240_000)], as_files: false }
                }
                ("picture", _) => {
                    let art = ferrogram_core::art::landscape(9, 640, 420);
                    let picture = ferrogram_client::host::PickedFile {
                        name: "evening.png".into(),
                        mime: "image/png".into(),
                        bytes: art.png.into(),
                        width: art.width,
                        height: art.height,
                        duration: 0.0,
                    };
                    Dialog::Files { key, files: vec![picture], as_files: false }
                }
                ("poll", _) => Dialog::Poll(key),
                ("checklist", _) => Dialog::Checklist(key),
                ("discussion", _) => Dialog::Discussion(key.peer),
                ("tasks" | "voters", _) => {
                    let store = client.store.borrow();
                    let found = store.thread(key).and_then(|thread| {
                        let mut messages = thread.messages.values().rev();
                        messages.find(|message| match &message.media {
                            Some(Media::Checklist(_)) => rest == "tasks",
                            Some(Media::Poll(_)) => rest == "voters",
                            _ => false,
                        })
                    });
                    let Some(id) = found.map(|message| message.id) else { return false };
                    match rest {
                        "tasks" => Dialog::Tasks { peer: key.peer, id },
                        _ => Dialog::Voters { peer: key.peer, id },
                    }
                }
                ("contact", _) => Dialog::Contact(key),
                ("location", _) => Dialog::Location(key),
                ("new-contact", _) => Dialog::NewContact,
                ("album", _) => Dialog::Album { album: None, story: None },
                ("edit-contact", _) => Dialog::EditContact(key.peer.bare()),
                ("mute", _) => Dialog::Mute(crate::notifications::place_of(key)),
                ("auto-delete", _) => Dialog::AutoDelete(key.peer),
                ("background", _) => Dialog::Background(key.peer),
                ("effect", _) => {
                    let written = ui.writing(key).with_untracked(|writing| writing.text.clone());
                    Dialog::Effect { key, text: if written.is_empty() { "Happy birthday!".into() } else { written } }
                }
                ("report", _) => Dialog::Report(key.peer),
                ("block", _) => Dialog::Block(key.peer),
                ("schedule", _) => Dialog::Schedule { key, text: "Good morning".into() },
                ("topic", _) => Dialog::Topic(key.peer),
                ("link", _) => Dialog::Link { peer: key.peer, link: None },
                ("link-edit", _) => {
                    let store = client.store.borrow();
                    let link = store.invites.get(&key.peer).and_then(|links| links.iter().find(|link| link.expires > 0)).map(|link| link.link.clone());
                    Dialog::Link { peer: key.peer, link }
                }
                ("code", _) => Dialog::Code("https://t.me/ferroui_team".into()),
                ("date", _) => Dialog::JumpToDate(key),
                ("pinned", _) => Dialog::Pinned(key),
                ("scheduled", _) => Dialog::Scheduled(key),
                ("actions", _) => Dialog::Actions(key.peer),
                ("readers", _) => {
                    let store = client.store.borrow();
                    let mine = store.thread(key).and_then(|thread| thread.messages.values().rev().find(|message| client.can_see_readers(message)).map(|message| message.id));
                    let Some(id) = mine else { return false };
                    Dialog::Readers { peer: key.peer, id }
                }
                ("story", _) => Dialog::Story(ferrogram_client::host::PickedFile {
                    name: "sunrise.mp4".into(),
                    mime: "video/mp4".into(),
                    bytes: vec![32_u8; 2_400_000].into(),
                    width: 720,
                    height: 1280,
                    duration: 12.0,
                }),
                ("viewers", _) => {
                    let store = client.store.borrow();
                    let mine = store.stories.iter().find(|entry| entry.peer == store.self_peer()).and_then(|entry| entry.stories.first()).map(|story| story.id);
                    let Some(id) = mine else { return false };
                    Dialog::StoryViewers(id)
                }
                ("stickers", _) => {
                    let first = client.store.borrow().sticker_sets.first().map(|set| (set.id, set.access_hash));
                    let Some((id, access_hash)) = first else { return false };
                    Dialog::Stickers { id, access_hash }
                }
                ("ask", _) => {
                    ui.ask("Delete the chat?", "The messages are removed from this device and from Telegram.", "Delete", true, || {});
                    return true;
                }
                _ => return false,
            };
            ui.show(dialog);
        }
        "write" => {
            let Some(key) = current else { return false };
            ui.writing(key).update(|writing| {
                writing.text = rest.to_string();
                writing.version += 1;
            });
        }
        "send" => {
            let Some(key) = current else { return false };
            client.send_text(key, rest, SendOptions::default());
            crate::message_list::show_end(key);
        }
        "advert" => {
            let Some(key) = current else { return false };
            let advert = match rest {
                "picture" => ferrogram_core::demo::advert_with(false),
                "video" => ferrogram_core::demo::advert_with(true),
                _ => ferrogram_core::demo::advert(),
            };
            let list = ferrogram_core::SponsoredList { loaded: time::now(), messages: vec![Rc::new(advert)], ..Default::default() };
            client.change(Part::MESSAGES, |store| store.sponsored.insert(key.peer, list));
        }
        "say" => client.say(rest),
        "notify" => return crate::notifications::go(rest),
        "wait" => {}
        _ => return false,
    }
    true
}

fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for letter in text.chars() {
        match letter {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            letter if (letter as u32) < 32 => {
                let _ = write!(out, "\\u{:04x}", letter as u32);
            }
            letter => out.push(letter),
        }
    }
    out.push('"');
    out
}

/// The middle of a text on the screen, for a press. The last one that is seen counts: it is in front,
/// or the newest.
pub fn place_of(text: &str) -> Option<(f64, f64)> {
    let root = crate::system::window()?;
    let (width, height) = ui().size.get_untracked();
    root.get_visual_descendants()
        .filter_map(|visual| {
            let size = visual.bounds().size();
            let at = match (visual.cast::<ferrogram_controls::TextView>(), visual.cast::<ferroui_controls::TextBlock>()) {
                (Some(view), _) => view.place_of(text)?.center(),
                (_, Some(block)) if block.text().is_some_and(|shown| &*shown == text) => ferroui_base::Point::new(size.width / 2.0, size.height / 2.0),
                // A button without words has a name.
                _ if visual.cast::<ferroui_controls::Button>().is_some_and(|button| ferroui_controls::automation::AutomationProperties::get_name(&button).is_some_and(|name| *name == *text)) => {
                    ferroui_base::Point::new(size.width / 2.0, size.height / 2.0)
                }
                _ => return None,
            };
            let seen = visual.cast::<Control>().is_some_and(|control| control.is_effectively_visible());
            let at = visual.translate_point(at, &root).filter(|_| seen)?;
            (at.x > 0.0 && at.x < width && at.y > 0.0 && at.y < height).then_some((at.x, at.y))
        })
        .last()
}

/// Where the buttons are that say nothing of what they do: they have neither words nor a name.
pub fn nameless() -> String {
    use ferroui_controls::{automation::AutomationProperties, Button, TextBlock};
    let Some(root) = crate::system::window() else { return String::new() };
    let (width, height) = ui().size.get_untracked();
    let speaks = |button: &Ref<Button>| {
        let named = AutomationProperties::get_name(button).is_some_and(|name| !name.trim().is_empty());
        named
            || button.get_visual_descendants().any(|visual| {
                visual.cast::<ferrogram_controls::TextView>().is_some() || visual.cast::<TextBlock>().is_some_and(|block| block.text().is_some_and(|text| !text.trim().is_empty()))
            })
    };
    let places: Vec<String> = root
        .get_visual_descendants()
        .filter_map(|visual| visual.cast::<Button>())
        .filter(|button| button.is_effectively_visible() && !speaks(button))
        // The parts of a scroll bar are no buttons to those who do not see it.
        .filter(|button| !button.get_visual_ancestors().any(|visual| visual.cast::<ferroui_controls::primitives::ScrollBar>().is_some()))
        .filter_map(|button| button.translate_point(ferroui_base::Point::new(0.0, 0.0), &root).map(|at| (at, button.bounds().size())))
        .filter(|(at, _)| at.x >= 0.0 && at.x < width && at.y >= 0.0 && at.y < height)
        .map(|(at, size)| format!("{:.0},{:.0} {:.0}x{:.0}", at.x, at.y, size.width, size.height))
        .collect();
    places.join("; ")
}

/// What the interface shows, as JSON.
pub fn state() -> String {
    untrack(|| {
        let (ui, client) = (ui(), client());
        let store = client.store.borrow();
        let key = ui.current();
        let thread = key.and_then(|key| store.thread(key));
        let newest = thread.and_then(|thread| thread.messages.values().next_back());
        let (width, height) = ui.size.get();
        let (aim, (offset, extent, viewport)) = key.and_then(crate::message_list::place_of).unwrap_or_default();
        let fields = [
            ("mode", quoted(&format!("{:?}", client.mode.get()))),
            ("locked", client.is_locked_now().to_string()),
            ("finding", quoted(&ui.searching.with(Option::is_some).then(|| ui.found.get()).unwrap_or_default())),
            ("link", quoted(&format!("{:?}", client.link.get()))),
            ("loginError", quoted(&client.login.get().error)),
            ("login", quoted(format!("{:?}", client.login.get().step).split([' ', '{']).next().unwrap_or_default())),
            ("size", format!("[{width},{height}]")),
            ("phone", ui.is_phone().to_string()),
            ("dark", ui.theme.get().dark.to_string()),
            ("strong", ui.theme.get().strong.to_string()),
            ("chats", store.chats.len().to_string()),
            ("folders", store.folders.len().to_string()),
            ("folder", ui.folder.get().to_string()),
            ("chat", quoted(&key.map(|key| key.from.map_or_else(|| store.title(key.peer), |from| store.saved_title(from))).unwrap_or_default())),
            ("topic", key.and_then(|key| key.topic).unwrap_or_default().to_string()),
            ("albums", store.albums_of(store.self_peer()).len().to_string()),
            ("messages", thread.map_or(0, |thread| thread.messages.len()).to_string()),
            ("newest", quoted(newest.map(|message| message.body.text.as_str()).unwrap_or_default())),
            ("unseen", key.and_then(|key| store.chats.get(&key.peer)).map_or(0, |chat| chat.unread_mentions + chat.unread_reactions).to_string()),
            ("aim", quoted(&aim)),
            ("scroll", format!("[{offset},{extent},{viewport}]")),
            ("left", quoted(&format!("{:?}", ui.left.with(|pages| pages.last().copied()).unwrap_or(LeftPage::Chats)))),
            ("right", quoted(&ui.right.with(|pages| pages.last().map(|page| format!("{page:?}")).unwrap_or_default()))),
            ("chatsPanel", quoted(&format!("{:?}", ui.chats_place()))),
            ("infoPanel", quoted(&format!("{:?}", ui.info_place()))),
            ("leftOpen", ui.left_open.get().to_string()),
            ("rightOpen", ui.right_open.get().to_string()),
            ("dialog", ui.dialog.with(Option::is_some).to_string()),
            ("editing", ui.editing.with(Option::is_some).to_string()),
            ("photo", newest.and_then(|message| message.photo()).map_or("[0,0]".into(), |photo| format!("[{},{}]", photo.full.width, photo.full.height))),
            ("writing", quoted(&key.map(|key| ui.writing(key).with(|writing| writing.text.clone())).unwrap_or_default())),
            ("replying", key.is_some_and(|key| ui.writing(key).with(|writing| writing.reply.is_some())).to_string()),
            ("menuOpen", crate::widgets::menu_is_open().to_string()),
            ("keyboard", ui.keys_open.get().to_string()),
            ("viewing", ui.viewing.with(Option::is_some).to_string()),
            ("picture", ui.viewing.with_untracked(|viewing| viewing.as_ref().map_or(0, |viewing| viewing.at + 1)).to_string()),
            ("video", crate::player::watched_seconds().to_string()),
            ("held", quoted(ui.held.get().map_or("", |held| match (held.visual, held.as_files) {
                (true, false) => "pictures",
                _ => "files",
            }))),
            ("gone", thread.map_or(0, |thread| thread.messages.values().filter(|message| matches!(message.media, Some(Media::Gone(_)))).count()).to_string()),
            ("covered", thread.map_or(0, |thread| thread.messages.values().filter(|message| matches!(message.media, Some(Media::Passing { .. }))).count()).to_string()),
            ("adverts", crate::sponsored::seen().to_string()),
            ("passing", ui.viewing.with_untracked(|viewing| viewing.as_ref().and_then(crate::ui::Viewing::passes)).map_or(-1, |(peer, id)| client.time_left(peer, id).unwrap_or(0)).to_string()),
            ("app", ui.app.with(Option::is_some).to_string()),
            ("zoom", ui.zoomed.get().to_string()),
            ("story", ui.story.with(Option::is_some).to_string()),
            ("file", quoted(&ui.file.get().unwrap_or_default())),
            ("playing", ui.playing.with(Option::is_some).to_string()),
            ("menuApps", store.menu_apps.len().to_string()),
            ("filming", quoted(&ui.filming.get().map(|filming| format!("{:?}:{}", filming.step, filming.seconds)).unwrap_or_default())),
            ("document", quoted(&ui.documents.borrow().as_ref().map_or(String::new(), |documents| documents.active.get()))),
            ("documents", ui.documents.borrow().as_ref().map_or(0, |documents| documents.open.with(Vec::len)).to_string()),
            ("banner", quoted(&client.banner().get().map(|banner| format!("{}: {}", banner.title, banner.text)).unwrap_or_default())),
            ("permission", quoted(&format!("{:?}", client.permission().get()))),
            ("notice", quoted(&client.notice.get().map(|notice| notice.text).unwrap_or_default())),
        ];
        let body: Vec<String> = fields.into_iter().map(|(name, value)| format!("\"{name}\":{value}")).collect();
        format!("{{{}}}", body.join(","))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_quoted_for_json() {
        assert_eq!(quoted("a \"b\"\\\n"), "\"a \\\"b\\\"\\\\\\u000a\"");
    }
}
