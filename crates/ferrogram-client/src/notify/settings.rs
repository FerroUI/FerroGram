//! The settings of the notifications, which Telegram keeps for all devices of the account.

use crate::actions::{input_document, upload_key};
use crate::convert::{self, objects, peer_of, text};
use crate::host::PickedFile;
use crate::{explain, Client, Part};
use ferrogram_core::*;
use ferrogram_mtproto::{call, random_i64, tl, Tl, TlObject, TlValue};

/// How long and how large a sound of a notification may be, and how many an account keeps.
pub const TONE_SECONDS: f64 = 5.0;
pub const TONE_BYTES: usize = 307_200;
pub const MOST_TONES: usize = 100;

fn tone(object: &TlObject) -> Option<Tone> {
    Some(match object.name {
        "notificationSoundDefault" => Tone::Default,
        "notificationSoundNone" => Tone::None,
        "notificationSoundRingtone" => Tone::Ringtone(object.long("id")?),
        "notificationSoundLocal" => Tone::Elsewhere { title: text(object, "title"), data: text(object, "data") },
        _ => return None,
    })
}

fn tone_tl(tone: &Tone) -> Tl {
    match tone {
        Tone::Default => tl("notificationSoundDefault"),
        Tone::None => tl("notificationSoundNone"),
        Tone::Ringtone(id) => tl("notificationSoundRingtone").arg("id", *id),
        Tone::Elsewhere { title, data } => tl("notificationSoundLocal").arg("title", title).arg("data", data),
    }
}

/// Reads the settings of one level. What is missing is as in the level above.
pub(crate) fn notify_settings(object: Option<&TlObject>) -> NotifySettings {
    let Some(object) = object else { return NotifySettings::default() };
    let switch = |name| match object.get(name) {
        Some(TlValue::Bool(on)) => Some(*on),
        _ => None,
    };
    NotifySettings {
        // The time is not negative, and the largest one does not fit into the number otherwise.
        muted_until: object.int("mute_until").map(|until| until as u32 as i64),
        preview: switch("show_previews"),
        silent: switch("silent"),
        tone: object.obj("other_sound").and_then(tone),
        stories_muted: switch("stories_muted"),
        stories_hidden: switch("stories_hide_sender"),
        stories_tone: object.obj("stories_other_sound").and_then(tone),
    }
}

fn notify_settings_tl(settings: &NotifySettings) -> Tl {
    tl("inputPeerNotifySettings")
        .arg("show_previews", settings.preview)
        .arg("silent", settings.silent)
        .arg("mute_until", settings.muted_until.map(|until| until.clamp(0, FOREVER) as i32))
        .arg("sound", settings.tone.as_ref().map(tone_tl))
        .arg("stories_muted", settings.stories_muted)
        .arg("stories_hide_sender", settings.stories_hidden)
        .arg("stories_sound", settings.stories_tone.as_ref().map(tone_tl))
}

fn place_of(object: &TlObject) -> Option<NotifyPlace> {
    Some(match object.name {
        "notifyUsers" => NotifyPlace::Scope(NotifyScope::Private),
        "notifyChats" => NotifyPlace::Scope(NotifyScope::Groups),
        "notifyBroadcasts" => NotifyPlace::Scope(NotifyScope::Channels),
        "notifyForumTopic" => NotifyPlace::Topic(peer_of(object, "peer")?, object.int("top_msg_id")?),
        _ => NotifyPlace::Chat(peer_of(object, "peer")?),
    })
}

fn reactions_from(object: Option<&TlObject>) -> ReactionsFrom {
    match object.map(|object| object.name) {
        Some("reactionNotificationsFromContacts") => ReactionsFrom::Contacts,
        Some(_) => ReactionsFrom::Everyone,
        None => ReactionsFrom::Nobody,
    }
}

fn reactions_from_tl(from: ReactionsFrom) -> Option<Tl> {
    match from {
        ReactionsFrom::Nobody => None,
        ReactionsFrom::Contacts => Some(tl("reactionNotificationsFromContacts")),
        ReactionsFrom::Everyone => Some(tl("reactionNotificationsFromAll")),
    }
}

fn reaction_settings(object: &TlObject) -> ReactionSettings {
    ReactionSettings {
        messages: reactions_from(object.obj("messages_notify_from")),
        stories: reactions_from(object.obj("stories_notify_from")),
        preview: object.flag("show_previews"),
        tone: object.obj("sound").and_then(tone).unwrap_or_default(),
    }
}

impl Client {
    fn notify_peer(&self, place: NotifyPlace) -> Tl {
        match place {
            NotifyPlace::Scope(NotifyScope::Private) => tl("inputNotifyUsers"),
            NotifyPlace::Scope(NotifyScope::Groups) => tl("inputNotifyChats"),
            NotifyPlace::Scope(NotifyScope::Channels) => tl("inputNotifyBroadcasts"),
            NotifyPlace::Chat(peer) => tl("inputNotifyPeer").arg("peer", self.input_peer(peer)),
            NotifyPlace::Topic(peer, topic) => {
                tl("inputNotifyForumTopic").arg("peer", self.input_peer(peer)).arg("top_msg_id", topic)
            }
        }
    }

    // ---- Loading ----------------------------------------------------------------------------

    /// Loads what decides about notifications, when an account opens.
    pub(crate) fn load_notify_settings(&self) {
        for scope in NotifyScope::ALL {
            let place = NotifyPlace::Scope(scope);
            self.try_ask(call("account.getNotifySettings").arg("peer", self.notify_peer(place)), move |client, answer| {
                let Ok(value) = answer else { return };
                let settings = notify_settings(value.as_obj());
                client.change(Part::CHATS.and(Part::ACCOUNT), |store| store.set_notify(place, settings));
                client.publish_unread();
            });
        }
        self.try_ask(call("account.getReactionsNotifySettings"), |client, answer| {
            let Ok(value) = answer else { return };
            if let Some(object) = value.as_obj() {
                let settings = reaction_settings(object);
                client.change(Part::ACCOUNT, |store| store.notify.reactions = settings);
            }
        });
        // The answer is whether it is left out, like the value that is set.
        self.try_ask(call("account.getContactSignUpNotification"), |client, answer| {
            if let Ok(TlValue::Bool(silent)) = answer {
                client.change(Part::ACCOUNT, |store| store.notify.contact_joined = !silent);
            }
        });
        let top = call("contacts.getTopPeers").flag("correspondents", true).arg("offset", 0).arg("limit", 20).arg("hash", 0i64);
        self.try_ask(top, |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj().filter(|object| object.name == "contacts.topPeers") else { return };
            client.take_people(object);
            let top: Vec<PeerId> = objects(object, "categories")
                .flat_map(|category| objects(category, "peers"))
                .filter_map(|entry| peer_of(entry, "peer"))
                .collect();
            client.change(Part::ACCOUNT, |store| store.notify.top = top);
        });
    }

    /// Loads what only the settings show: the chats with settings of their own, and the sounds.
    pub fn load_notify_details(&self) {
        if !self.is_live() || !self.first_time("notify details") {
            return;
        }
        let query = call("account.getNotifyExceptions").flag("compare_sound", true).flag("compare_stories", true);
        self.try_ask(query, |client, answer| match answer {
            Ok(value) => client.apply_updates(&value),
            Err(_) => client.forget_asked("notify details"),
        });
        self.load_ringtones();
    }

    /// Takes settings that were changed on another device.
    pub(crate) fn take_notify_settings(&self, update: &TlObject) {
        let Some(place) = update.obj("peer").and_then(place_of) else { return };
        let settings = notify_settings(update.obj("notify_settings"));
        self.change(Part::CHATS.and(Part::ACCOUNT), |store| {
            if let NotifyPlace::Chat(peer) = place {
                if peer.is_user() {
                    store.ensure_private_chat(peer.bare());
                }
            }
            store.set_notify(place, settings)
        });
        self.publish_unread();
    }

    /// Loads one topic, whose settings are needed.
    pub(crate) fn learn_topic(&self, peer: PeerId, topic: i32, then: impl FnOnce(&Client) + 'static) {
        let query = call("messages.getForumTopicsByID").arg("peer", self.input_peer(peer)).arg("topics", vec![topic]);
        self.try_ask(query, move |client, answer| {
            let found = answer.ok().and_then(|value| {
                let object = value.as_obj()?;
                client.take_people(object);
                let found = objects(object, "topics").find_map(convert::topic);
                found
            });
            client.change(Part::CHATS, |store| {
                let Some(chat) = store.chats.get_mut(&peer) else { return };
                if chat.topics.iter().all(|known| known.id != topic) {
                    // Also one that is gone is known now.
                    chat.topics.push(found.unwrap_or(Topic { id: topic, unread: 1, ..Topic::default() }));
                }
            });
            then(client);
        });
    }

    // ---- Changing ---------------------------------------------------------------------------

    /// Changes the settings of a level. They come back as they were when the server refuses.
    pub fn set_notify(&self, place: NotifyPlace, settings: NotifySettings) {
        let query = call("account.updateNotifySettings").arg("peer", self.notify_peer(place)).arg("settings", notify_settings_tl(&settings));
        let old = self.change(Part::CHATS.and(Part::ACCOUNT), |store| store.set_notify(place, settings));
        self.publish_unread();
        if self.is_live() {
            self.try_ask(query, move |client, answer| {
                if let Err(error) = answer {
                    client.change(Part::CHATS.and(Part::ACCOUNT), |store| store.set_notify(place, old));
                    client.publish_unread();
                    client.complain(explain(&error));
                }
            });
        }
    }

    pub fn change_notify(&self, place: NotifyPlace, change: impl FnOnce(&mut NotifySettings)) {
        let mut settings = self.store.borrow().notify_at(place);
        change(&mut settings);
        self.set_notify(place, settings);
    }

    /// Mutes a place until a time. Zero lets it sound again, whatever holds for all others.
    pub fn mute_at(&self, place: NotifyPlace, until: i64) {
        let until = until.clamp(0, FOREVER);
        let above = {
            let store = self.store.borrow();
            match place {
                NotifyPlace::Scope(_) => None,
                NotifyPlace::Chat(peer) => Some(store.notify_in(NotifyPlace::Scope(NotifyScope::of_peer(peer, &store)))),
                NotifyPlace::Topic(peer, _) => Some(store.notify_in(NotifyPlace::Chat(peer))),
            }
        };
        // A chat that sounds like all others is no exception.
        let as_above = until == 0 && above.is_some_and(|above| !above.is_muted(time::now()));
        self.change_notify(place, |settings| settings.muted_until = (!as_above).then_some(until));
    }

    /// Mutes a chat until a time; zero lets it sound again.
    pub fn mute(&self, peer: PeerId, until: i64) {
        self.mute_at(NotifyPlace::Chat(peer), until);
    }

    pub fn set_reaction_settings(&self, settings: ReactionSettings) {
        let mut value = tl("reactionsNotifySettings").arg("sound", tone_tl(&settings.tone)).arg("show_previews", settings.preview);
        value = value
            .arg("messages_notify_from", reactions_from_tl(settings.messages))
            .arg("stories_notify_from", reactions_from_tl(settings.stories));
        let query = call("account.setReactionsNotifySettings").arg("settings", value);
        let old = self.change(Part::ACCOUNT, |store| std::mem::replace(&mut store.notify.reactions, settings));
        self.set_or_undo(query, move |store| store.notify.reactions = old);
    }

    pub fn set_contact_joined(&self, on: bool) {
        let old = self.change(Part::ACCOUNT, |store| std::mem::replace(&mut store.notify.contact_joined, on));
        let query = call("account.setContactSignUpNotification").arg("silent", !on);
        self.set_or_undo(query, move |store| store.notify.contact_joined = old);
    }

    /// Gives all chats and all kinds of chats the settings of a new account.
    pub fn reset_notify(&self) {
        let reset = |client: &Client| {
            client.change(Part::CHATS.and(Part::ACCOUNT), |store| {
                for chat in store.chats.values_mut() {
                    chat.notify = NotifySettings::default();
                    chat.topics.iter_mut().for_each(|topic| topic.notify = NotifySettings::default());
                }
                for scope in NotifyScope::ALL {
                    store.set_notify(NotifyPlace::Scope(scope), NotifySettings::default());
                }
            });
            client.publish_unread();
            client.say("The notifications are as in the beginning.");
        };
        if !self.is_live() {
            return reset(self);
        }
        self.ask(call("account.resetNotifySettings"), move |client, _| reset(client));
    }

    // ---- Sounds -----------------------------------------------------------------------------

    pub(crate) fn load_ringtones(&self) {
        self.try_ask(call("account.getSavedRingtones").arg("hash", 0i64), |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj().filter(|object| object.name == "account.savedRingtones") else { return };
            let found: Vec<Document> = objects(object, "ringtones").filter_map(|one| convert::document(one, false)).collect();
            client.change(Part::ACCOUNT, |store| {
                store.notify.ringtones = found;
                store.notify.loaded = true;
            });
        });
    }

    /// Adds a sound to those of the account.
    pub fn add_ringtone(&self, file: PickedFile) {
        let kind = match file.mime.as_str() {
            "audio/mpeg" | "audio/mp3" => "audio/mpeg",
            "audio/ogg" | "application/ogg" => "audio/ogg",
            _ => return self.complain("A sound for notifications is an MP3 or an OGG file."),
        };
        if file.bytes.len() > TONE_BYTES {
            return self.complain("A sound for notifications is no larger than 300 KB.");
        }
        if file.duration > TONE_SECONDS + 0.5 {
            return self.complain("A sound for notifications is no longer than five seconds.");
        }
        if self.store.borrow().notify.ringtones.len() >= MOST_TONES {
            return self.complain("Telegram keeps no more than a hundred sounds.");
        }
        let random = random_i64();
        if !self.is_live() {
            let document = Document {
                id: random,
                file: FileRef::memory(format!("tone/{random}"), file.bytes),
                name: file.name.clone(),
                mime: kind.into(),
                width: 0,
                height: 0,
                duration: file.duration,
                thumb: None,
                kind: DocumentKind::Audio { title: String::new(), performer: String::new() },
                spoiler: false,
            };
            self.change(Part::ACCOUNT, |store| store.notify.ringtones.insert(0, document));
            return;
        }
        let name = file.name.clone();
        self.upload(upload_key(random), file.bytes, file.name, move |client, uploaded| match uploaded {
            Ok(uploaded) => {
                let query = call("account.uploadRingtone").arg("file", uploaded).arg("file_name", name).arg("mime_type", kind);
                client.try_ask(query, |client, answer| match answer {
                    Ok(_) => client.load_ringtones(),
                    Err(error) => client.complain(match error.message.as_str() {
                        "RINGTONE_MIME_INVALID" => "Telegram does not know this kind of sound.".to_string(),
                        _ => explain(&error),
                    }),
                });
            }
            Err(error) => client.complain(error),
        });
    }

    pub fn remove_ringtone(&self, id: i64) {
        let old = self.change(Part::ACCOUNT, |store| {
            let old = store.notify.ringtones.clone();
            store.notify.ringtones.retain(|tone| tone.id != id);
            old
        });
        let source = old.iter().find(|tone| tone.id == id).map(|tone| tone.file.source.clone());
        if let Some(FileSource::Document { id, access_hash, reference, .. }) = source {
            let query = call("account.saveRingtone").arg("id", input_document(id, access_hash, &reference)).arg("unsave", true);
            self.set_or_undo(query, move |store| store.notify.ringtones = old);
        }
    }
}
