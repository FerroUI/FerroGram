//! What the user does with messages: reading, writing, sending files, changing and searching.

use crate::convert::{self, objects, peer_of};
use crate::host::{PickedFile, Recording};
use crate::updates::set_draft;
use crate::{explain, Client, Part};
use ferrogram_core::text::{parse_markup, utf16_len};
use ferrogram_core::*;
use ferrogram_mtproto::{call, random_i64, tl, Tl, TlObject, TlValue};
use std::collections::HashSet;
use std::rc::Rc;

/// The messages of a page of the history.
const PAGE: i32 = 50;
/// The longest text of a message and of a caption.
const LONGEST_TEXT: usize = 4096;
const LONGEST_CAPTION: usize = 1024;

/// How a message is sent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SendOptions {
    pub reply_to: Option<MessageId>,
    /// The part of the message that is answered.
    pub quote: String,
    pub silent: bool,
    /// When the message is sent later.
    pub schedule: Option<i64>,
    pub no_link_preview: bool,
    /// How long a photo, a video or a voice message is there after it was opened.
    pub lasts: Option<Lasts>,
    /// The effect that plays over it, or 0. Only in chats with one person.
    pub effect: i64,
}

/// The kinds of shared content a profile lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MediaKind {
    Media,
    Files,
    Links,
    Music,
    Voice,
    Gifs,
}

impl MediaKind {
    pub const ALL: [MediaKind; 6] = [Self::Media, Self::Files, Self::Links, Self::Music, Self::Voice, Self::Gifs];

    pub fn label(self) -> &'static str {
        match self {
            Self::Media => "Media",
            Self::Files => "Files",
            Self::Links => "Links",
            Self::Music => "Music",
            Self::Voice => "Voice",
            Self::Gifs => "GIFs",
        }
    }

    fn filter(self) -> &'static str {
        match self {
            Self::Media => "inputMessagesFilterPhotoVideo",
            Self::Files => "inputMessagesFilterDocument",
            Self::Links => "inputMessagesFilterUrl",
            Self::Music => "inputMessagesFilterMusic",
            Self::Voice => "inputMessagesFilterRoundVoice",
            Self::Gifs => "inputMessagesFilterGif",
        }
    }

    fn has(self, message: &Message) -> bool {
        match (&message.media, self) {
            (Some(Media::Photo(_)), Self::Media) => true,
            (Some(Media::Document(document)), kind) => match &document.kind {
                DocumentKind::Video { round: false } => kind == Self::Media,
                DocumentKind::File => kind == Self::Files,
                DocumentKind::Audio { .. } => kind == Self::Music,
                DocumentKind::Voice { .. } | DocumentKind::Video { round: true } => kind == Self::Voice,
                DocumentKind::Gif => kind == Self::Gifs,
                DocumentKind::Sticker { .. } => false,
            },
            (_, Self::Links) => message
                .body
                .entities
                .iter()
                .any(|entity| matches!(entity.kind, EntityKind::Url | EntityKind::TextUrl(_))),
            _ => false,
        }
    }
}

/// What a search found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchResult {
    pub peers: Vec<PeerId>,
    /// Chats that somebody pays for to be found.
    pub sponsored: Vec<SponsoredPeer>,
    /// Public chats and people that are not in the list.
    pub global: Vec<PeerId>,
    pub messages: Vec<MessageRef>,
    /// All messages that match, which can be more than those that are here.
    pub total: i32,
    pub loading: bool,
}

impl Client {
    // ---- Naming peers for the server --------------------------------------------------------

    pub(crate) fn input_peer(&self, peer: PeerId) -> Tl {
        let store = self.store.borrow();
        match peer.kind() {
            _ if peer.is_user() && peer.bare() == store.me => tl("inputPeerSelf"),
            PeerKind::User => tl("inputPeerUser")
                .arg("user_id", peer.bare())
                .arg("access_hash", store.users.get(&peer.bare()).map_or(0, |user| user.access_hash)),
            PeerKind::Group => tl("inputPeerChat").arg("chat_id", peer.bare()),
            PeerKind::Channel => tl("inputPeerChannel")
                .arg("channel_id", peer.bare())
                .arg("access_hash", store.chats.get(&peer).map_or(0, |chat| chat.access_hash)),
        }
    }

    pub(crate) fn input_user(&self, id: i64) -> Tl {
        let store = self.store.borrow();
        if id == store.me {
            return tl("inputUserSelf");
        }
        tl("inputUser")
            .arg("user_id", id)
            .arg("access_hash", store.users.get(&id).map_or(0, |user| user.access_hash))
    }

    /// What the server needs to know about the format of a text.
    pub(crate) fn entities(&self, body: &RichText) -> Option<Vec<Tl>> {
        convert::entities_tl(body, |user| self.input_user(user))
    }

    pub(crate) fn input_channel(&self, peer: PeerId) -> Tl {
        tl("inputChannel")
            .arg("channel_id", peer.bare())
            .arg("access_hash", self.store.borrow().chats.get(&peer).map_or(0, |chat| chat.access_hash))
    }

    // ---- Reading ----------------------------------------------------------------------------

    /// Opens a chat: loads the end of its history, or the place where the user stopped reading.
    pub fn open(&self, key: ThreadKey) {
        if key.peer.is_user() {
            self.change(Part::CHATS, |store| store.ensure_private_chat(key.peer.bare()));
        }
        let (loaded, loading, unread, read) = {
            let store = self.store.borrow();
            let thread = store.thread(key);
            let (unread, read) = store.reading(key);
            (thread.is_some_and(|thread| thread.loaded), thread.is_some_and(|thread| thread.loading), unread, read)
        };
        self.load_sponsored(key.peer);
        self.load_bar(key.peer);
        if !self.is_live() {
            if !loaded {
                self.change(Part::MESSAGES, |store| {
                    let all = store.thread(ThreadKey::chat(key.peer)).filter(|_| key.from.is_some());
                    let own = all.map(|thread| thread.messages.values().filter(|message| message.saved_from == key.from).map(|message| (*message.0).clone()).collect());
                    store.load(key, own.unwrap_or_default(), LoadedPart::Latest { complete: true });
                });
            }
            return;
        }
        if loaded || loading {
            return;
        }
        if unread > PAGE - 10 && read > 0 {
            self.load_page(key, read, -(PAGE / 2), |_, _| LoadedPart::Around { has_older: true, has_newer: true });
        } else {
            self.load_latest(key);
        }
    }

    /// Loads the end of the history again, when the user jumps to it.
    pub fn load_latest(&self, key: ThreadKey) {
        self.load_page(key, 0, 0, |messages, all| LoadedPart::Latest { complete: all || messages < 20 });
    }

    pub fn load_older(&self, key: ThreadKey) {
        let oldest = {
            let store = self.store.borrow();
            let Some(thread) = store.thread(key).filter(|thread| thread.has_older && !thread.loading) else { return };
            thread.messages.keys().find_map(|id| id.server_id())
        };
        if let Some(id) = oldest {
            self.load_page(key, id, 0, |messages, all| LoadedPart::Older { complete: all || messages < 10 });
        }
    }

    pub fn load_newer(&self, key: ThreadKey) {
        let newest = {
            let store = self.store.borrow();
            let Some(thread) = store.thread(key).filter(|thread| thread.has_newer && !thread.loading) else { return };
            thread.messages.keys().rev().find_map(|id| id.server_id())
        };
        if let Some(id) = newest {
            // The message itself is part of the answer, so a page with nothing else is the end.
            self.load_page(key, id, -PAGE + 1, |messages, _| LoadedPart::Newer { complete: messages <= 1 });
        }
    }

    /// Loads the messages around one, to jump to it. Returns whether it is there already.
    pub fn load_around(&self, key: ThreadKey, id: MessageId) -> bool {
        let here = self.store.borrow().thread(key).is_some_and(|thread| thread.messages.contains_key(&id));
        if here || !self.is_live() {
            return here;
        }
        if let Some(id) = id.server_id() {
            self.load_page(key, id, -(PAGE / 2), |_, _| LoadedPart::Around { has_older: true, has_newer: true });
        }
        false
    }

    /// Finds the first message that was sent at a time or after it.
    pub fn find_by_date(&self, key: ThreadKey, date: i64, done: impl FnOnce(Option<MessageId>) + 'static) {
        if !self.is_live() {
            let store = self.store.borrow();
            let found = store.thread(key).and_then(|thread| {
                let after = thread.messages.values().find(|message| message.date >= date);
                after.or_else(|| thread.messages.values().next_back()).map(|message| message.id)
            });
            drop(store);
            return done(found);
        }
        let query = self.history_query(key);
        // One message newer than the date: the list goes back in time, so the place moves up by one.
        let query = query
            .arg("offset_id", 0)
            .arg("offset_date", date as i32)
            .arg("add_offset", -1)
            .arg("limit", 1)
            .arg("max_id", 0)
            .arg("min_id", 0)
            .arg("hash", 0i64);
        self.ask(query, move |client, value| {
            let Some(object) = value.as_obj() else { return };
            done(client.take_messages(object).first().map(|message| message.id));
        });
    }

    pub(crate) fn history_query(&self, key: ThreadKey) -> Tl {
        match (key.from, key.topic) {
            (Some(from), _) => call("messages.getSavedHistory").arg("peer", self.input_peer(from)),
            (None, Some(topic)) => call("messages.getReplies").arg("peer", self.input_peer(key.peer)).arg("msg_id", topic),
            (None, None) => call("messages.getHistory").arg("peer", self.input_peer(key.peer)),
        }
    }

    fn load_page(
        &self,
        key: ThreadKey,
        offset: i32,
        add: i32,
        part: impl Fn(usize, bool) -> LoadedPart + 'static,
    ) {
        if !self.is_live() {
            return;
        }
        self.change(Part::MESSAGES, |store| store.threads.entry(key).or_default().loading = true);
        let query = self.history_query(key);
        let query = query
            .arg("offset_id", offset)
            .arg("offset_date", 0)
            .arg("add_offset", add)
            .arg("limit", PAGE)
            .arg("max_id", 0)
            .arg("min_id", 0)
            .arg("hash", 0i64);
        self.try_ask(query, move |client, answer| {
            let value = match answer {
                Ok(value) => value,
                Err(error) => {
                    client.change(Part::MESSAGES, |store| {
                        let thread = store.threads.entry(key).or_default();
                        thread.loading = false;
                        thread.loaded = true;
                        thread.has_older = false;
                    });
                    return client.complain(explain(&error));
                }
            };
            let Some(object) = value.as_obj() else { return };
            let mut messages = client.take_messages(object);
            for message in &mut messages {
                message.topic = key.topic.or(message.topic);
            }
            let all = object.name == "messages.messages";
            let place = part(messages.len(), all);
            client.change(Part::CHATS.and(Part::MESSAGES), |store| {
                if let (Some(pts), Some(chat)) = (object.int("pts"), store.chats.get_mut(&key.peer)) {
                    if chat.pts == 0 {
                        chat.pts = pts;
                    }
                }
                store.load(key, messages, place);
            });
            client.load_answered(key);
        });
    }

    /// The messages of an answer. The people they name are taken first.
    pub(crate) fn take_messages(&self, object: &TlObject) -> Vec<Message> {
        self.take_people(object);
        let store = self.store.borrow();
        objects(object, "messages").filter_map(|value| convert::message(value, &store)).collect()
    }

    /// Loads messages that are answered by loaded ones but are not loaded themselves.
    fn load_answered(&self, key: ThreadKey) {
        let missing: HashSet<i32> = {
            let store = self.store.borrow();
            let Some(thread) = store.thread(key) else { return };
            thread
                .messages
                .values()
                .filter_map(|message| message.reply.as_ref())
                .filter(|reply| reply.sender.is_empty() && reply.peer.is_none())
                .filter_map(|reply| reply.message.server_id())
                .filter(|&id| id > 0)
                .collect()
        };
        if missing.is_empty() {
            return;
        }
        let client = self.rc();
        self.fetch_messages(key.peer, missing.into_iter().map(MessageId::server).collect(), move |found| {
            client.change(Part::MESSAGES, |store| {
                let Some(thread) = store.thread(key) else { return };
                let open: Vec<(MessageId, MessageId)> = thread
                    .messages
                    .values()
                    .filter_map(|message| Some((message.id, message.reply.as_ref()?)))
                    .filter(|(_, reply)| reply.sender.is_empty())
                    .map(|(id, reply)| (id, reply.message))
                    .collect();
                for (id, target) in open {
                    let found = found.iter().find(|message| message.id == target);
                    let (sender, excerpt) = match found {
                        Some(found) => (store.sender_name(found), found.summary()),
                        None => ("Deleted message".to_string(), String::new()),
                    };
                    store.update_message(key.peer, id, |message| {
                        if let Some(reply) = &mut message.reply {
                            reply.sender = sender.clone();
                            if reply.excerpt.is_empty() {
                                reply.excerpt = excerpt.clone();
                            }
                        }
                    });
                }
            });
        });
    }

    /// Loads single messages.
    pub(crate) fn fetch_messages(&self, peer: PeerId, ids: Vec<MessageId>, done: impl FnOnce(Vec<Message>) + 'static) {
        if !self.is_live() {
            return done(Vec::new());
        }
        let ids: Vec<Tl> =
            ids.into_iter().filter_map(|id| id.server_id()).map(|id| tl("inputMessageID").arg("id", id)).collect();
        let query = if peer.is_channel() {
            call("channels.getMessages").arg("channel", self.input_channel(peer)).arg("id", ids)
        } else {
            call("messages.getMessages").arg("id", ids)
        };
        self.try_ask(query, move |client, answer| {
            let messages = match &answer {
                Ok(value) => value.as_obj().map(|object| client.take_messages(object)).unwrap_or_default(),
                Err(_) => Vec::new(),
            };
            done(messages);
        });
    }

    /// Marks the chat as read up to a message the user has seen.
    pub fn read_up_to(&self, key: ThreadKey, id: MessageId) {
        let Some(max) = id.server_id() else { return };
        self.saw_posts(key, id);
        let needed = {
            let store = self.store.borrow();
            let Some(chat) = store.chats.get(&key.peer) else { return };
            match key.topic {
                Some(_) => {
                    let (unread, read) = store.reading(key);
                    read < max || unread > 0
                }
                None => chat.read_inbox_max < max || chat.unread_mark || chat.unread > 0 && chat.read_inbox_max <= max,
            }
        };
        if !needed {
            return;
        }
        self.change(Part::CHATS, |store| {
            match key.topic {
                Some(id) => {
                    let Some(chat) = store.chats.get_mut(&key.peer) else { return };
                    match chat.topics.iter_mut().find(|topic| topic.id == id) {
                        Some(topic) => {
                            chat.unread = (chat.unread - topic.unread).max(0);
                            topic.read_inbox_max = topic.read_inbox_max.max(max);
                            topic.unread = 0;
                        }
                        None => store.comments.entry(key).or_default().read = max,
                    }
                }
                None => store.read_inbox(key.peer, max, None),
            }
        });
        self.publish_unread();
        if !self.is_live() {
            return;
        }
        let query = match key.topic {
            Some(topic) => call("messages.readDiscussion")
                .arg("peer", self.input_peer(key.peer))
                .arg("msg_id", topic)
                .arg("read_max_id", max),
            None if key.peer.is_channel() => {
                call("channels.readHistory").arg("channel", self.input_channel(key.peer)).arg("max_id", max)
            }
            None => call("messages.readHistory").arg("peer", self.input_peer(key.peer)).arg("max_id", max),
        };
        self.try_ask(query, move |client, answer| {
            if let Ok(value) = answer {
                client.used_numbers(key.peer, &value);
            }
        });
    }

    /// Tells the others that the user is writing, at most every five seconds.
    pub fn writing(&self, key: ThreadKey) {
        let now = time::now();
        if !self.is_live() || now - self.typing_sent.get() < 5 || key.peer.is_user() && key.peer.bare() == self.me() {
            return;
        }
        self.typing_sent.set(now);
        self.tell_action(key, "sendMessageTypingAction");
    }

    pub(crate) fn tell_action(&self, key: ThreadKey, action: &'static str) {
        if self.is_live() {
            let query = call("messages.setTyping").arg("peer", self.input_peer(key.peer)).arg("action", tl(action));
            self.try_ask(query.arg("top_msg_id", key.topic), |_, _| {});
        }
    }

    pub fn save_draft(&self, key: ThreadKey, markup: &str, reply_to: Option<MessageId>) {
        let body = parse_markup(markup.trim_end());
        let same = {
            let store = self.store.borrow();
            let Some(chat) = store.chats.get(&key.peer) else { return };
            let known = match key.topic {
                Some(topic) => chat.topics.iter().find(|known| known.id == topic).and_then(|topic| topic.draft.as_ref()),
                None => chat.draft.as_ref(),
            };
            match known {
                Some(draft) => draft.body == body && draft.reply_to == reply_to,
                None => body.is_empty() && reply_to.is_none(),
            }
        };
        if same {
            return;
        }
        let draft = (!body.is_empty() || reply_to.is_some())
            .then(|| Draft { body: body.clone(), reply_to, date: time::now() });
        self.change(Part::CHATS, |store| set_draft(store, key, draft));
        if self.is_live() {
            let query = call("messages.saveDraft")
                .arg("reply_to", self.input_reply(key, &SendOptions { reply_to, ..SendOptions::default() }))
                .arg("peer", self.input_peer(key.peer))
                .arg("message", &body.text)
                .arg("entities", self.entities(&body));
            self.try_ask(query, |_, _| {});
        }
    }

    // ---- Sending ----------------------------------------------------------------------------

    pub(crate) fn input_reply(&self, key: ThreadKey, options: &SendOptions) -> Option<Tl> {
        let reply = options.reply_to.and_then(|id| id.server_id());
        let topic = key.topic.filter(|&topic| topic > 1);
        let target = reply.or(topic)?;
        let quote = (!options.quote.is_empty()).then(|| options.quote.clone());
        Some(
            tl("inputReplyToMessage")
                .arg("reply_to_msg_id", target)
                .arg("top_msg_id", topic.filter(|_| reply.is_some()))
                .arg("quote_text", quote),
        )
    }

    /// A message of this account that is on its way.
    pub(crate) fn outgoing(&self, key: ThreadKey, options: &SendOptions) -> Message {
        let store = self.store.borrow();
        let mut message = Message::new(store.next_pending_id(key.peer), key.peer, time::now());
        let me = PeerId::user(store.me);
        message.outgoing = true;
        message.topic = key.topic;
        message.saved_from = Some(me).filter(|&me| me == key.peer);
        message.sender = Some(me);
        message.sender_name = store.peer_name(me);
        message.silent = options.silent;
        message.effect = options.effect;
        message.state = SendState::Sending;
        message.random_id = random_i64();
        if let Some(chat) = store.chats.get(&key.peer).filter(|chat| chat.is_broadcast()) {
            message.post = true;
            message.sender = Some(chat.id);
            message.sender_name = chat.title.clone();
        } else if let Some(who) = store.chats.get(&key.peer).and_then(|chat| chat.writes_as) {
            message.sender = Some(who);
            message.sender_name = store.peer_name(who);
        }
        message.reply = options.reply_to.map(|id| {
            let answered = store.message(key.peer, id);
            ReplyInfo {
                message: id,
                peer: None,
                quote: options.quote.clone(),
                sender: answered.as_ref().map(|message| store.sender_name(message)).unwrap_or_default(),
                excerpt: match options.quote.is_empty() {
                    true => answered.map(|message| message.summary()).unwrap_or_default(),
                    false => options.quote.clone(),
                },
            }
        });
        message
    }

    /// Shows a message as on its way. A message for later waits in the list of planned ones.
    pub(crate) fn show_outgoing(&self, mut message: Message, options: &SendOptions) {
        if let Some(date) = options.schedule {
            if self.is_live() {
                return;
            }
            message.date = date;
            message.scheduled = true;
            message.state = SendState::Sent;
            self.change(Part::MESSAGES, |store| {
                store.scheduled.entry(message.peer).or_default().push(MessageRef::new(message));
            });
            return;
        }
        self.effect_waits(&message);
        let now = message.date;
        self.change(Part::CHATS.and(Part::MESSAGES), |store| {
            set_draft(store, message.key(), None);
            store.add_message(message, now);
        });
    }

    /// Sends a text with the marks of the composer. Long texts become several messages.
    pub fn send_text(&self, key: ThreadKey, markup: &str, options: SendOptions) {
        let mut options = options;
        for part in split_text(&parse_markup(markup), LONGEST_TEXT) {
            self.send_body(key, part, &options);
            options.reply_to = None;
            options.quote.clear();
            options.effect = 0;
        }
    }

    fn send_body(&self, key: ThreadKey, body: RichText, options: &SendOptions) {
        if body.text.trim().is_empty() {
            return;
        }
        let mut message = self.outgoing(key, options);
        message.body = body;
        if !self.is_live() && !options.no_link_preview {
            message.media = text::first_link(&message.body.text).and_then(|link| demo::web_page(&link)).map(Media::WebPage);
        }
        self.show_outgoing(message.clone(), options);
        if self.is_live() {
            self.post_text(message, options.clone());
        } else {
            self.demo_sent(key, message, options);
        }
    }

    fn post_text(&self, message: Message, options: SendOptions) {
        let query = call("messages.sendMessage")
            .flag("no_webpage", options.no_link_preview)
            .flag("silent", options.silent)
            .flag("clear_draft", true)
            .arg("peer", self.input_peer(message.peer))
            .arg("reply_to", self.input_reply(message.key(), &options))
            .arg("message", &message.body.text)
            .arg("random_id", message.random_id)
            .arg("entities", self.entities(&message.body))
            .arg("schedule_date", options.schedule.map(|date| date as i32))
            .arg("effect", (options.effect != 0).then_some(options.effect));
        self.post(query, vec![message.random_id], options.schedule.is_some());
    }

    /// Sends messages and takes the confirmation.
    pub(crate) fn post(&self, query: Tl, random: Vec<i64>, scheduled: bool) {
        self.try_ask(query, move |client, answer| match answer {
            Ok(value) => {
                let short = value.as_obj().filter(|object| object.name == "updateShortSentMessage");
                if let (Some(short), Some(&random)) = (short, random.first()) {
                    client.short_confirmation(short, random);
                }
                client.apply_updates(&value);
                if scheduled {
                    client.say("Your message has been scheduled.");
                }
            }
            Err(error) => {
                client.change(Part::MESSAGES.and(Part::CHATS), |store| {
                    for &random in &random {
                        if let Some((peer, id)) = store.find_pending(random) {
                            store.update_message(peer, id, |message| message.state = SendState::Failed);
                        }
                    }
                });
                client.complain(explain(&error));
            }
        });
    }

    fn short_confirmation(&self, short: &TlObject, random: i64) {
        let (id, date) = (short.int("id").unwrap_or(0), short.int("date").unwrap_or(0) as i64);
        let media = short.obj("media").and_then(|value| convert::media(value, date));
        let entities = short.vec("entities").to_vec();
        let place = self.change(Part::CHATS.and(Part::MESSAGES), |store| {
            let (peer, id) = store.confirm_sent(random, id, date)?;
            store.update_message(peer, id, |message| {
                message.body = convert::rich_text(&message.body.text, &entities);
                message.media = media.clone().or_else(|| message.media.clone());
            });
            Some(peer)
        });
        if let Some(peer) = place {
            self.used_numbers(peer, &TlValue::Object(short.clone()));
        }
    }

    /// Sends files. Photos and videos become one album; with `as_files` nothing is compressed.
    pub fn send_files(
        &self,
        key: ThreadKey,
        files: Vec<PickedFile>,
        caption: &str,
        as_files: bool,
        options: SendOptions,
    ) {
        let caption = parse_markup(caption);
        let (caption, rest) = match utf16_len(&caption.text) > LONGEST_CAPTION {
            true => (RichText::default(), Some(caption)),
            false => (caption, None),
        };
        let media = |file: &PickedFile| !as_files && (is_photo(file) || file.mime.starts_with("video/"));
        for (number, group) in files.chunks(10).enumerate() {
            let alike = group.iter().all(media) || !group.iter().any(media);
            let album = (group.len() > 1 && alike && options.lasts.is_none()).then(random_i64);
            let mut messages = Vec::new();
            for (index, file) in group.iter().enumerate() {
                let mut message = self.outgoing(key, &options);
                message.album = album;
                message.media = Some(for_a_while(media_of(file, as_files, message.random_id), options.lasts));
                if index == 0 && number == 0 {
                    message.body = caption.clone();
                }
                self.show_outgoing(message.clone(), &options);
                messages.push((message, file.clone()));
            }
            if !self.is_live() {
                for (message, _) in messages {
                    self.demo_sent(key, message, &options);
                }
                continue;
            }
            match album {
                Some(_) => self.post_album(messages, options.clone()),
                None => {
                    for (message, file) in messages {
                        self.post_file(message, file, options.clone());
                    }
                }
            }
        }
        if let Some(rest) = rest {
            for part in split_text(&rest, LONGEST_TEXT) {
                self.send_body(key, part, &options);
            }
        }
    }

    fn post_file(&self, message: Message, file: PickedFile, options: SendOptions) {
        self.upload(upload_key(message.random_id), file.bytes.clone(), file.name.clone(), move |client, uploaded| {
            let Some(uploaded) = client.uploaded(message.random_id, uploaded) else { return };
            let media = uploaded_media(&message, &file, uploaded);
            client.post_media(message, media, options);
        });
    }

    /// Takes the end of an upload. A message that was deleted meanwhile is not sent.
    fn uploaded(&self, random: i64, uploaded: Result<Tl, String>) -> Option<Tl> {
        let pending = self.store.borrow().find_pending(random);
        match uploaded {
            Ok(file) => pending.map(|_| file),
            Err(error) => {
                if let Some((peer, id)) = pending {
                    self.change(Part::MESSAGES, |store| {
                        store.update_message(peer, id, |message| message.state = SendState::Failed)
                    });
                    self.complain(error);
                }
                None
            }
        }
    }

    fn post_media(&self, message: Message, media: Tl, options: SendOptions) {
        let query = call("messages.sendMedia")
            .flag("silent", options.silent)
            .flag("clear_draft", true)
            .arg("peer", self.input_peer(message.peer))
            .arg("reply_to", self.input_reply(message.key(), &options))
            .arg("media", media)
            .arg("message", &message.body.text)
            .arg("random_id", message.random_id)
            .arg("entities", self.entities(&message.body))
            .arg("schedule_date", options.schedule.map(|date| date as i32))
            .arg("effect", (options.effect != 0).then_some(options.effect));
        self.post(query, vec![message.random_id], options.schedule.is_some());
    }

    /// Uploads the files of an album one after the other and sends them together.
    fn post_album(&self, messages: Vec<(Message, PickedFile)>, options: SendOptions) {
        self.album_step(messages.into(), Vec::new(), options);
    }

    fn album_step(
        &self,
        mut waiting: std::collections::VecDeque<(Message, PickedFile)>,
        mut ready: Vec<(Message, Tl)>,
        options: SendOptions,
    ) {
        let Some((message, file)) = waiting.pop_front() else {
            let Some((first, _)) = ready.first() else { return };
            let (peer, key) = (first.peer, first.key());
            let random: Vec<i64> = ready.iter().map(|(message, _)| message.random_id).collect();
            let items: Vec<Tl> = ready
                .into_iter()
                .map(|(message, media)| {
                    tl("inputSingleMedia")
                        .arg("media", media)
                        .arg("random_id", message.random_id)
                        .arg("message", &message.body.text)
                        .arg("entities", self.entities(&message.body))
                })
                .collect();
            let query = call("messages.sendMultiMedia")
                .flag("silent", options.silent)
                .flag("clear_draft", true)
                .arg("peer", self.input_peer(peer))
                .arg("reply_to", self.input_reply(key, &options))
                .arg("multi_media", items)
                .arg("schedule_date", options.schedule.map(|date| date as i32))
            .arg("effect", (options.effect != 0).then_some(options.effect));
            return self.post(query, random, options.schedule.is_some());
        };
        let random = message.random_id;
        self.upload(upload_key(random), file.bytes.clone(), file.name.clone(), move |client, uploaded| {
            let Some(uploaded) = client.uploaded(random, uploaded) else {
                return client.album_step(waiting, ready, options);
            };
            // Files of an album have to be known to the server before they are sent together.
            let query = call("messages.uploadMedia")
                .arg("peer", client.input_peer(message.peer))
                .arg("media", uploaded_media(&message, &file, uploaded));
            client.try_ask(query, move |client, answer| {
                let media = answer.map_err(|error| explain(&error)).and_then(|value| {
                    value.as_obj().and_then(input_media).ok_or_else(|| "The file could not be uploaded.".into())
                });
                if let Some(media) = client.uploaded(random, media) {
                    ready.push((message, media));
                }
                client.album_step(waiting, ready, options);
            });
        });
    }

    pub fn send_voice(&self, key: ThreadKey, recording: Recording, options: SendOptions) {
        let mut message = self.outgoing(key, &options);
        let file = PickedFile {
            name: "voice.ogg".into(),
            mime: recording.mime.clone(),
            bytes: recording.bytes.clone(),
            width: 0,
            height: 0,
            duration: recording.duration,
        };
        let voice = Document {
            kind: DocumentKind::Voice { waveform: recording.waveform.into() },
            ..plain_document(&file, message.random_id)
        };
        message.media = Some(for_a_while(Media::Document(voice), options.lasts));
        self.show_outgoing(message.clone(), &options);
        if self.is_live() {
            self.post_file(message, file, options);
        } else {
            self.demo_sent(key, message, &options);
        }
    }

    /// Sends a video message, with a picture of it that is seen before it is loaded.
    pub fn send_round(&self, key: ThreadKey, film: PickedFile, still: Option<Rc<[u8]>>, options: SendOptions) {
        let mut message = self.outgoing(key, &options);
        let random = message.random_id;
        let thumb = still.clone().map(|still| Picture {
            file: FileRef::memory(format!("sent/{random}/still"), still),
            width: film.width,
            height: film.height,
            tiny: None,
        });
        let round = Document { kind: DocumentKind::Video { round: true }, thumb, ..plain_document(&film, random) };
        message.media = Some(for_a_while(Media::Document(round), options.lasts));
        self.show_outgoing(message.clone(), &options);
        if !self.is_live() {
            return self.demo_sent(key, message, &options);
        }
        let Some(still) = still else { return self.post_file(message, film, options) };
        self.upload(format!("{}/still", upload_key(random)).into(), still, "still.jpg".into(), move |client, still| {
            client.upload(upload_key(random), film.bytes.clone(), film.name.clone(), move |client, uploaded| {
                let Some(uploaded) = client.uploaded(random, uploaded) else { return };
                // Without the picture it is still the message.
                let media = uploaded_media(&message, &film, uploaded).arg("thumb", still.ok());
                client.post_media(message, media, options);
            });
        });
    }

    /// Sends a sticker or a GIF that is on the server.
    pub fn send_document(&self, key: ThreadKey, document: &Document, options: SendOptions) {
        let mut message = self.outgoing(key, &options);
        message.media = Some(Media::Document(document.clone()));
        self.show_outgoing(message.clone(), &options);
        self.change(Part::ACCOUNT, |store| {
            if let DocumentKind::Sticker { .. } = document.kind {
                store.recent_stickers.retain(|known| known.id != document.id);
                store.recent_stickers.insert(0, document.clone());
                store.recent_stickers.truncate(30);
            }
        });
        if !self.is_live() {
            return self.demo_sent(key, message, &options);
        }
        match &document.file.source {
            FileSource::Document { id, access_hash, reference, .. } => {
                let media = tl("inputMediaDocument").arg("id", input_document(*id, *access_hash, reference));
                self.post_media(message, media, options);
            }
            _ => self.complain("This sticker is not available."),
        }
    }

    pub fn send_contact(&self, key: ThreadKey, user: i64, options: SendOptions) {
        let Some(user) = self.store.borrow().users.get(&user).cloned() else { return };
        if user.phone.is_empty() {
            return self.complain("This user's phone number is hidden.");
        }
        let media = Media::Contact {
            first_name: user.first_name.clone(),
            last_name: user.last_name.clone(),
            phone: user.phone.clone(),
            user: Some(user.peer()),
        };
        let input = tl("inputMediaContact")
            .arg("phone_number", &user.phone)
            .arg("first_name", &user.first_name)
            .arg("last_name", &user.last_name)
            .arg("vcard", "");
        self.send_media(key, media, input, options);
    }

    pub fn send_location(&self, key: ThreadKey, latitude: f64, longitude: f64, options: SendOptions) {
        if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
            return self.complain("These coordinates are not valid.");
        }
        let media = Media::Location { latitude, longitude, title: String::new(), address: String::new(), live_until: 0 };
        let input = tl("inputMediaGeoPoint")
            .arg("geo_point", tl("inputGeoPoint").arg("lat", latitude).arg("long", longitude));
        self.send_media(key, media, input, options);
    }

    pub fn send_dice(&self, key: ThreadKey, emoji: &str, options: SendOptions) {
        let value = (random_i64().rem_euclid(6) + 1) as i32;
        let value = if self.is_live() { 0 } else { value };
        let media = Media::Dice { emoji: emoji.to_string(), value };
        self.send_media(key, media, tl("inputMediaDice").arg("emoticon", emoji), options);
    }

    /// Sends the game of a bot.
    pub fn send_game(&self, key: ThreadKey, bot: i64, name: &str) {
        if !self.is_live() {
            return self.say("The demo cannot send the games of bots.");
        }
        let media = Media::Game { title: name.to_string(), description: String::new(), photo: None };
        let game = tl("inputGameShortName").arg("bot_id", self.input_user(bot)).arg("short_name", name);
        self.send_media(key, media, tl("inputMediaGame").arg("id", game), SendOptions::default());
    }

    pub fn send_poll(&self, key: ThreadKey, poll: Poll, options: SendOptions) {
        let words = |text: &str| tl("textWithEntities").arg("text", text).arg("entities", Vec::<Tl>::new());
        let answers: Vec<Tl> = poll
            .options
            .iter()
            .enumerate()
            .map(|(index, option)| {
                tl("pollAnswer").arg("text", words(&option.text)).arg("option", vec![b'0' + index as u8])
            })
            .collect();
        let correct: Vec<Vec<u8>> = poll
            .options
            .iter()
            .enumerate()
            .filter(|(_, option)| option.correct)
            .map(|(index, _)| vec![b'0' + index as u8])
            .collect();
        let value = tl("poll")
            .arg("id", random_i64())
            .flag("public_voters", poll.public_voters)
            .flag("multiple_choice", poll.multiple)
            .flag("quiz", poll.quiz)
            .arg("question", words(&poll.question))
            .arg("answers", answers);
        let input = tl("inputMediaPoll")
            .arg("poll", value)
            .arg("correct_answers", poll.quiz.then_some(correct))
            .arg("solution", (!poll.solution.is_empty()).then(|| poll.solution.clone()));
        let input = match poll.solution.is_empty() {
            true => input,
            false => input.arg("solution_entities", Vec::<Tl>::new()),
        };
        let mut shown = poll;
        shown.id = random_i64();
        for (index, option) in shown.options.iter_mut().enumerate() {
            option.data = vec![b'0' + index as u8];
        }
        self.send_media(key, Media::Poll(shown), input, options);
    }

    pub(crate) fn send_media(&self, key: ThreadKey, media: Media, input: Tl, options: SendOptions) {
        let mut message = self.outgoing(key, &options);
        message.media = Some(media);
        self.show_outgoing(message.clone(), &options);
        if self.is_live() {
            self.post_media(message, input, options);
        } else {
            self.demo_sent(key, message, &options);
        }
    }

    /// Sends a message again that could not be sent.
    pub fn send_again(&self, peer: PeerId, id: MessageId) {
        let Some(message) = self.message(peer, id).filter(|message| message.state == SendState::Failed) else { return };
        let message = (*message.0).clone();
        self.change(Part::MESSAGES, |store| {
            store.update_message(peer, id, |message| message.state = SendState::Sending)
        });
        let options = SendOptions {
            reply_to: message.reply.as_ref().map(|reply| reply.message),
            silent: message.silent,
            ..SendOptions::default()
        };
        if !self.is_live() {
            return self.demo_sent(message.key(), message, &options);
        }
        let file = crate::files::files_of(&message).into_iter().find_map(|file| file.bytes().cloned());
        match (&message.media, file) {
            (None | Some(Media::WebPage(_)), _) => self.post_text(message, options),
            (Some(media), Some(blob)) => {
                let (name, mime, width, height, duration) = match media {
                    Media::Document(document) => (
                        document.name.clone(),
                        document.mime.clone(),
                        document.width,
                        document.height,
                        document.duration,
                    ),
                    Media::Photo(photo) => {
                        ("photo.jpg".into(), "image/jpeg".into(), photo.full.width, photo.full.height, 0.0)
                    }
                    _ => return,
                };
                let file = PickedFile { name, mime, bytes: blob.0, width, height, duration };
                self.post_file(message, file, options);
            }
            (Some(Media::Document(document)), None) => {
                if let FileSource::Document { id, access_hash, reference, .. } = &document.file.source {
                    let media = tl("inputMediaDocument").arg("id", input_document(*id, *access_hash, reference));
                    self.post_media(message, media, options);
                }
            }
            _ => self.complain("This message can't be resent. Please write a new one."),
        }
    }

    // ---- Changing messages ------------------------------------------------------------------

    pub fn edit(&self, peer: PeerId, id: MessageId, markup: &str) {
        let body = parse_markup(markup.trim_end());
        let Some(message) = self.message(peer, id) else { return };
        if body == message.body {
            return;
        }
        if body.is_empty() && matches!(message.media, None | Some(Media::WebPage(_))) {
            return self.complain("A message cannot be empty. Delete it instead.");
        }
        let before = (message.body.clone(), message.edited);
        let now = time::now();
        self.change(Part::CHATS.and(Part::MESSAGES), |store| {
            store.update_message(peer, id, |message| {
                message.body = body.clone();
                message.edited = Some(now);
            })
        });
        if !self.is_live() {
            return;
        }
        let query = call("messages.editMessage")
            .arg("peer", self.input_peer(peer))
            .arg("id", id.server_id().unwrap_or(0))
            .arg("message", &body.text)
            .arg("entities", self.entities(&body))
            .arg("schedule_date", message.scheduled.then_some(message.date as i32));
        self.try_ask(query, move |client, answer| match answer {
            Ok(value) => client.apply_updates(&value),
            Err(error) => {
                client.change(Part::CHATS.and(Part::MESSAGES), |store| {
                    store.update_message(peer, id, |message| {
                        (message.body, message.edited) = before.clone();
                    })
                });
                client.complain(explain(&error));
            }
        });
    }

    /// Whether a message may be edited here.
    pub fn can_edit(&self, message: &Message) -> bool {
        let plain = message.service.is_none() && message.forward.is_none() && message.id.server_id().is_some();
        let has_text = match &message.media {
            None | Some(Media::WebPage(_)) | Some(Media::Photo(_)) => true,
            Some(Media::Document(document)) => {
                !matches!(document.kind, DocumentKind::Sticker { .. } | DocumentKind::Video { round: true })
            }
            _ => false,
        };
        let store = self.store.borrow();
        let Some(chat) = store.chats.get(&message.peer) else { return false };
        let own = message.outgoing || chat.kind == ChatKind::Saved;
        let of_channel = chat.is_broadcast() && (chat.creator || chat.admin.is_some_and(|rights| rights.edit_messages));
        let fresh = time::now() - message.date < 48 * 3600 || chat.kind == ChatKind::Saved || of_channel;
        plain && has_text && (own || of_channel) && fresh
    }

    /// Whether a message may be deleted for everybody.
    pub fn can_delete_for_all(&self, message: &Message) -> bool {
        let store = self.store.borrow();
        let Some(chat) = store.chats.get(&message.peer) else { return false };
        match chat.kind {
            ChatKind::Saved => false,
            ChatKind::Private | ChatKind::Bot => message.id.server_id().is_some(),
            _ => message.outgoing || chat.can_delete_of_others(),
        }
    }

    pub fn delete(&self, peer: PeerId, ids: &[MessageId], for_all: bool) {
        for id in ids.iter().filter(|id| id.server_id().is_none()) {
            if let Some(message) = self.message(peer, *id) {
                self.upload_state(&upload_key(message.random_id)).set(crate::FileState::Away);
            }
        }
        self.change(Part::CHATS.and(Part::MESSAGES), |store| store.remove_messages(peer, ids));
        let ids: Vec<i32> = ids.iter().filter_map(|id| id.server_id()).collect();
        if !self.is_live() || ids.is_empty() {
            return;
        }
        let query = if peer.is_channel() {
            call("channels.deleteMessages").arg("channel", self.input_channel(peer)).arg("id", ids)
        } else {
            call("messages.deleteMessages").flag("revoke", for_all).arg("id", ids)
        };
        self.ask(query, move |client, value| client.used_numbers(peer, &value));
    }

    /// Forwards messages to chats, with or without the names of their senders.
    pub fn forward(&self, from: PeerId, ids: &[MessageId], to: &[PeerId], hide_names: bool, comment: &str) {
        let mut ids: Vec<MessageId> = ids.iter().copied().filter(|id| id.server_id().is_some()).collect();
        ids.sort_unstable();
        for &target in to {
            let key = ThreadKey::chat(target);
            if target.is_user() {
                self.change(Part::CHATS, |store| store.ensure_private_chat(target.bare()));
            }
            if !comment.trim().is_empty() {
                self.send_text(key, comment, SendOptions::default());
            }
            let mut random = Vec::new();
            for &id in &ids {
                let Some(original) = self.message(from, id) else { continue };
                let mut message = self.outgoing(key, &SendOptions::default());
                message.body = original.body.clone();
                message.media = original.media.clone();
                message.album = original.album;
                if !hide_names {
                    let store = self.store.borrow();
                    message.forward = original.forward.clone().or_else(|| {
                        Some(ForwardInfo {
                            name: store.sender_name(&original),
                            peer: original.sender,
                            message: original.post.then_some(original.id),
                            date: original.date,
                        })
                    });
                }
                random.push(message.random_id);
                self.show_outgoing(message.clone(), &SendOptions::default());
                if !self.is_live() {
                    self.demo_sent(key, message, &SendOptions { silent: true, ..SendOptions::default() });
                }
            }
            if self.is_live() && !random.is_empty() {
                let numbers: Vec<i32> = ids.iter().filter_map(|id| id.server_id()).collect();
                let query = call("messages.forwardMessages")
                    .flag("drop_author", hide_names)
                    .arg("from_peer", self.input_peer(from))
                    .arg("id", numbers)
                    .arg("random_id", random.clone())
                    .arg("to_peer", self.input_peer(target));
                self.post(query, random, false);
            }
        }
        let count = if ids.len() == 1 { "Message".to_string() } else { format!("{} messages", ids.len()) };
        match to {
            [one] => self.say(format!("{count} forwarded to {}", self.chat_title(*one))),
            many => self.say(format!("{count} forwarded to {} chats", many.len())),
        }
    }

    pub fn chat_title(&self, peer: PeerId) -> String {
        let store = self.store.borrow();
        store.chats.get(&peer).map_or_else(|| store.peer_name(peer), |chat| chat.title.clone())
    }

    /// Adds a reaction, or takes it back.
    pub fn react(&self, peer: PeerId, id: MessageId, kind: ReactionKind) {
        let Some(message) = self.message(peer, id).filter(|message| message.id.server_id().is_some()) else { return };
        let before = message.reactions.clone();
        let after = toggled(&before, &kind);
        let chosen: Vec<ReactionKind> =
            after.iter().filter(|reaction| reaction.chosen).map(|reaction| reaction.kind.clone()).collect();
        self.change(Part::MESSAGES, |store| {
            store.update_message(peer, id, |message| message.reactions = after.clone())
        });
        let tags = peer == PeerId::user(self.me());
        if !self.is_live() {
            if tags {
                self.load_saved_tags();
            }
            return;
        }
        let list: Vec<Tl> = chosen
            .iter()
            .map(convert::reaction_tl)
            .collect();
        let query = call("messages.sendReaction")
            .flag("add_to_recent", !list.is_empty())
            .arg("peer", self.input_peer(peer))
            .arg("msg_id", id.server_id().unwrap_or(0))
            .arg("reaction", list);
        self.try_ask(query, move |client, answer| match answer {
            Ok(value) => {
                client.apply_updates(&value);
                if tags {
                    client.load_saved_tags();
                }
            }
            Err(error) => {
                client.change(Part::MESSAGES, |store| {
                    store.update_message(peer, id, |message| message.reactions = before.clone())
                });
                client.complain(explain(&error));
            }
        });
    }

    /// Who reacted to a message, for groups.
    pub fn reactions_of(&self, peer: PeerId, id: MessageId, done: impl FnOnce(Vec<(PeerId, ReactionKind)>) + 'static) {
        if !self.is_live() {
            return done(self.demo_reactions(peer, id));
        }
        let query = call("messages.getMessageReactionsList")
            .arg("peer", self.input_peer(peer))
            .arg("id", id.server_id().unwrap_or(0))
            .arg("limit", 100);
        self.try_ask(query, move |client, answer| {
            let Ok(value) = answer else { return done(Vec::new()) };
            let Some(object) = value.as_obj() else { return done(Vec::new()) };
            client.take_people(object);
            done(
                objects(object, "reactions")
                    .filter_map(|entry| Some((peer_of(entry, "peer_id")?, convert::reaction_kind(entry.obj("reaction")?)?)))
                    .collect(),
            );
        });
    }

    /// Invented people for the reactions of a message, as many as it counts.
    fn demo_reactions(&self, peer: PeerId, id: MessageId) -> Vec<(PeerId, ReactionKind)> {
        let store = self.store.borrow();
        let (Some(message), Some(chat)) = (store.message(peer, id), store.chats.get(&peer)) else { return Vec::new() };
        let me = PeerId::user(store.me);
        let others: Vec<PeerId> = match peer.is_user() {
            true => vec![peer],
            // Who has written the message comes last.
            false => {
                let (mut last, mut first): (Vec<PeerId>, Vec<PeerId>) =
                    chat.members.iter().map(|member| PeerId::user(member.user)).filter(|&who| who != me).partition(|&who| Some(who) == message.sender);
                first.append(&mut last);
                first
            }
        };
        let mut found = Vec::new();
        for reaction in &message.reactions {
            let rest = (reaction.count - i32::from(reaction.chosen)).max(0) as usize;
            let people = reaction.chosen.then_some(me).into_iter().chain(others.iter().copied().take(rest));
            found.extend(people.map(|who| (who, reaction.kind.clone())));
        }
        found
    }

    /// Votes in a poll; an empty choice takes the vote back.
    pub fn vote(&self, peer: PeerId, id: MessageId, choice: Vec<Vec<u8>>) {
        if !self.is_live() {
            self.change(Part::MESSAGES, |store| {
                store.update_message(peer, id, |message| {
                    let Some(Media::Poll(poll)) = &mut message.media else { return };
                    let voted = poll.voted();
                    for option in &mut poll.options {
                        let chosen = choice.contains(&option.data);
                        option.voters += i32::from(chosen) - i32::from(option.chosen);
                        option.chosen = chosen;
                    }
                    poll.total_voters += i32::from(!choice.is_empty()) - i32::from(voted);
                })
            });
            return;
        }
        let query = call("messages.sendVote")
            .arg("peer", self.input_peer(peer))
            .arg("msg_id", id.server_id().unwrap_or(0))
            .arg("options", choice);
        self.act(query);
    }

    /// Ends a poll of this account.
    pub fn close_poll(&self, peer: PeerId, id: MessageId) {
        let Some(message) = self.message(peer, id) else { return };
        let Some(Media::Poll(poll)) = &message.media else { return };
        if !self.is_live() {
            self.change(Part::MESSAGES, |store| {
                store.update_message(peer, id, |message| {
                    if let Some(Media::Poll(poll)) = &mut message.media {
                        poll.closed = true;
                    }
                })
            });
            return;
        }
        let words = |text: &str| tl("textWithEntities").arg("text", text).arg("entities", Vec::<Tl>::new());
        let answers: Vec<Tl> = poll
            .options
            .iter()
            .map(|option| tl("pollAnswer").arg("text", words(&option.text)).arg("option", option.data.clone()))
            .collect();
        let value = tl("poll")
            .arg("id", poll.id)
            .flag("closed", true)
            .arg("question", words(&poll.question))
            .arg("answers", answers);
        let query = call("messages.editMessage")
            .arg("peer", self.input_peer(peer))
            .arg("id", id.server_id().unwrap_or(0))
            .arg("media", tl("inputMediaPoll").arg("poll", value));
        self.act(query);
    }

    pub fn pin(&self, peer: PeerId, id: MessageId, pinned: bool, silent: bool) {
        self.change(Part::CHATS.and(Part::MESSAGES), |store| {
            store.update_message(peer, id, |message| message.pinned = pinned)
        });
        if self.is_live() {
            let query = call("messages.updatePinnedMessage")
                .flag("silent", silent)
                .flag("unpin", !pinned)
                .arg("peer", self.input_peer(peer))
                .arg("id", id.server_id().unwrap_or(0));
            self.act(query);
        }
    }

    pub fn unpin_all(&self, peer: PeerId) {
        let pinned: Vec<MessageId> = {
            let store = self.store.borrow();
            store.chats.get(&peer).map(|chat| chat.pinned_messages.iter().map(|message| message.id).collect())
        }
        .unwrap_or_default();
        self.change(Part::CHATS.and(Part::MESSAGES), |store| {
            for id in pinned {
                store.update_message(peer, id, |message| message.pinned = false);
            }
            if let Some(chat) = store.chats.get_mut(&peer) {
                chat.pinned_messages.clear();
            }
        });
        if self.is_live() {
            let query = call("messages.unpinAllMessages").arg("peer", self.input_peer(peer));
            self.ask(query, move |client, value| client.used_numbers(peer, &value));
        }
    }

    /// The pinned messages of a chat.
    pub fn load_pinned(&self, peer: PeerId) {
        if !self.is_live() {
            return;
        }
        let query = self.search_query(peer, None, "", "inputMessagesFilterPinned", 0, 50);
        self.try_ask(query, move |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj() else { return };
            let messages = client.take_messages(object);
            client.change(Part::CHATS, |store| {
                if let Some(chat) = store.chats.get_mut(&peer) {
                    chat.pinned_messages = messages.into_iter().map(MessageRef::new).collect();
                }
            });
        });
    }

    // ---- Bots -------------------------------------------------------------------------------

    /// Presses a button that asks the bot. The answer is shown as a notice, or is a link.
    pub fn press_callback(&self, peer: PeerId, id: MessageId, data: Vec<u8>, follow: impl FnOnce(&str) + 'static) {
        if !self.is_live() {
            return self.demo_button(peer, &data);
        }
        let query = call("messages.getBotCallbackAnswer")
            .arg("peer", self.input_peer(peer))
            .arg("msg_id", id.server_id().unwrap_or(0))
            .arg("data", data);
        self.ask(query, move |client, value| {
            let Some(answer) = value.as_obj() else { return };
            if let Some(text) = answer.str("message").filter(|text| !text.is_empty()) {
                client.say(text);
            }
            if let Some(link) = answer.str("url") {
                follow(link);
            }
        });
    }

    pub fn start_bot(&self, bot: i64, parameter: &str) {
        let key = ThreadKey::chat(PeerId::user(bot));
        if !self.is_live() || parameter.is_empty() {
            return self.send_text(key, "/start", SendOptions::default());
        }
        let query = call("messages.startBot")
            .arg("bot", self.input_user(bot))
            .arg("peer", self.input_peer(key.peer))
            .arg("random_id", random_i64())
            .arg("start_param", parameter);
        self.act(query);
    }

    // ---- Scheduled messages -----------------------------------------------------------------

    pub fn load_scheduled(&self, peer: PeerId) {
        if !self.is_live() {
            return;
        }
        let query = call("messages.getScheduledHistory").arg("peer", self.input_peer(peer)).arg("hash", 0i64);
        self.ask(query, move |client, value| {
            let Some(object) = value.as_obj() else { return };
            let mut messages = client.take_messages(object);
            for message in &mut messages {
                message.scheduled = true;
            }
            messages.sort_by_key(|message| message.date);
            client.change(Part::MESSAGES, |store| {
                store.scheduled.insert(peer, messages.into_iter().map(MessageRef::new).collect());
            });
        });
    }

    pub fn delete_scheduled(&self, peer: PeerId, id: MessageId) {
        self.change(Part::MESSAGES, |store| {
            if let Some(list) = store.scheduled.get_mut(&peer) {
                list.retain(|message| message.id != id);
            }
        });
        if let (true, Some(id)) = (self.is_live(), id.server_id()) {
            self.act(call("messages.deleteScheduledMessages").arg("peer", self.input_peer(peer)).arg("id", vec![id]));
        }
    }

    pub fn send_scheduled_now(&self, peer: PeerId, id: MessageId) {
        if let (true, Some(id)) = (self.is_live(), id.server_id()) {
            return self
                .act(call("messages.sendScheduledMessages").arg("peer", self.input_peer(peer)).arg("id", vec![id]));
        }
        let message = self.change(Part::MESSAGES, |store| {
            let list = store.scheduled.get_mut(&peer)?;
            let place = list.iter().position(|message| message.id == id)?;
            Some((*list.remove(place).0).clone())
        });
        if let Some(mut message) = message {
            message.scheduled = false;
            message.date = time::now();
            message.id = self.store.borrow().next_pending_id(peer);
            message.state = SendState::Sending;
            let key = message.key();
            self.show_outgoing(message.clone(), &SendOptions::default());
            self.demo_sent(key, message, &SendOptions::default());
        }
    }

    // ---- Search -----------------------------------------------------------------------------

    fn search_query(&self, peer: PeerId, topic: Option<i32>, text: &str, filter: &'static str, before: i32, limit: i32) -> Tl {
        call("messages.search")
            .arg("peer", self.input_peer(peer))
            .arg("q", text)
            .arg("top_msg_id", topic)
            .arg("filter", tl(filter))
            .arg("min_date", 0)
            .arg("max_date", 0)
            .arg("offset_id", before)
            .arg("add_offset", 0)
            .arg("limit", limit)
            .arg("max_id", 0)
            .arg("min_id", 0)
            .arg("hash", 0i64)
    }

    /// Searches the messages of a chat, older than `before` when it is given. Saved ones may have a tag.
    pub fn search_chat(
        &self,
        key: ThreadKey,
        text: &str,
        tag: Option<&ReactionKind>,
        before: Option<MessageId>,
        done: impl FnOnce(SearchResult) + 'static,
    ) {
        if !self.is_live() {
            let messages = self.store.borrow().search_thread(key, text, tag);
            let total = messages.len() as i32;
            return done(SearchResult { messages, total, ..SearchResult::default() });
        }
        let before = before.and_then(|id| id.server_id()).unwrap_or(0);
        let query = self
            .search_query(key.peer, key.topic, text, "inputMessagesFilterEmpty", before, 50)
            .arg("saved_peer_id", key.from.map(|from| self.input_peer(from)))
            .arg("saved_reaction", tag.map(|tag| vec![convert::reaction_tl(tag)]));
        self.try_ask(query, move |client, answer| done(client.found_messages(answer)));
    }

    fn found_messages(&self, answer: crate::net::Answer) -> SearchResult {
        match answer {
            Ok(value) => {
                let Some(object) = value.as_obj() else { return SearchResult::default() };
                let messages: Vec<MessageRef> =
                    self.take_messages(object).into_iter().map(MessageRef::new).collect();
                let total = object.int("count").unwrap_or(messages.len() as i32);
                SearchResult { messages, total, ..SearchResult::default() }
            }
            Err(error) => {
                self.complain(explain(&error));
                SearchResult::default()
            }
        }
    }

    /// What is shared in a chat, older than `before` when it is given.
    pub fn shared_media(
        &self,
        peer: PeerId,
        kind: MediaKind,
        before: Option<MessageId>,
        done: impl FnOnce(SearchResult) + 'static,
    ) {
        if !self.is_live() {
            let store = self.store.borrow();
            let mut messages: Vec<MessageRef> = store
                .thread(ThreadKey::chat(peer))
                .map(|thread| thread.messages.values().filter(|message| kind.has(message)).cloned().collect())
                .unwrap_or_default();
            drop(store);
            messages.reverse();
            let total = messages.len() as i32;
            return done(SearchResult { messages, total, ..SearchResult::default() });
        }
        let before = before.and_then(|id| id.server_id()).unwrap_or(0);
        let query = self.search_query(peer, None, "", kind.filter(), before, 60);
        self.try_ask(query, move |client, answer| done(client.found_messages(answer)));
    }

    /// Searches chats, people and messages everywhere. The part that is known here comes first;
    /// `done` is called again with what the server found.
    pub fn search_everywhere(&self, text: &str, done: impl Fn(SearchResult) + 'static) {
        let text = text.trim().to_string();
        let (peers, local) = {
            let store = self.store.borrow();
            (store.search_peers(&text), store.search_messages(None, &text))
        };
        let live = self.is_live() && text.chars().count() >= 2;
        let first = SearchResult {
            total: local.len() as i32,
            peers,
            sponsored: Vec::new(),
            global: Vec::new(),
            messages: local,
            loading: live,
        };
        done(first.clone());
        if !live {
            return;
        }
        let done = Rc::new(done);
        let state = Rc::new(std::cell::RefCell::new((first, 3)));
        let finish = {
            let (state, done) = (state.clone(), done.clone());
            Rc::new(move || {
                let mut state = state.borrow_mut();
                state.1 -= 1;
                state.0.loading = state.1 > 0;
                let result = state.0.clone();
                drop(state);
                done(result);
            })
        };
        let (found, finished) = (state.clone(), finish.clone());
        self.try_ask(call("contacts.getSponsoredPeers").arg("q", &text), move |client, answer| {
            if let Some(object) = answer.as_ref().ok().and_then(TlValue::as_obj) {
                found.borrow_mut().0.sponsored = client.take_sponsored_peers(object);
            }
            finished();
        });
        let (found, finished) = (state.clone(), finish.clone());
        self.try_ask(call("contacts.search").arg("q", &text).arg("limit", 20), move |client, answer| {
            if let Some(object) = answer.as_ref().ok().and_then(TlValue::as_obj) {
                client.take_people(object);
                let peers = object.vec("my_results").iter().chain(object.vec("results"));
                let mut state = found.borrow_mut();
                for peer in peers.filter_map(TlValue::as_obj).filter_map(convert::peer) {
                    if peer.is_user() {
                        client.store.borrow_mut().ensure_private_chat(peer.bare());
                    }
                    if !state.0.peers.contains(&peer) && !state.0.global.contains(&peer) {
                        state.0.global.push(peer);
                    }
                }
            }
            finished();
        });
        let query = call("messages.searchGlobal")
            .arg("q", &text)
            .arg("filter", tl("inputMessagesFilterEmpty"))
            .arg("min_date", 0)
            .arg("max_date", 0)
            .arg("offset_rate", 0)
            .arg("offset_peer", tl("inputPeerEmpty"))
            .arg("offset_id", 0)
            .arg("limit", 50);
        self.try_ask(query, move |client, answer| {
            if answer.is_ok() {
                let result = client.found_messages(answer);
                let mut state = state.borrow_mut();
                state.0.messages = result.messages;
                state.0.total = result.total;
            }
            finish();
        });
    }

    /// The public link of a message, or the link for the members of the chat.
    pub fn message_link(&self, peer: PeerId, id: MessageId) -> Option<String> {
        let id = id.server_id()?;
        if !peer.is_channel() {
            return None;
        }
        let store = self.store.borrow();
        let chat = store.chats.get(&peer)?;
        let topic = store.message(peer, MessageId::server(id)).and_then(|message| message.topic).filter(|_| chat.forum);
        let place = topic.map_or_else(|| id.to_string(), |topic| format!("{topic}/{id}"));
        Some(match chat.username.is_empty() {
            true => format!("https://t.me/c/{}/{place}", peer.bare()),
            false => format!("https://t.me/{}/{place}", chat.username),
        })
    }
}

/// The name of the upload of a message.
pub fn upload_key(random: i64) -> Rc<str> {
    format!("upload/{random}").into()
}

pub(crate) fn input_document(id: i64, access_hash: i64, reference: &[u8]) -> Tl {
    tl("inputDocument").arg("id", id).arg("access_hash", access_hash).arg("file_reference", reference.to_vec())
}

/// Names media the server has already, to send it.
fn input_media(object: &TlObject) -> Option<Tl> {
    let reference = |value: &TlObject| value.bytes("file_reference").unwrap_or_default().to_vec();
    match object.name {
        "messageMediaPhoto" => {
            let photo = object.obj("photo")?;
            let id = tl("inputPhoto")
                .arg("id", photo.long("id")?)
                .arg("access_hash", photo.long("access_hash")?)
                .arg("file_reference", reference(photo));
            Some(tl("inputMediaPhoto").arg("id", id))
        }
        "messageMediaDocument" => {
            let document = object.obj("document")?;
            let id = input_document(document.long("id")?, document.long("access_hash")?, &reference(document));
            Some(tl("inputMediaDocument").arg("id", id))
        }
        _ => None,
    }
}

fn is_photo(file: &PickedFile) -> bool {
    let known = matches!(file.mime.as_str(), "image/jpeg" | "image/png" | "image/webp" | "image/bmp");
    let (width, height) = (file.width as f64, file.height as f64);
    let shape = width > 0.0 && height > 0.0 && width + height <= 10_000.0 && width / height <= 20.0 && height / width <= 20.0;
    known && shape && file.bytes.len() <= 10 * 1024 * 1024
}

fn plain_document(file: &PickedFile, random: i64) -> Document {
    Document {
        id: random,
        file: FileRef::memory(format!("sent/{random}"), file.bytes.clone()),
        name: file.name.clone(),
        mime: file.mime.clone(),
        width: file.width,
        height: file.height,
        duration: file.duration,
        thumb: None,
        kind: DocumentKind::File,
        spoiler: false,
    }
}

/// What a chosen file looks like in the chat while it is sent.
pub(crate) fn media_of(file: &PickedFile, as_file: bool, random: i64) -> Media {
    if !as_file && is_photo(file) {
        let picture = Picture {
            file: FileRef::memory(format!("sent/{random}"), file.bytes.clone()),
            width: file.width,
            height: file.height,
            tiny: None,
        };
        return Media::Photo(Photo { id: random, preview: picture.clone(), full: picture, spoiler: false });
    }
    let kind = match file.mime.split('/').next() {
        _ if as_file => DocumentKind::File,
        Some("video") => DocumentKind::Video { round: false },
        Some("audio") => DocumentKind::Audio { title: String::new(), performer: String::new() },
        _ if file.mime == "image/gif" => DocumentKind::Gif,
        _ => DocumentKind::File,
    };
    Media::Document(Document { kind, ..plain_document(file, random) })
}

/// Media that is gone after a while, when it is of a kind that can be.
fn for_a_while(media: Media, lasts: Option<Lasts>) -> Media {
    let passes = match &media {
        Media::Photo(_) => true,
        Media::Document(document) => matches!(document.kind, DocumentKind::Video { .. } | DocumentKind::Voice { .. }),
        _ => false,
    };
    match lasts.filter(|_| passes) {
        Some(lasts) => Media::Passing { media: Box::new(media), lasts },
        None => media,
    }
}

/// Names an uploaded file for the server, with what it is.
pub(crate) fn uploaded_media(message: &Message, file: &PickedFile, uploaded: Tl) -> Tl {
    let (media, seconds) = match &message.media {
        Some(Media::Passing { media, lasts }) => (Some(&**media), Some(lasts.seconds())),
        media => (media.as_ref(), None),
    };
    let Some(Media::Document(document)) = media else {
        return tl("inputMediaUploadedPhoto").arg("file", uploaded).arg("ttl_seconds", seconds);
    };
    let mut attributes = vec![tl("documentAttributeFilename").arg("file_name", &file.name)];
    match &document.kind {
        DocumentKind::Video { round } => attributes.push(
            tl("documentAttributeVideo")
                .flag("round_message", *round)
                .flag("supports_streaming", true)
                .arg("duration", file.duration)
                .arg("w", file.width)
                .arg("h", file.height),
        ),
        DocumentKind::Voice { waveform } => attributes.push(
            tl("documentAttributeAudio")
                .flag("voice", true)
                .arg("duration", file.duration.round() as i32)
                .arg("waveform", convert::pack_waveform(waveform)),
        ),
        DocumentKind::Audio { title, performer } => attributes.push(
            tl("documentAttributeAudio")
                .arg("duration", file.duration.round() as i32)
                .arg("title", (!title.is_empty()).then(|| title.clone()))
                .arg("performer", (!performer.is_empty()).then(|| performer.clone())),
        ),
        DocumentKind::Gif => attributes.push(tl("documentAttributeAnimated")),
        _ => {}
    }
    let mime = if file.mime.is_empty() { "application/octet-stream" } else { &file.mime };
    tl("inputMediaUploadedDocument")
        .flag("force_file", document.kind == DocumentKind::File)
        .arg("file", uploaded)
        .arg("mime_type", mime)
        .arg("attributes", attributes)
        .arg("ttl_seconds", seconds)
}

/// The reactions after one was pressed: an account has one reaction on a message.
fn toggled(before: &[Reaction], kind: &ReactionKind) -> Vec<Reaction> {
    let had = before.iter().any(|reaction| reaction.chosen && reaction.kind == *kind);
    let mut after: Vec<Reaction> = before.to_vec();
    for reaction in &mut after {
        if reaction.chosen {
            reaction.chosen = false;
            reaction.count -= 1;
        }
    }
    if !had {
        match after.iter_mut().find(|reaction| reaction.kind == *kind) {
            Some(reaction) => {
                reaction.chosen = true;
                reaction.count += 1;
            }
            None => after.push(Reaction { kind: kind.clone(), count: 1, chosen: true }),
        }
    }
    after.retain(|reaction| reaction.count > 0);
    after
}

/// Cuts a text in parts of at most `most` units, at the ends of lines or words.
fn split_text(body: &RichText, most: usize) -> Vec<RichText> {
    let mut parts = Vec::new();
    let mut start = 0;
    while start < body.text.len() {
        let rest = &body.text[start..];
        let mut end = body.text.len();
        if utf16_len(rest) > most {
            let limit = start + text::byte_offset(rest, most);
            let piece = &body.text[start..limit];
            let cut = piece.rfind('\n').or_else(|| piece.rfind(' ')).filter(|&cut| cut > 0);
            end = cut.map_or(limit, |cut| start + cut + 1);
        }
        let entities = body
            .entities
            .iter()
            .filter_map(|entity| {
                let (from, to) = (entity.start.max(start), entity.end().min(end));
                (to > from).then(|| TextEntity { start: from - start, len: to - from, kind: entity.kind.clone() })
            })
            .collect();
        parts.push(RichText { text: body.text[start..end].to_string(), entities });
        start = end;
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reaction_replaces_the_one_before() {
        let heart = ReactionKind::emoji("❤️");
        let thumb = ReactionKind::emoji("👍");
        let first = toggled(&[Reaction { kind: thumb.clone(), count: 2, chosen: false }], &thumb);
        assert_eq!((3, true), (first[0].count, first[0].chosen));
        let second = toggled(&first, &heart);
        assert_eq!((2, false), (second[0].count, second[0].chosen));
        assert_eq!((1, true), (second[1].count, second[1].chosen));
        assert_eq!(1, toggled(&second, &heart).len());
    }

    #[test]
    fn long_texts_are_cut_between_words() {
        let body = parse_markup("**aaaa bbbb** cccc");
        let parts = split_text(&body, 10);
        assert_eq!(vec!["aaaa bbbb ", "cccc"], parts.iter().map(|part| part.text.as_str()).collect::<Vec<_>>());
        assert_eq!(9, parts[0].entities[0].len);
        assert!(parts[1].entities.is_empty());
        assert!(split_text(&RichText::default(), 10).is_empty());
        assert_eq!(3, split_text(&RichText::plain("a".repeat(25)), 10).len());
    }
}
