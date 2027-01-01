//! Notifications: what a click on one opens, the banner inside of the window, and the words and menus
//! that the pages about them share.

mod chat;
mod pages;

pub use chat::{MuteDialog, PlacePage, ToneDialog};
pub use pages::{AddExceptionPage, NotificationsPage, ReactionNotices, ScopePage, StoryNotices};

use crate::common::*;
use ferrogram_client::{Banner, Target};
use ferrogram_core::{NotifyPlace, NotifyScope, NotifySettings, Tone, FOREVER};
use ferroui_base::media::MediaContext;
use ferroui_controls::{Window, WindowState};

/// Opens what the user chooses in a notification, and tells the client when the user is back.
pub fn follow() {
    client().on_notification(|target| {
        crate::shell::with_main_window(|window| {
            if let Some(window) = window.clone().cast::<Window>() {
                if window.window_state() == WindowState::Minimized {
                    window.set_window_state(WindowState::Normal);
                }
                window.activate();
            }
        });
        open(target);
    });
    effect(|| {
        ui().seen.get();
        untrack(|| client().sees());
    });
}

fn open(target: Target) {
    let ui = ui();
    batch(|| {
        ui.viewing.set(None);
        ui.dialog.set(None);
        match target {
            Target::Message(key, id) => {
                ui.story.set(None);
                ui.open_message(key, id);
            }
            Target::Stories(peer) => {
                let store = client();
                let store = store.store.borrow();
                let known = store.stories.iter().find(|entry| entry.peer == peer);
                let first = known.map(|entry| entry.stories.iter().position(|story| !story.seen).unwrap_or(0));
                drop(store);
                ui.story.set(first.map(|at| (peer, at)));
            }
        }
    });
}

// ---- Words ----------------------------------------------------------------------------------

/// The chats of a scope, in the middle of a sentence.
pub fn scope_name(scope: NotifyScope) -> &'static str {
    match scope {
        NotifyScope::Private => "private chats",
        NotifyScope::Groups => "groups",
        NotifyScope::Channels => "channels",
    }
}

/// Until when something is muted.
pub fn mute_words(until: i64, now: i64) -> String {
    // Other applications mute for good with times that are only very far away.
    if until > now + 10 * 365 * 86_400 || until >= FOREVER {
        return "Off".into();
    }
    format!("Muted until {}", time::short(until, now))
}

/// Whether the settings let something through.
pub fn state_words(settings: &NotifySettings, now: i64) -> String {
    match settings.muted_until {
        Some(until) if until > now => mute_words(until, now),
        _ => "On".into(),
    }
}

/// The name of a sound.
pub fn tone_name(tone: &Tone) -> String {
    match tone {
        Tone::Default => "Default".into(),
        Tone::None => "No sound".into(),
        Tone::Ringtone(id) => client().read(Part::ACCOUNT, |store| {
            let known = store.notify.ringtones.iter().find(|tone| tone.id == *id);
            known.map_or_else(|| "Sound of the account".to_string(), |tone| bare_name(&tone.name))
        }),
        Tone::Elsewhere { title, .. } if title.is_empty() => "Sound of another app".into(),
        Tone::Elsewhere { title, .. } => title.clone(),
    }
}

/// A name without the end that tells the kind of the file.
fn bare_name(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((name, end)) if !name.is_empty() && end.len() <= 4 => name.to_string(),
        _ => name.to_string(),
    }
}

/// What makes the settings of a chat different from all others.
pub fn exception_words(settings: &NotifySettings, now: i64) -> String {
    let mut parts = Vec::new();
    match settings.muted_until {
        Some(0) => parts.push("On".to_string()),
        Some(until) if until > now => parts.push(mute_words(until, now)),
        _ => {}
    }
    match settings.preview {
        Some(true) => parts.push("with message text".into()),
        Some(false) => parts.push("without message text".into()),
        None => {}
    }
    match (&settings.tone, settings.silent) {
        (Some(Tone::None), _) | (_, Some(true)) => parts.push("no sound".into()),
        (Some(_), _) => parts.push("own sound".into()),
        _ => {}
    }
    match settings.stories_muted {
        Some(true) => parts.push("no stories".into()),
        Some(false) => parts.push("stories".into()),
        None => {}
    }
    let text = parts.join(", ");
    let mut letters = text.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => "Own settings".into(),
    }
}

// ---- Menus ----------------------------------------------------------------------------------

/// What the settings of a chat or of a topic in it belong to. The comments below a post have none.
pub fn place_of(key: ThreadKey) -> NotifyPlace {
    let forum = client().store.borrow().chats.get(&key.peer).is_some_and(|chat| chat.forum);
    NotifyPlace::of(ThreadKey { topic: key.topic.filter(|_| forum), ..key })
}

/// Muting for a time, or letting it sound again, and the way to the other settings.
pub fn mute_entry(place: NotifyPlace, more: impl Fn() + 'static) -> Entry {
    let client = client();
    let muted = client.store.borrow().notify_in(place).is_muted(time::now());
    match muted {
        true => entry(icons::BELL, "Unmute", move || crate::common::client().mute_at(place, 0)),
        false => {
            let mut entries = mute_entries(place);
            entries.push(Entry::Line);
            entries.push(entry(icons::SETTINGS, "More settings", more));
            Entry::More { icon: icons::BELL_OFF, text: "Mute".into(), entries }
        }
    }
}

pub fn mute_entries(place: NotifyPlace) -> Vec<Entry> {
    let until = move |title: &str, seconds: i64| {
        entry(icons::CLOCK, title, move || client().mute_at(place, time::now() + seconds))
    };
    vec![
        until("For 1 hour", 3600),
        until("For 8 hours", 8 * 3600),
        until("For 2 days", 2 * 86_400),
        entry(icons::CLOCK, "Until a date\u{2026}", move || ui().show(Dialog::Mute(place))),
        entry(icons::BELL_OFF, "Until I turn it back on", move || client().mute_at(place, FOREVER)),
    ]
}

/// Shows the settings of a chat or a topic beside it.
pub fn open_beside(place: NotifyPlace) {
    let (peer, topic) = match place {
        NotifyPlace::Scope(_) => return,
        NotifyPlace::Chat(peer) => (peer, None),
        NotifyPlace::Topic(peer, topic) => (peer, Some(topic)),
    };
    ui().show_right(vec![RightPage::Info(peer), RightPage::Notify(peer, topic)]);
}

/// Opens a page of the settings.
fn open_section(section: Section) -> Act {
    act(move || ui().push_left(LeftPage::Settings(section)))
}

// ---- The banner -----------------------------------------------------------------------------

/// Runs something after the next pictures of the screen.
fn after_pictures(count: u32, run: impl FnOnce() + 'static) {
    MediaContext::instance().request_animation_frame(move |_| if count > 1 { after_pictures(count - 1, run) } else { run() });
}

/// A new message of another chat, above the one that is open. It goes by itself.
#[component(rerender)]
pub fn NewsBanner() -> Element {
    let banner = client().banner().get();
    let shown = use_signal(|| false);
    use_effect_with(banner.as_ref().map(|banner| banner.id), move |id: &Option<u64>| {
        let Some(id) = *id else { return shown.set(false) };
        let drawn = move || after_pictures(3, move || client().banner_is_drawn(id));
        if shown.get_untracked() {
            return drawn();
        }
        ferrogram_client::host::after(std::time::Duration::from_millis(20), move || {
            if shown.is_alive() {
                shown.set(true);
            }
            drawn();
        });
    });
    let Some(banner) = banner else { return border().is_visible(false).into_element() };
    let p = theme().palette();
    let phone = ui().is_phone();
    let (inside, top) = (shown.get(), if phone { 8.0 } else { 64.0 });
    border()
        .width(if phone { f64::NAN } else { 372.0 })
        .horizontal_alignment(if phone { HorizontalAlignment::Stretch } else { HorizontalAlignment::Right })
        .vertical_alignment(VerticalAlignment::Top)
        .margin((if phone { 8.0 } else { 14.0 }, if inside { top } else { top - 24.0 }, if phone { 8.0 } else { 14.0 }, 0.0))
        .opacity(if inside { 1.0 } else { 0.0 })
        .transitions(transitions([
            transition(ferroui_base::Visual::opacity_property(), ms(160)),
            transition(ferroui_base::layout::Layoutable::margin_property(), ms(200)),
        ]))
        .corner_radius(Radius::DIALOG)
        .clip_to_bounds(true)
        .background(color(p.surface_elevated))
        .border_brush(color(p.border_strong))
        .border_thickness(1.0)
        .box_shadow(shadow(0.0, 8.0, 26.0, color(0x44000000)))
        .child(rsx! { BannerRow { banner } })
        .into_element()
}

#[component(rerender)]
fn BannerRow(banner: Banner) -> Element {
    let p = theme().palette();
    let (id, face) = (banner.id, banner.face);
    let picture = banner.picture.as_ref().and_then(|file| ready(file, 96));
    let (title, text) = (banner.title.clone(), banner.text.clone());
    rsx! {
        Grid {
            column_definitions: "*,Auto",
            Button {
                class: "row",
                corner_radius: 0.0,
                min_height: 68.0,
                with(move |button| {
                    button.set_value(ferroui_controls::automation::AutomationProperties::name_property(), Some(format!("{title}: {text}")));
                }),
                on_click: {
                    let banner = banner.clone();
                    move |_| client().use_banner(&banner)
                },
                Grid {
                    column_definitions: "Auto,*,Auto",
                    margin: (12.0, 10.0, 4.0, 10.0),
                    // A story of somebody who is not named has no face.
                    if face == PeerId(0) {
                        Avatar { face: Face::of_icon(icons::BELL, 5), size: 42.0, theme: theme() }
                    } else {
                        PeerFace { key: face.0, peer: face, size: 42.0, behind: p.surface_elevated }
                    }
                    StackPanel {
                        Grid.column: 1,
                        margin: (12.0, 0.0, 8.0, 0.0),
                        spacing: 2.0,
                        vertical_alignment: VerticalAlignment::Center,
                        { strong(banner.title.clone(), Font::BODY, p.text_primary).horizontal_alignment(HorizontalAlignment::Left) }
                        {
                            words(banner.text.clone(), Font::BODY - 0.5, p.text_secondary)
                                .max_lines(2)
                                .text_trimming(<dyn TextTrimming>::character_ellipsis())
                        }
                    }
                    if let Some(picture) = picture {
                        Decorator {
                            Grid.column: 2,
                            width: 42.0,
                            height: 42.0,
                            vertical_alignment: VerticalAlignment::Center,
                            Picture { source: Some(picture), radius: CornerRadius::uniform(6.0) }
                        }
                    }
                }
            }
            Decorator {
                Grid.column: 1,
                margin: (2.0, 0.0, 8.0, 0.0),
                IconButton { icon: icons::CLOSE, tip: "Close", size: 32.0, glyph_size: 15.0, press: act(move || client().close_banner(id)) }
            }
        }
    }
}

// ---- Places for the checks ------------------------------------------------------------------

/// Goes to a page about notifications, or lets something happen in the demo workspace.
pub fn go(place: &str) -> bool {
    use ferrogram_core::demo::Happening;
    let scope = |name: &str| NotifyScope::ALL.into_iter().find(|scope| format!("{scope:?}").eq_ignore_ascii_case(name));
    let current = untrack(|| ui().current());
    let happens = |what| {
        client().demo_happens(what, 0);
        true
    };
    match place.split_once(':').unwrap_or((place, "")) {
        ("stories", _) => ui().push_left(LeftPage::Settings(Section::StoryNotices)),
        ("reactions", _) => ui().push_left(LeftPage::Settings(Section::ReactionNotices)),
        ("add", name) => match scope(name) {
            Some(scope) => ui().push_left(LeftPage::Settings(Section::AddException(scope))),
            None => return false,
        },
        ("chat", _) => match current {
            Some(key) => open_beside(place_of(key)),
            None => return false,
        },
        ("exception", _) => match current {
            Some(key) => ui().push_left(LeftPage::Settings(Section::NoticesOf(place_of(key)))),
            None => return false,
        },
        ("tone", _) => match current {
            Some(key) => ui().show(Dialog::Tone(crate::ui::ToneOf::Place(place_of(key)))),
            None => return false,
        },
        ("test", _) => client().try_notification(),
        ("message", _) => return happens(Happening::Message),
        ("picture", _) => return happens(Happening::Picture),
        ("mention", _) => return happens(Happening::Mention),
        ("reaction", _) => return happens(Happening::Reaction),
        ("story", _) => return happens(Happening::Story),
        ("edit", _) => client().demo_edits(),
        ("delete", _) => client().demo_deletes(),
        ("read", _) => client().demo_reads(),
        (name, _) => match scope(name) {
            Some(scope) => ui().push_left(LeftPage::Settings(Section::NoticeScope(scope))),
            None => return false,
        },
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_700_000_000;

    #[test]
    fn a_mute_says_when_it_ends() {
        assert_eq!(mute_words(FOREVER, NOW), "Off");
        assert_eq!(mute_words(NOW + 60, NOW), format!("Muted until {}", time::clock(NOW + 60)));
        let muted = |until| NotifySettings { muted_until: until, ..NotifySettings::default() };
        assert_eq!(state_words(&muted(None), NOW), "On");
        assert_eq!(state_words(&muted(Some(NOW - 1)), NOW), "On");
        assert_eq!(state_words(&muted(Some(FOREVER)), NOW), "Off");
    }

    #[test]
    fn an_exception_says_what_is_different() {
        let settings = NotifySettings {
            muted_until: Some(0),
            preview: Some(false),
            tone: Some(Tone::None),
            stories_muted: Some(true),
            ..NotifySettings::default()
        };
        assert_eq!(exception_words(&settings, NOW), "On, without message text, no sound, no stories");
        let sound = NotifySettings { tone: Some(Tone::Ringtone(1)), ..NotifySettings::default() };
        assert_eq!(exception_words(&sound, NOW), "Own sound");
        assert_eq!(exception_words(&NotifySettings { stories_hidden: Some(true), ..NotifySettings::default() }, NOW), "Own settings");
    }

    #[test]
    fn a_sound_has_its_name_without_the_kind() {
        assert_eq!(bare_name("Bells.mp3"), "Bells");
        assert_eq!(bare_name("Two notes"), "Two notes");
        assert_eq!(bare_name("v1.final cut"), "v1.final cut");
    }
}
