//! What the administrators of a group or a channel decide about it, and who writes there.

use crate::convert::{self, objects, peer_of};
use crate::{explain, Client, Part};
use ferrogram_core::*;
use ferrogram_mtproto::{call, tl, RpcError, TlValue};

/// What is switched on or off for a group or a channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupSwitch {
    /// The posts of a channel carry the name of who wrote them.
    Signatures,
    /// New members do not see what was written before.
    HiddenHistory,
    /// An administrator lets in who wants to join.
    JoinByRequest,
    /// Only members write, also below the posts the group discusses.
    JoinToSend,
    /// The group is divided into topics.
    Topics,
}

impl GroupSwitch {
    pub fn of(self, chat: &Chat) -> bool {
        match self {
            Self::Signatures => chat.signatures,
            Self::HiddenHistory => chat.hidden_history,
            Self::JoinByRequest => chat.join_by_request,
            Self::JoinToSend => chat.join_to_send,
            Self::Topics => chat.forum,
        }
    }

    fn set(self, chat: &mut Chat, on: bool) {
        *match self {
            Self::Signatures => &mut chat.signatures,
            Self::HiddenHistory => &mut chat.hidden_history,
            Self::JoinByRequest => &mut chat.join_by_request,
            Self::JoinToSend => &mut chat.join_to_send,
            Self::Topics => &mut chat.forum,
        } = on;
    }
}

impl Client {
    /// Does something that only a large group can have. A small one becomes a large one first, and
    /// gets another address by that.
    pub(crate) fn with_supergroup(&self, peer: PeerId, then: impl FnOnce(&Client, PeerId) + 'static) {
        if peer.is_channel() || !self.is_live() {
            return then(self, peer);
        }
        let query = call("messages.migrateChat").arg("chat_id", peer.bare());
        self.ask(query, move |client, value| {
            let Some(object) = value.as_obj() else { return };
            let new = objects(object, "chats").filter_map(convert::chat).find_map(|(chat, _)| chat.moved_to);
            client.apply_updates(&value);
            let Some(new) = new else { return };
            client.refresh_chat(new);
            then(client, new);
        });
    }

    fn edit_chat(&self, peer: PeerId, change: impl FnOnce(&mut Chat)) {
        self.change(Part::CHATS, |store| {
            if let Some(chat) = store.chats.get_mut(&peer) {
                change(chat);
            }
        });
    }

    /// Takes the answer to a change that is shown already, and undoes it when it was refused.
    fn settle(&self, peer: PeerId, answer: Result<TlValue, RpcError>, undo: impl FnOnce(&mut Chat)) {
        match answer {
            Ok(value) => self.apply_updates(&value),
            Err(error) if error.message == "CHAT_NOT_MODIFIED" => {}
            Err(error) => {
                self.edit_chat(peer, undo);
                self.complain(explain(&error));
            }
        }
    }

    pub fn set_group_switch(&self, peer: PeerId, what: GroupSwitch, on: bool) {
        self.with_supergroup(peer, move |client, peer| {
            client.edit_chat(peer, |chat| what.set(chat, on));
            if !client.is_live() {
                return;
            }
            let channel = client.input_channel(peer);
            let query = match what {
                GroupSwitch::Signatures => call("channels.toggleSignatures").flag("signatures_enabled", on),
                GroupSwitch::HiddenHistory => call("channels.togglePreHistoryHidden").arg("enabled", on),
                GroupSwitch::JoinByRequest => call("channels.toggleJoinRequest").arg("enabled", on),
                GroupSwitch::JoinToSend => call("channels.toggleJoinToSend").arg("enabled", on),
                GroupSwitch::Topics => call("channels.toggleForum").arg("enabled", on).arg("tabs", false),
            };
            client.try_ask(query.arg("channel", channel), move |client, answer| {
                client.settle(peer, answer, |chat| what.set(chat, !on));
                if what == GroupSwitch::Topics {
                    client.refresh_chat(peer);
                }
            });
        });
    }

    pub fn set_allowed_reactions(&self, peer: PeerId, allowed: AllowedReactions) {
        let before = self.store.borrow().chats.get(&peer).map(|chat| chat.reactions.clone()).unwrap_or_default();
        if before == allowed {
            return;
        }
        self.edit_chat(peer, |chat| chat.reactions = allowed.clone());
        if self.is_live() {
            let query = call("messages.setChatAvailableReactions")
                .arg("peer", self.input_peer(peer))
                .arg("available_reactions", convert::allowed_reactions_tl(&allowed));
            self.try_ask(query, move |client, answer| client.settle(peer, answer, |chat| chat.reactions = before));
        }
    }

    // ---- The group that discusses a channel -------------------------------------------------

    /// The groups of this account that can discuss the posts of a channel.
    pub fn discussion_groups(&self, done: impl FnOnce(Vec<PeerId>) + 'static) {
        if !self.is_live() {
            let store = self.store.borrow();
            let groups = store.chats.values().filter(|chat| chat.is_group() && chat.creator && !chat.left);
            let groups: Vec<PeerId> = groups.map(|chat| chat.id).collect();
            drop(store);
            return done(groups);
        }
        self.try_ask(call("channels.getGroupsForDiscussion"), move |client, answer| {
            let Ok(value) = answer else { return done(Vec::new()) };
            let Some(object) = value.as_obj() else { return done(Vec::new()) };
            client.take_people(object);
            let chats = objects(object, "chats").filter_map(convert::chat).map(|(chat, _)| chat);
            done(chats.filter(|chat| chat.moved_to.is_none()).map(|chat| chat.id).collect());
        });
    }

    /// Lets a group discuss the posts of a channel, or ends it.
    pub fn set_discussion(&self, channel: PeerId, group: Option<PeerId>) {
        let Some(group) = group else { return self.link_discussion(channel, None) };
        self.with_supergroup(group, move |client, group| {
            // Who comes from a post has to see what was written below it.
            let hidden = client.store.borrow().chats.get(&group).is_some_and(|chat| chat.hidden_history);
            if hidden {
                client.set_group_switch(group, GroupSwitch::HiddenHistory, false);
            }
            client.link_discussion(channel, Some(group));
        });
    }

    fn link_discussion(&self, channel: PeerId, group: Option<PeerId>) {
        let before = self.store.borrow().chats.get(&channel).and_then(|chat| chat.linked_chat);
        let show = move |client: &Client, now: Option<PeerId>, old: Option<PeerId>| {
            client.edit_chat(channel, |chat| chat.linked_chat = now);
            if let Some(old) = old {
                client.edit_chat(old, |chat| chat.linked_chat = None);
            }
            if let Some(now) = now {
                client.edit_chat(now, |chat| chat.linked_chat = Some(channel));
            }
        };
        show(self, group, before);
        if !self.is_live() {
            return;
        }
        let value = match group {
            Some(group) => self.input_channel(group),
            None => tl("inputChannelEmpty"),
        };
        let query =
            call("channels.setDiscussionGroup").arg("broadcast", self.input_channel(channel)).arg("group", value);
        self.try_ask(query, move |client, answer| {
            if let Err(error) = answer {
                show(client, before, group);
                client.complain(explain(&error));
            }
        });
    }

    // ---- Who the user writes as -------------------------------------------------------------

    /// Loads who the user can write as in a group: as themself, as the group, or as a channel.
    pub(crate) fn load_send_as(&self, peer: PeerId) {
        // Only these groups allow it.
        let asks = self.store.borrow().chats.get(&peer).is_some_and(|chat| {
            chat.kind == ChatKind::Supergroup && !chat.left && (!chat.username.is_empty() || chat.linked_chat.is_some() || chat.creator)
        });
        if !asks || !self.is_live() {
            return;
        }
        let query = call("channels.getSendAs").arg("peer", self.input_peer(peer));
        self.try_ask(query, move |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj() else { return };
            client.take_people(object);
            let free = objects(object, "peers").filter(|one| !one.flag("premium_required"));
            let peers: Vec<PeerId> = free.filter_map(|one| peer_of(one, "peer")).collect();
            client.edit_chat(peer, |chat| chat.send_as = peers);
        });
    }

    pub fn write_as(&self, peer: PeerId, who: PeerId) {
        let before = self.store.borrow().chats.get(&peer).and_then(|chat| chat.writes_as);
        self.edit_chat(peer, |chat| chat.writes_as = Some(who));
        if self.is_live() {
            let query = call("messages.saveDefaultSendAs")
                .arg("peer", self.input_peer(peer))
                .arg("send_as", self.input_peer(who));
            self.try_ask(query, move |client, answer| {
                if let Err(error) = answer {
                    client.edit_chat(peer, |chat| chat.writes_as = before);
                    client.complain(explain(&error));
                }
            });
        }
    }
}
