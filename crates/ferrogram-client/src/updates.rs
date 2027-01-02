//! Keeps the store in step with the server.
//!
//! Every change of the account has a number in a sequence. Changes that arrive in order are
//! applied; when one is missing, the difference since the last known number is fetched. Channels
//! have a sequence each.

use crate::convert::{self, objects, peer_of};
use crate::host::after;
use crate::notify::notify_settings;
use crate::{Client, Mode, Part};
use ferrogram_core::*;
use ferrogram_mtproto::{call, tl, Tl, TlObject, TlValue};
use std::time::Duration;

/// Where the account is in the sequence of its changes.
#[derive(Default)]
pub(crate) struct Position {
    known: bool,
    pts: i32,
    qts: i32,
    date: i32,
    seq: i32,
    fetching: bool,
    /// Something was missed while a difference was fetched.
    again: bool,
    planned: bool,
}

impl Client {
    /// Shows the account that is signed in and loads what it has.
    pub(crate) fn start_live(&self) {
        {
            let session = self.net.session.borrow();
            let id = session.user_id.unwrap_or(0);
            let mut store = self.store.borrow_mut();
            store.me = id;
            if !store.users.contains_key(&id) {
                store.upsert_user(User {
                    id,
                    first_name: session.user_name.clone().unwrap_or_default(),
                    username: session.user_handle.clone().unwrap_or_default(),
                    phone: session.user_phone.clone().unwrap_or_default(),
                    is_self: true,
                    ..User::default()
                });
            }
        }
        self.touch(Part::ALL);
        self.note_account();
        self.mode.set_if_changed(Mode::Live);
        self.refresh_lock();
        self.net.start_up();
        if self.net.state() == crate::LinkState::Online {
            self.catch_up();
        }
    }

    /// Brings the account up to date after the connection was made.
    pub(crate) fn catch_up(&self) {
        let known = self.position.borrow().known;
        if known {
            self.fetch_difference();
        } else if self.first_time("start") {
            self.load_account();
        }
    }

    fn load_account(&self) {
        self.updating.set_if_changed(true);
        self.ask(call("updates.getState"), |client, value| {
            if let Some(state) = value.as_obj() {
                client.take_state(state);
            }
        });
        self.load_chats();
        self.load_archive();
        self.load_folders();
        self.load_contacts();
        self.load_stories();
        self.load_self();
        self.load_notify_settings();
        self.load_menu_apps();
        self.try_ask(call("account.updateStatus").arg("offline", false), |_, _| {});
    }

    fn take_state(&self, state: &TlObject) {
        let mut position = self.position.borrow_mut();
        position.known = true;
        position.pts = state.int("pts").unwrap_or(position.pts);
        position.qts = state.int("qts").unwrap_or(position.qts);
        position.date = state.int("date").unwrap_or(position.date);
        position.seq = state.int("seq").unwrap_or(position.seq);
    }

    fn fetch_difference(&self) {
        let query = {
            let mut position = self.position.borrow_mut();
            if position.fetching || !position.known {
                position.again |= position.fetching;
                return;
            }
            position.fetching = true;
            call("updates.getDifference")
                .arg("pts", position.pts)
                .arg("date", position.date.max(1))
                .arg("qts", position.qts)
        };
        self.updating.set_if_changed(true);
        self.try_ask(query, |client, answer| {
            client.position.borrow_mut().fetching = false;
            let mut more = false;
            match answer.ok().as_ref().and_then(TlValue::as_obj) {
                Some(object) => match object.name {
                    "updates.differenceEmpty" => {
                        let mut position = client.position.borrow_mut();
                        position.date = object.int("date").unwrap_or(position.date);
                        position.seq = object.int("seq").unwrap_or(position.seq);
                    }
                    "updates.difference" | "updates.differenceSlice" => {
                        client.take_people(object);
                        for message in objects(object, "new_messages") {
                            client.take_message(message);
                        }
                        for update in objects(object, "other_updates") {
                            client.update(update, true);
                        }
                        if let Some(state) = object.obj("state").or_else(|| object.obj("intermediate_state")) {
                            client.take_state(state);
                        }
                        more = object.name.ends_with("Slice");
                    }
                    // Too much was missed: the lists are loaded again.
                    _ => {
                        client.position.borrow_mut().pts = object.int("pts").unwrap_or(0);
                        client.reload_everything();
                    }
                },
                None => {
                    client.updating.set_if_changed(false);
                    return;
                }
            }
            let again = std::mem::take(&mut client.position.borrow_mut().again);
            if more || again {
                client.fetch_difference();
            } else {
                client.updating.set_if_changed(false);
                client.publish_unread();
            }
        });
    }

    fn reload_everything(&self) {
        self.store.borrow_mut().threads.clear();
        self.load_chats();
        self.load_archive();
        if let Some(key) = self.active.get() {
            self.open(key);
        }
        self.touch(Part::ALL);
    }

    /// Fetches what is missing a moment later: often it only comes out of order.
    fn plan_difference(&self) {
        if std::mem::replace(&mut self.position.borrow_mut().planned, true) {
            return;
        }
        let client = self.rc();
        after(Duration::from_millis(500), move || {
            client.position.borrow_mut().planned = false;
            client.fetch_difference();
        });
    }

    /// Whether a change is the next of the sequence of the account. Others are dropped: they were
    /// applied before, or the difference brings them.
    fn is_next(&self, update: &TlObject) -> bool {
        let (Some(pts), count) = (update.int("pts"), update.int("pts_count").unwrap_or(0)) else { return true };
        let mut position = self.position.borrow_mut();
        if !position.known || position.fetching {
            position.again |= position.fetching;
            return false;
        }
        if position.pts + count == pts {
            position.pts = pts;
            return true;
        }
        let missing = position.pts + count < pts;
        drop(position);
        if missing {
            self.plan_difference();
        }
        false
    }

    fn is_next_of(&self, channel: PeerId, update: &TlObject) -> bool {
        let (Some(pts), count) = (update.int("pts"), update.int("pts_count").unwrap_or(0)) else { return true };
        let known = match self.store.borrow_mut().chats.get_mut(&channel) {
            Some(chat) if chat.pts == 0 || chat.pts + count == pts => {
                chat.pts = pts;
                return true;
            }
            Some(chat) => chat.pts,
            None => return true,
        };
        if known + count < pts {
            self.channel_difference(channel);
        }
        false
    }

    /// Takes over the numbers a call of this device used up.
    pub(crate) fn used_numbers(&self, peer: PeerId, value: &TlValue) {
        let Some(object) = value.as_obj().filter(|object| object.int("pts").is_some()) else { return };
        if peer.is_channel() {
            self.is_next_of(peer, object);
        } else {
            self.is_next(object);
        }
    }

    pub(crate) fn channel_difference(&self, channel: PeerId) {
        let pts = self.store.borrow().chats.get(&channel).map_or(0, |chat| chat.pts);
        if pts == 0 || !self.first_time(format!("difference {channel:?}")) {
            return;
        }
        let query = call("updates.getChannelDifference")
            .arg("channel", self.input_channel(channel))
            .arg("filter", tl("channelMessagesFilterEmpty"))
            .arg("pts", pts)
            .arg("limit", 100);
        self.try_ask(query, move |client, answer| {
            client.forget_asked(&format!("difference {channel:?}"));
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj() else { return };
            let set_pts = |pts: Option<i32>| {
                if let (Some(pts), Some(chat)) = (pts, client.store.borrow_mut().chats.get_mut(&channel)) {
                    chat.pts = pts;
                }
            };
            client.take_people(object);
            if let Some(pause) = object.int("timeout") {
                client.watch_at.set(client.seconds.get() + pause.clamp(3, 120) as u32);
            }
            match object.name {
                "updates.channelDifference" => {
                    for message in objects(object, "new_messages") {
                        client.take_message(message);
                    }
                    for update in objects(object, "other_updates") {
                        client.update(update, true);
                    }
                    set_pts(object.int("pts"));
                    if !object.flag("final") {
                        client.channel_difference(channel);
                    }
                }
                "updates.channelDifferenceTooLong" => {
                    if let Some(dialog) = object.obj("dialog") {
                        client.take_dialogs(object, std::iter::once(dialog), None);
                    }
                    client.store.borrow_mut().threads.retain(|key, _| key.peer != channel);
                    client.touch(Part::ALL);
                    if let Some(key) = client.active.get().filter(|key| key.peer == channel) {
                        client.open(key);
                    }
                }
                _ => set_pts(object.int("pts")),
            }
            client.publish_unread();
        });
    }

    // ---- Containers -------------------------------------------------------------------------

    /// Takes the people and chats that come with every answer.
    pub(crate) fn take_people(&self, object: &TlObject) {
        {
            let mut store = self.store.borrow_mut();
            for user in objects(object, "users").filter_map(convert::user) {
                store.upsert_user(user);
            }
            for (chat, partial) in objects(object, "chats").filter_map(convert::chat) {
                let (id, left) = (chat.id, chat.left && !partial);
                store.upsert_chat(chat, partial);
                if left && id.is_channel() {
                    if let Some(chat) = store.chats.get_mut(&id) {
                        chat.listed = false;
                    }
                }
            }
        }
        self.touch(Part::CHATS);
    }

    pub(crate) fn apply_updates(&self, value: &TlValue) {
        let Some(object) = value.as_obj() else { return };
        match object.name {
            "updates" | "updatesCombined" => {
                self.take_people(object);
                let seq = object.int("seq").unwrap_or(0);
                if seq > 0 {
                    let start = object.int("seq_start").unwrap_or(seq);
                    let mut position = self.position.borrow_mut();
                    if position.known && start > position.seq + 1 && position.seq > 0 {
                        drop(position);
                        self.plan_difference();
                    } else if seq > position.seq {
                        position.seq = seq;
                        position.date = object.int("date").unwrap_or(position.date);
                    }
                }
                // The numbers of sent messages come first: they say which one is confirmed.
                let updates: Vec<&TlObject> = objects(object, "updates").collect();
                for update in updates.iter().filter(|update| update.name == "updateMessageID") {
                    self.update(update, false);
                }
                for update in updates.iter().filter(|update| update.name != "updateMessageID") {
                    self.update(update, false);
                }
            }
            "updateShort" => {
                if let Some(update) = object.obj("update") {
                    self.update(update, false);
                }
            }
            "updateShortMessage" | "updateShortChatMessage" => {
                let message = convert::short_message(object, &self.store.borrow());
                let unknown = message.as_ref().is_none_or(|message| message.sender_name.is_empty());
                if unknown {
                    self.plan_difference();
                } else if self.is_next(object) {
                    if let Some(message) = message {
                        self.arrived(message);
                    }
                }
            }
            "updatesTooLong" => self.fetch_difference(),
            // The short confirmation of a message is taken by what sent it.
            "updateShortSentMessage" => {}
            _ => self.update(object, false),
        }
        self.publish_unread();
    }

    fn take_message(&self, object: &TlObject) {
        self.tasks_changed(object);
        let message = convert::message(object, &self.store.borrow());
        if let Some(message) = message {
            self.arrived(message);
        }
    }

    /// Takes a message that is new, and tells the user about it.
    pub(crate) fn arrived(&self, message: Message) {
        let now = time::now();
        let peer = message.peer;
        let unknown_chat = !peer.is_user() && !self.store.borrow().chats.contains_key(&peer);
        if unknown_chat {
            return self.refresh_chat(peer);
        }
        let first = self.store.borrow().chats.get(&peer).is_none_or(|chat| !chat.listed);
        if message.outgoing {
            self.keep_sent_file(&message);
        }
        let news = message.clone();
        let new = self.change(Part::CHATS.and(Part::MESSAGES), |store| store.add_message(message, now));
        if first && self.is_live() {
            self.refresh_chat(peer);
        }
        if new {
            if !news.outgoing {
                self.effect_waits(&news);
            }
            self.tell_message(&news);
        }
    }

    /// The file of a message that was sent from here is known under the name the server gave it.
    fn keep_sent_file(&self, message: &Message) {
        let old = self.store.borrow().message(message.peer, message.id);
        let Some(old) = old.filter(|old| !matches!(old.media, Some(Media::Passing { .. }))) else { return };
        let (Some(had), Some(has)) = (sent_blob(&old), crate::files::files_of(message).into_iter().next()) else {
            return;
        };
        self.files.also_known_as(&has.key, had);
        if let Some(photo) = message.photo() {
            if let Some(blob) = sent_blob(&old) {
                self.files.also_known_as(&photo.full.file.key, blob);
            }
        }
    }

    // ---- Single changes ---------------------------------------------------------------------

    /// Applies one change. `known_order` holds for what comes in a difference, which is complete.
    fn update(&self, update: &TlObject, known_order: bool) {
        let chats = Part::CHATS;
        let peer = || peer_of(update, "peer");
        let ids = || update.vec("messages").iter().filter_map(TlValue::as_int).collect::<Vec<i32>>();
        let channel = update.long("channel_id").map(PeerId::channel);
        // Changes with a number are applied in their order.
        if !known_order && update.int("pts").is_some() && update.name != "updateChannelTooLong" {
            let of_message = || update.obj("message").and_then(|message| peer_of(message, "peer_id"));
            let next = match update.name {
                "updateReadChannelInbox" => true,
                name if name.contains("Channel") => match channel.or_else(of_message) {
                    Some(channel) => self.is_next_of(channel, update),
                    None => true,
                },
                _ => self.is_next(update),
            };
            if !next {
                return;
            }
        }
        match update.name {
            // Messages
            "updateNewMessage" | "updateNewChannelMessage" => {
                if let Some(message) = update.obj("message") {
                    self.take_message(message);
                }
            }
            "updateEditMessage" | "updateEditChannelMessage" => {
                let message = update.obj("message").and_then(|value| convert::message(value, &self.store.borrow()));
                if let Some(message) = message {
                    self.change(Part::CHATS.and(Part::MESSAGES), |store| store.edit_message(message.clone()));
                    self.news_edited(&message);
                }
            }
            "updateMessageID" => {
                let (random, id) = (update.long("random_id").unwrap_or(0), update.int("id").unwrap_or(0));
                self.change(Part::CHATS.and(Part::MESSAGES), |store| store.confirm_sent(random, id, 0));
            }
            "updateDeleteMessages" => {
                self.change(Part::ALL, |store| store.delete_messages(None, &ids()));
                self.news_deleted(None, &ids().into_iter().map(MessageId::server).collect::<Vec<_>>());
            }
            "updateDeleteChannelMessages" => {
                self.change(Part::ALL, |store| store.delete_messages(channel, &ids()));
                self.news_deleted(channel, &ids().into_iter().map(MessageId::server).collect::<Vec<_>>());
            }
            "updateReadHistoryInbox" => {
                let (max, rest) = (update.int("max_id").unwrap_or(0), update.int("still_unread_count"));
                if let Some(peer) = peer() {
                    self.change(chats, |store| store.read_inbox(peer, max, rest));
                }
            }
            "updateReadChannelInbox" => {
                let (max, rest) = (update.int("max_id").unwrap_or(0), update.int("still_unread_count"));
                if let Some(peer) = channel {
                    self.change(chats, |store| store.read_inbox(peer, max, rest));
                }
            }
            "updateReadHistoryOutbox" | "updateReadChannelOutbox" => {
                if let Some(peer) = peer().or(channel) {
                    let max = update.int("max_id").unwrap_or(0);
                    self.change(Part::CHATS.and(Part::MESSAGES), |store| store.read_outbox(peer, max));
                }
            }
            "updateReadChannelDiscussionOutbox" => {
                if let (Some(peer), Some(topic)) = (channel, update.int("top_msg_id")) {
                    let max = update.int("read_max_id").unwrap_or(0);
                    self.change(Part::CHATS.and(Part::MESSAGES), |store| store.read_topic_outbox(peer, topic, max));
                }
            }
            // Something changed that no update tells.
            "updatePtsChanged" => self.fetch_difference(),
            "updateReadChannelDiscussionInbox" => {
                if let Some(peer) = channel {
                    let (topic, max) = (update.int("top_msg_id"), update.int("read_max_id").unwrap_or(0));
                    self.change(chats, |store| {
                        let chat = store.chats.get_mut(&peer)?;
                        let topic = chat.topics.iter_mut().find(|known| Some(known.id) == topic)?;
                        topic.read_inbox_max = topic.read_inbox_max.max(max);
                        if topic.top_message.as_ref().is_none_or(|top| top.id <= MessageId::server(max)) {
                            topic.unread = 0;
                        }
                        Some(())
                    });
                }
            }
            "updateMessageReactions" => {
                if let (Some(peer), Some(id)) = (peer(), update.int("msg_id")) {
                    let value = update.obj("reactions");
                    let reactions = value.map(convert::reactions).unwrap_or_default();
                    // A short answer leaves out which reactions are of this account.
                    let partial = value.is_some_and(|value| value.flag("min"));
                    let new = value.is_some_and(convert::has_new_reaction);
                    self.change(Part::MESSAGES.and(Part::CHATS), |store| {
                        let known = store.message(peer, MessageId::server(id)).map(|message| message.new_reaction);
                        if let Some(chat) = store.chats.get_mut(&peer) {
                            chat.unread_reactions = match (known, new) {
                                (Some(false), true) => chat.unread_reactions + 1,
                                (Some(true), false) => (chat.unread_reactions - 1).max(0),
                                (None, true) => chat.unread_reactions.max(1),
                                _ => chat.unread_reactions,
                            };
                        }
                        store.update_message(peer, MessageId::server(id), |message| {
                            message.new_reaction = new;
                            let mut reactions = reactions.clone();
                            if partial {
                                for reaction in &mut reactions {
                                    reaction.chosen = message
                                        .reactions
                                        .iter()
                                        .any(|known| known.chosen && known.kind == reaction.kind);
                                }
                            }
                            message.reactions = reactions;
                        })
                    });
                    if let Some((from, kind, date)) = value.and_then(convert::newest_reaction) {
                        self.tell_reaction(peer, MessageId::server(id), from, &kind, date);
                    }
                }
            }
            "updateMessagePoll" => {
                if let (Some(id), Some(results)) = (update.long("poll_id"), update.obj("results")) {
                    let fresh = update.obj("poll").and_then(|value| convert::poll(value, None));
                    self.change(Part::MESSAGES, |store| {
                        for (peer, message) in messages_with_poll(store, id) {
                            store.update_message(peer, message, |message| {
                                if let Some(Media::Poll(poll)) = &mut message.media {
                                    if let Some(fresh) = &fresh {
                                        poll.closed = fresh.closed;
                                    }
                                    convert::poll_results(poll, results);
                                }
                            });
                        }
                    });
                }
            }
            "updateReadMessagesContents" => self.contents_read(None, &ids()),
            "updateChannelReadMessagesContents" => self.contents_read(channel, &ids()),
            "updateChannelAvailableMessages" => {
                if let (Some(peer), Some(least)) = (channel, update.int("available_min_id")) {
                    self.change(Part::ALL, |store| store.forget_before(peer, MessageId::server(least)));
                }
            }
            "updateWebPage" | "updateChannelWebPage" => {
                let page = update.obj("webpage");
                if let Some(id) = page.and_then(|page| page.long("id")) {
                    self.page_arrived(id, page.and_then(convert::web_page));
                }
            }
            "updateChannelMessageViews" | "updateChannelMessageForwards" => {
                if let (Some(peer), Some(id)) = (channel, update.int("id")) {
                    let (views, forwards) = (update.int("views"), update.int("forwards"));
                    self.change(Part::MESSAGES, |store| {
                        store.update_message(peer, MessageId::server(id), |message| {
                            message.views = views.unwrap_or(message.views);
                            message.forwards = forwards.unwrap_or(message.forwards);
                        })
                    });
                }
            }
            "updatePinnedMessages" | "updatePinnedChannelMessages" => {
                if let Some(peer) = peer().or(channel) {
                    self.pins_changed(peer, ids(), update.flag("pinned"));
                }
            }
            "updateNewScheduledMessage" => {
                let message = update.obj("message").and_then(|value| convert::message(value, &self.store.borrow()));
                if let Some(mut message) = message {
                    message.scheduled = true;
                    self.change(Part::MESSAGES, |store| {
                        let list = store.scheduled.entry(message.peer).or_default();
                        list.retain(|known| known.id != message.id);
                        list.push(MessageRef::new(message));
                        list.sort_by_key(|message| message.date);
                    });
                }
            }
            "updateDeleteScheduledMessages" => {
                if let Some(peer) = peer() {
                    let ids = ids();
                    self.change(Part::MESSAGES, |store| {
                        if let Some(list) = store.scheduled.get_mut(&peer) {
                            list.retain(|message| !message.id.server_id().is_some_and(|id| ids.contains(&id)));
                        }
                    });
                }
            }
            // People
            "updateUserTyping" => self.typing(update.long("user_id").map(PeerId::user), update.long("user_id"), update),
            "updateChatUserTyping" => {
                let who = peer_of(update, "from_id").filter(|peer| peer.is_user()).map(PeerId::bare);
                self.typing(update.long("chat_id").map(PeerId::group), who, update);
            }
            "updateChannelUserTyping" => {
                let who = peer_of(update, "from_id").filter(|peer| peer.is_user()).map(PeerId::bare);
                self.typing(channel, who, update);
            }
            "updateUserStatus" => {
                if let Some(id) = update.long("user_id") {
                    let presence = convert::presence(update.obj("status"));
                    self.change(chats, |store| {
                        if let Some(user) = store.users.get_mut(&id) {
                            user.presence = presence;
                        }
                    });
                }
            }
            "updateUserName" => {
                if let Some(mut user) =
                    update.long("user_id").and_then(|id| self.store.borrow().users.get(&id).cloned())
                {
                    user.first_name = convert::text(update, "first_name");
                    user.last_name = convert::text(update, "last_name");
                    let active = objects(update, "usernames").find(|name| name.flag("active"));
                    user.username = active.map(|name| convert::text(name, "username")).unwrap_or_default();
                    self.change(Part::ALL, |store| store.upsert_user(user));
                }
            }
            "updateUserEmojiStatus" => {
                let status = convert::emoji_status(update.obj("emoji_status"));
                self.change(chats, |store| {
                    if let Some(user) = update.long("user_id").and_then(|id| store.users.get_mut(&id)) {
                        user.status = status;
                    }
                });
            }
            "updateUserPhone" => {
                let phone = convert::text(update, "phone");
                self.change(chats, |store| {
                    if let Some(user) = update.long("user_id").and_then(|id| store.users.get_mut(&id)) {
                        user.phone = phone;
                    }
                });
            }
            "updateUser" => {
                if let Some(id) = update.long("user_id") {
                    self.refresh_user(id);
                }
            }
            "updateChannel" => {
                if let Some(channel) = channel {
                    self.refresh_chat(channel);
                }
            }
            "updateChat" => {
                if let Some(id) = update.long("chat_id") {
                    self.refresh_chat(PeerId::group(id));
                }
            }
            "updateChatParticipants" | "updateChatParticipantAdd" | "updateChatParticipantDelete"
            | "updateChatParticipantAdmin" => {
                let id = update
                    .long("chat_id")
                    .or_else(|| update.obj("participants").and_then(|list| list.long("chat_id")));
                if let Some(peer) = id.map(PeerId::group) {
                    if self.store.borrow().chats.get(&peer).is_some_and(|chat| chat.full_loaded) {
                        self.reload_profile(peer);
                    }
                }
            }
            "updatePeerBlocked" => {
                if let Some(peer) = peer_of(update, "peer_id") {
                    let blocked = update.flag("blocked");
                    self.change(Part::ALL, |store| set_blocked(store, peer, blocked));
                }
            }
            "updatePeerSettings" => self.take_bar(update),
            "updatePeerWallpaper" => {
                if let Some(peer) = peer() {
                    self.take_backdrop_change(peer, update);
                }
            }
            "updateTranscribedAudio" => self.take_spoken(update),
            "updateSavedDialogPinned" | "updatePinnedSavedDialogs" => self.saved_chats_changed(),
            "updateSavedReactionTags" => self.load_saved_tags(),
            "updateBotCommands" => {
                let commands = convert::bot_commands(update);
                self.change(chats, |store| {
                    if let Some(user) = update.long("bot_id").and_then(|id| store.users.get_mut(&id)) {
                        user.commands = commands;
                    }
                });
            }
            "updateBotMenuButton" => {
                if let Some(bot) = update.long("bot_id") {
                    self.take_menu_button(bot, update.obj("button"));
                }
            }
            "updateAttachMenuBots" => self.load_menu_apps(),
            "updateWebViewResultSent" => {
                if let Some(query) = update.long("query_id") {
                    self.web_app_answered(query);
                }
            }
            "updateContactsReset" => self.load_contacts(),
            // The list of chats
            "updateChannelTooLong" => {
                if let Some(channel) = channel {
                    self.channel_difference(channel);
                }
            }
            "updateNotifySettings" => self.take_notify_settings(update),
            "updateSavedRingtones" => self.load_ringtones(),
            "updateDraftMessage" => {
                if let Some(peer) = peer() {
                    let draft = update.obj("draft").and_then(convert::draft);
                    let topic = update.int("top_msg_id");
                    self.change(chats, |store| set_draft(store, ThreadKey::part(peer, topic), draft));
                }
            }
            "updateDialogPinned" => {
                if let Some(peer) = update.get("peer").and_then(convert::dialog_peer) {
                    let pinned = update.flag("pinned");
                    self.change(chats, |store| pin_chat(store, peer, pinned));
                }
            }
            "updatePinnedDialogs" => {
                let order: Vec<PeerId> = update.vec("order").iter().filter_map(convert::dialog_peer).collect();
                let archived = update.int("folder_id") == Some(1);
                if order.is_empty() {
                    self.load_chats();
                } else {
                    self.change(chats, |store| {
                        for chat in store.chats.values_mut().filter(|chat| chat.archived == archived) {
                            let place = order.iter().position(|&peer| peer == chat.id);
                            chat.pinned = place.is_some();
                            chat.pin_order = place.unwrap_or(0) as i32;
                        }
                    });
                }
            }
            "updateFolderPeers" => {
                let moved: Vec<(PeerId, bool)> = objects(update, "folder_peers")
                    .filter_map(|entry| Some((peer_of(entry, "peer")?, entry.int("folder_id") == Some(1))))
                    .collect();
                self.change(chats, |store| {
                    for (peer, archived) in moved {
                        if let Some(chat) = store.chats.get_mut(&peer) {
                            chat.archived = archived;
                        }
                    }
                });
            }
            "updateDialogUnreadMark" => {
                if let Some(peer) = update.get("peer").and_then(convert::dialog_peer) {
                    let unread = update.flag("unread");
                    self.change(chats, |store| {
                        if let Some(chat) = store.chats.get_mut(&peer) {
                            chat.unread_mark = unread;
                        }
                    });
                }
            }
            "updateDialogFilter" | "updateDialogFilterOrder" | "updateDialogFilters" => self.load_folders(),
            "updatePendingJoinRequests" => {
                if let Some(peer) = peer() {
                    self.requests_changed(peer, update.int("requests_pending").unwrap_or(0));
                }
            }
            "updateChatDefaultBannedRights" => {
                if let (Some(peer), Some(rights)) = (peer(), update.obj("default_banned_rights")) {
                    let rights = convert::restrictions(rights);
                    self.change(chats, |store| {
                        if let Some(chat) = store.chats.get_mut(&peer) {
                            chat.default_restrictions = rights;
                        }
                    });
                }
            }
            "updatePeerHistoryTTL" => {
                if let Some(peer) = peer() {
                    let period = update.int("ttl_period").unwrap_or(0);
                    self.change(chats, |store| {
                        if let Some(chat) = store.chats.get_mut(&peer) {
                            chat.auto_delete = period;
                        }
                    });
                }
            }
            "updatePinnedForumTopic" | "updatePinnedForumTopics" => {
                if let Some(peer) = peer() {
                    self.load_topics(peer);
                }
            }
            // The account
            "updateLoginToken" => {
                if self.mode.get_untracked() == Mode::Login {
                    self.export_token();
                }
            }
            "updatePrivacy" => {
                let key = update.obj("key").and_then(|key| convert::privacy_key(key.name));
                if let Some(key) = key {
                    let rule = convert::privacy_rule(update.vec("rules"));
                    self.change(Part::ACCOUNT, |store| store.privacy.insert(key, rule));
                }
            }
            "updateNewAuthorization" => {
                if update.flag("unconfirmed") {
                    let device = convert::text(update, "device");
                    let place = convert::text(update, "location");
                    self.say(format!("New login to your account: {device}, {place}"));
                }
                self.load_sessions();
            }
            "updateServiceNotification" => {
                if update.flag("popup") {
                    self.say(convert::text(update, "message"));
                }
                self.take_service_notice(update);
            }
            "updateStickerSets" | "updateStickerSetsOrder" | "updateNewStickerSet" => {
                self.forget_asked("stickers");
                self.change(Part::ACCOUNT, |_| ());
            }
            "updateRecentStickers" => self.load_recent_stickers(),
            "updateFavedStickers" => self.load_favorite_stickers(),
            "updateSavedGifs" => self.forget_asked("gifs"),
            "updateStory" => {
                let story = update.obj("story").filter(|story| story.name == "storyItem").and_then(|story| convert::story(story, 0));
                if let (Some(peer), Some(gone)) = (peer(), update.obj("story").filter(|story| story.name == "storyItemDeleted").and_then(|story| story.int("id"))) {
                    self.change(Part::ACCOUNT, |store| store.remove_story(peer, gone));
                }
                if let (Some(peer), Some(story)) = (peer(), story) {
                    self.tell_story(peer, &story);
                    // The shelves are asked for again when they are opened.
                    self.change(Part::ACCOUNT, |store| store.update_story(peer, story.id, |known| *known = Story { seen: known.seen, ..story.clone() }));
                }
                self.load_stories();
            }
            "updateNewStoryReaction" => {
                let kind = update.obj("reaction").and_then(convert::reaction_kind);
                if let (Some(peer), Some(id), Some(kind)) = (peer(), update.int("story_id"), kind) {
                    self.tell_story_reaction(id, peer, &kind);
                }
            }
            "updateReadStories" => {
                if let Some(peer) = peer() {
                    let max = update.int("max_id").unwrap_or(0);
                    self.change(Part::ACCOUNT, |store| {
                        for entry in store.stories.iter_mut().filter(|entry| entry.peer == peer) {
                            for story in entry.stories.iter_mut().filter(|story| story.id <= max) {
                                story.seen = true;
                            }
                        }
                    });
                }
            }
            _ => {}
        }
    }

    fn typing(&self, peer: Option<PeerId>, user: Option<i64>, update: &TlObject) {
        let (Some(peer), Some(user)) = (peer, user) else { return };
        if user == self.me() {
            return;
        }
        let action = update.obj("action").map_or("", convert::typing_action);
        self.change(Part::CHATS, |store| store.set_typing(peer, user, action, time::now() + 6));
    }

    fn pins_changed(&self, peer: PeerId, ids: Vec<i32>, pinned: bool) {
        let mut unknown = Vec::new();
        self.change(Part::CHATS.and(Part::MESSAGES), |store| {
            for id in ids {
                let id = MessageId::server(id);
                if !store.update_message(peer, id, |message| message.pinned = pinned) && pinned {
                    unknown.push(id);
                }
            }
        });
        if !unknown.is_empty() {
            let client = self.rc();
            self.fetch_messages(peer, unknown, move |messages| {
                client.change(Part::CHATS, |store| {
                    if let Some(chat) = store.chats.get_mut(&peer) {
                        for message in messages {
                            chat.pinned_messages.retain(|known| known.id != message.id);
                            chat.pinned_messages.push(MessageRef::new(message));
                        }
                        chat.pinned_messages.sort_by_key(|message| std::cmp::Reverse(message.id));
                    }
                });
            });
        }
    }

    // ---- The list of chats ------------------------------------------------------------------

    /// Takes a page of the list of chats.
    pub(crate) fn take_dialogs<'a>(
        &self,
        object: &TlObject,
        dialogs: impl Iterator<Item = &'a TlObject>,
        archived: Option<bool>,
    ) {
        let messages: Vec<Message> = {
            let store = self.store.borrow();
            objects(object, "messages").filter_map(|value| convert::message(value, &store)).collect()
        };
        let mut store = self.store.borrow_mut();
        for dialog in dialogs.filter(|dialog| dialog.name == "dialog") {
            let Some(peer) = peer_of(dialog, "peer") else { continue };
            if peer.is_user() {
                store.ensure_private_chat(peer.bare());
            }
            // A group that became a larger one is in the list under its new address.
            let Some(chat) = store.chats.get_mut(&peer).filter(|chat| chat.moved_to.is_none()) else { continue };
            let top = MessageId::server(dialog.int("top_message").unwrap_or(0));
            if let Some(message) = messages.iter().find(|message| message.peer == peer && message.id == top) {
                chat.top_message = Some(MessageRef::new(message.clone()));
            }
            chat.listed = true;
            chat.pinned = dialog.flag("pinned");
            chat.archived = archived.unwrap_or(dialog.int("folder_id") == Some(1));
            chat.unread = dialog.int("unread_count").unwrap_or(0);
            chat.unread_mark = dialog.flag("unread_mark");
            chat.unread_mentions = dialog.int("unread_mentions_count").unwrap_or(0);
            chat.unread_reactions = dialog.int("unread_reactions_count").unwrap_or(0);
            chat.read_inbox_max = dialog.int("read_inbox_max_id").unwrap_or(0);
            chat.read_outbox_max = dialog.int("read_outbox_max_id").unwrap_or(0);
            chat.notify = notify_settings(dialog.obj("notify_settings"));
            chat.auto_delete = dialog.int("ttl_period").unwrap_or(0);
            chat.draft = dialog.obj("draft").and_then(convert::draft);
            if let Some(pts) = dialog.int("pts") {
                chat.pts = pts;
            }
        }
        store.settle_mutes();
        drop(store);
        self.touch(Part::ALL);
    }

    fn dialogs_query(&self, folder: i32, after: Option<&MessageRef>) -> Tl {
        let (date, id, peer) = match after {
            Some(message) => {
                (message.date as i32, message.id.server_id().unwrap_or(0), self.input_peer(message.peer))
            }
            None => (0, 0, tl("inputPeerEmpty")),
        };
        call("messages.getDialogs")
            .flag("exclude_pinned", after.is_some())
            .arg("folder_id", folder)
            .arg("offset_date", date)
            .arg("offset_id", id)
            .arg("offset_peer", peer)
            .arg("limit", 100)
            .arg("hash", 0i64)
    }

    /// Loads the list of chats from its start.
    pub(crate) fn load_chats(&self) {
        self.load_chat_page(None, 0);
    }

    fn load_chat_page(&self, after: Option<MessageRef>, page: i32) {
        self.store.borrow_mut().list_loading = true;
        self.touch(Part::CHATS);
        self.try_ask(self.dialogs_query(0, after.as_ref()), move |client, answer| {
            let Ok(value) = answer else {
                client.store.borrow_mut().list_loading = false;
                client.touch(Part::CHATS);
                client.updating.set_if_changed(false);
                return;
            };
            let Some(object) = value.as_obj() else { return };
            client.take_people(object);
            let dialogs: Vec<&TlObject> = objects(object, "dialogs").collect();
            client.take_dialogs(object, dialogs.iter().copied(), Some(false));
            if page == 0 {
                client.number_pins(&dialogs);
                client.updating.set_if_changed(false);
            }
            let last = dialogs
                .iter()
                .rev()
                .filter_map(|dialog| peer_of(dialog, "peer"))
                .find_map(|peer| client.store.borrow().chats.get(&peer).and_then(|chat| chat.top_message.clone()));
            let complete = object.name == "messages.dialogs" || dialogs.len() < 20 || last.is_none();
            {
                let mut store = client.store.borrow_mut();
                store.list_complete = complete;
                store.list_loading = false;
            }
            client.touch(Part::CHATS);
            client.publish_unread();
            client.use_chosen();
            // Folders, search and unread counts need the whole list.
            if let Some(last) = last.filter(|_| !complete && page < 50) {
                let client = client.rc();
                crate::host::after(Duration::from_millis(250), move || {
                    client.load_chat_page(Some(last), page + 1);
                });
            }
        });
    }

    fn number_pins(&self, dialogs: &[&TlObject]) {
        let mut store = self.store.borrow_mut();
        let pinned = dialogs.iter().filter(|dialog| dialog.flag("pinned")).filter_map(|dialog| peer_of(dialog, "peer"));
        for (place, peer) in pinned.enumerate() {
            if let Some(chat) = store.chats.get_mut(&peer) {
                chat.pin_order = place as i32;
            }
        }
    }

    pub(crate) fn load_archive(&self) {
        self.try_ask(self.dialogs_query(1, None), |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj() else { return };
            client.take_people(object);
            let dialogs: Vec<&TlObject> = objects(object, "dialogs").collect();
            client.take_dialogs(object, dialogs.iter().copied(), Some(true));
            client.number_pins(&dialogs);
            client.touch(Part::CHATS);
        });
    }

    /// Loads the place of one chat in the list again.
    pub(crate) fn refresh_chat(&self, peer: PeerId) {
        if !self.is_live() {
            return;
        }
        // Without its access hash a channel can only be found by the difference.
        if peer.is_channel() && self.store.borrow().chats.get(&peer).is_none_or(|chat| chat.access_hash == 0) {
            return self.plan_difference();
        }
        let query = call("messages.getPeerDialogs")
            .arg("peers", vec![tl("inputDialogPeer").arg("peer", self.input_peer(peer))]);
        self.try_ask(query, move |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj() else { return };
            client.take_people(object);
            let left = client.store.borrow().chats.get(&peer).is_some_and(|chat| chat.left);
            if !left {
                client.take_dialogs(object, objects(object, "dialogs"), None);
            }
            client.publish_unread();
        });
    }
}

fn sent_blob(message: &Message) -> Option<Blob> {
    crate::files::files_of(message).iter().find_map(|file| file.bytes().cloned())
}

fn messages_with_poll(store: &Store, id: i64) -> Vec<(PeerId, MessageId)> {
    store
        .threads
        .iter()
        .flat_map(|(key, thread)| thread.messages.values().map(|message| (key.peer, message)))
        .filter(|(_, message)| matches!(&message.media, Some(Media::Poll(poll)) if poll.id == id))
        .map(|(peer, message)| (peer, message.id))
        .collect()
}

pub(crate) fn set_blocked(store: &mut Store, peer: PeerId, blocked: bool) {
    if let Some(user) = store.users.get_mut(&peer.bare()).filter(|_| peer.is_user()) {
        user.is_blocked = blocked;
    }
    store.blocked.retain(|&id| id != peer.bare());
    if blocked {
        store.blocked.push(peer.bare());
    }
}

pub(crate) fn set_draft(store: &mut Store, key: ThreadKey, draft: Option<Draft>) {
    let Some(chat) = store.chats.get_mut(&key.peer) else { return };
    match key.topic {
        Some(topic) => {
            if let Some(topic) = chat.topics.iter_mut().find(|known| known.id == topic) {
                topic.draft = draft;
            }
        }
        None => chat.draft = draft,
    }
}

/// Pins a chat at the top of the pinned ones, or lets it go.
pub(crate) fn pin_chat(store: &mut Store, peer: PeerId, pinned: bool) {
    let Some(archived) = store.chats.get(&peer).map(|chat| chat.archived) else { return };
    for chat in store.chats.values_mut().filter(|chat| chat.pinned && chat.archived == archived) {
        chat.pin_order += 1;
    }
    if let Some(chat) = store.chats.get_mut(&peer) {
        chat.pinned = pinned;
        chat.pin_order = 0;
    }
}
