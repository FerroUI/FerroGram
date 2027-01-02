//! The settings: the account, notifications, privacy, data, looks, folders and devices.

use crate::common::*;
use crate::keyboard;
use crate::notifications::{AddExceptionPage, NotificationsPage, PlacePage, ReactionNotices, ScopePage, StoryNotices};
use crate::people::{PeerAction, PeerRow, PhotoButton};
use ferrogram_client::host::PickedFile;
use ferrogram_client::{Contrast, Motion, PasswordState, Settings, ThemeChoice, LANGUAGES};
use ferrogram_core::{Folder, GlobalPrivacy, PrivacyKey, PrivacyRule};
use ferrogram_theme::{ACCENTS, WALLPAPERS};
use std::time::Duration;

#[component(rerender)]
pub fn SettingsPage(section: Section) -> Element {
    match section {
        Section::Main => rsx! { MainPage {} },
        Section::Profile => rsx! { ProfilePage {} },
        Section::Notifications => rsx! { NotificationsPage {} },
        Section::NoticeScope(scope) => rsx! { ScopePage { key: format!("{scope:?}"), scope } },
        Section::StoryNotices => rsx! { StoryNotices {} },
        Section::ReactionNotices => rsx! { ReactionNotices {} },
        Section::AddException(scope) => rsx! { AddExceptionPage { key: format!("{scope:?}"), scope } },
        Section::NoticesOf(place) => rsx! { PlacePage { key: format!("{place:?}"), place, left: true } },
        Section::Privacy => rsx! { PrivacyPage {} },
        Section::Blocked => rsx! { BlockedPage {} },
        Section::Password => rsx! { PasswordPage {} },
        Section::Passcode => rsx! { crate::lock::PasscodePage {} },
        Section::Language => rsx! { LanguagePage {} },
        Section::Data => rsx! { DataPage {} },
        Section::Appearance => rsx! { AppearancePage {} },
        Section::Folders => rsx! { FoldersPage {} },
        Section::Stories => rsx! { crate::kept_stories::OwnStoriesPage {} },
        Section::Sessions => rsx! { SessionsPage {} },
        Section::Sites => rsx! { SitesPage {} },
        Section::Stickers => rsx! { StickersPage {} },
        Section::Keyboard => rsx! { KeyboardPage {} },
        Section::Shortcuts => rsx! { ShortcutsPage {} },
        Section::About => rsx! { AboutPage {} },
    }
}

/// What the keys do. The names of the keys are those of the system.
#[component(rerender)]
fn ShortcutsPage() -> Element {
    let apple = crate::system::uses_command();
    let groups = [
        (
            "Chats",
            vec![
                ("Search", "@K"),
                ("Search in this chat", "@F"),
                ("Next chat", "Alt Down"),
                ("Previous chat", "Alt Up"),
                ("Saved Messages", "@0"),
                ("Folders, from the first", "@1 \u{2013} 8"),
                ("The last folder", "@9"),
                ("Settings", "@,"),
                ("Back, or close", "Esc"),
            ],
        ),
        (
            "Messages",
            vec![
                ("Scroll", "Page Up / Down"),
                ("The newest message", "End"),
                ("Edit your last message", "Up"),
                ("Reply to the one above", "Ctrl Up"),
                ("Reply to the one below", "Ctrl Down"),
            ],
        ),
        (
            "Writing",
            vec![
                ("New line", "Shift Enter"),
                ("Bold", "@B"),
                ("Italic", "@I"),
                ("Code", "@^M"),
                ("Strikethrough", "@^X"),
                ("Spoiler", "@^P"),
                ("Link", "@^K"),
            ],
        ),
    ];
    let p = theme().palette();
    let cards: Vec<Element> = groups
        .into_iter()
        .map(|(title, keys)| {
            let rows: Vec<Element> = keys
                .into_iter()
                .map(|(what, keys)| {
                    rsx! {
                        Grid {
                            key: what,
                            column_definitions: "*,Auto",
                            margin: (14.0, 7.0),
                            min_height: 26.0,
                            { line(what, Font::BODY, p.text_primary) }
                            Border {
                                Grid.column: 1,
                                corner_radius: Radius::CONTROL,
                                padding: (8.0, 3.0),
                                background: color(p.part_in),
                                { line(key_names(keys, apple), Font::CAPTION + 0.5, p.text_secondary) }
                            }
                        }
                    }
                })
                .collect();
            rsx! { Card { key: title, title, StackPanel { margin: (0.0, 4.0), { in_order(rows) } } } }
        })
        .collect();
    rsx! { Page { title: "Shortcuts", back: back(), StackPanel { { in_order(cards) } } } }
}

/// The keys as the system writes them: `@` is the key for commands, `^` is Shift.
fn key_names(keys: &str, apple: bool) -> String {
    let (command, shift) = if apple { ("\u{2318}", "\u{21E7}") } else { ("Ctrl+", "Shift+") };
    let named = keys.replace('@', command).replace('^', shift);
    if apple {
        named.replace("Alt ", "\u{2325}").replace("Shift ", shift).replace("Ctrl ", "\u{2303}").replace("Down", "\u{2193}").replace("Up", "\u{2191}")
    } else {
        named.replace("Alt ", "Alt+").replace("Shift ", "Shift+").replace("Ctrl ", "Ctrl+")
    }
}

fn back() -> Option<Act> {
    Some(act(|| ui().pop_left()))
}

fn open(section: Section) -> Act {
    act(move || ui().push_left(LeftPage::Settings(section)))
}

/// A switch of the settings of this device.
fn device_switch(title: &str, below: &str, read: fn(&Settings) -> bool, write: fn(&mut Settings, bool)) -> Element {
    let on = client().settings.with(read);
    rsx! {
        SwitchRow {
            title: title.to_string(),
            below: below.to_string(),
            on,
            change: Rc::new(move |on: bool| client().set(|settings| write(settings, on))) as Rc<dyn Fn(bool)>,
        }
    }
}

#[component(rerender)]
fn MainPage() -> Element {
    let p = theme().palette();
    let (name, second) = client().read(Part::CHATS, |store| {
        let user = store.self_user();
        let name = user.map(User::name).unwrap_or_default();
        let second = user.map(|user| match user.username.is_empty() {
            true => format!("+{}", user.phone),
            false => format!("@{}", user.username),
        });
        (name, second.unwrap_or_default())
    });
    let demo = client().mode.get() == Mode::Demo;
    let language = client().settings.with(|settings| language_name(&settings.translate_to));
    let keyboard = client().settings.with(|settings| settings.keyboard);
    let leave = act(move || {
        let (title, text, yes) = match demo {
            true => ("Leave demo", "You will return to the login screen.", "Leave"),
            false => ("Log out", "Your account and messages will be removed from this device. They stay on Telegram.", "Log out"),
        };
        ui().ask(title, text, yes, !demo, || client().sign_out());
    });
    rsx! {
        Page {
            title: "Settings",
            back: back(),
            StackPanel {
                Button {
                    class: "row",
                    corner_radius: Radius::SURFACE,
                    margin: (0.0, 0.0, 0.0, 14.0),
                    on_click: { let open = open(Section::Profile); move |_| open() },
                    Grid {
                        column_definitions: "Auto,*,Auto",
                        margin: (8.0, 8.0),
                        PeerFace { peer: PeerId::user(client().me()), size: 64.0, own: true }
                        StackPanel {
                            Grid.column: 1,
                            margin: (14.0, 0.0),
                            spacing: 3.0,
                            vertical_alignment: VerticalAlignment::Center,
                            { strong(name, Font::TITLE + 1.0, p.text_primary) }
                            { line(second, Font::BODY - 0.5, p.text_secondary) }
                        }
                        Decorator { Grid.column: 2, Icon { path: icons::RIGHT, size: 16.0, color: p.text_tertiary } }
                    }
                }
                Card {
                    StackPanel {
                        LinkRow { icon: icons::BELL, title: "Notifications and sounds", leads: true, press: open(Section::Notifications) }
                        LinkRow { icon: icons::LOCK, title: "Privacy", leads: true, press: open(Section::Privacy) }
                        LinkRow { icon: icons::DOWNLOAD, title: "Data and storage", leads: true, press: open(Section::Data) }
                        LinkRow { icon: icons::PALETTE, title: "Appearance", leads: true, press: open(Section::Appearance) }
                        LinkRow { icon: icons::KEYBOARD, title: "On-screen keyboard", value: if keyboard { "On" } else { "Off" }, leads: true, press: open(Section::Keyboard) }
                        if !ui().is_phone() {
                            LinkRow { icon: icons::QUICK, title: "Shortcuts", leads: true, press: open(Section::Shortcuts) }
                        }
                        LinkRow { icon: icons::LANGUAGE, title: "Translate to", value: language, leads: true, press: open(Section::Language) }
                    }
                }
                Card {
                    StackPanel {
                        LinkRow { icon: icons::CAMERA, title: "My stories", leads: true, press: open(Section::Stories) }
                        LinkRow { icon: icons::FOLDER, title: "Folders", leads: true, press: open(Section::Folders) }
                        LinkRow { icon: icons::STICKER, title: "Stickers", leads: true, press: open(Section::Stickers) }
                        LinkRow { icon: icons::DEVICES, title: "Devices", leads: true, press: open(Section::Sessions) }
                    }
                }
                Card {
                    StackPanel {
                        LinkRow { icon: icons::INFO, title: "About FerroGram", leads: true, press: open(Section::About) }
                        LinkRow { icon: icons::EXIT, title: if demo { "Leave demo" } else { "Log out" }, danger: !demo, press: leave }
                    }
                }
            }
        }
    }
}

// ---- The account ----------------------------------------------------------------------------

#[component(rerender)]
fn ProfilePage() -> Element {
    let p = theme().palette();
    let user = client().read(Part::CHATS, |store| store.self_user().cloned()).unwrap_or_default();
    let first = use_signal(|| user.first_name.clone());
    let last = use_signal(|| user.last_name.clone());
    let bio = use_signal(|| user.bio.clone());
    let username = use_signal(|| user.username.clone());
    let photo = use_signal(|| None::<PickedFile>);
    let verdict = use_signal(|| None::<Result<(), String>>);
    let has_photo = user.photo.is_some();
    let old = user.username.clone();
    use_effect_with(username.get(), {
        let old = old.clone();
        move |name: &String| {
            let name = name.trim().trim_start_matches('@').to_string();
            verdict.set(None);
            if name.is_empty() || name == old {
                return;
            }
            ferrogram_client::host::after(Duration::from_millis(400), move || {
                if username.is_alive() && username.with_untracked(|now| now.trim().trim_start_matches('@') == name) {
                    client().check_username(&name, move |result| {
                        if verdict.is_alive() {
                            verdict.set(Some(result));
                        }
                    });
                }
            });
        }
    });
    let (note, ink) = match verdict.get() {
        Some(Ok(())) => ("This username is available.".to_string(), p.success),
        Some(Err(error)) => (error, p.danger),
        None => ("People can find you by your username without knowing your phone number.".to_string(), p.text_secondary),
    };
    let phone = if user.phone.is_empty() { String::new() } else { format!("+{}", user.phone) };
    let before = (user.first_name.clone(), user.last_name.clone(), user.bio.clone());
    let save = act(move || {
        let now = (first.get_untracked().trim().to_string(), last.get_untracked().trim().to_string(), bio.get_untracked().trim().to_string());
        if now != before && !now.0.is_empty() {
            client().update_profile(&now.0, &now.1, &now.2);
        }
        let name = username.get_untracked().trim().trim_start_matches('@').to_string();
        if name != old {
            client().set_username(&name);
        }
        if let Some(photo) = photo.get_untracked() {
            client().set_profile_photo(photo);
        }
        ui().pop_left();
    });
    rsx! {
        Page {
            title: "Profile",
            back: back(),
            StackPanel {
                spacing: 14.0,
                PhotoButton { file: photo, size: 100.0, face: Some(own_face()) }
                if has_photo {
                    Decorator {
                        horizontal_alignment: HorizontalAlignment::Center,
                        WordButton { text: "Remove photo", look: "link", press: act(|| client().delete_profile_photo()) }
                    }
                }
                Field { value: first, label: "First name", most: 64 }
                Field { value: last, label: "Last name", most: 64 }
                Field { value: bio, label: "Bio", tall: true, most: 70 }
                StackPanel {
                    spacing: 5.0,
                    Field { value: username, label: "Username", hint: "username", most: 32 }
                    { words(note, Font::CAPTION, ink) }
                }
                if !phone.is_empty() {
                    Card { LinkRow { icon: icons::PHONE, title: "Phone number", value: phone.clone(), press: act(move || client().copy(&phone, "The phone number")) } }
                }
                WordButton { text: "Save", wide: true, enabled: first.with(|name| !name.trim().is_empty()), press: save }
            }
        }
    }
}

// ---- Privacy --------------------------------------------------------------------------------

/// The times after which an unused account ends, in days.
const AWAY: [i32; 6] = [30, 90, 180, 365, 548, 730];

fn away(days: i32) -> String {
    match days {
        ..=0 => String::new(),
        1..=45 => "1 month".into(),
        days => format!("{} months", ((days as f64) / 30.42).round() as i32),
    }
}

#[component(rerender)]
fn PrivacyPage() -> Element {
    use_hook(|| {
        client().load_privacy();
        client().load_blocked();
        client().load_sites();
        client().load_timers();
        client().load_global_privacy();
    });
    let (rules, blocked, sites) = client().read(Part::ACCOUNT, |store| (store.privacy.clone(), store.blocked.len(), store.sites.len()));
    let (days, period) = client().read(Part::ACCOUNT, |store| (store.account_days, store.new_chats_delete));
    let passcode = client().has_passcode();
    let global = client().read(Part::ACCOUNT, |store| store.global_privacy);
    let timers: NodeRef<ferroui_controls::StackPanel> = use_hook(NodeRef::new);
    let choose = move |entries: Vec<Entry>| {
        if let Some(timers) = timers.get() {
            show_menu(&timers.upcast(), true, entries);
        }
    };
    let target: NodeRef<ferroui_controls::StackPanel> = use_hook(NodeRef::new);
    let rows: Vec<Element> = PrivacyKey::ALL
        .into_iter()
        .map(|key| {
            let rule = rules.get(&key).copied().unwrap_or_default();
            rsx! {
                LinkRow {
                    key: key.label(),
                    icon: "",
                    title: key.label(),
                    value: rule.label(),
                    press: act(move || {
                        let entries = PrivacyRule::ALL
                            .into_iter()
                            .map(|known| check(known.label(), known == rule, move || client().set_privacy(key, known)))
                            .collect();
                        if let Some(target) = target.get() {
                            show_menu(&target.upcast(), true, entries);
                        }
                    }),
                }
            }
        })
        .collect();
    rsx! {
        Page {
            title: "Privacy",
            back: back(),
            StackPanel {
                Card {
                    title: "Who can see my info",
                    StackPanel { node_ref(target), { in_order(rows) } }
                }
                Card {
                    StackPanel {
                        LinkRow { icon: icons::BLOCK, title: "Blocked users", value: blocked.to_string(), leads: true, press: open(Section::Blocked) }
                        LinkRow { icon: icons::LOCK, title: "Passcode", value: if passcode { "On" } else { "Off" }, leads: true, press: open(Section::Passcode) }
                        LinkRow { icon: icons::KEY, title: "Two-step verification", leads: true, press: open(Section::Password) }
                        LinkRow { icon: icons::DEVICES, title: "Devices", leads: true, press: open(Section::Sessions) }
                        if sites > 0 {
                            LinkRow { icon: icons::GLOBE, title: "Connected websites", value: sites.to_string(), leads: true, press: open(Section::Sites) }
                        }
                    }
                }
                Card {
                    StackPanel {
                        SwitchRow {
                            title: "Hide when I read",
                            below: "Others don't see the time at which you read their messages",
                            on: global.hide_read,
                            change: Rc::new(move |on| client().set_global_privacy(GlobalPrivacy { hide_read: on, ..global })) as Rc<dyn Fn(bool)>,
                        }
                        SwitchRow {
                            title: "Archive chats with strangers",
                            below: "New chats with people who are not your contacts are muted and go to the archive",
                            on: global.archive_new,
                            change: Rc::new(move |on| client().set_global_privacy(GlobalPrivacy { archive_new: on, ..global })) as Rc<dyn Fn(bool)>,
                        }
                        SwitchRow {
                            title: "Keep archived chats archived",
                            below: "They stay in the archive when a message comes, even if they are not muted",
                            on: global.keep_unmuted,
                            change: Rc::new(move |on| client().set_global_privacy(GlobalPrivacy { keep_unmuted: on, ..global })) as Rc<dyn Fn(bool)>,
                        }
                        SwitchRow {
                            title: "Also those in folders",
                            on: global.keep_unmuted || global.keep_in_folders,
                            enabled: !global.keep_unmuted,
                            change: Rc::new(move |on| client().set_global_privacy(GlobalPrivacy { keep_in_folders: on, ..global })) as Rc<dyn Fn(bool)>,
                        }
                    }
                }
                Card {
                    note: "An account that is not used for this time is deleted with its messages and contacts.",
                    StackPanel {
                        node_ref(timers),
                        LinkRow {
                            icon: icons::CLOCK,
                            title: "Auto-delete in new chats",
                            value: crate::info::period(period),
                            press: act(move || choose(
                                [0, 86_400, 604_800, 2_678_400]
                                    .into_iter()
                                    .map(|known| check(crate::info::period(known), known == period, move || client().set_new_chats_delete(known)))
                                    .collect(),
                            )),
                        }
                        LinkRow {
                            icon: icons::TRASH,
                            title: "Delete unused account",
                            value: away(days),
                            press: act(move || choose(
                                AWAY.into_iter().map(|known| check(away(known), away(known) == away(days), move || client().set_account_days(known))).collect(),
                            )),
                        }
                    }
                }
            }
        }
    }
}

#[component(rerender)]
fn BlockedPage() -> Element {
    let blocked: Vec<PeerId> = client().read(Part::ACCOUNT, |store| store.blocked.iter().map(|id| PeerId::user(*id)).collect());
    let empty = blocked.is_empty();
    rsx! {
        Page {
            title: "Blocked users",
            back: back(),
            if empty {
                Empty { icon: icons::BLOCK, title: "No blocked users", text: "Blocked users can't message you. You can block someone from their chat menu." }
            } else {
                Card {
                    note: "Press a user to unblock them.",
                    StackPanel {
                        for peer in blocked {
                            PeerRow {
                                key: peer.0,
                                peer,
                                press: PeerAction(Rc::new(|peer| {
                                    let text = format!("{} will be able to message you again.", client().chat_title(peer));
                                    ui().ask("Unblock", &text, "Unblock", false, move || client().block(peer, false));
                                })),
                            }
                        }
                    }
                }
            }
        }
    }
}

// ---- Data -----------------------------------------------------------------------------------

fn language_name(code: &str) -> String {
    LANGUAGES.iter().find(|(known, _)| *known == code).map_or(code, |(_, name)| name).to_string()
}

/// The language messages are translated to.
#[component(rerender)]
fn LanguagePage() -> Element {
    let now = client().settings.with(|settings| settings.translate_to.clone());
    let rows: Vec<Element> = LANGUAGES
        .into_iter()
        .map(|(code, name)| {
            let chosen = now == code;
            rsx! { ChoiceRow { key: code, title: name, chosen, press: act(move || client().set(|settings| settings.translate_to = code.to_string())) } }
        })
        .collect();
    rsx! {
        Page {
            title: "Translate to",
            back: back(),
            Card {
                note: "To translate a message, right-click or hold it and choose Translate. Telegram translates it.",
                StackPanel { { in_order(rows) } }
            }
        }
    }
}

// ---- The on-screen keyboard -----------------------------------------------------------------

#[component(rerender)]
fn KeyboardPage() -> Element {
    let p = theme().palette();
    let on = client().settings.with(|settings| settings.keyboard);
    let sample = use_signal(String::new);
    let all = use_signal(|| false);
    let look = on.then(keyboard::look).flatten();
    let switches = |list: &[(&'static str, &'static str, keyboard::Switch)]| {
        let rows: Vec<Element> = list
            .iter()
            .map(|(title, below, switch)| {
                let switch = *switch;
                rsx! {
                    SwitchRow {
                        key: *title,
                        title: title.to_string(),
                        below: below.to_string(),
                        on: look.as_ref().is_some_and(|look| look.has(switch)),
                        change: Rc::new(move |on: bool| keyboard::turn(switch, on)) as Rc<dyn Fn(bool)>,
                    }
                }
            })
            .collect();
        in_order(rows)
    };
    use keyboard::Switch;
    let layout = switches(&[
        ("Number row", "", Switch::Numbers),
        ("Floating", "Drag it by its handle to where it is in nobody's way", Switch::Floats),
        ("In two halves", "For two thumbs on a wide window", Switch::Split),
        ("Show the pressed key", "", Switch::Preview),
    ]);
    let typing = switches(&[
        ("Suggestions", "", Switch::Suggestions),
        ("Correct words", "", Switch::Corrections),
        ("Capital letters", "At the start of a sentence", Switch::Capitals),
        ("Swipe over the letters", "Write a word without lifting the finger", Switch::Glide),
    ]);
    let languages: Vec<Element> = look
        .as_ref()
        .map(|look| look.languages.clone())
        .unwrap_or_default()
        .into_iter()
        .filter(|language| language.chosen || all.get())
        .map(|language| {
            let id = language.id.clone();
            rsx! {
                ChoiceRow {
                    key: language.id.clone(),
                    title: language.name,
                    below: language.layout,
                    chosen: language.chosen,
                    press: act(move || keyboard::turn_language(&id)),
                }
            }
        })
        .collect();
    let size = look.as_ref().map_or(1.0, |look| look.size);
    rsx! {
        Page {
            title: "Keyboard",
            back: back(),
            StackPanel {
                Card {
                    note: "It opens when you write, and types into the field you are in. Hold a key for more letters.",
                    { device_switch("On-screen keyboard", "", |s| s.keyboard, |s, on| s.keyboard = on) }
                }
                if on {
                    Card { Border { padding: (14.0, 12.0), Field { value: sample, hint: "Try it here" } } }
                    Card { title: "Layout", StackPanel { { layout } } }
                    Card {
                        title: "Size",
                        Grid {
                            column_definitions: "Auto,*,Auto",
                            margin: (14.0, 12.0),
                            { line("Small", Font::CAPTION, p.text_secondary) }
                            Slider {
                                Grid.column: 1,
                                margin: (12.0, 0.0),
                                minimum: 0.7,
                                maximum: 1.4,
                                tick_frequency: 0.05,
                                is_snap_to_tick_enabled: true,
                                value: size,
                                on_value_changed: move |e| keyboard::set_size(e.new_value()),
                            }
                            { line("Large", Font::CAPTION, p.text_secondary).grid_column(2) }
                        }
                    }
                    Card { title: "Typing", StackPanel { { typing } } }
                    Card {
                        title: "Languages",
                        note: "With more than one, the key with the globe goes to the next.",
                        StackPanel {
                            { in_order(languages) }
                            if !all.get() {
                                LinkRow { icon: icons::PLUS, title: "Add a language", press: act(move || all.set(true)) }
                            }
                        }
                    }
                }
            }
        }
    }
}

// ---- The second password --------------------------------------------------------------------

#[component(rerender)]
fn PasswordPage() -> Element {
    let p = theme().palette();
    let known = use_signal(|| None::<Result<PasswordState, String>>);
    let load = move || {
        client().password_state(move |state| {
            if known.is_alive() {
                known.set(Some(state));
            }
        });
    };
    use_hook(load);
    let (current, first, second) = (use_signal(String::new), use_signal(String::new), use_signal(String::new));
    let (hint, email, code) = (use_signal(String::new), use_signal(String::new), use_signal(String::new));
    let error = use_signal(String::new);
    let busy = use_signal(|| false);
    // What follows an answer: a word about it, or what went wrong.
    let after = move |done: &'static str, result: Result<(), String>| {
        if !busy.is_alive() {
            return;
        }
        busy.set(false);
        match result {
            Ok(()) => {
                for field in [current, first, second, hint, email, code] {
                    field.set(String::new());
                }
                error.set(String::new());
                client().say(done);
                load();
            }
            Err(text) => error.set(text),
        }
    };
    let state = match known.get() {
        Some(Ok(state)) => state,
        Some(Err(text)) => return rsx! { Page { title: "Two-step verification", back: back(), Empty { icon: icons::WARNING, title: "Not available", text } } },
        None => return rsx! { Page { title: "Two-step verification", back: back(), Decorator { height: 200.0, Spinner {} } } },
    };
    let set = state.set;
    let save = act(move || {
        let (new, again) = (first.get_untracked(), second.get_untracked());
        if new.is_empty() {
            return error.set("Enter a new password.".into());
        }
        if new != again {
            return error.set("The passwords are not the same.".into());
        }
        if new == hint.get_untracked().trim() {
            return error.set("The hint must not be the password.".into());
        }
        busy.set(true);
        let done = if set { "Your password was changed." } else { "Your password was set." };
        client().set_password(&current.get_untracked(), &new, &hint.get_untracked(), &email.get_untracked(), move |result| after(done, result));
    });
    let remove = act(move || {
        if current.with_untracked(String::is_empty) {
            return error.set("Enter your current password first.".into());
        }
        ui().ask("Turn two-step verification off?", "A code will be enough to sign in to your account.", "Turn off", true, move || {
            busy.set(true);
            client().set_password(&current.get_untracked(), "", "", "", move |result| after("Two-step verification is off.", result));
        });
    });
    let confirm = act(move || {
        busy.set(true);
        client().confirm_password_email(&code.get_untracked(), move |result| after("Your password is active.", result));
    });
    let give_up = act(move || client().cancel_password_email(move |result| after("The setup was cancelled.", result)));
    let (problem, free) = (error.get(), !busy.get());
    if !state.unconfirmed.is_empty() {
        let text = format!("Enter the code that was sent to {}.", state.unconfirmed);
        return rsx! {
            Page {
                title: "Two-step verification",
                back: back(),
                StackPanel {
                    spacing: 14.0,
                    { words(text, Font::BODY, p.text_primary) }
                    Field { value: code, label: "Code", most: 12, enter: Some(confirm.clone()) }
                    if !problem.is_empty() {
                        { words(problem, Font::BODY - 0.5, p.danger) }
                    }
                    WordButton { text: "Confirm", wide: true, enabled: free && code.with(|code| !code.trim().is_empty()), press: confirm }
                    WordButton { text: "Cancel the setup", look: "link", press: give_up }
                }
            }
        };
    }
    let about = match (set, state.hint.is_empty()) {
        (false, _) => "A password that is asked for when you sign in on a new device, in addition to the code.".to_string(),
        (true, true) => "Two-step verification is on.".to_string(),
        (true, false) => format!("Two-step verification is on. Your hint: {}", state.hint),
    };
    let recovery = if state.recovery { "New recovery email (optional)" } else { "Recovery email (optional)" };
    rsx! {
        Page {
            title: "Two-step verification",
            back: back(),
            StackPanel {
                spacing: 14.0,
                { words(about, Font::BODY, p.text_secondary) }
                if set {
                    Field { value: current, label: "Current password", kind: Some(Asked::Password), secret: true }
                }
                Field { value: first, label: "New password", kind: Some(Asked::NewPassword), secret: true }
                Field { value: second, label: "New password again", kind: Some(Asked::NewPassword), secret: true }
                Field { value: hint, label: "Hint (optional)", most: 255 }
                StackPanel {
                    spacing: 5.0,
                    Field { value: email, label: recovery }
                    { words("You need it to get into your account when you forget the password.", Font::CAPTION, p.text_secondary) }
                }
                if !problem.is_empty() {
                    { words(problem, Font::BODY - 0.5, p.danger) }
                }
                WordButton { text: if set { "Change password" } else { "Set password" }, wide: true, enabled: free, press: save }
                if set {
                    WordButton { text: "Turn off", look: "link", enabled: free, press: remove }
                }
            }
        }
    }
}

// ---- Data -----------------------------------------------------------------------------------

#[component(rerender)]
fn DataPage() -> Element {
    const SIZES: [(i32, &str); 5] = [(0, "Never"), (1, "Up to 1 MB"), (5, "Up to 5 MB"), (20, "Up to 20 MB"), (100, "Up to 100 MB")];
    let most = client().settings.with(|settings| settings.load_files_mb);
    let sizes: Vec<Element> = SIZES
        .into_iter()
        .map(|(size, title)| {
            rsx! {
                ChoiceRow { key: title, title, chosen: most == size, press: act(move || client().set(|settings| settings.load_files_mb = size)) }
            }
        })
        .collect();
    let (used, kept) = client().files.size();
    rsx! {
        Page {
            title: "Data and storage",
            back: back(),
            StackPanel {
                Card {
                    { device_switch("Download photos automatically", "", |s| s.load_photos, |s, on| s.load_photos = on) }
                }
                Card { title: "Download files automatically", StackPanel { { in_order(sizes) } } }
                Card {
                    title: "Storage",
                    note: "Downloaded files are cached on this device. They stay in the Telegram cloud and can be downloaded again.",
                    StackPanel {
                        LinkRow { icon: icons::FILE, title: "Cache size", value: format!("{} in {} files", time::file_size(used as i64), kept), press: act(|| {}) }
                        LinkRow {
                            icon: icons::TRASH,
                            title: "Clear cache",
                            press: act(|| ui().ask("Clear the cache?", "Files stay in the Telegram cloud and are downloaded again when you open them.", "Clear", false, || {
                                host().cache_clear();
                                client().say("The cache was cleared.");
                            })),
                        }
                    }
                }
            }
        }
    }
}

// ---- Appearance -----------------------------------------------------------------------------

/// A small picture of a chat in a theme.
#[component(rerender)]
fn ThemeTile(title: &'static str, dark: Option<bool>, chosen: bool, press: Act) -> Element {
    let theme = theme();
    let p = theme.palette();
    let looks: Vec<Theme> = match dark {
        Some(dark) => vec![Theme { dark, ..theme }],
        None => vec![Theme { dark: false, ..theme }, Theme { dark: true, ..theme }],
    };
    let halves = looks.len() as i32;
    let parts: Vec<Element> = looks
        .into_iter()
        .map(|look| {
            let q = look.palette();
            let bar = |argb: u32, side: HorizontalAlignment, width: f64| {
                border().background(color(argb)).corner_radius(5.0).height(12.0).width(width).horizontal_alignment(side)
            };
            rsx! {
                Border {
                    background: color(q.wallpaper_top),
                    StackPanel {
                        margin: (7.0, 0.0),
                        spacing: 5.0,
                        vertical_alignment: VerticalAlignment::Center,
                        { bar(q.bubble_in_bg, HorizontalAlignment::Left, if halves == 1 { 46.0 } else { 24.0 }) }
                        { bar(q.bubble_out_bg, HorizontalAlignment::Right, if halves == 1 { 54.0 } else { 26.0 }) }
                        { bar(q.bubble_in_bg, HorizontalAlignment::Left, if halves == 1 { 34.0 } else { 18.0 }) }
                    }
                }
            }
        })
        .collect();
    rsx! {
        Button {
            class: "veil",
            horizontal_alignment: HorizontalAlignment::Stretch,
            horizontal_content_alignment: HorizontalAlignment::Stretch,
            on_click: move |_| press(),
            StackPanel {
                spacing: 6.0,
                Border {
                    height: 72.0,
                    corner_radius: Radius::SURFACE,
                    clip_to_bounds: true,
                    border_thickness: 2.0,
                    border_brush: color(if chosen { p.accent } else { p.border_subtle }),
                    UniformGrid { rows: 1, columns: halves, { in_order(parts) } }
                }
                { line(title, Font::CAPTION + 0.5, if chosen { p.accent_light } else { p.text_secondary }).horizontal_alignment(HorizontalAlignment::Center) }
            }
        }
    }
}

#[component(rerender)]
fn AppearancePage() -> Element {
    let theme = theme();
    let p = theme.palette();
    let now = client().settings.get();
    let choose = |choice: ThemeChoice| act(move || client().set(|settings| settings.theme = choice));
    let accents: Vec<Element> = (0..ACCENTS.len())
        .map(|index| {
            let tint = theme.accent_color(index);
            let chosen = now.accent == index;
            rsx! {
                Button {
                    key: index as i64,
                    class: "veil",
                    width: 36.0,
                    height: 36.0,
                    corner_radius: 18.0,
                    ToolTip.tip: ACCENTS[index].name,
                    AutomationProperties.name: ACCENTS[index].name,
                    on_click: move |_| client().set(|settings| settings.accent = index),
                    Border {
                        width: 36.0,
                        height: 36.0,
                        corner_radius: 18.0,
                        border_thickness: 2.0,
                        border_brush: color(if chosen { tint } else { 0 }),
                        Border {
                            width: 26.0,
                            height: 26.0,
                            corner_radius: 13.0,
                            background: color(tint),
                            if chosen {
                                Icon { path: icons::CHECK, size: 15.0, color: 0xFFFFFFFF }
                            }
                        }
                    }
                }
            }
        })
        .collect();
    let wallpapers: Vec<Element> = (0..WALLPAPERS.len())
        .map(|index| {
            let chosen = now.wallpaper == index;
            rsx! {
                Button {
                    key: index as i64,
                    class: "veil",
                    corner_radius: Radius::SURFACE,
                    ToolTip.tip: WALLPAPERS[index].name,
                    AutomationProperties.name: WALLPAPERS[index].name,
                    horizontal_alignment: HorizontalAlignment::Stretch,
                    horizontal_content_alignment: HorizontalAlignment::Stretch,
                    on_click: move |_| client().set(|settings| settings.wallpaper = index),
                    Border {
                        height: 78.0,
                        corner_radius: Radius::SURFACE,
                        clip_to_bounds: true,
                        border_thickness: 2.0,
                        border_brush: color(if chosen { p.accent } else { p.border_subtle }),
                        ferrogram_controls::Wallpaper { theme: Theme { strong: false, ..theme.with_wallpaper(index) } }
                    }
                }
            }
        })
        .collect();
    let moves = now.motion;
    let amounts: Vec<Element> = [
        (Motion::System, "Like the system"),
        (Motion::Full, "Full"),
        (Motion::Calm, "Calm: things fade and nothing moves"),
        (Motion::Off, "Off"),
    ]
    .into_iter()
    .map(|(amount, title)| rsx! { ChoiceRow { key: title, title, chosen: moves == amount, press: act(move || client().set(|settings| settings.motion = amount)) } })
    .collect();
    let contrasts: Vec<Element> = [(Contrast::System, "Like the system"), (Contrast::Usual, "Usual"), (Contrast::More, "More")]
        .into_iter()
        .map(|(contrast, title)| rsx! { ChoiceRow { key: title, title, chosen: now.contrast == contrast, press: act(move || client().set(|settings| settings.contrast = contrast)) } })
        .collect();
    let sizes: Vec<Element> = [(100, "Usual"), (115, "Large"), (130, "Larger"), (150, "Largest")]
        .into_iter()
        .map(|(size, title)| rsx! { ChoiceRow { key: title, title, chosen: now.interface_size == size, press: act(move || client().set(|settings| settings.interface_size = size)) } })
        .collect();
    let size = now.text_size;
    let sample_look = TextLook::bubble(theme, size as f64, false);
    rsx! {
        Page {
            title: "Appearance",
            back: back(),
            StackPanel {
                Card {
                    title: "Theme",
                    UniformGrid {
                        rows: 1,
                        columns: 3,
                        column_spacing: 10.0,
                        margin: 12.0,
                        ThemeTile { title: "System", dark: None, chosen: now.theme == ThemeChoice::System, press: choose(ThemeChoice::System) }
                        ThemeTile { title: "Light", dark: Some(false), chosen: now.theme == ThemeChoice::Light, press: choose(ThemeChoice::Light) }
                        ThemeTile { title: "Dark", dark: Some(true), chosen: now.theme == ThemeChoice::Dark, press: choose(ThemeChoice::Dark) }
                    }
                }
                Card {
                    title: "Accent color",
                    StackPanel { orientation: Orientation::Horizontal, spacing: 8.0, margin: 12.0, { in_order(accents) } }
                }
                Card {
                    title: "Chat background",
                    note: if theme.strong { "With more contrast the background is plain." } else { "" },
                    UniformGrid { columns: 3, column_spacing: 10.0, row_spacing: 10.0, margin: 12.0, { in_order(wallpapers) } }
                }
                Card { title: "Contrast", StackPanel { { in_order(contrasts) } } }
                Card {
                    title: "Size of all text",
                    note: "It comes on top of the text size of the system.",
                    StackPanel { { in_order(sizes) } }
                }
                Card { title: "Animations", StackPanel { { in_order(amounts) } } }
                if cfg!(any(target_os = "macos", target_os = "ios", target_os = "android")) {
                    Card {
                        title: "Menus and questions",
                        { device_switch("Of the system", "What has pictures or choices in it stays drawn by the app", |settings| settings.system_menus, |settings, on| settings.system_menus = on) }
                    }
                }
                Card {
                    title: "Message text size",
                    StackPanel {
                        margin: (14.0, 12.0),
                        spacing: 10.0,
                        Border {
                            background: color(p.bubble_in_bg),
                            border_brush: color(p.border_subtle),
                            border_thickness: 1.0,
                            corner_radius: (14.0, 14.0, 14.0, 4.0),
                            padding: (11.0, 7.0),
                            horizontal_alignment: HorizontalAlignment::Left,
                            FormattedText {
                                body: ferrogram_core::text::parse_markup("This is how messages look. **Bold**, __italic__ and `code`."),
                                look: sample_look,
                                find: String::new(),
                            }
                        }
                        Grid {
                            column_definitions: "Auto,*,Auto",
                            { line("A", 12.0, p.text_secondary) }
                            Slider {
                                Grid.column: 1,
                                margin: (12.0, 0.0),
                                minimum: 12.0,
                                maximum: 20.0,
                                tick_frequency: 1.0,
                                is_snap_to_tick_enabled: true,
                                value: size as f64,
                                on_value_changed: move |e| {
                                    let size = e.new_value().round() as i32;
                                    if client().settings.with_untracked(|settings| settings.text_size) != size {
                                        client().set(|settings| settings.text_size = size);
                                    }
                                },
                            }
                            { line("A", 20.0, p.text_secondary).grid_column(2) }
                        }
                    }
                }
                Card {
                    title: "Keyboard",
                    StackPanel {
                        { device_switch("Send with Enter", "Use Shift+Enter for a new line", |s| s.enter_sends, |s, on| s.enter_sends = on) }
                    }
                }
                Card {
                    title: "Stickers and GIFs",
                    StackPanel {
                        { device_switch("Play animated stickers", "Otherwise they show their still picture", |s| s.move_stickers, |s, on| s.move_stickers = on) }
                        { device_switch("Play GIFs and video messages in the chat", "Without sound, and only while they can be seen", |s| s.play_gifs, |s, on| s.play_gifs = on) }
                    }
                }
                PanelsCard {}
            }
        }
    }
}

/// Where the side panels are.
#[component(rerender)]
fn PanelsCard() -> Element {
    let now = client().settings.with(|settings| (settings.chats_panel, settings.info_panel));
    let target: NodeRef<ferroui_controls::StackPanel> = use_hook(NodeRef::new);
    let word = |place: PanelPlace| match place {
        PanelPlace::Pinned => "Pinned",
        PanelPlace::AutoHide => "Auto-hide",
        PanelPlace::Hidden => "Hidden",
    };
    let choose = move |left: bool, now: PanelPlace| {
        act(move || {
            let entries = [PanelPlace::Pinned, PanelPlace::AutoHide, PanelPlace::Hidden]
                .into_iter()
                .map(|place| {
                    check(word(place), place == now, move || if left { ui().place_chats(place) } else { ui().place_info(place) })
                })
                .collect();
            if let Some(target) = target.get() {
                show_menu(&target.upcast(), true, entries);
            }
        })
    };
    rsx! {
        Card {
            title: "Panels",
            note: "Pinned panels stay beside the chat. Auto-hide leaves a narrow strip at the edge that opens the panel over the chat. Hidden panels open from the buttons above the chat.",
            StackPanel {
                node_ref(target),
                LinkRow { icon: icons::PANEL_LEFT, title: "Chats", value: word(now.0), press: choose(true, now.0) }
                LinkRow { icon: icons::PANEL_RIGHT, title: "Information", value: word(now.1), press: choose(false, now.1) }
            }
        }
    }
}

// ---- Folders --------------------------------------------------------------------------------

#[component(rerender)]
fn FoldersPage() -> Element {
    let p = theme().palette();
    let folders = client().read(Part::ACCOUNT, |store| store.folders.clone());
    let count = folders.len();
    let rows: Vec<Element> = folders
        .into_iter()
        .enumerate()
        .map(|(at, folder)| {
            let id = folder.id;
            let chats = client().read(Part::CHATS, |store| store.chat_list(id, time::now()).len());
            rsx! {
                Grid {
                    key: id as i64,
                    column_definitions: "*,Auto,Auto",
                    LinkRow { icon: icons::FOLDER, title: folder.title.clone(), value: format!("{chats} chats"), press: act(move || ui().push_left(LeftPage::Folder(id))) }
                    Decorator { Grid.column: 1, IconButton { icon: icons::UP, tip: "Move up", size: 30.0, glyph_size: 15.0, enabled: at > 0, press: act(move || client().move_folder(id, -1)) } }
                    Decorator { Grid.column: 2, margin: (0.0, 0.0, 8.0, 0.0), IconButton { icon: icons::DOWN, tip: "Move down", size: 30.0, glyph_size: 15.0, enabled: at + 1 < count, press: act(move || client().move_folder(id, 1)) } }
                }
            }
        })
        .collect();
    rsx! {
        Page {
            title: "Folders",
            back: back(),
            StackPanel {
                if count > 0 {
                    Card { StackPanel { { in_order(rows) } } }
                } else {
                    { words("Create folders for different groups of chats and switch between them from the side bar.", Font::BODY, p.text_secondary).margin((12.0, 0.0, 12.0, 14.0)) }
                }
                WordButton { text: "New folder", icon: icons::PLUS, look: "soft", wide: true, press: act(|| ui().push_left(LeftPage::Folder(0))) }
            }
        }
    }
}

/// One folder: its name, the kinds of chats and the chats it holds.
#[component(rerender)]
pub fn FolderPage(id: i32) -> Element {
    let start = client().store.borrow().folders.iter().find(|folder| folder.id == id).cloned();
    let fresh = start.is_none();
    let shared = start.as_ref().is_some_and(|folder| folder.shared);
    let foreign = start.as_ref().is_some_and(|folder| folder.shared && !folder.has_links);
    let folder = use_signal(move || start.unwrap_or_default());
    let title = use_signal(|| folder.with_untracked(|folder| folder.title.clone()));
    let query = use_signal(String::new);
    let now = folder.get();
    type Read = fn(&Folder) -> bool;
    type Write = fn(&mut Folder, bool);
    let switch = |title: &'static str, read: Read, write: Write| {
        rsx! {
            SwitchRow {
                title,
                on: read(&now),
                change: Rc::new(move |on: bool| folder.update(|folder| write(folder, on))) as Rc<dyn Fn(bool)>,
            }
        }
    };
    let kinds = vec![
        switch("Contacts", |f| f.contacts, |f, on| f.contacts = on),
        switch("Non-contacts", |f| f.non_contacts, |f, on| f.non_contacts = on),
        switch("Groups", |f| f.groups, |f, on| f.groups = on),
        switch("Channels", |f| f.channels, |f, on| f.channels = on),
        switch("Bots", |f| f.bots, |f, on| f.bots = on),
    ];
    let without = vec![
        switch("Muted", |f| f.exclude_muted, |f, on| f.exclude_muted = on),
        switch("Read", |f| f.exclude_read, |f, on| f.exclude_read = on),
        switch("Archived chats", |f| f.exclude_archived, |f, on| f.exclude_archived = on),
    ];
    let words = query.get();
    let chats: Vec<PeerId> = client().read(Part::CHATS, |store| match words.trim().is_empty() {
        true => {
            let mut list = now.include.clone();
            list.extend(store.chat_list(0, time::now()).into_iter().filter(|peer| !now.include.contains(peer)).take(30));
            list
        }
        false => store.search_peers(&words).into_iter().take(30).collect(),
    });
    let has_any = now.contacts || now.non_contacts || now.groups || now.channels || now.bots || !now.include.is_empty() || !now.pinned.is_empty();
    let save = act(move || {
        let mut folder = folder.get_untracked();
        // A link may have been made while the page was open.
        if let Some(known) = client().store.borrow().folders.iter().find(|known| known.id == id) {
            (folder.shared, folder.has_links) = (known.shared, known.has_links);
        }
        folder.title = title.get_untracked().trim().to_string();
        client().save_folder(folder);
        ui().pop_left();
    });
    let remove = act(move || {
        if foreign {
            return ui().show(Dialog::LeaveFolder(id));
        }
        ui().ask("Delete folder", "The chats in this folder will not be deleted.", "Delete", true, move || {
            client().delete_folder(id);
            if ui().folder.get_untracked() == id {
                ui().folder.set(0);
            }
            ui().pop_left();
        });
    });
    rsx! {
        Page {
            title: if fresh { "New folder" } else { "Folder" },
            back: back(),
            StackPanel {
                Decorator { margin: (0.0, 0.0, 0.0, 14.0), Field { value: title, label: "Name", focus: fresh, most: 12 } }
                if !shared {
                    Card { title: "Included chat types", StackPanel { { in_order(kinds) } } }
                    Card { title: "Excluded chats", StackPanel { { in_order(without) } } }
                }
                if !fresh {
                    crate::shared_folders::FolderLinks { folder: id }
                }
                Card {
                    title: "Included chats",
                    StackPanel {
                        Decorator { margin: 10.0, SearchField { value: query, hint: "Search chats" } }
                        for peer in chats {
                            PeerRow {
                                key: peer.0,
                                peer,
                                chosen: Some(now.include.contains(&peer) || now.pinned.contains(&peer)),
                                press: PeerAction(Rc::new(move |peer| folder.update(|folder| {
                                    if folder.include.contains(&peer) || folder.pinned.contains(&peer) {
                                        folder.include.retain(|known| *known != peer);
                                        folder.pinned.retain(|known| *known != peer);
                                    } else {
                                        folder.include.push(peer);
                                    }
                                }))),
                            }
                        }
                    }
                }
                StackPanel {
                    spacing: 8.0,
                    WordButton { text: "Save", wide: true, enabled: has_any && title.with(|title| !title.trim().is_empty()), press: save }
                    if !fresh {
                        WordButton { text: "Delete folder", look: "danger", wide: true, press: remove }
                    }
                }
            }
        }
    }
}

// ---- Devices --------------------------------------------------------------------------------

#[component(rerender)]
fn SessionsPage() -> Element {
    use_hook(|| client().load_sessions());
    let p = theme().palette();
    let now = client().minute.get();
    let sessions = client().read(Part::ACCOUNT, |store| store.sessions.clone());
    let others = sessions.iter().filter(|session| !session.current).count();
    let row = |session: ferrogram_core::Session| {
        let hash = session.hash;
        let current = session.current;
        let name = session.device.clone();
        rsx! {
            Button {
                key: hash,
                class: "row",
                corner_radius: 0.0,
                is_hit_test_visible: !current,
                focusable: !current,
                on_click: move |_| {
                    let text = format!("{name} will be logged out.");
                    ui().ask("Terminate session", &text, "Terminate", true, move || client().end_session(hash));
                },
                Grid {
                    column_definitions: "Auto,*",
                    margin: (14.0, 9.0),
                    Icon { path: icons::DEVICES, size: 22.0, color: p.accent }
                    StackPanel {
                        Grid.column: 1,
                        margin: (14.0, 0.0, 0.0, 0.0),
                        spacing: 2.0,
                        { strong(session.device.clone(), Font::BODY, p.text_primary) }
                        { line(format!("{} \u{00b7} {}", session.app, session.platform), Font::CAPTION, p.text_primary) }
                        {
                            line(
                                format!("{} \u{00b7} {}", session.location, if current { "online".to_string() } else { time::list_time(session.active, now) }),
                                Font::CAPTION,
                                p.text_secondary,
                            )
                        }
                    }
                }
            }
        }
    };
    let (mine, rest): (Vec<_>, Vec<_>) = sessions.into_iter().partition(|session| session.current);
    let waiting = mine.is_empty() && rest.is_empty();
    let mine: Vec<Element> = mine.into_iter().map(row).collect();
    let rest: Vec<Element> = rest.into_iter().map(row).collect();
    rsx! {
        Page {
            title: "Devices",
            back: back(),
            StackPanel {
                if waiting {
                    Spinner {}
                }
                if !mine.is_empty() {
                    Card { title: "This device", StackPanel { { in_order(mine) } } }
                }
                if others > 0 {
                    Card { title: "Other devices", note: "Press a device to log it out.", StackPanel { { in_order(rest) } } }
                    WordButton {
                        text: "Terminate all other sessions",
                        look: "danger",
                        wide: true,
                        press: act(|| ui().ask("Terminate all other sessions?", "Only this device will stay logged in.", "Log out", true, || client().end_other_sessions())),
                    }
                }
            }
        }
    }
}

/// The websites where the account was used to sign in.
#[component(rerender)]
fn SitesPage() -> Element {
    use_hook(|| client().load_sites());
    let p = theme().palette();
    let now = client().minute.get();
    let sites = client().read(Part::ACCOUNT, |store| store.sites.clone());
    let empty = sites.is_empty();
    let rows: Vec<Element> = sites
        .into_iter()
        .map(|site| {
            let (hash, domain) = (site.hash, site.domain.clone());
            let second = [site.bot.clone(), site.browser.clone()].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" \u{00b7} ");
            rsx! {
                Button {
                    key: hash,
                    class: "row",
                    corner_radius: 0.0,
                    on_click: move |_| {
                        let text = format!("You will be logged out of {domain}.");
                        ui().ask("Disconnect website", &text, "Disconnect", true, move || client().leave_site(Some(hash)));
                    },
                    Grid {
                        column_definitions: "Auto,*",
                        margin: (14.0, 9.0),
                        Icon { path: icons::GLOBE, size: 22.0, color: p.accent }
                        StackPanel {
                            Grid.column: 1,
                            margin: (14.0, 0.0, 0.0, 0.0),
                            spacing: 2.0,
                            { strong(site.domain.clone(), Font::BODY, p.text_primary) }
                            { line(second, Font::CAPTION, p.text_primary) }
                            { line(format!("{} \u{00b7} {}", site.location, time::list_time(site.active, now)), Font::CAPTION, p.text_secondary) }
                        }
                    }
                }
            }
        })
        .collect();
    rsx! {
        Page {
            title: "Connected websites",
            back: back(),
            StackPanel {
                if empty {
                    Empty { icon: icons::GLOBE, title: "No connected websites", text: "Websites where you log in with Telegram appear here." }
                } else {
                    Card { note: "Press a website to log out of it.", StackPanel { { in_order(rows) } } }
                    WordButton {
                        text: "Disconnect all websites",
                        look: "danger",
                        wide: true,
                        press: act(|| ui().ask("Disconnect all websites?", "You will be logged out of every website you used with Telegram.", "Disconnect", true, || client().leave_site(None))),
                    }
                }
            }
        }
    }
}

// ---- Stickers and about ---------------------------------------------------------------------

#[component(rerender)]
fn StickersPage() -> Element {
    use_hook(|| client().load_stickers());
    let p = theme().palette();
    let sets = client().read(Part::ACCOUNT, |store| store.sticker_sets.clone());
    let empty = sets.is_empty();
    let rows: Vec<Element> = sets
        .into_iter()
        .map(|set| {
            let (id, access_hash) = (set.id, set.access_hash);
            let first = set.stickers.first().cloned();
            rsx! {
                Button {
                    key: id,
                    class: "row",
                    height: 58.0,
                    corner_radius: 0.0,
                    on_click: move |_| ui().show(Dialog::Stickers { id, access_hash }),
                    Grid {
                        column_definitions: "Auto,*",
                        margin: (14.0, 0.0),
                        Border {
                            width: 40.0,
                            height: 40.0,
                            if let Some(first) = first {
                                crate::media::StickerPart { document: first, size: 38.0 }
                            } else {
                                Icon { path: icons::STICKER, size: 24.0, color: p.text_secondary }
                            }
                        }
                        StackPanel {
                            Grid.column: 1,
                            margin: (14.0, 0.0, 0.0, 0.0),
                            spacing: 2.0,
                            vertical_alignment: VerticalAlignment::Center,
                            { strong(set.title.clone(), Font::BODY, p.text_primary) }
                            { line(format!("{} stickers", set.count.max(set.stickers.len() as i32)), Font::CAPTION, p.text_secondary) }
                        }
                    }
                }
            }
        })
        .collect();
    rsx! {
        Page {
            title: "Stickers",
            back: back(),
            if empty {
                Empty { icon: icons::STICKER, title: "No sticker sets", text: "Press a sticker in a chat to add its set." }
            } else {
                Card { StackPanel { { in_order(rows) } } }
            }
        }
    }
}

#[component(rerender)]
fn AboutPage() -> Element {
    let p = theme().palette();
    let link = |icon: &'static str, title: &'static str, url: &'static str| {
        rsx! { LinkRow { icon, title, press: act(move || host().open_url(url)) } }
    };
    let links = vec![
        link(icons::CODE, "Source code", "https://github.com/FerroUI/FerroGram"),
        link(icons::WARNING, "Report a problem", "https://github.com/FerroUI/FerroGram/issues"),
        link(icons::LINK, "FerroUI", "https://ferroui.com"),
    ];
    rsx! {
        Page {
            title: "About",
            back: back(),
            StackPanel {
                StackPanel {
                    spacing: 6.0,
                    margin: (0.0, 8.0, 0.0, 18.0),
                    Border {
                        width: 76.0,
                        height: 76.0,
                        corner_radius: 22.0,
                        background: color(p.accent_fill),
                        horizontal_alignment: HorizontalAlignment::Center,
                        Icon { path: icons::PLANE, size: 42.0, color: 0xFFFFFFFF }
                    }
                    { strong("FerroGram", Font::HEADING, p.text_primary).horizontal_alignment(HorizontalAlignment::Center) }
                    { line(format!("Version {}", env!("CARGO_PKG_VERSION")), Font::CAPTION, p.text_secondary).horizontal_alignment(HorizontalAlignment::Center) }
                }
                {
                    words(
                        "An independent client for Telegram, written in Rust with FerroUI. It connects directly to Telegram with no server in between. Your keys and messages stay on this device.",
                        Font::BODY,
                        p.text_secondary,
                    )
                    .text_alignment(TextAlignment::Center)
                    .margin((10.0, 0.0, 10.0, 18.0))
                }
                Card { StackPanel { { in_order(links) } } }
                { words("FerroGram is not affiliated with Telegram. It uses the official Telegram API for third-party apps.", Font::CAPTION, p.text_tertiary).margin((12.0, 0.0)) }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::key_names;

    #[test]
    fn keys_are_named_as_the_system_does() {
        assert_eq!(key_names("@^K", false), "Ctrl+Shift+K");
        assert_eq!(key_names("Alt Down", false), "Alt+Down");
        assert_eq!(key_names("@^K", true), "\u{2318}\u{21E7}K");
        assert_eq!(key_names("Ctrl Up", true), "\u{2303}\u{2191}");
    }
}
