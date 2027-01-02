//! What surrounds reading: the views of posts, who has seen a message, mentions, translations and
//! the previews of links.

use crate::convert::{self, objects};
use crate::{explain, Client, Part};
use ferrogram_core::*;
use ferrogram_mtproto::call;

/// The posts that are counted together.
const POSTS: usize = 25;
/// The largest group whose readers Telegram names.
const SMALL_GROUP: i32 = 100;
/// How long Telegram remembers who has read a message.
const REMEMBERED: i64 = 7 * 86_400;

/// What can wait for the user in a chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unseen {
    Mentions,
    Reactions,
}

/// The languages of the translations, by their codes.
pub const LANGUAGES: [(&str, &str); 24] = [
    ("en", "English"),
    ("ar", "Arabic"),
    ("zh", "Chinese"),
    ("cs", "Czech"),
    ("da", "Danish"),
    ("nl", "Dutch"),
    ("fi", "Finnish"),
    ("fr", "French"),
    ("de", "German"),
    ("el", "Greek"),
    ("he", "Hebrew"),
    ("hi", "Hindi"),
    ("hu", "Hungarian"),
    ("id", "Indonesian"),
    ("it", "Italian"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("no", "Norwegian"),
    ("pl", "Polish"),
    ("pt", "Portuguese"),
    ("es", "Spanish"),
    ("sv", "Swedish"),
    ("tr", "Turkish"),
    ("uk", "Ukrainian"),
];

impl Client {
    // ---- Views ------------------------------------------------------------------------------

    /// Counts the posts up to one as viewed, each once, and learns how often others have.
    pub(crate) fn saw_posts(&self, key: ThreadKey, up_to: MessageId) {
        if !self.is_live() {
            return;
        }
        let ids: Vec<i32> = {
            let store = self.store.borrow();
            if !store.chats.get(&key.peer).is_some_and(Chat::is_broadcast) {
                return;
            }
            let Some(thread) = store.thread(key) else { return };
            thread.messages.range(..=up_to).rev().take(POSTS).filter_map(|(id, _)| id.server_id()).collect()
        };
        let ids: Vec<i32> =
            ids.into_iter().filter(|id| self.first_time(format!("post {:?} {id}", key.peer))).collect();
        if ids.is_empty() {
            return;
        }
        let query = call("messages.getMessagesViews")
            .arg("peer", self.input_peer(key.peer))
            .arg("id", ids.clone())
            .arg("increment", true);
        self.try_ask(query, move |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj() else { return };
            client.take_people(object);
            client.change(Part::MESSAGES, |store| {
                for (id, seen) in ids.iter().zip(objects(object, "views")) {
                    store.update_message(key.peer, MessageId::server(*id), |message| {
                        message.views = seen.int("views").unwrap_or(message.views);
                        message.forwards = seen.int("forwards").unwrap_or(message.forwards);
                        if let Some(replies) = seen.obj("replies").filter(|replies| replies.flag("comments")) {
                            message.comments = replies.int("replies");
                        }
                    });
                }
            });
        });
    }

    /// Tells that a voice message was played or a mention seen.
    pub fn heard(&self, peer: PeerId, ids: &[MessageId]) {
        let news: Vec<i32> = self.change(Part::MESSAGES.and(Part::CHATS), |store| {
            let mut news = Vec::new();
            for &id in ids {
                let known = store.message(peer, id).filter(|message| message.unheard);
                let Some(known) = known else { continue };
                // What others have not played yet is their matter.
                if known.outgoing {
                    continue;
                }
                store.update_message(peer, id, |message| message.unheard = false);
                if known.mentioned {
                    if let Some(chat) = store.chats.get_mut(&peer) {
                        chat.unread_mentions = (chat.unread_mentions - 1).max(0);
                    }
                }
                news.extend(id.server_id());
            }
            news
        });
        if news.is_empty() || !self.is_live() {
            return;
        }
        self.tell_seen(peer, news);
    }

    /// The messages between two are on the screen: what they say about the user was seen.
    pub fn saw(&self, key: ThreadKey, first: MessageId, last: MessageId) {
        let (mentions, reactions) = {
            let store = self.store.borrow();
            let Some(thread) = store.thread(key).filter(|_| first <= last) else { return };
            let (mut mentions, mut reactions) = (Vec::new(), Vec::new());
            for (id, message) in thread.messages.range(first..=last) {
                if message.mentioned && message.unheard && !message.is_voice() {
                    mentions.push(*id);
                }
                if message.new_reaction {
                    reactions.push(*id);
                }
            }
            (mentions, reactions)
        };
        if !mentions.is_empty() {
            self.heard(key.peer, &mentions);
        }
        if !reactions.is_empty() {
            self.see_reactions(key.peer, &reactions);
        }
    }

    /// Tells that the reactions to some messages were seen.
    pub fn see_reactions(&self, peer: PeerId, ids: &[MessageId]) {
        let news: Vec<i32> = self.change(Part::MESSAGES.and(Part::CHATS), |store| {
            let new = |id: &&MessageId| store.message(peer, **id).is_some_and(|message| message.new_reaction);
            let seen: Vec<MessageId> = ids.iter().filter(new).copied().collect();
            for &id in &seen {
                store.update_message(peer, id, |message| message.new_reaction = false);
            }
            if let Some(chat) = store.chats.get_mut(&peer) {
                chat.unread_reactions = (chat.unread_reactions - seen.len() as i32).max(0);
            }
            seen.into_iter().filter_map(MessageId::server_id).collect()
        });
        if !news.is_empty() && self.is_live() {
            self.tell_seen(peer, news);
        }
    }

    fn tell_seen(&self, peer: PeerId, ids: Vec<i32>) {
        let query = match peer.is_channel() {
            true => call("channels.readMessageContents").arg("channel", self.input_channel(peer)),
            false => call("messages.readMessageContents"),
        };
        self.try_ask(query.arg("id", ids), move |client, answer| {
            if let Ok(value) = answer {
                client.used_numbers(peer, &value);
            }
        });
    }

    /// Finds the oldest message that mentions the user, or has a reaction to one of theirs, that
    /// was not seen.
    pub fn next_unseen(&self, key: ThreadKey, what: Unseen, done: impl FnOnce(MessageId) + 'static) {
        let waits = move |message: &MessageRef| match what {
            Unseen::Mentions => message.mentioned && message.unheard,
            Unseen::Reactions => message.new_reaction,
        };
        let known = self.store.borrow().thread(key).and_then(|thread| {
            thread.messages.values().find(|message| waits(message)).map(|message| message.id)
        });
        if !self.is_live() {
            if let Some(id) = known {
                done(id);
            }
            return;
        }
        let name = match what {
            Unseen::Mentions => "messages.getUnreadMentions",
            Unseen::Reactions => "messages.getUnreadReactions",
        };
        let query = call(name)
            .arg("peer", self.input_peer(key.peer))
            .arg("top_msg_id", key.topic.filter(|&topic| topic > 1))
            .arg("offset_id", 1)
            .arg("add_offset", -1)
            .arg("limit", 1)
            .arg("max_id", 0)
            .arg("min_id", 0);
        self.ask(query, move |client, value| {
            let Some(object) = value.as_obj() else { return };
            let found = client.take_messages(object).into_iter().next().map(|message| message.id).or(known);
            match found {
                Some(id) => done(id),
                // The number was out of date.
                None => client.forget_unseen(key.peer, what),
            }
        });
    }

    fn forget_unseen(&self, peer: PeerId, what: Unseen) {
        self.change(Part::CHATS, |store| {
            let Some(chat) = store.chats.get_mut(&peer) else { return };
            match what {
                Unseen::Mentions => chat.unread_mentions = 0,
                Unseen::Reactions => chat.unread_reactions = 0,
            }
        });
    }

    /// Marks every mention of the user, or every reaction to their messages, as seen.
    pub fn see_all(&self, key: ThreadKey, what: Unseen) {
        self.forget_unseen(key.peer, what);
        self.change(Part::MESSAGES, |store| {
            let ids: Vec<MessageId> = store
                .thread(key)
                .map(|thread| {
                    let waits = thread.messages.values().filter(|message| match what {
                        Unseen::Mentions => message.mentioned && message.unheard,
                        Unseen::Reactions => message.new_reaction,
                    });
                    waits.map(|message| message.id).collect()
                })
                .unwrap_or_default();
            for id in ids {
                store.update_message(key.peer, id, |message| match what {
                    Unseen::Mentions => message.unheard = false,
                    Unseen::Reactions => message.new_reaction = false,
                });
            }
        });
        if !self.is_live() {
            return;
        }
        let name = match what {
            Unseen::Mentions => "messages.readMentions",
            Unseen::Reactions => "messages.readReactions",
        };
        let query =
            call(name).arg("peer", self.input_peer(key.peer)).arg("top_msg_id", key.topic.filter(|&topic| topic > 1));
        self.try_ask(query, move |client, answer| {
            if let Ok(value) = answer {
                client.used_numbers(key.peer, &value);
            }
        });
    }

    // ---- Who has seen it --------------------------------------------------------------------

    /// Whether Telegram tells who has read a message.
    pub fn can_see_readers(&self, message: &Message) -> bool {
        let store = self.store.borrow();
        let Some(chat) = store.chats.get(&message.peer) else { return false };
        let small = match chat.kind {
            ChatKind::Private => true,
            ChatKind::Group | ChatKind::Supergroup => (1..=SMALL_GROUP).contains(&chat.member_count),
            _ => false,
        };
        let read = message.id.server_id().is_some_and(|id| id <= store.read_by_others(message.peer, message.topic));
        small && message.outgoing && (read || !message.peer.is_user()) && time::now() - message.date < REMEMBERED
    }

    /// Who has read a message of the user, and when. The date is zero when it is not told.
    pub fn readers(&self, peer: PeerId, id: MessageId, done: impl FnOnce(Vec<(PeerId, i64)>) + 'static) {
        if !self.is_live() {
            let store = self.store.borrow();
            let Some(message) = store.message(peer, id) else { return done(Vec::new()) };
            let chat = store.chats.get(&peer);
            let read = id.server_id().is_some_and(|id| id <= store.read_by_others(peer, message.topic));
            let people: Vec<i64> = match peer.is_user() {
                true => vec![peer.bare()],
                false => chat.map(|chat| chat.members.iter().map(|member| member.user).collect()).unwrap_or_default(),
            };
            let now = time::now();
            let readers = people.into_iter().filter(|&user| read && user != store.me).enumerate();
            let readers =
                readers.map(|(at, user)| (PeerId::user(user), (message.date + 90 * (at as i64 + 1)).min(now))).collect();
            drop(store);
            return done(readers);
        }
        let number = id.server_id().unwrap_or(0);
        let query = match peer.is_user() {
            true => call("messages.getOutboxReadDate"),
            false => call("messages.getMessageReadParticipants"),
        };
        self.try_ask(query.arg("peer", self.input_peer(peer)).arg("msg_id", number), move |client, answer| {
            let value = match answer {
                Ok(value) => value,
                // The other side hides when it reads, or the user does.
                Err(error) if error.message.contains("PRIVACY_RESTRICTED") => return done(vec![(peer, 0)]),
                Err(error) => {
                    client.complain(explain(&error));
                    return done(Vec::new());
                }
            };
            if let Some(date) = value.as_obj().and_then(|object| object.int("date")) {
                return done(vec![(peer, date as i64)]);
            }
            let readers = value.as_vec().unwrap_or_default().iter().filter_map(|reader| {
                let reader = reader.as_obj()?;
                Some((PeerId::user(reader.long("user_id")?), reader.int("date").unwrap_or(0) as i64))
            });
            done(readers.collect());
        });
    }

    // ---- Translations -----------------------------------------------------------------------

    /// Shows a message in the language of the user, or again as it was written.
    pub fn translate(&self, peer: PeerId, id: MessageId, show: bool) {
        if !show {
            self.change(Part::TRANSLATIONS, |store| store.translations.remove(&(peer, id)));
            return;
        }
        let Some(message) = self.message(peer, id) else { return };
        if !self.is_live() {
            return match demo::translation(&message.body.text) {
                Some(text) => {
                    self.change(Part::TRANSLATIONS, |store| store.translations.insert((peer, id), text::parse_markup(text)));
                }
                None => self.complain("The demo has no translation of this message."),
            };
        }
        let language = self.settings.with_untracked(|settings| settings.translate_to.clone());
        let query = call("messages.translateText")
            .arg("peer", self.input_peer(peer))
            .arg("id", vec![id.server_id().unwrap_or(0)])
            .arg("to_lang", language);
        self.ask(query, move |client, value| {
            let translated = value
                .as_obj()
                .and_then(|object| objects(object, "result").next())
                .map(|text| convert::rich_text(text.str("text").unwrap_or_default(), text.vec("entities")));
            match translated.filter(|body| !body.text.is_empty()) {
                Some(body) => client.change(Part::TRANSLATIONS, |store| {
                    store.translations.insert((peer, id), body);
                }),
                None => client.complain("Telegram could not translate this message."),
            }
        });
    }

    // ---- Links ------------------------------------------------------------------------------

    /// Finds out how the first link of a text will look.
    pub fn link_preview(&self, text: &str, done: impl FnOnce(Option<WebPage>) + 'static) {
        if !self.is_live() {
            return done(text::first_link(text).and_then(|link| demo::web_page(&link)));
        }
        let query = call("messages.getWebPagePreview").arg("message", text);
        self.try_ask(query, move |client, answer| {
            let Ok(value) = answer else { return done(None) };
            let Some(object) = value.as_obj() else { return done(None) };
            client.take_people(object);
            let media = object.obj("media").and_then(|media| convert::media(media, time::now()));
            done(match media {
                Some(Media::WebPage(page)) => Some(page),
                _ => None,
            });
        });
    }

    // ---- What administrators did ------------------------------------------------------------

    /// The recent actions in a group or a channel, newest first, older than `before`.
    pub fn recent_actions(&self, peer: PeerId, before: i64, done: impl FnOnce(Vec<LogEntry>) + 'static) {
        if !self.is_live() {
            let entries = if before == 0 { demo::recent_actions(&self.store.borrow(), peer) } else { Vec::new() };
            return done(entries);
        }
        let query = call("channels.getAdminLog")
            .arg("channel", self.input_channel(peer))
            .arg("q", "")
            .arg("max_id", before)
            .arg("min_id", 0i64)
            .arg("limit", 50);
        self.try_ask(query, move |client, answer| {
            let value = match answer {
                Ok(value) => value,
                Err(error) => {
                    client.complain(explain(&error));
                    return done(Vec::new());
                }
            };
            let Some(object) = value.as_obj() else { return done(Vec::new()) };
            client.take_people(object);
            let store = client.store.borrow();
            let entries = objects(object, "events").filter_map(|event| convert::log_entry(event, &store)).collect();
            drop(store);
            done(entries);
        });
    }

    /// Forbids or allows to forward and to save what is written in a chat.
    pub fn protect(&self, peer: PeerId, protected: bool) {
        self.change(Part::CHATS, |store| {
            if let Some(chat) = store.chats.get_mut(&peer) {
                chat.protected = protected;
            }
        });
        if self.is_live() {
            self.act(call("messages.toggleNoForwards").arg("peer", self.input_peer(peer)).arg("enabled", protected));
        }
    }

    // ---- Finding stickers -------------------------------------------------------------------

    /// Finds sticker sets by their names, or the ones that are popular now. The first stickers of each
    /// come along.
    pub fn find_sticker_sets(&self, words: &str, done: impl FnOnce(Vec<StickerSet>) + 'static) {
        let words = words.trim().to_string();
        if !self.is_live() {
            let store = self.store.borrow();
            let lower = words.to_lowercase();
            let sets = store.sticker_sets.iter().filter(|set| set.title.to_lowercase().contains(&lower)).cloned().collect();
            drop(store);
            return done(sets);
        }
        let query = match words.is_empty() {
            true => call("messages.getFeaturedStickers").arg("hash", 0i64),
            false => call("messages.searchStickerSets").arg("q", words).arg("hash", 0i64),
        };
        self.try_ask(query, move |_, answer| {
            let Ok(value) = answer else { return done(Vec::new()) };
            let Some(object) = value.as_obj() else { return done(Vec::new()) };
            let sets = objects(object, "sets").filter_map(|covered| {
                let mut set = covered.obj("set").and_then(convert::sticker_set)?;
                let covers = objects(covered, "covers").chain(objects(covered, "documents")).chain(covered.obj("cover"));
                set.stickers = covers.filter_map(|cover| convert::document(cover, false)).take(5).collect();
                Some(set)
            });
            done(sets.take(40).collect());
        });
    }

    /// The stickers that go with an emoji.
    pub fn stickers_of(&self, emoji: &str, done: impl FnOnce(Vec<Document>) + 'static) {
        if !self.is_live() {
            let store = self.store.borrow();
            let has = |document: &&Document| match &document.kind {
                DocumentKind::Sticker { emoji: own, .. } => own.trim_end_matches('\u{fe0f}') == emoji.trim_end_matches('\u{fe0f}'),
                _ => false,
            };
            let found = store.sticker_sets.iter().flat_map(|set| &set.stickers).filter(has).cloned().collect();
            drop(store);
            return done(found);
        }
        self.try_ask(call("messages.getStickers").arg("emoticon", emoji).arg("hash", 0i64), |_, answer| {
            let Ok(value) = answer else { return done(Vec::new()) };
            let Some(object) = value.as_obj() else { return done(Vec::new()) };
            done(objects(object, "stickers").filter_map(|found| convert::document(found, false)).take(40).collect());
        });
    }
}
