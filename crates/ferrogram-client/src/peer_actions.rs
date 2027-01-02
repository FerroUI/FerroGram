//! What the user does with people and with the account: contacts, the profile, privacy, sessions,
//! stickers, stories and links.

use crate::convert::{self, objects, peer_of};
use crate::host::{host, PickedFile};
use crate::updates::set_blocked;
use crate::{explain, Client, Part};
use ferrogram_core::*;
use ferrogram_mtproto::{call, random_i64, tl, Tl, TlValue};

/// A chat behind an invite link.
#[derive(Clone, Debug, PartialEq)]
pub struct Invite {
    pub hash: String,
    pub title: String,
    pub about: String,
    pub members: i32,
    pub broadcast: bool,
    /// An administrator has to let the user in.
    pub needs_approval: bool,
}

/// Where a link to Telegram leads.
#[derive(Clone, Debug, PartialEq)]
pub enum LinkTarget {
    Chat { peer: PeerId, message: Option<MessageId>, start: String },
    /// The page of a bot: one with a name of its own, or its main page.
    Page { bot: PeerId, name: Option<String>, start: String },
    /// The app of a bot in the menus: for the chat in front, for another one, or for one to choose.
    MenuApp { bot: PeerId, chat: Option<PeerId>, start: String, choose: Option<AppPlaces> },
    Invite(Invite),
    /// A folder that somebody shares.
    Folder(crate::FolderInvite),
    /// A link that is not one of Telegram, or a feature that is not here.
    Outside(String),
}

/// The parts of a link to Telegram.
#[derive(Clone, Debug, PartialEq, Eq)]
enum TelegramLink {
    Name { name: String, message: Option<i32>, start: String },
    Page { name: String, page: Option<String>, start: String },
    MenuApp { bot: String, chat: Option<String>, start: String, choose: Option<AppPlaces> },
    Private { channel: i64, message: i32 },
    Invite(String),
    Folder(String),
    Stickers(String),
}

fn is_name(name: &str) -> bool {
    name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// Whether the second part of a link names a page of a bot, and not a message.
fn is_page(name: &str) -> bool {
    name.len() >= 3 && is_name(name) && !name.bytes().all(|byte| byte.is_ascii_digit())
}

fn parse_link(link: &str) -> Option<TelegramLink> {
    let parameter = |query: &str, name: &str| {
        query.split('&').find_map(|pair| pair.split_once('=').filter(|(key, _)| *key == name)).map(|(_, v)| v.to_string())
    };
    let flag = |query: &str, name: &str| query.split('&').any(|pair| pair == name);
    // `name` is the one of the chat, or of the bot itself.
    let menu_app = |name: &str, query: &str| {
        let start = parameter(query, "startattach");
        if let Some(bot) = parameter(query, "attach") {
            return Some(TelegramLink::MenuApp { bot, chat: Some(name.to_string()), start: start.unwrap_or_default(), choose: None });
        }
        if start.is_none() && !flag(query, "startattach") {
            return None;
        }
        let choose = parameter(query, "choose").map(|words| AppPlaces::parse(&words)).filter(|places| *places != AppPlaces::default());
        Some(TelegramLink::MenuApp { bot: name.to_string(), chat: None, start: start.unwrap_or_default(), choose })
    };
    if let Some(rest) = link.strip_prefix("tg://").or_else(|| link.strip_prefix("tg:")) {
        let (action, query) = rest.split_once('?').unwrap_or((rest, ""));
        return match action.trim_end_matches('/') {
            "resolve" if parameter(query, "appname").is_some() || parameter(query, "startapp").is_some() || flag(query, "startapp") => {
                Some(TelegramLink::Page {
                    name: parameter(query, "domain")?,
                    page: parameter(query, "appname"),
                    start: parameter(query, "startapp").unwrap_or_default(),
                })
            }
            "resolve" => {
                let name = parameter(query, "domain").or_else(|| Some(format!("+{}", parameter(query, "phone")?)))?;
                menu_app(&name, query).or_else(|| Some(TelegramLink::Name {
                    message: parameter(query, "post").and_then(|id| id.parse().ok()),
                    start: parameter(query, "start").unwrap_or_default(),
                    name,
                }))
            }
            "join" => Some(TelegramLink::Invite(parameter(query, "invite")?)),
            "privatepost" => Some(TelegramLink::Private {
                channel: parameter(query, "channel")?.parse().ok()?,
                message: parameter(query, "post")?.parse().ok()?,
            }),
            "addstickers" => Some(TelegramLink::Stickers(parameter(query, "set")?)),
            "addlist" => Some(TelegramLink::Folder(parameter(query, "slug")?)),
            _ => None,
        };
    }
    let rest = link.strip_prefix("https://").or_else(|| link.strip_prefix("http://")).unwrap_or(link);
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    let path = ["t.me/", "telegram.me/", "telegram.dog/"].iter().find_map(|host| rest.strip_prefix(host))?;
    let (path, query) = path.split_once('?').unwrap_or((path, ""));
    let path = path.split('#').next().unwrap_or(path);
    let mut parts = path.split('/').filter(|part| !part.is_empty());
    let first = parts.next()?;
    let second = parts.next();
    match first {
        "joinchat" => Some(TelegramLink::Invite(second?.to_string())),
        "addstickers" | "addemoji" => Some(TelegramLink::Stickers(second?.to_string())),
        "addlist" => Some(TelegramLink::Folder(second?.to_string())),
        "c" => Some(TelegramLink::Private {
            channel: second?.parse().ok()?,
            message: parts.next_back().and_then(|id| id.parse().ok())?,
        }),
        "s" => Some(TelegramLink::Name { name: second?.to_string(), message: None, start: String::new() }),
        "share" | "proxy" | "socks" | "login" | "addtheme" | "setlanguage" | "boost" | "iv" | "bg" => None,
        // A number is the one of a phone.
        phone if phone.len() > 1 && phone.starts_with('+') && phone[1..].bytes().all(|byte| byte.is_ascii_digit()) => {
            menu_app(phone, query).or_else(|| Some(TelegramLink::Name { name: phone.to_string(), message: None, start: String::new() }))
        }
        _ if first.starts_with('+') => Some(TelegramLink::Invite(first[1..].to_string())),
        name if is_name(name) && second.is_none() && menu_app(name, query).is_some() => menu_app(name, query),
        name if is_name(name) && (flag(query, "startapp") || parameter(query, "startapp").is_some() || second.is_some_and(is_page)) => {
            Some(TelegramLink::Page {
                name: name.to_string(),
                page: second.map(str::to_string),
                start: parameter(query, "startapp").unwrap_or_default(),
            })
        }
        name if is_name(name) => Some(TelegramLink::Name {
            name: name.to_string(),
            message: parts.next_back().or(second).and_then(|id| id.parse().ok()),
            start: parameter(query, "start").unwrap_or_default(),
        }),
        _ => None,
    }
}

impl Client {
    // ---- People -----------------------------------------------------------------------------

    pub(crate) fn load_self(&self) {
        let me = PeerId::user(self.me());
        self.try_ask(call("users.getFullUser").arg("id", tl("inputUserSelf")), move |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj() else { return };
            client.take_people(object);
            let bio = object.obj("full_user").map(|full| convert::text(full, "about")).unwrap_or_default();
            client.change(Part::ACCOUNT, |store| {
                store.ensure_private_chat(me.bare());
                if let Some(user) = store.users.get_mut(&me.bare()) {
                    user.bio = bio;
                }
            });
            client.note_account();
        });
    }

    pub(crate) fn refresh_user(&self, id: i64) {
        self.try_ask(call("users.getUsers").arg("id", vec![self.input_user(id)]), |client, answer| {
            let Ok(value) = answer else { return };
            let users: Vec<User> = value
                .as_vec()
                .unwrap_or_default()
                .iter()
                .filter_map(TlValue::as_obj)
                .filter_map(convert::user)
                .collect();
            client.change(Part::CHATS, |store| users.into_iter().for_each(|user| store.upsert_user(user)));
        });
    }

    pub(crate) fn load_contacts(&self) {
        self.try_ask(call("contacts.getContacts").arg("hash", 0i64), |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj().filter(|object| object.name == "contacts.contacts") else { return };
            client.take_people(object);
            let contacts = objects(object, "contacts").filter_map(|contact| contact.long("user_id")).collect();
            client.change(Part::ACCOUNT, |store| store.contacts = contacts);
        });
    }

    /// Adds somebody by phone number and hands over who it is.
    pub fn add_contact_by_phone(
        &self,
        phone: &str,
        first_name: &str,
        last_name: &str,
        done: impl FnOnce(PeerId) + 'static,
    ) {
        let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
        if digits.len() < 7 || first_name.trim().is_empty() {
            return self.complain("Enter a first name and a phone number with the country code.");
        }
        if !self.is_live() {
            return self.say("The demo has no directory of phone numbers.");
        }
        let contact = tl("inputPhoneContact")
            .arg("client_id", random_i64())
            .arg("phone", format!("+{digits}"))
            .arg("first_name", first_name.trim())
            .arg("last_name", last_name.trim());
        self.ask(call("contacts.importContacts").arg("contacts", vec![contact]), move |client, value| {
            let Some(object) = value.as_obj() else { return };
            client.take_people(object);
            let found = objects(object, "imported").find_map(|entry| entry.long("user_id"));
            match found {
                Some(id) => {
                    client.change(Part::ACCOUNT, |store| {
                        store.contacts.push(id);
                        store.ensure_private_chat(id);
                    });
                    done(PeerId::user(id));
                }
                None => client.say("This number is not on Telegram."),
            }
        });
    }

    /// Adds somebody, who may see the number of the user then when `shares_number` is set.
    pub fn add_contact(&self, id: i64, first_name: &str, last_name: &str, shares_number: bool) {
        if first_name.trim().is_empty() {
            return self.complain("A contact needs a first name.");
        }
        let phone = self.store.borrow().users.get(&id).map(|user| user.phone.clone()).unwrap_or_default();
        self.change(Part::ALL, |store| {
            if let Some(mut user) = store.users.get(&id).cloned() {
                user.first_name = first_name.trim().to_string();
                user.last_name = last_name.trim().to_string();
                user.is_contact = true;
                user.min = false;
                store.upsert_user(user);
            }
            if !store.contacts.contains(&id) {
                store.contacts.push(id);
            }
            if let Some(chat) = store.chats.get_mut(&PeerId::user(id)) {
                chat.bar.hide();
            }
        });
        if self.is_live() {
            let query = call("contacts.addContact")
                .flag("add_phone_privacy_exception", shares_number)
                .arg("id", self.input_user(id))
                .arg("first_name", first_name.trim())
                .arg("last_name", last_name.trim())
                .arg("phone", phone);
            self.act(query);
        }
    }

    pub fn delete_contact(&self, id: i64) {
        self.change(Part::ALL, |store| {
            store.contacts.retain(|&known| known != id);
            if let Some(user) = store.users.get_mut(&id) {
                user.is_contact = false;
            }
        });
        if self.is_live() {
            self.act(call("contacts.deleteContacts").arg("id", vec![self.input_user(id)]));
        }
    }

    pub fn block(&self, peer: PeerId, blocked: bool) {
        self.change(Part::ALL, |store| set_blocked(store, peer, blocked));
        let name = self.store.borrow().peer_name(peer);
        self.say(if blocked { format!("{name} is blocked.") } else { format!("{name} was unblocked.") });
        if self.is_live() {
            let query = call(if blocked { "contacts.block" } else { "contacts.unblock" });
            self.ask(query.arg("id", self.input_peer(peer)), |_, _| {});
        }
    }

    pub fn load_blocked(&self) {
        if !self.is_live() {
            return;
        }
        self.try_ask(call("contacts.getBlocked").arg("offset", 0).arg("limit", 100), |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj() else { return };
            client.take_people(object);
            let blocked: Vec<PeerId> = objects(object, "blocked").filter_map(|entry| peer_of(entry, "peer_id")).collect();
            client.change(Part::ACCOUNT, |store| {
                store.blocked.clear();
                for peer in blocked {
                    set_blocked(store, peer, true);
                }
            });
        });
    }

    // ---- The profile ------------------------------------------------------------------------

    pub fn update_profile(&self, first_name: &str, last_name: &str, bio: &str) {
        let (first, last, bio) = (first_name.trim(), last_name.trim(), bio.trim());
        if first.is_empty() {
            return self.complain("The first name cannot be empty.");
        }
        if bio.chars().count() > 70 && !self.store.borrow().self_user().is_some_and(|user| user.is_premium) {
            return self.complain("The bio has at most 70 characters.");
        }
        self.change(Part::ALL, |store| {
            let me = store.me;
            if let Some(user) = store.users.get_mut(&me) {
                user.first_name = first.to_string();
                user.last_name = last.to_string();
                user.bio = bio.to_string();
            }
        });
        if !self.is_live() {
            return self.say("Your profile was updated.");
        }
        let query = call("account.updateProfile").arg("first_name", first).arg("last_name", last).arg("about", bio);
        self.try_ask(query, |client, answer| match answer {
            Ok(_) => client.say("Your profile was updated."),
            Err(error) => {
                client.complain(explain(&error));
                client.load_self();
            }
        });
    }

    pub fn set_username(&self, username: &str) {
        let username = username.trim().trim_start_matches('@').to_string();
        let apply = {
            let username = username.clone();
            move |client: &Client| {
                client.change(Part::ALL, |store| {
                    let me = store.me;
                    if let Some(user) = store.users.get_mut(&me) {
                        user.username = username;
                    }
                });
                client.say("Your username was updated.");
            }
        };
        if !self.is_live() {
            return apply(self);
        }
        self.ask(call("account.updateUsername").arg("username", username), move |client, _| apply(client));
    }

    /// Says whether a username is free, for the field where it is typed.
    pub fn check_username(&self, username: &str, done: impl FnOnce(Result<(), String>) + 'static) {
        let username = username.trim().trim_start_matches('@').to_string();
        let valid = (5..=32).contains(&username.len())
            && username.starts_with(|first: char| first.is_ascii_alphabetic())
            && username.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
        if !valid {
            return done(Err("Use 5 to 32 letters, digits or underscores, and start with a letter.".into()));
        }
        if !self.is_live() {
            return done(match self.store.borrow().find_username(&username) {
                Some(peer) if peer != self.store.borrow().self_peer() => Err("This username is taken.".into()),
                _ => Ok(()),
            });
        }
        self.try_ask(call("account.checkUsername").arg("username", username), |_, answer| {
            done(match answer {
                Ok(TlValue::Bool(true)) => Ok(()),
                Ok(_) => Err("This username is taken.".into()),
                Err(error) => Err(explain(&error)),
            });
        });
    }

    pub fn set_profile_photo(&self, file: PickedFile) {
        let me = PeerId::user(self.me());
        self.show_photo(me, &file);
        if !self.is_live() {
            return;
        }
        self.upload("upload/photo/self".into(), file.bytes, file.name, |client, uploaded| match uploaded {
            Ok(uploaded) => client.ask(call("photos.uploadProfilePhoto").arg("file", uploaded), |client, value| {
                if let Some(object) = value.as_obj() {
                    client.take_people(object);
                }
                client.say("Your photo was updated.");
            }),
            Err(error) => client.complain(error),
        });
    }

    pub fn delete_profile_photo(&self) {
        self.change(Part::ALL, |store| {
            let me = store.me;
            if let Some(user) = store.users.get_mut(&me) {
                user.photo = None;
            }
        });
        if self.is_live() {
            self.ask(call("photos.updateProfilePhoto").arg("id", tl("inputPhotoEmpty")), |client, value| {
                if let Some(object) = value.as_obj() {
                    client.take_people(object);
                }
            });
        }
    }

    // ---- Privacy and sessions ---------------------------------------------------------------

    pub fn load_privacy(&self) {
        if !self.is_live() || !self.first_time("privacy") {
            return;
        }
        for key in PrivacyKey::ALL {
            self.try_ask(call("account.getPrivacy").arg("key", convert::privacy_key_tl(key)), move |client, answer| {
                let Ok(value) = answer else { return client.forget_asked("privacy") };
                if let Some(object) = value.as_obj() {
                    let rule = convert::privacy_rule(object.vec("rules"));
                    client.change(Part::ACCOUNT, |store| store.privacy.insert(key, rule));
                }
            });
        }
    }

    pub fn set_privacy(&self, key: PrivacyKey, rule: PrivacyRule) {
        let before = self.change(Part::ACCOUNT, |store| store.privacy.insert(key, rule));
        if !self.is_live() {
            return;
        }
        let query = call("account.setPrivacy")
            .arg("key", convert::privacy_key_tl(key))
            .arg("rules", convert::privacy_rule_tl(rule));
        self.try_ask(query, move |client, answer| {
            if let Err(error) = answer {
                client.change(Part::ACCOUNT, |store| match before {
                    Some(before) => store.privacy.insert(key, before),
                    None => store.privacy.remove(&key),
                });
                client.complain(explain(&error));
            }
        });
    }

    pub fn load_sessions(&self) {
        if !self.is_live() {
            return;
        }
        self.try_ask(call("account.getAuthorizations"), |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj() else { return };
            let mut sessions: Vec<Session> = objects(object, "authorizations").filter_map(convert::session).collect();
            sessions.sort_by_key(|session| (!session.current, std::cmp::Reverse(session.active)));
            client.change(Part::ACCOUNT, |store| store.sessions = sessions);
        });
    }

    pub fn end_session(&self, hash: i64) {
        if !self.is_live() {
            self.change(Part::ACCOUNT, |store| store.sessions.retain(|session| session.hash != hash));
            return;
        }
        self.ask(call("account.resetAuthorization").arg("hash", hash), |client, _| client.load_sessions());
    }

    pub fn end_other_sessions(&self) {
        if !self.is_live() {
            self.change(Part::ACCOUNT, |store| store.sessions.retain(|session| session.current));
            return;
        }
        self.ask(call("auth.resetAuthorizations"), |client, _| client.load_sessions());
    }

    // ---- Stickers and GIFs ------------------------------------------------------------------

    /// Loads the sticker sets and saved GIFs when the panel is opened.
    pub fn load_stickers(&self) {
        if !self.is_live() {
            return;
        }
        if self.first_time("stickers") {
            self.load_recent_stickers();
            self.load_favorite_stickers();
            self.try_ask(call("messages.getAllStickers").arg("hash", 0i64), |client, answer| {
                let Ok(value) = answer else { return client.forget_asked("stickers") };
                let Some(object) = value.as_obj() else { return };
                let sets: Vec<StickerSet> = objects(object, "sets").filter_map(convert::sticker_set).collect();
                client.change(Part::ACCOUNT, |store| {
                    let known = std::mem::take(&mut store.sticker_sets);
                    store.sticker_sets = sets
                        .into_iter()
                        .map(|set| known.iter().find(|old| old.id == set.id && old.loaded).cloned().unwrap_or(set))
                        .collect();
                });
            });
        }
        if self.first_time("gifs") {
            self.try_ask(call("messages.getSavedGifs").arg("hash", 0i64), |client, answer| {
                let Ok(value) = answer else { return client.forget_asked("gifs") };
                let Some(object) = value.as_obj() else { return };
                let gifs = objects(object, "gifs").filter_map(|gif| convert::document(gif, false)).collect();
                client.change(Part::ACCOUNT, |store| store.saved_gifs = gifs);
            });
        }
    }

    pub(crate) fn load_recent_stickers(&self) {
        self.try_ask(call("messages.getRecentStickers").arg("hash", 0i64), |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj().filter(|object| object.name == "messages.recentStickers") else { return };
            let recent: Vec<Document> =
                objects(object, "stickers").filter_map(|sticker| convert::document(sticker, false)).take(30).collect();
            client.change(Part::ACCOUNT, |store| store.recent_stickers = recent);
        });
    }

    /// Loads the stickers of a set, and hands over the set when it is not one of the user.
    pub fn load_sticker_set(&self, id: i64, access_hash: i64, done: impl FnOnce(StickerSet, bool) + 'static) {
        let known = self.store.borrow().sticker_sets.iter().find(|set| set.id == id).cloned();
        if let Some(set) = known.clone().filter(|set| set.loaded) {
            return done(set, true);
        }
        if !self.is_live() {
            return;
        }
        let set = tl("inputStickerSetID").arg("id", id).arg("access_hash", access_hash);
        self.ask_sticker_set(set, done);
    }

    fn ask_sticker_set(&self, set: Tl, done: impl FnOnce(StickerSet, bool) + 'static) {
        self.ask(call("messages.getStickerSet").arg("stickerset", set).arg("hash", 0), move |client, value| {
            let Some(object) = value.as_obj() else { return };
            let Some(mut set) = object.obj("set").and_then(convert::sticker_set) else { return };
            set.stickers = objects(object, "documents").filter_map(|sticker| convert::document(sticker, false)).collect();
            set.loaded = true;
            let installed = client.change(Part::ACCOUNT, |store| {
                match store.sticker_sets.iter_mut().find(|known| known.id == set.id) {
                    Some(known) => {
                        *known = set.clone();
                        true
                    }
                    None => false,
                }
            });
            done(set, installed);
        });
    }

    pub fn install_sticker_set(&self, set: &StickerSet, install: bool) {
        self.change(Part::ACCOUNT, |store| {
            store.sticker_sets.retain(|known| known.id != set.id);
            if install {
                store.sticker_sets.insert(0, set.clone());
            }
        });
        if self.is_live() {
            let id = tl("inputStickerSetID").arg("id", set.id).arg("access_hash", set.access_hash);
            self.ask(
                match install {
                    true => call("messages.installStickerSet").arg("stickerset", id).arg("archived", false),
                    false => call("messages.uninstallStickerSet").arg("stickerset", id),
                },
                |_, _| {},
            );
        }
    }

    pub fn save_gif(&self, document: &Document, saved: bool) {
        self.change(Part::ACCOUNT, |store| {
            store.saved_gifs.retain(|known| known.id != document.id);
            if saved {
                store.saved_gifs.insert(0, document.clone());
            }
        });
        if let (true, FileSource::Document { id, access_hash, reference, .. }) = (self.is_live(), &document.file.source) {
            let gif = crate::actions::input_document(*id, *access_hash, reference);
            self.ask(call("messages.saveGif").arg("id", gif).arg("unsave", !saved), |_, _| {});
        }
    }

    // ---- Links ------------------------------------------------------------------------------

    /// Finds out where a link leads. Links outside of Telegram come back as they are.
    pub fn follow(&self, link: &str, done: impl FnOnce(LinkTarget) + 'static) {
        let Some(target) = parse_link(link) else {
            return done(LinkTarget::Outside(text::with_scheme(link)));
        };
        match target {
            TelegramLink::Name { name, message, start } => self.find_peer(&name, move |peer| {
                done(LinkTarget::Chat { peer, message: message.map(MessageId::server), start });
            }),
            TelegramLink::Page { name, page, start } => {
                self.find_peer(&name, move |bot| done(LinkTarget::Page { bot, name: page, start }));
            }
            TelegramLink::MenuApp { bot, chat, start, choose } => self.find_peer(&bot, move |bot| match chat {
                Some(chat) => crate::client().find_peer(&chat, move |chat| done(LinkTarget::MenuApp { bot, chat: Some(chat), start, choose })),
                None => done(LinkTarget::MenuApp { bot, chat: None, start, choose }),
            }),
            TelegramLink::Private { channel, message } => {
                let peer = PeerId::channel(channel);
                if self.store.borrow().chats.contains_key(&peer) {
                    let message = Some(MessageId::server(message));
                    done(LinkTarget::Chat { peer, message, start: String::new() });
                } else {
                    self.complain("You are not a member of this chat.");
                }
            }
            TelegramLink::Invite(hash) => self.check_invite(hash, done),
            TelegramLink::Folder(slug) => self.find_folder_link(slug, |invite| done(LinkTarget::Folder(invite))),
            TelegramLink::Stickers(name) => {
                if !self.is_live() {
                    return done(LinkTarget::Outside(format!("https://t.me/addstickers/{name}")));
                }
                let set = tl("inputStickerSetShortName").arg("short_name", name);
                self.ask_sticker_set(set, |set, installed| {
                    if !installed {
                        crate::client().install_sticker_set(&set, true);
                    }
                    crate::client().say(format!("The stickers “{}” were added.", set.title));
                });
            }
        }
    }

    /// Finds the peer with a public name, or with a phone number that starts with `+`.
    pub fn find_peer(&self, name: &str, done: impl FnOnce(PeerId) + 'static) {
        let name = name.trim_start_matches('@').to_string();
        let phone = name.strip_prefix('+').map(str::to_string);
        let known = match &phone {
            Some(phone) => self.store.borrow().users.values().find(|user| user.phone.trim_start_matches('+') == phone).map(User::peer),
            None => self.store.borrow().find_username(&name),
        };
        if let Some(peer) = known {
            if peer.is_user() {
                self.change(Part::CHATS, |store| store.ensure_private_chat(peer.bare()));
            }
            return done(peer);
        }
        if !self.is_live() {
            return self.say(format!("{}{name} is not part of the demo.", if phone.is_some() { "" } else { "@" }));
        }
        let query = match phone {
            Some(phone) => call("contacts.resolvePhone").arg("phone", phone),
            None => call("contacts.resolveUsername").arg("username", name),
        };
        self.ask(query, move |client, value| {
            let Some(object) = value.as_obj() else { return };
            client.take_people(object);
            if let Some(peer) = peer_of(object, "peer") {
                if peer.is_user() {
                    client.change(Part::CHATS, |store| store.ensure_private_chat(peer.bare()));
                }
                done(peer);
            }
        });
    }

    fn check_invite(&self, hash: String, done: impl FnOnce(LinkTarget) + 'static) {
        if !self.is_live() {
            return self.say("The demo has no invite links.");
        }
        self.ask(call("messages.checkChatInvite").arg("hash", &hash), move |client, value| {
            let Some(object) = value.as_obj() else { return };
            if let Some((chat, partial)) = object.obj("chat").and_then(convert::chat) {
                let peer = chat.id;
                client.change(Part::CHATS, |store| store.upsert_chat(chat, partial));
                return done(LinkTarget::Chat { peer, message: None, start: String::new() });
            }
            done(LinkTarget::Invite(Invite {
                hash,
                title: convert::text(object, "title"),
                about: convert::text(object, "about"),
                members: object.int("participants_count").unwrap_or(0),
                broadcast: object.flag("broadcast"),
                needs_approval: object.flag("request_needed"),
            }));
        });
    }

    pub fn accept_invite(&self, hash: &str, done: impl FnOnce(PeerId) + 'static) {
        self.try_ask(call("messages.importChatInvite").arg("hash", hash), move |client, answer| match answer {
            Ok(value) => {
                let chat = value.as_obj().and_then(|object| objects(object, "chats").find_map(convert::chat));
                client.apply_updates(&value);
                if let Some((chat, _)) = chat {
                    client.refresh_chat(chat.id);
                    done(chat.id);
                }
            }
            Err(error) if error.message == "INVITE_REQUEST_SENT" => client.say(explain(&error)),
            Err(error) => client.complain(explain(&error)),
        });
    }

    /// Copies a text and says so.
    pub fn copy(&self, text: &str, what: &str) {
        host().copy_text(text);
        // "The link" is a good name within a sentence; as its start it is "Link".
        let what = what.strip_prefix("The ").unwrap_or(what);
        let first = what.chars().next().map(|first| first.to_uppercase().to_string()).unwrap_or_default();
        self.say(format!("{first}{} copied.", what.get(first.len()..).unwrap_or_default()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_to_telegram_are_understood() {
        let name = |name: &str, message, start: &str| {
            Some(TelegramLink::Name { name: name.into(), message, start: start.into() })
        };
        assert_eq!(name("durov", None, ""), parse_link("https://t.me/durov"));
        assert_eq!(name("durov", Some(12), ""), parse_link("t.me/durov/12"));
        assert_eq!(name("durov", Some(12), ""), parse_link("https://t.me/durov/3/12"));
        assert_eq!(name("SomeBot", None, "abc"), parse_link("https://t.me/SomeBot?start=abc"));
        assert_eq!(name("durov", Some(5), ""), parse_link("tg://resolve?domain=durov&post=5"));
        assert_eq!(Some(TelegramLink::Invite("AbC".into())), parse_link("https://t.me/+AbC"));
        assert_eq!(Some(TelegramLink::Invite("AbC".into())), parse_link("https://t.me/joinchat/AbC"));
        assert_eq!(Some(TelegramLink::Private { channel: 77, message: 9 }), parse_link("https://t.me/c/77/9"));
        let page = |page: Option<&str>, start: &str| {
            Some(TelegramLink::Page { name: "SomeBot".into(), page: page.map(str::to_string), start: start.into() })
        };
        assert_eq!(page(Some("shop"), "abc"), parse_link("https://t.me/SomeBot/shop?startapp=abc"));
        assert_eq!(page(Some("shop"), ""), parse_link("t.me/SomeBot/shop"));
        assert_eq!(page(None, ""), parse_link("https://t.me/SomeBot?startapp"));
        assert_eq!(page(None, "abc"), parse_link("https://t.me/SomeBot?startapp=abc"));
        assert_eq!(page(Some("shop"), "abc"), parse_link("tg://resolve?domain=SomeBot&appname=shop&startapp=abc"));
        let app = |chat: Option<&str>, start: &str, choose: Option<&str>| {
            Some(TelegramLink::MenuApp { bot: "SomeBot".into(), chat: chat.map(str::to_string), start: start.into(), choose: choose.map(AppPlaces::parse) })
        };
        assert_eq!(app(None, "", None), parse_link("https://t.me/SomeBot?startattach"));
        assert_eq!(app(None, "abc", Some("users+groups")), parse_link("https://t.me/SomeBot?startattach=abc&choose=users+groups"));
        assert_eq!(app(Some("ada"), "abc", None), parse_link("https://t.me/ada?attach=SomeBot&startattach=abc"));
        assert_eq!(app(Some("+4912"), "", None), parse_link("tg://resolve?phone=4912&attach=SomeBot"));
        assert_eq!(Some(TelegramLink::Name { name: "+4912".into(), message: None, start: String::new() }), parse_link("https://t.me/+4912"));
        assert_eq!(Some(TelegramLink::Invite("4912aB".into())), parse_link("https://t.me/+4912aB"));
        assert_eq!(None, parse_link("https://ferroui.com/durov"));
        assert_eq!(None, parse_link("https://t.me/share?url=x"));
    }
}
