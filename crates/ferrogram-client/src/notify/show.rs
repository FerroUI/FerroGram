//! Puts a notification on the screen: its words, its pictures, its sound and its buttons.

use super::{Kept, Permission, Shown, Subject, Target};
use crate::host::host;
use crate::notify::actions::Activation;
use crate::{Client, FileState};
use ferrogram_core::notice::{self, Words};
use ferrogram_core::*;
use ferroui_base::platform::notifications::{
    AppNotificationActivationType, AppNotificationBuilder, AppNotificationButton, AppNotificationImageCrop, AppNotificationManager,
    BadgeNotificationManager,
};
use ferroui_base::threading::Dispatcher;
use ferroui_base::utilities::DateTime;
pub(super) const APP: &str = "FerroGram";
/// The name of the input for an answer.
pub(super) const ANSWER: &str = "answer";
/// A notification of a browser has no input for text.
const ANSWERS: bool = !cfg!(target_family = "wasm");

/// The name a chat has in a notification.
pub(super) fn place(store: &Store, key: ThreadKey) -> String {
    match store.chats.get(&key.peer).map(|chat| chat.kind) {
        // Only what was planned arrives there.
        Some(ChatKind::Saved) => "Reminder".into(),
        _ => notice::place_name(store, key),
    }
}

/// The kind of a picture or a sound, by its first bytes.
pub(super) fn mime_of(bytes: &[u8]) -> &'static str {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        [b'R', b'I', b'F', b'F', ..] => "audio/wav",
        [b'O', b'g', b'g', b'S', ..] => "audio/ogg",
        [0xFF, 0xD8, ..] => "image/jpeg",
        [b'I', b'D', b'3', ..] | [0xFF, 0xE0..=0xFF, ..] => "audio/mpeg",
        _ => "image/jpeg",
    }
}

fn group_of(account: i64) -> String {
    format!("account.{account}")
}

impl Client {
    // ---- Permission -------------------------------------------------------------------------

    pub(crate) fn refresh_permission(&self) {
        self.notifier.permission.set_if_changed(Permission::of(AppNotificationManager.setting()));
    }

    /// Asks the system to allow notifications. Browsers let a page ask only after a click.
    pub fn ask_permission(&self, done: impl FnOnce(&Client, bool) + 'static) {
        let client = self.rc();
        let asked = AppNotificationManager.request_permission();
        drop(Dispatcher::ui_thread().start_local(async move {
            let allowed = asked.await;
            ferroui_view::batch(|| {
                client.refresh_permission();
                done(&client, allowed);
            });
        }));
    }

    // ---- Pictures ---------------------------------------------------------------------------

    fn face_file(&self, peer: PeerId) -> Option<FileRef> {
        self.store.borrow().peer_photo(peer).map(|photo| photo.small)
    }

    pub(super) fn load_face(&self, peer: PeerId) {
        if let Some(file) = self.face_file(peer) {
            self.load_file(&file, None);
        }
    }

    pub(super) fn face_is_coming(&self, peer: PeerId) -> bool {
        self.face_file(peer).is_some_and(|file| self.file(&file).with_untracked(|state| matches!(state, FileState::Loading { .. })))
    }

    /// The address of a file that is here, for the system to read it.
    fn address(&self, name: &str, file: &FileRef) -> Option<String> {
        let blob = self.file(file).with_untracked(|state| state.blob().cloned())?;
        host().notice_address(name, mime_of(&blob.0), &blob.0)
    }

    fn face_address(&self, peer: PeerId) -> Option<String> {
        let (name, color, known) = {
            let store = self.store.borrow();
            (store.peer_name(peer), store.peer_color(peer), store.users.contains_key(&peer.bare()) || store.chats.contains_key(&peer))
        };
        if !known {
            return None;
        }
        let photo = self.face_file(peer).and_then(|file| self.address(&format!("face-{}", peer.0), &file));
        photo.or_else(|| host().face_address(&initials(&name), color))
    }

    // ---- Sound ------------------------------------------------------------------------------

    /// Whether it is not too soon for another sound.
    pub(super) fn may_sound(&self) -> bool {
        let now = time::now();
        self.notifier.sounded.replace(now) != now
    }

    /// The file of a sound of the account, when it is here.
    fn tone_file(&self, id: i64) -> Option<FileRef> {
        let file = self.store.borrow().notify.ringtones.iter().find(|tone| tone.id == id).map(|tone| tone.file.clone())?;
        self.load_file(&file, None);
        Some(file)
    }

    /// Plays a sound inside of the window.
    pub fn play_tone(&self, tone: &Tone) {
        let sound = match tone {
            Tone::None => return,
            Tone::Ringtone(id) => self.tone_file(*id).and_then(|file| self.file(&file).with_untracked(|state| state.blob().cloned())),
            _ => None,
        };
        match sound {
            Some(blob) => host().play_tone(Some((blob.0.clone(), mime_of(&blob.0)))),
            None => host().play_tone(None),
        }
    }

    // ---- Notifications ----------------------------------------------------------------------

    /// The words of a notification, as far as this device may show them.
    fn words_of(&self, entry: &Shown, names: bool, text: bool) -> Words {
        if !names {
            let count = entry.lines.count();
            let text = match count {
                0 if matches!(entry.subject, Subject::Story(_)) => "There is a new story".into(),
                0 => "There is a new reaction".into(),
                1 => "You have a new message".into(),
                _ => format!("You have {count} new messages"),
            };
            return Words { title: APP.into(), text };
        }
        if let Some(words) = &entry.words {
            return words.clone();
        }
        let Subject::Thread(key) = entry.subject else { return Words::default() };
        let name = place(&self.store.borrow(), key);
        let mut lines = entry.lines.clone();
        lines.all.iter_mut().for_each(|line| line.preview &= text);
        lines.words(&name)
    }

    /// Shows a notification, or changes the one that is there.
    pub(super) fn put_up(&self, entry: &Shown, quietly: bool) {
        let settings = self.settings.get_untracked();
        let (names, text) = self.may_name();
        let words = self.words_of(entry, names, text);
        let account = self.account();
        let choice = Activation::new(account, entry.target);
        let arguments = |what: &'static str| choice.arguments(what);
        let mut builder = AppNotificationBuilder::new()
            .add_text(words.title)
            .add_text(words.text)
            .set_tag(entry.subject.tag())
            .set_group(group_of(account))
            .set_time_stamp(DateTime::UNIX_EPOCH.add_ticks(entry.date * 10_000_000));
        for (name, value) in arguments("open") {
            builder = builder.add_argument(name, value);
        }
        if names {
            if let Some(face) = self.face_address(entry.face) {
                builder = builder.set_app_logo_override(face, AppNotificationImageCrop::Circle);
            }
            let picture = entry.picture.as_ref().filter(|_| text).and_then(|file| self.address(&format!("picture-{}", entry.subject.tag()), file));
            if let Some(picture) = picture {
                builder = builder.set_hero_image(picture);
            }
        }
        if let (Subject::Thread(key), true) = (entry.subject, names) {
            let button = |content: &str, what| {
                let button = AppNotificationButton::new(content).set_activation_type(AppNotificationActivationType::Background);
                arguments(what).into_iter().fold(button, |button, (name, value)| button.add_argument(name, value))
            };
            let writes = self.store.borrow().chats.get(&key.peer).is_some_and(|chat| chat.can_send_in(key.topic));
            if ANSWERS && writes {
                builder = builder.add_text_box(ANSWER, "Write a message", "").add_button(button("Reply", "answer").set_input_id(ANSWER));
            }
            builder = builder.add_button(button("Mark as read", "read"));
            if self.store.borrow().chats.get(&key.peer).is_some_and(|chat| chat.kind != ChatKind::Saved) {
                builder = builder.add_button(button("Mute for 1 hour", "mute"));
            }
        }
        let loud = !quietly && entry.alert.loud && settings.sounds && self.may_sound();
        builder = match loud {
            false => builder.mute_audio(),
            true if host().plays_tones() => {
                self.play_tone(&entry.alert.tone);
                builder.mute_audio()
            }
            true => match &entry.alert.tone {
                Tone::Ringtone(id) => match self.tone_file(*id).and_then(|file| self.address(&format!("tone-{id}"), &file)) {
                    Some(address) => builder.set_audio_uri(address),
                    None => builder,
                },
                _ => builder,
            },
        };
        let mut notification = builder.build_notification();
        notification.set_suppress_display(quietly);
        if AppNotificationManager.show(&mut notification).is_err() {
            return;
        }
        if let Target::Message(key, id) = entry.target {
            let kept = Kept { tag: entry.subject.tag(), account, peer: key.peer.0, topic: key.topic, message: id.0 };
            self.notifier.keep(|all| {
                all.retain(|known| known.tag != kept.tag);
                all.push(kept);
            });
        }
    }

    pub(super) fn take_down_tag(&self, tag: &str) {
        AppNotificationManager.remove_by_tag_and_group(tag, &group_of(self.account()));
        self.notifier.keep(|all| all.retain(|known| known.tag != tag));
    }

    /// Takes away everything about an account that is signed out.
    pub(crate) fn forget_notifications(&self) {
        let account = self.account();
        AppNotificationManager.remove_by_group(&group_of(account));
        self.notifier.keep(|all| all.retain(|known| known.account != account));
    }

    /// Takes every notification away: what they tell is hidden from now on.
    pub(crate) fn hide_notifications(&self) {
        let others = self.accounts.with_untracked(|accounts| accounts.list.iter().map(|account| account.id).collect::<Vec<_>>());
        for account in others.into_iter().chain([self.account()]) {
            AppNotificationManager.remove_by_group(&group_of(account));
        }
        self.notifier.keep(Vec::clear);
        self.leave_notifications();
    }

    /// Shows what a notification looks like, and asks for the permission before when that is open.
    pub fn try_notification(&self) {
        if self.notifier.permission.get_untracked() == Permission::Open {
            return self.ask_permission(|client, allowed| {
                if allowed {
                    client.try_notification();
                }
            });
        }
        let settings = self.settings.get_untracked();
        let text = if settings.notification_text { "This is how a new message looks." } else { "You have a new message" };
        let mut builder = AppNotificationBuilder::new().add_text(APP).add_text(text).set_tag("test").set_group("test").add_argument("do", "nothing");
        if settings.sounds && host().plays_tones() {
            self.play_tone(&Tone::Default);
        }
        if !settings.sounds || host().plays_tones() {
            builder = builder.mute_audio();
        }
        if let Err(error) = AppNotificationManager.show(&mut builder.build_notification()) {
            self.complain(format!("The notification was not shown: {error}"));
        }
    }

    // ---- The badge --------------------------------------------------------------------------

    /// Shows how much is unread, in the title of the window and on the icon.
    pub(crate) fn publish_unread(&self) {
        let (on, muted, chats) = self.settings.with_untracked(|settings| (settings.badge, settings.badge_muted, settings.badge_chats));
        let count = self.store.borrow().badge(muted, chats, time::now());
        host().set_unread(count);
        let count = if on { count } else { 0 };
        if self.notifier.badge.replace(Some(count)) != Some(count) {
            let badge = BadgeNotificationManager::current();
            match u32::try_from(count) {
                Ok(count) if count > 0 => badge.set_badge_as_count(count),
                _ => badge.clear_badge(),
            }
        }
    }
}
