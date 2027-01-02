//! Everything the client knows about the account, and the rules by which it changes.
//!
//! The service and the demo workspace change it through the same functions, so what the views show
//! after an update does not depend on where the update came from.

use crate::backdrop::{Backdrop, ChatStyle};
use crate::model::*;
use crate::notify::{NotifyBook, NotifyScope};
use crate::saved::{SavedChat, SavedTag};
use crate::shelf::{Shelf, StoryAlbum, StoryShelf};
use crate::sponsored::{Sponsored, SponsoredList};
use crate::stats::{Stats, StatsOf};
use crate::time;
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

/// Where loaded messages lie relative to what a thread holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadedPart {
    /// The end of the history: replaces what is loaded.
    Latest { complete: bool },
    /// A part around an old message: replaces what is loaded.
    Around { has_older: bool, has_newer: bool },
    Older { complete: bool },
    Newer { complete: bool },
}

#[derive(Default)]
pub struct Store {
    pub me: i64,
    pub users: HashMap<i64, User>,
    pub chats: HashMap<PeerId, Chat>,
    pub threads: HashMap<ThreadKey, Thread>,
    /// What is known about the comments of posts, by their thread in the discussion group.
    pub comments: HashMap<ThreadKey, Comments>,
    pub scheduled: HashMap<PeerId, Vec<MessageRef>>,
    /// The links to join a chat, and the people who ask to.
    pub invites: HashMap<PeerId, Vec<InviteLink>>,
    pub requests: HashMap<PeerId, Vec<JoinRequest>>,
    /// The settings of the notifications that belong to no single chat.
    pub notify: NotifyBook,
    pub folders: Vec<Folder>,
    pub contacts: Vec<i64>,
    pub blocked: Vec<i64>,
    pub sessions: Vec<Session>,
    pub sites: Vec<Site>,
    /// The days after which the account ends when it is not used, or 0 when that is not known.
    pub account_days: i32,
    /// The timer of the messages in new chats, in seconds.
    pub new_chats_delete: i32,
    pub privacy: BTreeMap<PrivacyKey, PrivacyRule>,
    pub sticker_sets: Vec<StickerSet>,
    pub recent_stickers: Vec<Document>,
    /// The apps of bots that the user has in the menus.
    pub menu_apps: Vec<crate::MenuApp>,
    pub favorite_stickers: Vec<Document>,
    pub saved_gifs: Vec<Document>,
    pub stories: Vec<PeerStories>,
    /// What advertisers show in channels and in the chats of bots.
    pub sponsored: HashMap<PeerId, SponsoredList>,
    /// The texts that are shown in the language of the user.
    pub translations: HashMap<(PeerId, MessageId), RichText>,
    /// Saved Messages by the chats they come from, and whether all of these are known.
    pub saved_chats: Vec<SavedChat>,
    pub saved_complete: bool,
    pub saved_tags: Vec<SavedTag>,
    pub similar: HashMap<PeerId, Similar>,
    /// The themes for chats, and the backgrounds of the account.
    pub styles: Vec<Rc<ChatStyle>>,
    pub backdrops: Vec<Rc<Backdrop>>,
    /// The effects a message can be sent with.
    pub effects: Vec<Rc<crate::effect::Effect>>,
    pub stats: HashMap<StatsOf, Stats>,
    /// The channel that was joined last, until what is like it was hidden.
    pub just_joined: Option<PeerId>,
    /// Stories that stay, by whose they are and where they are shown.
    pub shelves: HashMap<(PeerId, Shelf), StoryShelf>,
    /// The albums of stories on a profile.
    pub story_albums: HashMap<PeerId, Vec<StoryAlbum>>,
    pub global_privacy: GlobalPrivacy,
    /// The links to the folders of the user, and the new chats of folders that others shared.
    pub folder_links: HashMap<i32, Vec<FolderLink>>,
    pub folder_news: HashMap<i32, Vec<PeerId>>,
    /// The voice messages that were written out.
    pub spoken: HashMap<(PeerId, MessageId), Spoken>,
    /// Every chat of the list is loaded.
    pub list_complete: bool,
    pub list_loading: bool,
}

impl Store {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn self_peer(&self) -> PeerId {
        PeerId::user(self.me)
    }

    /// The theme of a chat, when it has one that is known.
    pub fn style_of(&self, peer: PeerId) -> Option<&Rc<ChatStyle>> {
        let emoji = &self.chats.get(&peer).filter(|chat| !chat.style.is_empty())?.style;
        self.styles.iter().find(|style| style.emoji == *emoji)
    }

    pub fn self_user(&self) -> Option<&User> {
        self.users.get(&self.me)
    }

    // ---- Peers ------------------------------------------------------------------------------

    /// The mark beside the name of somebody. The saved messages have none.
    pub fn name_mark(&self, peer: PeerId) -> Option<NameMark> {
        if !peer.is_user() {
            return self.chats.get(&peer)?.status.map(NameMark::Picture);
        }
        let user = self.users.get(&peer.bare()).filter(|user| !user.is_self && !user.is_deleted)?;
        user.status.map(NameMark::Picture).or(user.is_premium.then_some(NameMark::Premium))
    }

    /// Takes a user from the server. What a partial user lacks stays as it was known.
    pub fn upsert_user(&mut self, mut user: User) {
        if let Some(known) = self.users.get(&user.id) {
            if user.min {
                let mut merged = known.clone();
                if known.min {
                    merged = user.clone();
                } else if merged.photo.is_none() {
                    merged.photo = user.photo.take();
                }
                user = merged;
            } else {
                user.bio = known.bio.clone();
                user.commands = if user.commands.is_empty() { known.commands.clone() } else { user.commands };
                user.menu = user.menu.or_else(|| known.menu.clone());
                user.is_blocked = known.is_blocked;
                if user.access_hash == 0 {
                    user.access_hash = known.access_hash;
                }
            }
        }
        if user.is_self {
            self.me = user.id;
        }
        let peer = user.peer();
        if let Some(chat) = self.chats.get_mut(&peer) {
            apply_user_to_chat(&user, chat);
        }
        self.users.insert(user.id, user);
    }

    /// Takes a group or a channel from the server and keeps its place in the list, its members and
    /// the rest of what only other answers say.
    pub fn upsert_chat(&mut self, chat: Chat, partial: bool) {
        match self.chats.get_mut(&chat.id) {
            None => {
                self.insert_chat(chat);
            }
            Some(known) => {
                known.title = chat.title;
                known.username = chat.username;
                known.photo = chat.photo;
                known.verified = chat.verified;
                known.status = chat.status;
                known.scam = chat.scam;
                known.forum = chat.forum;
                known.protected = chat.protected;
                known.kind = chat.kind;
                known.color = chat.color;
                if chat.moved_to.is_some() {
                    known.moved_to = chat.moved_to;
                    known.listed = false;
                }
                if !partial {
                    if chat.access_hash != 0 {
                        known.access_hash = chat.access_hash;
                    }
                    known.creator = chat.creator;
                    known.left = chat.left;
                    known.join_to_send = chat.join_to_send;
                    known.join_by_request = chat.join_by_request;
                    known.signatures = chat.signatures;
                    known.admin = chat.admin;
                    known.restrictions = chat.restrictions;
                    known.default_restrictions = chat.default_restrictions;
                    if chat.member_count > 0 {
                        known.member_count = chat.member_count;
                    }
                }
            }
        }
    }

    /// The chat with a user, made when it was not in the list.
    pub fn ensure_private_chat(&mut self, id: i64) -> PeerId {
        let peer = PeerId::user(id);
        if !self.chats.contains_key(&peer) {
            let mut chat = Chat::new(peer, ChatKind::Private, format!("User {id}"));
            if let Some(user) = self.users.get(&id) {
                apply_user_to_chat(user, &mut chat);
            }
            self.insert_chat(chat);
        }
        peer
    }

    /// A chat that is new here is muted when all chats of its kind are.
    fn insert_chat(&mut self, mut chat: Chat) {
        let scope = self.notify.scope(NotifyScope::of(chat.kind));
        chat.muted_until = chat.notify.muted_until.or(scope.muted_until).unwrap_or(0);
        self.chats.insert(chat.id, chat);
    }

    /// The name of a chat in a list: the chat with oneself is called the saved messages.
    pub fn title(&self, peer: PeerId) -> String {
        if peer == self.self_peer() {
            "Saved Messages".into()
        } else {
            self.peer_name(peer)
        }
    }

    pub fn peer_name(&self, peer: PeerId) -> String {
        if peer.is_user() {
            if let Some(user) = self.users.get(&peer.bare()) {
                return user.name();
            }
        }
        self.chats.get(&peer).map_or_else(String::new, |chat| chat.title.clone())
    }

    pub fn peer_photo(&self, peer: PeerId) -> Option<PeerPhoto> {
        if peer.is_user() {
            if let Some(user) = self.users.get(&peer.bare()) {
                return user.photo.clone();
            }
        }
        self.chats.get(&peer).and_then(|chat| chat.photo.clone())
    }

    pub fn peer_color(&self, peer: PeerId) -> i32 {
        if peer.is_user() {
            if let Some(user) = self.users.get(&peer.bare()) {
                return user.color;
            }
        }
        self.chats.get(&peer).map_or((peer.bare().rem_euclid(7)) as i32, |chat| chat.color)
    }

    /// The peer with a public name.
    /// Whether a chat can be part of a folder that is shared: others have to be able to join it.
    pub fn can_share_in_folder(&self, peer: PeerId) -> bool {
        self.chats.get(&peer).is_some_and(|chat| !peer.is_user() && !chat.left && (!chat.username.is_empty() || chat.can_invite()))
    }

    pub fn find_username(&self, name: &str) -> Option<PeerId> {
        let name = name.trim_start_matches('@');
        if name.is_empty() {
            return None;
        }
        self.users
            .values()
            .find(|user| user.username.eq_ignore_ascii_case(name))
            .map(User::peer)
            .or_else(|| {
                self.chats.values().find(|chat| chat.username.eq_ignore_ascii_case(name)).map(|chat| chat.id)
            })
    }

    // ---- The list ---------------------------------------------------------------------------

    fn in_folder(&self, chat: &Chat, folder: i32, now: i64) -> bool {
        match folder {
            FOLDER_ALL => !chat.archived,
            FOLDER_ARCHIVE => chat.archived,
            id => self.folders.iter().find(|folder| folder.id == id).is_some_and(|folder| {
                self.folder_has(folder, chat, now)
            }),
        }
    }

    fn folder_has(&self, folder: &Folder, chat: &Chat, now: i64) -> bool {
        if folder.exclude.contains(&chat.id) {
            return false;
        }
        if folder.pinned.contains(&chat.id) || folder.include.contains(&chat.id) {
            return true;
        }
        if folder.exclude_archived && chat.archived
            || folder.exclude_muted && chat.is_muted(now) && chat.unread_mentions == 0
            || folder.exclude_read && !chat.has_unread()
        {
            return false;
        }
        match chat.kind {
            ChatKind::Bot => folder.bots,
            ChatKind::Group | ChatKind::Supergroup => folder.groups,
            ChatKind::Channel => folder.channels,
            ChatKind::Saved => folder.contacts,
            ChatKind::Private => {
                let contact = self.users.get(&chat.id.bare()).is_some_and(|user| user.is_contact);
                if contact {
                    folder.contacts
                } else {
                    folder.non_contacts
                }
            }
        }
    }

    /// The chats of a folder in the order of the list.
    pub fn chat_list(&self, folder: i32, now: i64) -> Vec<PeerId> {
        let order: Option<&Folder> = self.folders.iter().find(|f| f.id == folder && folder > 0);
        let mut rows: Vec<(u8, i64, PeerId)> = self
            .chats
            .values()
            .filter(|chat| chat.listed && self.in_folder(chat, folder, now))
            .map(|chat| {
                let pin = match order {
                    Some(folder) => folder.pinned.iter().position(|&id| id == chat.id).map(|place| place as i64),
                    None => chat.pinned.then_some(chat.pin_order as i64),
                };
                match pin {
                    Some(place) => (0, place, chat.id),
                    None => (1, -chat.activity(), chat.id),
                }
            })
            .collect();
        rows.sort_unstable();
        rows.into_iter().map(|(_, _, id)| id).collect()
    }

    pub fn is_pinned_in(&self, chat: &Chat, folder: i32) -> bool {
        if folder > 0 {
            self.folders.iter().any(|f| f.id == folder && f.pinned.contains(&chat.id))
        } else {
            chat.pinned
        }
    }

    /// The chats with unread messages of a folder, and whether one of them is not muted.
    pub fn folder_unread(&self, folder: i32, now: i64) -> (usize, bool) {
        let mut count = 0;
        let mut loud = false;
        for chat in self.chats.values() {
            if chat.listed && chat.has_unread() && self.in_folder(chat, folder, now) {
                count += 1;
                loud |= !chat.is_muted(now) || chat.unread_mentions > 0;
            }
        }
        (count, loud)
    }

    // ---- Messages ---------------------------------------------------------------------------

    pub fn thread(&self, key: ThreadKey) -> Option<&Thread> {
        self.threads.get(&key)
    }

    /// What a part of a chat belongs to: the forum of a topic, the channel with the post of comments, or
    /// Saved Messages.
    pub fn parent(&self, key: ThreadKey) -> Option<ThreadKey> {
        if key.from.is_some() {
            return Some(ThreadKey::chat(key.peer));
        }
        key.topic?;
        let channel = self.comments.get(&key).and_then(|comments| comments.channel);
        let forum = self.chats.get(&key.peer).is_some_and(|chat| chat.forum).then_some(key.peer);
        channel.or(forum).map(ThreadKey::chat)
    }

    /// How many messages are unread in a chat, a topic or below a post, and which was read last.
    pub fn reading(&self, key: ThreadKey) -> (i32, i32) {
        let Some(chat) = self.chats.get(&key.peer) else { return (0, 0) };
        match key.topic {
            None => (chat.unread, chat.read_inbox_max),
            Some(id) => match chat.topics.iter().find(|topic| topic.id == id) {
                Some(topic) => (topic.unread, topic.read_inbox_max),
                // Comments are read on their own, apart from the group they are written in.
                None => (0, self.comments.get(&key).map_or(0, |comments| comments.read)),
            },
        }
    }

    pub fn message(&self, peer: PeerId, id: MessageId) -> Option<MessageRef> {
        self.threads
            .iter()
            .filter(|(key, _)| key.peer == peer)
            .find_map(|(_, thread)| thread.messages.get(&id).cloned())
            .or_else(|| {
                let chat = self.chats.get(&peer)?;
                chat.top_message
                    .iter()
                    .chain(&chat.pinned_messages)
                    .find(|message| message.id == id)
                    .cloned()
            })
    }

    /// Puts a loaded part of the history in its place.
    pub fn load(&mut self, key: ThreadKey, messages: Vec<Message>, part: LoadedPart) {
        let thread = self.threads.entry(key).or_default();
        thread.loading = false;
        thread.loaded = true;
        match part {
            LoadedPart::Latest { complete } => {
                // What is being sent is known only here.
                thread.messages.retain(|id, _| id.server_id().is_none());
                thread.has_older = !complete;
                thread.has_newer = false;
            }
            LoadedPart::Around { has_older, has_newer } => {
                thread.messages.clear();
                thread.has_older = has_older;
                thread.has_newer = has_newer;
            }
            LoadedPart::Older { complete } => thread.has_older = !complete,
            LoadedPart::Newer { complete } => thread.has_newer = !complete,
        }
        for message in messages {
            thread.messages.insert(message.id, MessageRef::new(message));
        }
        if !thread.has_older {
            for post in self.comments.get(&key).iter().flat_map(|comments| &comments.posts) {
                thread.messages.insert(post.id, post.clone());
            }
        }
        self.link_replies(key);
    }

    /// Fills in who and what replies answer, from the messages that are loaded.
    fn link_replies(&mut self, key: ThreadKey) {
        let Some(thread) = self.threads.get(&key) else { return };
        let open: Vec<(MessageId, MessageId)> = thread
            .messages
            .values()
            .filter_map(|message| {
                let reply = message.reply.as_ref()?;
                (reply.sender.is_empty() && reply.peer.is_none()).then_some((message.id, reply.message))
            })
            .collect();
        for (id, target) in open {
            let Some(found) = self.message(key.peer, target) else { continue };
            let (sender, excerpt) = (self.sender_name(&found), found.summary());
            self.update_message(key.peer, id, |message| {
                if let Some(reply) = &mut message.reply {
                    reply.sender = sender.clone();
                    reply.excerpt = excerpt.clone();
                }
            });
        }
    }

    pub fn sender_name(&self, message: &Message) -> String {
        if !message.sender_name.is_empty() {
            return message.sender_name.clone();
        }
        let name = message.sender.map(|peer| self.peer_name(peer)).unwrap_or_default();
        if name.is_empty() {
            self.peer_name(message.peer)
        } else {
            name
        }
    }

    /// Takes a new message: into the thread when its end is loaded, and to the top of the list.
    /// Returns whether it was not known yet.
    pub fn add_message(&mut self, message: Message, now: i64) -> bool {
        let peer = message.peer;
        let message = MessageRef::new(message);
        let known = self.message(peer, message.id).is_some();
        let topic = message.topic.map(|topic| ThreadKey::part(peer, Some(topic)));
        let keys = [Some(ThreadKey::chat(peer)), topic, message.saved_from.map(|from| ThreadKey::saved(peer, from))];
        for key in keys.into_iter().flatten() {
            if let Some(thread) = self.threads.get_mut(&key) {
                if thread.loaded && !thread.has_newer {
                    thread.messages.insert(message.id, message.clone());
                }
            }
        }
        self.note_saved(&message);
        if !self.chats.contains_key(&peer) && peer.is_user() {
            self.ensure_private_chat(peer.bare());
        }
        let sender = message.sender;
        let topic = message.topic;
        if let Some(chat) = self.chats.get_mut(&peer) {
            let newer = chat.top_message.as_ref().is_none_or(|top| top.id <= message.id);
            if newer {
                chat.top_message = Some(message.clone());
            }
            if !chat.left {
                chat.listed = true;
            }
            if let Some(sender) = sender {
                chat.typing.retain(|typing| PeerId::user(typing.user) != sender);
            }
            let unread = !message.outgoing && !known && message.id.server_id().is_some_and(|id| id > chat.read_inbox_max);
            if unread {
                chat.unread += 1;
                if message.mentioned {
                    chat.unread_mentions += 1;
                }
            }
            if let Some(topic) = message.topic.and_then(|id| chat.topics.iter_mut().find(|topic| topic.id == id)) {
                if topic.top_message.as_ref().is_none_or(|top| top.id <= message.id) {
                    topic.top_message = Some(message.clone());
                }
                if unread {
                    topic.unread += 1;
                }
            }
        }
        if let Some(PeerKind::User) = sender.map(PeerId::kind) {
            if let Some(user) = sender.and_then(|sender| self.users.get_mut(&sender.bare())) {
                if let Presence::Offline { .. } = user.presence {
                    user.presence = Presence::Online { until: now + 30 };
                }
            }
        }
        self.link_replies(ThreadKey::chat(peer));
        if topic.is_some() {
            self.link_replies(ThreadKey::part(peer, topic));
        }
        !known
    }

    /// Changes a message everywhere it is kept.
    pub fn update_message(&mut self, peer: PeerId, id: MessageId, change: impl Fn(&mut Message)) -> bool {
        let Some(found) = self.message(peer, id) else { return false };
        let mut message = (*found.0).clone();
        change(&mut message);
        self.replace_message(peer, id, MessageRef::new(message));
        true
    }

    fn replace_message(&mut self, peer: PeerId, id: MessageId, message: MessageRef) {
        if message.saved_from.is_some() {
            self.saved_chats.iter_mut().filter_map(|chat| chat.top.as_mut()).filter(|top| top.id == id).for_each(|top| *top = message.clone());
        }
        for (key, thread) in &mut self.threads {
            if key.peer == peer && thread.messages.remove(&id).is_some() {
                thread.messages.insert(message.id, message.clone());
            }
        }
        if let Some(chat) = self.chats.get_mut(&peer) {
            let Chat { top_message, pinned_messages, topics, .. } = chat;
            let places = top_message
                .iter_mut()
                .chain(pinned_messages)
                .chain(topics.iter_mut().filter_map(|topic| topic.top_message.as_mut()));
            for place in places {
                if place.id == id {
                    *place = message.clone();
                }
            }
            pin_change(chat, &message);
        }
    }

    /// Takes the new version of a message that was edited. What the server left out stays.
    pub fn edit_message(&mut self, mut message: Message) {
        let Some(known) = self.message(message.peer, message.id) else { return };
        if let (Some(reply), Some(old)) = (&mut message.reply, &known.reply) {
            if reply.sender.is_empty() {
                *reply = old.clone();
            }
        }
        self.replace_message(message.peer, message.id, MessageRef::new(message));
    }

    /// Gives a sent message its place on the server.
    pub fn confirm_sent(&mut self, random_id: i64, id: i32, date: i64) -> Option<(PeerId, MessageId)> {
        let (peer, old) = self.find_pending(random_id)?;
        let new = MessageId::server(id);
        // The update with the message can arrive before the answer to the request.
        let known = self.message(peer, new).is_some();
        if known {
            self.remove_messages(peer, &[old]);
            return Some((peer, new));
        }
        let mut message = (*self.message(peer, old)?.0).clone();
        message.id = new;
        message.state = SendState::Sent;
        if date > 0 {
            message.date = date;
        }
        self.replace_message(peer, old, MessageRef::new(message));
        Some((peer, new))
    }

    pub fn find_pending(&self, random_id: i64) -> Option<(PeerId, MessageId)> {
        self.threads.iter().find_map(|(key, thread)| {
            thread
                .messages
                .values()
                .rev()
                .find(|message| message.random_id == random_id && random_id != 0 && message.id.server_id().is_none())
                .map(|message| (key.peer, message.id))
        })
    }

    /// The place of the next message that is sent to a chat.
    pub fn next_pending_id(&self, peer: PeerId) -> MessageId {
        let last_in_threads = self
            .threads
            .iter()
            .filter(|(key, _)| key.peer == peer)
            .filter_map(|(_, thread)| thread.messages.keys().next_back().copied())
            .max();
        let top = self.chats.get(&peer).and_then(|chat| chat.top_message.as_ref()).map(|message| message.id);
        let last = last_in_threads.max(top).unwrap_or_default();
        last.pending_after(last.0.rem_euclid(1000) + 1)
    }

    /// Removes messages from a chat, or the messages with these ids wherever they are when the
    /// server does not name the chat (private chats and basic groups share one sequence).
    pub fn delete_messages(&mut self, peer: Option<PeerId>, ids: &[i32]) -> Vec<PeerId> {
        let ids: Vec<MessageId> = ids.iter().map(|&id| MessageId::server(id)).collect();
        let peers: Vec<PeerId> = match peer {
            Some(peer) => vec![peer],
            None => self
                .chats
                .keys()
                .copied()
                .filter(|peer| !peer.is_channel())
                .filter(|&peer| ids.iter().any(|&id| self.message(peer, id).is_some()))
                .collect(),
        };
        for &peer in &peers {
            self.remove_messages(peer, &ids);
        }
        peers
    }

    pub fn remove_messages(&mut self, peer: PeerId, ids: &[MessageId]) {
        for (key, thread) in &mut self.threads {
            if key.peer == peer {
                for id in ids {
                    thread.messages.remove(id);
                }
            }
        }
        if peer == self.self_peer() {
            self.forget_saved(ids);
        }
        let newest = self
            .threads
            .get(&ThreadKey::chat(peer))
            .filter(|thread| thread.loaded && !thread.has_newer)
            .map(|thread| thread.newest().cloned());
        if let Some(chat) = self.chats.get_mut(&peer) {
            let unread = ids
                .iter()
                .filter(|id| id.server_id().is_some_and(|id| id > chat.read_inbox_max))
                .filter(|id| chat.top_message.as_ref().is_some_and(|top| top.id >= **id && !top.outgoing))
                .count() as i32;
            chat.unread = (chat.unread - unread).max(0);
            chat.pinned_messages.retain(|message| !ids.contains(&message.id));
            if chat.top_message.as_ref().is_some_and(|top| ids.contains(&top.id)) {
                chat.top_message = newest.flatten();
            }
        }
    }

    /// Everything up to a message was deleted for this account.
    pub fn forget_before(&mut self, peer: PeerId, last: MessageId) {
        let known = self.threads.iter().filter(|(key, _)| key.peer == peer);
        let ids: Vec<MessageId> = known.flat_map(|(_, thread)| thread.messages.range(..=last).map(|(id, _)| *id)).collect();
        self.remove_messages(peer, &ids);
    }

    /// The chat that holds a message, when only its number is known. Channels count on their own, all
    /// others together.
    pub fn holder_of(&self, id: MessageId) -> Option<PeerId> {
        self.chats.keys().copied().filter(|peer| !peer.is_channel()).find(|&peer| self.message(peer, id).is_some())
    }

    pub fn clear_history(&mut self, peer: PeerId) {
        if peer == self.self_peer() {
            self.saved_chats.clear();
            self.saved_tags.clear();
        }
        for (key, thread) in &mut self.threads {
            if key.peer == peer {
                thread.messages.clear();
                thread.has_older = false;
                thread.has_newer = false;
            }
        }
        if let Some(chat) = self.chats.get_mut(&peer) {
            chat.top_message = None;
            chat.unread = 0;
            chat.unread_mark = false;
            chat.unread_mentions = 0;
            chat.unread_reactions = 0;
            chat.pinned_messages.clear();
        }
    }

    // ---- Reading ----------------------------------------------------------------------------

    /// Marks the messages up to `max_id` as read here. `still_unread` is what the server counted.
    pub fn read_inbox(&mut self, peer: PeerId, max_id: i32, still_unread: Option<i32>) {
        let rest = self.threads.get(&ThreadKey::chat(peer)).map(|thread| {
            thread
                .messages
                .values()
                .filter(|message| !message.outgoing && message.id.server_id().is_some_and(|id| id > max_id))
                .count() as i32
        });
        if let Some(chat) = self.chats.get_mut(&peer) {
            if max_id < chat.read_inbox_max && still_unread.is_none() {
                return;
            }
            chat.read_inbox_max = chat.read_inbox_max.max(max_id);
            let at_end = chat.top_message.as_ref().is_none_or(|top| top.id <= MessageId::server(max_id));
            chat.unread = still_unread.or(rest).filter(|_| !at_end || still_unread.is_some()).unwrap_or(0);
            chat.unread_mark = false;
        }
    }

    /// Somebody has read what the user wrote in a topic.
    pub fn read_topic_outbox(&mut self, peer: PeerId, topic: i32, max_id: i32) {
        let topic = self.chats.get_mut(&peer).and_then(|chat| chat.topics.iter_mut().find(|known| known.id == topic));
        if let Some(topic) = topic {
            topic.read_outbox_max = topic.read_outbox_max.max(max_id);
        }
    }

    /// The last message of a chat or a topic that somebody else has read.
    pub fn read_by_others(&self, peer: PeerId, topic: Option<i32>) -> i32 {
        let Some(chat) = self.chats.get(&peer) else { return 0 };
        let topic = topic.filter(|_| chat.forum).and_then(|topic| chat.topics.iter().find(|known| known.id == topic));
        topic.map_or(chat.read_outbox_max, |topic| topic.read_outbox_max)
    }

    pub fn read_outbox(&mut self, peer: PeerId, max_id: i32) {
        if let Some(chat) = self.chats.get_mut(&peer) {
            chat.read_outbox_max = chat.read_outbox_max.max(max_id);
        }
    }

    // ---- Presence ---------------------------------------------------------------------------

    pub fn set_typing(&mut self, peer: PeerId, user: i64, action: &str, until: i64) {
        if let Some(chat) = self.chats.get_mut(&peer) {
            chat.typing.retain(|typing| typing.user != user);
            if !action.is_empty() {
                chat.typing.push(Typing { user, action: action.to_string(), until });
            }
        }
    }

    /// Drops what is over. Returns whether something changed.
    pub fn expire(&mut self, now: i64) -> bool {
        let mut changed = false;
        for chat in self.chats.values_mut() {
            let before = chat.typing.len();
            chat.typing.retain(|typing| typing.until > now);
            changed |= before != chat.typing.len();
        }
        for user in self.users.values_mut() {
            if let Presence::Online { until } = user.presence {
                if until <= now && !user.is_self {
                    user.presence = Presence::Offline { was_online: until };
                    changed = true;
                }
            }
        }
        changed
    }

    /// What somebody is doing in the chat now ("Ada is typing").
    pub fn typing_text(&self, chat: &Chat) -> Option<String> {
        let first = chat.typing.first()?;
        let name = |typing: &Typing| {
            self.users.get(&typing.user).map_or_else(String::new, |user| {
                if user.first_name.is_empty() { user.name() } else { user.first_name.clone() }
            })
        };
        Some(match (chat.kind, chat.typing.len()) {
            (ChatKind::Private | ChatKind::Bot, _) => first.action.clone(),
            (_, 1) => format!("{} is {}", name(first), first.action),
            (_, 2) if chat.typing.iter().all(|typing| typing.action == first.action) => {
                format!("{} and {} are {}", name(first), name(&chat.typing[1]), first.action)
            }
            (_, count) => format!("{count} people are typing"),
        })
    }

    /// The line below the name of a chat, and whether it is shown in the accent colour.
    pub fn status_line(&self, chat: &Chat, now: i64) -> (String, bool) {
        if let Some(typing) = self.typing_text(chat) {
            return (format!("{typing}…"), true);
        }
        let plural = |count: i32, one: &str, many: &str| {
            format!("{} {}", time::grouped(count), if count == 1 { one } else { many })
        };
        match chat.kind {
            ChatKind::Saved => ("your cloud storage".into(), false),
            ChatKind::Bot => ("bot".into(), false),
            ChatKind::Channel => match chat.member_count {
                0 => ("channel".into(), false),
                count => (plural(count, "subscriber", "subscribers"), false),
            },
            ChatKind::Group | ChatKind::Supergroup => {
                let online = chat.online_count.max(
                    chat.members
                        .iter()
                        .filter(|member| self.users.get(&member.user).is_some_and(|user| user.is_online(now)))
                        .count() as i32,
                );
                match (chat.member_count, online) {
                    (0, _) => ("group".into(), false),
                    (count, online) if online > 1 => {
                        (format!("{}, {} online", plural(count, "member", "members"), time::grouped(online)), false)
                    }
                    (count, _) => (plural(count, "member", "members"), false),
                }
            }
            ChatKind::Private => match self.users.get(&chat.id.bare()) {
                Some(user) => (presence_text(user, now), user.is_online(now)),
                None => (String::new(), false),
            },
        }
    }

    // ---- Search -----------------------------------------------------------------------------

    /// The chats and contacts whose name or username has a word that starts with each word of
    /// the query.
    pub fn search_peers(&self, query: &str) -> Vec<PeerId> {
        let words: Vec<String> =
            query.trim_start_matches('@').split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() {
            return Vec::new();
        }
        let matches = |name: &str, username: &str| {
            let name = name.to_lowercase();
            let username = username.to_lowercase();
            words.iter().all(|word| {
                name.split(|ch: char| !ch.is_alphanumeric()).any(|part| part.starts_with(word.as_str()))
                    || username.starts_with(word.as_str())
                    || name.starts_with(word.as_str())
            })
        };
        let mut found: Vec<(bool, i64, PeerId)> = self
            .chats
            .values()
            .filter(|chat| chat.listed || chat.id.is_user())
            .filter(|chat| {
                let alias = if chat.kind == ChatKind::Saved { "saved messages" } else { "" };
                matches(&chat.title, &chat.username) || !alias.is_empty() && matches(alias, "")
            })
            .map(|chat| (!chat.listed, -chat.activity(), chat.id))
            .collect();
        for &id in &self.contacts {
            let peer = PeerId::user(id);
            if let Some(user) = self.users.get(&id) {
                if !found.iter().any(|(_, _, known)| *known == peer) && matches(&user.name(), &user.username) {
                    found.push((true, 0, peer));
                }
            }
        }
        found.sort_unstable();
        found.into_iter().map(|(_, _, id)| id).collect()
    }

    /// The loaded messages with a text, the newest first.
    pub fn search_messages(&self, peer: Option<PeerId>, query: &str) -> Vec<MessageRef> {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<MessageRef> = self
            .threads
            .iter()
            .filter(|(key, _)| !key.is_part() && peer.is_none_or(|peer| peer == key.peer))
            .flat_map(|(_, thread)| thread.messages.values())
            .filter(|message| {
                message.service.is_none()
                    && (message.body.text.to_lowercase().contains(&query)
                        || message.media_label().to_lowercase().contains(&query))
            })
            .cloned()
            .collect();
        found.sort_by_key(|message| std::cmp::Reverse((message.date, message.id)));
        found
    }

    /// The contacts in the order of their names.
    pub fn contact_list(&self) -> Vec<i64> {
        let mut contacts: Vec<(String, i64)> = self
            .contacts
            .iter()
            .filter_map(|id| self.users.get(id).map(|user| (user.name().to_lowercase(), *id)))
            .collect();
        contacts.sort();
        contacts.dedup_by_key(|(_, id)| *id);
        contacts.into_iter().map(|(_, id)| id).collect()
    }
}

fn apply_user_to_chat(user: &User, chat: &mut Chat) {
    chat.kind = if user.is_self {
        ChatKind::Saved
    } else if user.is_bot {
        ChatKind::Bot
    } else {
        ChatKind::Private
    };
    chat.title = if user.is_self { "Saved Messages".into() } else { user.name() };
    chat.username = user.username.clone();
    chat.photo = if user.is_self { None } else { user.photo.clone() };
    chat.color = user.color;
    chat.verified = user.is_verified;
    chat.scam = user.is_scam;
    chat.access_hash = user.access_hash;
}

fn pin_change(chat: &mut Chat, message: &MessageRef) {
    let place = chat.pinned_messages.iter().position(|known| known.id == message.id);
    match (message.pinned, place) {
        (true, None) => {
            chat.pinned_messages.push(message.clone());
            chat.pinned_messages.sort_by_key(|message| std::cmp::Reverse(message.id));
        }
        (false, Some(place)) => {
            chat.pinned_messages.remove(place);
        }
        _ => {}
    }
}

pub fn presence_text(user: &User, now: i64) -> String {
    if user.is_bot {
        return "bot".into();
    }
    if user.is_support {
        return "support".into();
    }
    match user.presence {
        Presence::Online { until } if until > now => "online".into(),
        Presence::Online { until } => time::last_seen(until, now),
        Presence::Offline { was_online } => time::last_seen(was_online, now),
        Presence::Recently => "last seen recently".into(),
        Presence::LastWeek => "last seen within a week".into(),
        Presence::LastMonth => "last seen within a month".into(),
        Presence::Hidden => "last seen a long time ago".into(),
    }
}

// ---------------------------------------------------------------------------------------------
// The rows of a conversation
// ---------------------------------------------------------------------------------------------

/// What a conversation shows below each other.
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    /// What is known about somebody who wrote for the first time.
    Stranger,
    Day { key: i64, title: String },
    Unread,
    Service(MessageRef),
    /// A message, or the messages of an album. The first and the last one of a run of messages of
    /// one sender carry the name and the picture.
    Bubble { messages: Vec<MessageRef>, first: bool, last: bool },
    /// Not a message of the chat, but one that an advertiser shows there.
    Sponsored(Rc<Sponsored>),
}

/// How long after a message another one still belongs to the same run.
const RUN_SECONDS: i64 = 10 * 60;

/// Lays messages out in rows. `unread_after` is the last message that had been read when the chat
/// was opened.
pub fn thread_rows(thread: &Thread, unread_after: Option<i32>, now: i64) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    let mut previous: Option<MessageRef> = None;
    let mut marked = unread_after.is_none();
    for message in thread.messages.values() {
        let new_day = previous.as_ref().is_none_or(|last| !time::same_day(last.date, message.date));
        if new_day {
            rows.push(Row::Day { key: time::local(message.date).days, title: time::day_title(message.date, now) });
        }
        let mut broken = new_day;
        if !marked && !message.outgoing {
            if let (Some(id), Some(read)) = (message.id.server_id(), unread_after) {
                if id > read {
                    marked = true;
                    broken = true;
                    rows.push(Row::Unread);
                }
            }
        }
        if message.service.is_some() {
            rows.push(Row::Service(message.clone()));
            previous = Some(message.clone());
            continue;
        }
        let same_run = !broken
            && previous.as_ref().is_some_and(|last| {
                last.service.is_none()
                    && last.outgoing == message.outgoing
                    && last.sender == message.sender
                    && last.sender_name == message.sender_name
                    && !message.post
                    && message.date - last.date < RUN_SECONDS
            });
        let same_album = !broken
            && message.album.is_some()
            && previous.as_ref().is_some_and(|last| last.album == message.album);
        if let (true, Some(Row::Bubble { messages, .. })) = (same_album, rows.last_mut()) {
            messages.push(message.clone());
        } else {
            if same_run {
                if let Some(Row::Bubble { last, .. }) = rows.last_mut() {
                    *last = false;
                }
            }
            rows.push(Row::Bubble { messages: vec![message.clone()], first: !same_run, last: true });
        }
        previous = Some(message.clone());
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_798_750_000;

    fn message(id: i32, peer: PeerId, sender: i64, text: &str) -> Message {
        let mut message = Message::new(MessageId::server(id), peer, NOW - 1000 + id as i64);
        message.sender = Some(PeerId::user(sender));
        message.body = RichText::plain(text);
        message
    }

    fn user(id: i64, name: &str) -> User {
        User { id, first_name: name.into(), access_hash: 5, ..User::default() }
    }

    fn group() -> (Store, PeerId) {
        let mut store = Store::default();
        store.upsert_user(User { is_self: true, ..user(1, "Me") });
        store.upsert_user(user(2, "Ada"));
        store.upsert_user(user(3, "Linus"));
        let peer = PeerId::channel(10);
        let mut chat = Chat::new(peer, ChatKind::Supergroup, "Group");
        chat.listed = true;
        store.upsert_chat(chat, false);
        store.load(ThreadKey::chat(peer), vec![message(5, peer, 2, "hi")], LoadedPart::Latest { complete: true });
        (store, peer)
    }

    #[test]
    fn new_messages_count_as_unread_once() {
        let (mut store, peer) = group();
        assert!(store.add_message(message(6, peer, 2, "one"), NOW));
        assert!(!store.add_message(message(6, peer, 2, "one"), NOW));
        assert!(store.add_message(message(7, peer, 3, "two"), NOW));
        assert_eq!(2, store.chats[&peer].unread);
        store.read_inbox(peer, 6, None);
        assert_eq!(1, store.chats[&peer].unread);
        store.read_inbox(peer, 7, None);
        assert_eq!(0, store.chats[&peer].unread);
        assert_eq!("two", store.chats[&peer].top_message.as_ref().unwrap().body.text);
    }

    #[test]
    fn a_sent_message_takes_the_place_the_server_gives_it() {
        let (mut store, peer) = group();
        let id = store.next_pending_id(peer);
        let mut pending = message(0, peer, 1, "sent");
        pending.id = id;
        pending.outgoing = true;
        pending.random_id = 77;
        pending.state = SendState::Sending;
        store.add_message(pending, NOW);
        assert_eq!(0, store.chats[&peer].unread);
        assert_eq!(Some((peer, MessageId::server(6))), store.confirm_sent(77, 6, NOW));
        let thread = store.thread(ThreadKey::chat(peer)).unwrap();
        assert_eq!(2, thread.messages.len());
        assert_eq!(SendState::Sent, thread.newest().unwrap().state);
        assert_eq!(Some(6), store.chats[&peer].top_message.as_ref().unwrap().id.server_id());
        assert_eq!(None, store.confirm_sent(77, 6, NOW));
    }

    #[test]
    fn the_answer_and_the_update_of_a_sent_message_can_cross() {
        let (mut store, peer) = group();
        let mut pending = message(0, peer, 1, "sent");
        pending.id = store.next_pending_id(peer);
        pending.outgoing = true;
        pending.random_id = 9;
        store.add_message(pending, NOW);
        let mut confirmed = message(6, peer, 1, "sent");
        confirmed.outgoing = true;
        store.add_message(confirmed, NOW);
        store.confirm_sent(9, 6, NOW);
        assert_eq!(2, store.thread(ThreadKey::chat(peer)).unwrap().messages.len());
    }

    #[test]
    fn deleting_moves_the_top_of_the_list_back() {
        let (mut store, peer) = group();
        store.add_message(message(6, peer, 2, "gone"), NOW);
        assert_eq!(vec![peer], store.delete_messages(Some(peer), &[6]));
        assert_eq!("hi", store.chats[&peer].top_message.as_ref().unwrap().body.text);
        assert_eq!(0, store.chats[&peer].unread);
    }

    #[test]
    fn replies_name_what_they_answer() {
        let (mut store, peer) = group();
        let mut reply = message(6, peer, 3, "yes");
        reply.reply = Some(ReplyInfo {
            message: MessageId::server(5),
            peer: None,
            quote: String::new(),
            sender: String::new(),
            excerpt: String::new(),
        });
        store.add_message(reply, NOW);
        let found = store.message(peer, MessageId::server(6)).unwrap();
        let reply = found.reply.as_ref().unwrap();
        assert_eq!(("Ada", "hi"), (reply.sender.as_str(), reply.excerpt.as_str()));
    }

    #[test]
    fn pinned_chats_come_first_and_folders_filter() {
        let (mut store, peer) = group();
        for (id, date) in [(2, 10), (3, 20)] {
            let chat = store.ensure_private_chat(id);
            let mut text = message(1, chat, id, "x");
            text.date = NOW + date;
            store.add_message(text, NOW);
        }
        assert_eq!(vec![PeerId::user(3), PeerId::user(2), peer], store.chat_list(FOLDER_ALL, NOW));
        store.chats.get_mut(&peer).unwrap().pinned = true;
        assert_eq!(peer, store.chat_list(FOLDER_ALL, NOW)[0]);
        store.folders.push(Folder { id: 2, groups: true, ..Folder::default() });
        assert_eq!(vec![peer], store.chat_list(2, NOW));
        store.chats.get_mut(&peer).unwrap().archived = true;
        assert_eq!(vec![peer], store.chat_list(FOLDER_ARCHIVE, NOW));
        assert_eq!(2, store.chat_list(FOLDER_ALL, NOW).len());
        assert_eq!((2, true), store.folder_unread(FOLDER_ALL, NOW));
    }

    #[test]
    fn rows_group_runs_albums_days_and_the_unread_mark() {
        let (mut store, peer) = group();
        for (id, sender, album) in [(6, 2, None), (7, 2, Some(1)), (8, 2, Some(1)), (9, 3, None)] {
            let mut next = message(id, peer, sender, "m");
            next.album = album;
            store.add_message(next, NOW);
        }
        let rows = thread_rows(store.thread(ThreadKey::chat(peer)).unwrap(), Some(8), NOW);
        let shape: Vec<String> = rows
            .iter()
            .map(|row| match row {
                Row::Day { .. } => "day".into(),
                Row::Unread => "unread".into(),
                Row::Service(_) => "service".into(),
                Row::Stranger => "stranger".into(),
                Row::Sponsored(_) => "sponsored".into(),
                Row::Bubble { messages, first, last } => format!("{}{first}{last}", messages.len()),
            })
            .collect();
        assert_eq!(vec!["day", "1truefalse", "1falsefalse", "2falsetrue", "unread", "1truetrue"], shape);
    }

    #[test]
    fn typing_is_shown_and_expires() {
        let (mut store, peer) = group();
        store.set_typing(peer, 2, "typing", NOW + 6);
        assert_eq!(("Ada is typing…".to_string(), true), store.status_line(&store.chats[&peer], NOW));
        assert!(store.expire(NOW + 7));
        assert_eq!(("group".to_string(), false), store.status_line(&store.chats[&peer], NOW));
    }

    #[test]
    fn partial_users_do_not_replace_what_is_known() {
        let mut store = Store::default();
        store.upsert_user(User { phone: "123".into(), ..user(2, "Ada") });
        store.upsert_user(User { min: true, access_hash: 0, ..user(2, "A.") });
        assert_eq!("123", store.users[&2].phone);
        assert_eq!("Ada", store.users[&2].first_name);
    }

    #[test]
    fn the_search_finds_words_of_names() {
        let (mut store, peer) = group();
        store.contacts = vec![2, 3];
        assert_eq!(vec![peer], store.search_peers("gro"));
        assert_eq!(vec![PeerId::user(3)], store.search_peers("lin"));
        assert!(store.search_peers("").is_empty());
        assert_eq!(1, store.search_messages(Some(peer), "HI").len());
    }
}
