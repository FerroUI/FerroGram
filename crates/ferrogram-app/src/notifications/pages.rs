//! The settings of the notifications: of this device, of the account, and of each kind of chat.

use super::*;
use crate::people::{PeerAction, PeerMenu, PeerRow};
use crate::ui::ToneOf;
use ferrogram_client::{Permission, Settings};
use ferrogram_core::demo::Happening;
use ferrogram_core::ReactionsFrom;

fn back() -> Option<Act> {
    Some(act(|| ui().pop_left()))
}

/// A switch of the settings of this device.
fn device_switch(title: &str, below: &str, read: fn(&Settings) -> bool, write: fn(&mut Settings, bool)) -> Element {
    device_switch_if(true, title, below, read, write)
}

fn device_switch_if(enabled: bool, title: &str, below: &str, read: fn(&Settings) -> bool, write: fn(&mut Settings, bool)) -> Element {
    let on = client().settings.with(read);
    rsx! {
        SwitchRow {
            title: title.to_string(),
            below: below.to_string(),
            on,
            enabled,
            change: Rc::new(move |on: bool| client().set(|settings| write(settings, on))) as Rc<dyn Fn(bool)>,
        }
    }
}

// ---- Whether the system shows them ----------------------------------------------------------

/// How to allow notifications again after they were blocked.
fn unblock(browser: &str, system: &str) -> String {
    let browser = browser.split(' ').next().unwrap_or_default();
    match (browser, system) {
        ("Chrome" | "Edge" | "Opera", "Android") => {
            "Press the icon to the left of the address, then Permissions, and allow notifications for this page.".into()
        }
        ("Chrome" | "Edge" | "Opera", _) => {
            format!("Press the icon to the left of the address and set Notifications to Allow. If they are allowed there, allow {browser} in the notification settings of {system}.")
        }
        ("Firefox", _) => "Press the icon to the left of the address, remove the block of notifications and try again.".into(),
        ("Safari", "iOS") => "Open the settings of the device, then Notifications and FerroGram, and allow them.".into(),
        ("Safari", _) => "Open the settings of Safari, then Websites and Notifications, and allow this page.".into(),
        (_, "macOS") => "Open System Settings, then Notifications and FerroGram, and allow them.".into(),
        (_, "Windows") => "Open Settings, then System and Notifications, and switch FerroGram on.".into(),
        _ => "Allow them for FerroGram in the notification settings of your system.".into(),
    }
}

/// Why there are none at all.
fn missing(browser: &str, system: &str) -> String {
    let desktop = browser.to_lowercase().ends_with("computer");
    let why = match (desktop, system) {
        (false, "iOS") => "On this device only a page on the Home Screen can show them. Press Share, then Add to Home Screen, and open FerroGram from there.",
        (false, _) => "This browser shows no notifications of pages. Private windows often have none.",
        (true, "macOS") => "macOS shows them only for an application in a bundle, and FerroGram runs without one.",
        (true, _) => "Your desktop has no service that shows them.",
    };
    format!("{why} New messages of other chats still appear inside of the window.")
}

#[component(rerender)]
fn PermissionCard() -> Element {
    let p = theme().palette();
    let permission = client().permission().get();
    let (browser, system) = use_hook(|| host().device());
    let (title, text, button) = match permission {
        Permission::Allowed => return border().is_visible(false).into_element(),
        Permission::Open => ("Notifications are not switched on yet", "FerroGram may show new messages once you allow it. You are asked when you press the button.".to_string(), "Allow notifications"),
        Permission::Blocked => ("Notifications are blocked", unblock(&browser, &system), "Check again"),
        Permission::Unsupported => ("Notifications are not available here", missing(&browser, &system), ""),
    };
    let blocked = permission != Permission::Open;
    let press = act(move || match blocked {
        true => {
            client().sees();
            if client().permission().get_untracked() == Permission::Blocked {
                client().say("They are still blocked.");
            }
        }
        false => client().ask_permission(|client, allowed| {
            if allowed {
                client.set(|settings| settings.notifications = true);
            }
        }),
    });
    rsx! {
        Border {
            background: color(if blocked { p.card_bg } else { p.accent_subtle }),
            corner_radius: Radius::SURFACE,
            padding: 14.0,
            margin: (0.0, 0.0, 0.0, 14.0),
            Grid {
                column_definitions: "Auto,*",
                Decorator {
                    vertical_alignment: VerticalAlignment::Top,
                    Icon { path: if blocked { icons::BELL_OFF } else { icons::BELL }, size: 21.0, color: if blocked { p.warning } else { p.accent } }
                }
                StackPanel {
                    Grid.column: 1,
                    margin: (14.0, 0.0, 0.0, 0.0),
                    spacing: 6.0,
                    { words(title, Font::BODY, p.text_primary).font_weight(FontWeight::SemiBold) }
                    { words(text, Font::CAPTION + 0.5, p.text_secondary) }
                    if !button.is_empty() {
                        Decorator { margin: (0.0, 6.0, 0.0, 0.0), WordButton { text: button, look: if blocked { "soft" } else { "main" }, press } }
                    }
                }
            }
        }
    }
}

// ---- The first page -------------------------------------------------------------------------

/// A row that leads to one kind of news, with its state.
fn kind_row(icon: &'static str, title: &'static str, state: String, exceptions: usize, section: Section) -> Element {
    let below = match exceptions {
        0 => String::new(),
        1 => "1 exception".into(),
        count => format!("{count} exceptions"),
    };
    rsx! { LinkRow { key: title, icon, title, value: state, below, leads: true, press: open_section(section) } }
}

#[component(rerender)]
pub fn NotificationsPage() -> Element {
    use_hook(|| {
        client().load_notify_details();
        client().sees();
    });
    let now = client().minute.get();
    let (scopes, stories, reactions, joined) = client().read(Part::CHATS.and(Part::ACCOUNT), |store| {
        let scopes = NotifyScope::ALL.map(|scope| (scope, state_words(store.notify.scope(scope), now), store.exceptions(scope, now).len()));
        (scopes, store.notify.scope(NotifyScope::Private).stories_muted, store.notify.reactions.clone(), store.notify.contact_joined)
    });
    let on = client().settings.with(|settings| settings.notifications);
    let (banners, badge) = client().settings.with(|settings| (settings.in_app_banners, settings.badge));
    let change: Rc<dyn Fn(bool)> = Rc::new(move |on| {
        client().set(|settings| settings.notifications = on);
        if on && client().permission().get_untracked() == Permission::Open {
            client().ask_permission(|_, _| {});
        }
    });
    let mut kinds: Vec<Element> = scopes
        .into_iter()
        .map(|(scope, state, exceptions)| {
            let (icon, title) = match scope {
                NotifyScope::Private => (icons::PERSON, "Private chats"),
                NotifyScope::Groups => (icons::GROUP, "Groups"),
                NotifyScope::Channels => (icons::CHANNEL, "Channels"),
            };
            kind_row(icon, title, state, exceptions, Section::NoticeScope(scope))
        })
        .collect();
    let stories = match stories {
        None => "Close people",
        Some(false) => "On",
        Some(true) => "Off",
    };
    kinds.push(kind_row(icons::CAMERA, "Stories", stories.into(), 0, Section::StoryNotices));
    let reactions = match (reactions.messages, reactions.stories) {
        (ReactionsFrom::Nobody, ReactionsFrom::Nobody) => "Off",
        _ => "On",
    };
    kinds.push(kind_row(icons::HEART, "Reactions", reactions.into(), 0, Section::ReactionNotices));
    let demo = client().mode.get() == Mode::Demo;
    rsx! {
        Page {
            title: "Notifications and sounds",
            back: back(),
            StackPanel {
                PermissionCard {}
                Card {
                    title: "This device",
                    StackPanel {
                        SwitchRow { title: "Notifications", below: "Show new messages while FerroGram is in the background", on, change }
                        { device_switch_if(on, "Names", "Show who a message is from", |s| s.notification_names, |s, on| s.notification_names = on) }
                        { device_switch_if(on, "Message text", "Show what was written", |s| s.notification_text, |s, on| s.notification_text = on) }
                        { device_switch("Sounds", "Play a sound for new messages", |s| s.sounds, |s, on| s.sounds = on) }
                        LinkRow { icon: "", title: "Show a test notification", press: act(|| client().try_notification()) }
                    }
                }
                if demo {
                    TryCard {}
                }
                Card {
                    title: "What I am told about",
                    note: "These settings are the same on all of your devices.",
                    StackPanel {
                        { kinds }
                        SwitchRow {
                            title: "Contact joined Telegram",
                            on: joined,
                            change: Rc::new(|on: bool| client().set_contact_joined(on)) as Rc<dyn Fn(bool)>,
                        }
                    }
                }
                Card {
                    StackPanel {
                        { device_switch("Pinned messages", "Also in groups that are muted", |s| s.notify_pinned, |s, on| s.notify_pinned = on) }
                    }
                }
                Card {
                    title: "While FerroGram is in front",
                    StackPanel {
                        { device_switch("Banners", "Show new messages of other chats", |s| s.in_app_banners, |s, on| s.in_app_banners = on) }
                        { device_switch_if(banners, "Message text in banners", "", |s| s.in_app_text, |s, on| s.in_app_text = on) }
                        { device_switch("Sounds in the app", "", |s| s.in_app_sounds, |s, on| s.in_app_sounds = on) }
                    }
                }
                Card {
                    title: "Unread count",
                    note: "The title of the window always has the count.",
                    StackPanel {
                        { device_switch("Count on the icon", "Where the system shows one", |s| s.badge, |s, on| s.badge = on) }
                        { device_switch("Include muted chats", "", |s| s.badge_muted, |s, on| s.badge_muted = on) }
                        { device_switch("Count messages", if badge { "Off: count the chats with new messages" } else { "" }, |s| !s.badge_chats, |s, on| s.badge_chats = !on) }
                    }
                }
                Card {
                    StackPanel {
                        LinkRow {
                            icon: "",
                            title: "Reset all notifications",
                            danger: true,
                            press: act(|| ui().ask(
                                "Reset all notifications",
                                "All chats get the settings of a new account again, also on your other devices.",
                                "Reset",
                                true,
                                || client().reset_notify(),
                            )),
                        }
                    }
                }
            }
        }
    }
}

/// Lets something happen in the demo workspace, where nobody else is.
#[component(rerender)]
fn TryCard() -> Element {
    const SECONDS: u64 = 4;
    let happens = |title: &'static str, what: Happening| {
        let press = act(move || {
            client().demo_happens(what, SECONDS);
            client().say("It comes in a few seconds. Go to another window to see it there.");
        });
        rsx! { LinkRow { key: title, icon: "", title, press } }
    };
    let rows = vec![
        happens("A message from Maya", Happening::Message),
        happens("A photo in a group", Happening::Picture),
        happens("A mention in a muted group", Happening::Mention),
        happens("A reaction to my message", Happening::Reaction),
        happens("A new story", Happening::Story),
        rsx! { LinkRow { key: "edit", icon: "", title: "The last message is changed", press: act(|| client().demo_edits()) } },
        rsx! { LinkRow { key: "delete", icon: "", title: "The last message is deleted", press: act(|| client().demo_deletes()) } },
        rsx! { LinkRow { key: "read", icon: "", title: "I read it on another device", press: act(|| client().demo_reads()) } },
    ];
    rsx! {
        Card {
            title: "Try it in the demo",
            note: "With another chat open it appears inside of the window. With another window in front the system shows it.",
            StackPanel { { rows } }
        }
    }
}

// ---- One kind of chat -----------------------------------------------------------------------

#[component(rerender)]
pub fn ScopePage(scope: NotifyScope) -> Element {
    let now = client().minute.get();
    let place = NotifyPlace::Scope(scope);
    let (settings, exceptions) = client().read(Part::CHATS.and(Part::ACCOUNT), |store| {
        let exceptions: Vec<(PeerId, String)> =
            store.exceptions(scope, now).into_iter().map(|peer| (peer, exception_words(&store.notify_at(NotifyPlace::Chat(peer)), now))).collect();
        (store.notify_at(place), exceptions)
    });
    let muted = settings.is_muted(now);
    let preview = settings.preview.unwrap_or(true);
    let (title, word) = match scope {
        NotifyScope::Private => ("Private chats", "private chats"),
        NotifyScope::Groups => ("Groups", "groups"),
        NotifyScope::Channels => ("Channels", "channels"),
    };
    let below = match muted {
        true => mute_words(settings.muted_until.unwrap_or(0), now),
        false => String::new(),
    };
    let below = if below == "Off" { String::new() } else { below };
    let menu = PeerMenu(Rc::new(|peer| {
        vec![
            entry(icons::CHAT, "Open chat", move || ui().open_peer(peer)),
            Entry::Line,
            danger(icons::TRASH, "Remove exception", move || client().set_notify(NotifyPlace::Chat(peer), NotifySettings::default())),
        ]
    }));
    rsx! {
        Page {
            title,
            back: back(),
            StackPanel {
                Card {
                    StackPanel {
                        SwitchRow {
                            title: format!("Notifications of {word}"),
                            below,
                            on: !muted,
                            change: Rc::new(move |on: bool| client().mute_at(place, if on { 0 } else { FOREVER })) as Rc<dyn Fn(bool)>,
                        }
                        SwitchRow {
                            title: "Message text",
                            below: "Show what was written",
                            on: preview,
                            enabled: !muted,
                            change: Rc::new(move |on: bool| client().change_notify(place, |settings| settings.preview = Some(on))) as Rc<dyn Fn(bool)>,
                        }
                        LinkRow { icon: "", title: "Sound", value: tone_name(&heard(&settings)), leads: true, press: act(move || ui().show(Dialog::Tone(ToneOf::Place(place)))) }
                    }
                }
                Card {
                    title: "Exceptions",
                    note: if exceptions.is_empty() { format!("Chats with other settings than all {word} appear here.") } else { String::new() },
                    StackPanel {
                        LinkRow { icon: icons::PLUS, title: "Add an exception", press: open_section(Section::AddException(scope)) }
                        for known in exceptions {
                            PeerRow {
                                key: known.0.0,
                                peer: known.0,
                                below: Some(known.1.clone()),
                                menu: Some(menu.clone()),
                                press: PeerAction(Rc::new(|peer| ui().push_left(LeftPage::Settings(Section::NoticesOf(NotifyPlace::Chat(peer)))))),
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The sound of a level: a level without a sound has none, whatever was chosen before.
pub(super) fn heard(settings: &NotifySettings) -> Tone {
    match settings.silent {
        Some(true) => Tone::None,
        _ => settings.tone.clone().unwrap_or_default(),
    }
}

/// Chooses a chat that gets settings of its own.
#[component(rerender)]
pub fn AddExceptionPage(scope: NotifyScope) -> Element {
    let query = use_signal(String::new);
    let found = use_memo(move || {
        let wanted = query.get().trim().to_lowercase();
        client().read(Part::CHATS, |store| {
            let known = store.exceptions(scope, time::now());
            let chats = store.chats.values().filter(|chat| {
                chat.listed && chat.moved_to.is_none() && !chat.left && chat.id != store.self_peer() && NotifyScope::of(chat.kind) == scope && !known.contains(&chat.id)
            });
            let mut list: Vec<(i64, PeerId)> = chats
                .filter(|chat| store.title(chat.id).to_lowercase().split_whitespace().any(|part| part.starts_with(&wanted)) || wanted.is_empty())
                .map(|chat| (-chat.top_message.as_ref().map_or(0, |message| message.date), chat.id))
                .collect();
            list.sort_unstable_by_key(|(date, peer)| (*date, peer.0));
            list.into_iter().map(|(_, peer)| peer).collect::<Vec<_>>()
        })
    });
    let list = found.get();
    let (count, empty) = (list.len(), list.is_empty());
    let row = RowMaker(Rc::new(move |index| {
        let peer = list[index];
        let press = PeerAction(Rc::new(|peer| {
            batch(|| {
                ui().pop_left();
                ui().push_left(LeftPage::Settings(Section::NoticesOf(NotifyPlace::Chat(peer))));
            });
        }));
        (Key::from(peer.0), rsx! { Border { padding: (6.0, 1.0), PeerRow { peer, press } } })
    }));
    rsx! {
        Grid {
            row_definitions: "Auto,Auto,*",
            PageHead { title: "Add an exception", back: back() }
            Decorator { Grid.row: 1, margin: (12.0, 0.0, 12.0, 8.0), SearchField { value: query, hint: "Search chats" } }
            Decorator {
                Grid.row: 2,
                if empty {
                    Empty { icon: icons::CHAT, title: "No chats found" }
                } else {
                    Rows { count, row_height: 56.0, row, end_space: 8.0 }
                }
            }
        }
    }
}

// ---- Stories and reactions ------------------------------------------------------------------

#[component(rerender)]
pub fn StoryNotices() -> Element {
    let place = NotifyPlace::Scope(NotifyScope::Private);
    let settings = client().read(Part::ACCOUNT, |store| store.notify_at(place));
    let choice = |title: &'static str, below: &'static str, muted: Option<bool>| {
        let press = act(move || client().change_notify(place, |settings| settings.stories_muted = muted));
        rsx! { ChoiceRow { key: title, title, below, chosen: settings.stories_muted == muted, press } }
    };
    let choices = vec![
        choice("Close people", "The five people you write to most", None),
        choice("Everyone", "", Some(false)),
        choice("Nobody", "", Some(true)),
    ];
    let names = settings.stories_hidden != Some(true);
    let tone = settings.stories_tone.clone().unwrap_or_default();
    let on = settings.stories_muted != Some(true);
    rsx! {
        Page {
            title: "Stories",
            back: back(),
            StackPanel {
                Card {
                    title: "Tell me about new stories of",
                    note: "The settings of a private chat can make an exception for one person.",
                    StackPanel { { choices } }
                }
                Card {
                    StackPanel {
                        SwitchRow {
                            title: "Names",
                            below: "Show whose story it is",
                            on: names,
                            enabled: on,
                            change: Rc::new(move |on: bool| client().change_notify(place, |settings| settings.stories_hidden = Some(!on))) as Rc<dyn Fn(bool)>,
                        }
                        LinkRow { icon: "", title: "Sound", value: tone_name(&tone), leads: true, press: act(move || ui().show(Dialog::Tone(ToneOf::Stories(place)))) }
                    }
                }
            }
        }
    }
}

#[component(rerender)]
pub fn ReactionNotices() -> Element {
    let settings = client().read(Part::ACCOUNT, |store| store.notify.reactions.clone());
    let choices = |stories: bool, now: ReactionsFrom| -> Vec<Element> {
        [(ReactionsFrom::Everyone, "Everyone"), (ReactionsFrom::Contacts, "My contacts"), (ReactionsFrom::Nobody, "Nobody")]
            .into_iter()
            .map(|(from, title)| {
                let press = act(move || {
                    let mut settings = client().store.borrow().notify.reactions.clone();
                    *(if stories { &mut settings.stories } else { &mut settings.messages }) = from;
                    client().set_reaction_settings(settings);
                });
                rsx! { ChoiceRow { key: title, title, chosen: from == now, press } }
            })
            .collect()
    };
    let (messages, stories) = (choices(false, settings.messages), choices(true, settings.stories));
    let preview = settings.preview;
    rsx! {
        Page {
            title: "Reactions",
            back: back(),
            StackPanel {
                Card { title: "Reactions to my messages from", StackPanel { { messages } } }
                Card { title: "Reactions to my stories from", StackPanel { { stories } } }
                Card {
                    StackPanel {
                        SwitchRow {
                            title: "Message text",
                            below: "Show the reaction and the message",
                            on: preview,
                            change: Rc::new(|on: bool| {
                                let mut settings = client().store.borrow().notify.reactions.clone();
                                settings.preview = on;
                                client().set_reaction_settings(settings);
                            }) as Rc<dyn Fn(bool)>,
                        }
                        LinkRow { icon: "", title: "Sound", value: tone_name(&settings.tone), leads: true, press: act(|| ui().show(Dialog::Tone(ToneOf::Reactions))) }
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
    fn every_system_says_what_to_do() {
        for browser in ["Chrome 140", "Edge 140", "Opera 120", "Firefox 140", "Safari 26", "Browser", "Windows computer", "macOS computer", "Linux computer"] {
            for system in ["Android", "iOS", "macOS", "Windows", "Linux", "ChromeOS"] {
                let (blocked, none) = (unblock(browser, system), missing(browser, system));
                assert!(blocked.contains("llow") || blocked.contains("remove the block") || blocked.contains("switch FerroGram on"), "{browser} {system}: {blocked}");
                assert!(none.ends_with("inside of the window."));
            }
        }
        assert!(unblock("Chrome 140", "Windows").contains("allow Chrome in the notification settings of Windows"));
        assert!(missing("Safari 26", "iOS").contains("Add to Home Screen"));
        assert!(missing("macOS computer", "macOS").contains("bundle"));
    }

    #[test]
    fn what_is_silent_has_no_sound() {
        let settings = NotifySettings { silent: Some(true), tone: Some(Tone::Ringtone(3)), ..NotifySettings::default() };
        assert_eq!(heard(&settings), Tone::None);
        assert_eq!(heard(&NotifySettings::default()), Tone::Default);
    }
}
