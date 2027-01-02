//! The notifications of one chat or topic, and the dialogs for their sound and for a mute until a date.

use super::pages::heard;
use super::*;
use crate::dialogs::{close, date_of, unix_of, MomentPicker, Sheet};
use crate::ui::ToneOf;
use ferrogram_client::host::PickKind;
use ferrogram_core::ReactionSettings;

// ---- A chat ---------------------------------------------------------------------------------

/// The settings of a chat or a topic. What it leaves open is as in the level above it.
#[component(rerender)]
pub fn PlacePage(place: NotifyPlace, #[prop(default = false)] left: bool) -> Element {
    let p = theme().palette();
    let now = client().minute.get();
    let (peer, topic) = match place {
        NotifyPlace::Chat(peer) => (peer, None),
        NotifyPlace::Topic(peer, topic) => (peer, Some(topic)),
        NotifyPlace::Scope(_) => return border().into_element(),
    };
    let (own, above, scope, name, second, topics) = client().read(Part::CHATS.and(Part::ACCOUNT), |store| {
        let scope = NotifyScope::of_peer(peer, store);
        let above = match topic {
            Some(_) => NotifyPlace::Chat(peer),
            None => NotifyPlace::Scope(scope),
        };
        let chat = store.chats.get(&peer);
        let known = chat.map(|chat| chat.topics.as_slice()).unwrap_or_default();
        let title = known.iter().find(|known| Some(known.id) == topic).map(|known| known.title.clone());
        let topics: Vec<(i32, String, String)> = match (topic, chat) {
            (None, Some(chat)) if chat.forum => {
                let state = |id| match store.notify_at(NotifyPlace::Topic(peer, id)) {
                    settings if settings.is_exception(now) => exception_words(&settings, now),
                    _ => String::new(),
                };
                known.iter().map(|known| (known.id, known.title.clone(), state(known.id))).collect()
            }
            _ => Vec::new(),
        };
        let (name, second) = match title {
            Some(title) => (title, store.title(peer)),
            None => (store.title(peer), String::new()),
        };
        (store.notify_at(place), store.notify_in(above), scope, name, second, topics)
    });
    let others = match topic {
        Some(_) => "As for the whole group".to_string(),
        None => format!("As for all {}", scope_name(scope)),
    };
    let target: NodeRef<ferroui_controls::StackPanel> = use_hook(NodeRef::new);
    let menu = move |entries: Vec<Entry>| {
        if let Some(target) = target.get() {
            show_menu(&target.upcast(), true, entries);
        }
    };
    let muted = own.is_muted(now);
    let open = own.muted_until.is_none_or(|until| until != 0 && !muted);
    let until = match own.muted_until {
        Some(until) if muted => match mute_words(until, now) {
            words if words == "Off" => "Until I turn it back on".to_string(),
            words => words.replacen("Muted u", "U", 1),
        },
        _ => String::new(),
    };
    let states = vec![
        rsx! {
            ChoiceRow {
                key: "as-others",
                title: others.clone(),
                below: format!("Now: {}", state_words(&above, now)),
                chosen: open,
                press: act(move || client().change_notify(place, |settings| settings.muted_until = None)),
            }
        },
        rsx! {
            ChoiceRow {
                key: "on",
                title: "On",
                chosen: own.muted_until == Some(0),
                press: act(move || client().change_notify(place, |settings| settings.muted_until = Some(0))),
            }
        },
        rsx! {
            ChoiceRow { key: "muted", title: "Muted\u{2026}", below: until, chosen: muted, press: act(move || menu(mute_entries(place))) }
        },
    ];
    let word = |shown: bool| if shown { "Shown" } else { "Hidden" };
    let preview = match own.preview {
        Some(shown) => word(shown).to_string(),
        None => format!("{} (default)", word(above.preview.unwrap_or(true))),
    };
    let own_preview = own.preview;
    let choose_preview = {
        let others = others.clone();
        act(move || {
            let choice = |text: &str, value: Option<bool>| {
                check(text, own_preview == value, move || client().change_notify(place, |settings| settings.preview = value))
            };
            menu(vec![choice(&others, None), choice("Show the message text", Some(true)), choice("Hide the message text", Some(false))]);
        })
    };
    let sound = match (own.tone.is_some() || own.silent == Some(true), heard(&above)) {
        (true, _) => tone_name(&heard(&own)),
        (false, Tone::Default) => tone_name(&Tone::Default),
        (false, others) => format!("{} (default)", tone_name(&others)),
    };
    let own_stories = own.stories_muted;
    let stories = match own_stories {
        None => "Default",
        Some(false) => "On",
        Some(true) => "Off",
    };
    let choose_stories = act(move || {
        let choice = |text: &str, value: Option<bool>| {
            check(text, own_stories == value, move || client().change_notify(place, |settings| settings.stories_muted = value))
        };
        menu(vec![choice("As for all people", None), choice("On", Some(false)), choice("Off", Some(true))]);
    });
    let open_topic = move |id: i32| {
        act(move || match left {
            true => ui().push_left(LeftPage::Settings(Section::NoticesOf(NotifyPlace::Topic(peer, id)))),
            false => ui().push_right(RightPage::Notify(peer, Some(id))),
        })
    };
    rsx! {
        Page {
            title: "Notifications",
            back: Some(act(move || if left { ui().pop_left() } else { ui().pop_right() })),
            StackPanel {
                node_ref(target),
                Grid {
                    column_definitions: "Auto,*",
                    margin: (12.0, 2.0, 12.0, 16.0),
                    PeerFace { peer, size: 46.0 }
                    StackPanel {
                        Grid.column: 1,
                        margin: (14.0, 0.0, 0.0, 0.0),
                        spacing: 2.0,
                        vertical_alignment: VerticalAlignment::Center,
                        { strong(name, Font::TITLE, p.text_primary).horizontal_alignment(HorizontalAlignment::Left) }
                        if !second.is_empty() {
                            { line(second, Font::CAPTION, p.text_secondary).horizontal_alignment(HorizontalAlignment::Left) }
                        }
                    }
                }
                Card { StackPanel { { states } } }
                Card {
                    StackPanel {
                        LinkRow { icon: "", title: "Message text", value: preview, press: choose_preview }
                        LinkRow { icon: "", title: "Sound", value: sound, leads: true, press: act(move || ui().show(Dialog::Tone(ToneOf::Place(place)))) }
                        if peer.is_user() {
                            LinkRow { icon: "", title: "New stories", value: stories, press: choose_stories }
                        }
                    }
                }
                if !topics.is_empty() {
                    Card {
                        title: "Topics",
                        StackPanel {
                            for known in topics {
                                LinkRow { key: known.0 as i64, icon: icons::HASH, title: known.1.clone(), below: known.2.clone(), leads: true, press: open_topic(known.0) }
                            }
                        }
                    }
                }
                if own.is_exception(now) {
                    Card {
                        StackPanel {
                            LinkRow {
                                icon: "",
                                title: "Back to the default",
                                danger: true,
                                press: act(move || client().set_notify(place, NotifySettings::default())),
                            }
                        }
                    }
                }
            }
        }
    }
}

// ---- The sound ------------------------------------------------------------------------------

/// The sound that is chosen now; nothing when it is the one of the level above.
fn chosen_tone(of: ToneOf) -> Option<Tone> {
    let client = client();
    let store = client.store.borrow();
    match of {
        ToneOf::Place(place) => {
            let settings = store.notify_at(place);
            let own = settings.tone.is_some() || settings.silent == Some(true);
            (own || matches!(place, NotifyPlace::Scope(_))).then(|| heard(&settings))
        }
        ToneOf::Stories(place) => Some(store.notify_at(place).stories_tone.unwrap_or_default()),
        ToneOf::Reactions => Some(store.notify.reactions.tone.clone()),
    }
}

fn save_tone(of: ToneOf, tone: Option<Tone>) {
    let client = client();
    match of {
        ToneOf::Place(place) => client.change_notify(place, |settings| {
            settings.silent = None;
            settings.tone = tone;
        }),
        ToneOf::Stories(place) => client.change_notify(place, |settings| settings.stories_tone = tone),
        ToneOf::Reactions => {
            let settings = client.store.borrow().notify.reactions.clone();
            client.set_reaction_settings(ReactionSettings { tone: tone.unwrap_or_default(), ..settings });
        }
    }
}

/// Chooses a sound: a press plays it.
#[component(rerender)]
pub fn ToneDialog(of: ToneOf) -> Element {
    let p = theme().palette();
    use_hook(|| client().load_notify_details());
    let before = use_hook(|| chosen_tone(of));
    let chosen = use_signal({
        let before = before.clone();
        move || before
    });
    let known = client().read(Part::ACCOUNT, |store| {
        store.notify.ringtones.iter().map(|tone| (tone.id, super::bare_name(&tone.name))).collect::<Vec<_>>()
    });
    let pick = move |tone: Option<Tone>| {
        act(move || {
            if let Some(tone) = &tone {
                client().play_tone(tone);
            }
            chosen.set(tone.clone());
        })
    };
    let now = chosen.get();
    let mut rows: Vec<Element> = Vec::new();
    if let ToneOf::Place(place @ (NotifyPlace::Chat(_) | NotifyPlace::Topic(..))) = of {
        let title = match place {
            NotifyPlace::Topic(..) => "As for the whole group".to_string(),
            _ => "As for all others".to_string(),
        };
        rows.push(rsx! { ChoiceRow { key: "as-others", title, chosen: now.is_none(), press: pick(None) } });
    }
    for (key, tone) in [("default", Tone::Default), ("none", Tone::None)] {
        rows.push(rsx! { ChoiceRow { key, title: tone_name(&tone), chosen: now.as_ref() == Some(&tone), press: pick(Some(tone)) } });
    }
    if let Some(tone @ Tone::Elsewhere { .. }) = before {
        rows.push(rsx! {
            ChoiceRow { key: "elsewhere", title: tone_name(&tone), below: "Not on this device, which plays the default one", chosen: now.as_ref() == Some(&tone), press: pick(Some(tone)) }
        });
    }
    for (id, name) in known {
        let remove = act(move || {
            if chosen.with_untracked(|chosen| *chosen == Some(Tone::Ringtone(id))) {
                chosen.set(Some(Tone::Default));
            }
            client().remove_ringtone(id);
        });
        rows.push(rsx! {
            Grid {
                key: id,
                column_definitions: "*,Auto",
                ChoiceRow { title: name, chosen: now == Some(Tone::Ringtone(id)), press: pick(Some(Tone::Ringtone(id))) }
                Decorator { Grid.column: 1, margin: (0.0, 0.0, 8.0, 0.0), IconButton { icon: icons::TRASH, tip: "Remove the sound", size: 34.0, glyph_size: 17.0, press: remove } }
            }
        });
    }
    let add = act(|| {
        host().pick_files(PickKind::Any, false, Box::new(|files| {
            if let Some(file) = files.into_iter().next() {
                client().add_ringtone(file);
            }
        }));
    });
    let save = act(move || {
        save_tone(of, chosen.get_untracked());
        close();
    });
    rsx! {
        Sheet {
            title: "Sound",
            yes: Some(("Save".to_string(), save)),
            StackPanel {
                spacing: 8.0,
                StackPanel {
                    margin: (-14.0, 0.0),
                    { rows }
                    LinkRow { icon: icons::PLUS, title: "Add a sound", press: add }
                }
                { words("An MP3 or OGG file of no more than 5 seconds and 300 KB. Your sounds are kept in your account.", Font::CAPTION, p.text_secondary) }
            }
        }
    }
}

// ---- Until a date ---------------------------------------------------------------------------

#[component(rerender)]
pub fn MuteDialog(place: NotifyPlace) -> Element {
    // Tomorrow morning is a good guess for some peace.
    let start = use_hook(|| {
        let tomorrow = time::local(time::now() + 86_400);
        time::from_local(tomorrow.year, tomorrow.month, tomorrow.day, 8, 0)
    });
    let day = use_signal(|| Some(date_of(start)));
    let hour = use_signal(|| 8);
    let minute = use_signal(|| 0);
    let until = day.get().map(|day| unix_of(day, hour.get(), minute.get() * 5));
    let later = until.is_some_and(|until| until > time::now() + 30);
    let mute = act(move || {
        if let Some(until) = until {
            client().mute_at(place, until);
        }
        close();
    });
    rsx! {
        Sheet {
            title: "Mute until",
            yes: Some(("Mute".to_string(), mute)),
            enabled: later,
            MomentPicker { day, hour, minute }
        }
    }
}
