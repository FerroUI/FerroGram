//! Saved Messages by the chats they come from, and the tags on them.

use crate::convert::{self, objects, peer_of, text};
use crate::{explain, Client, Part};
use ferrogram_core::{MessageRef, PeerId, ReactionKind, SavedChat, SavedTag, Store, ThreadKey};
use ferrogram_mtproto::{call, tl, TlObject};

const ASKED: &str = "saved chats";
/// The longest name of a tag.
pub const TAG_NAME: usize = 12;

impl Client {
    /// Loads the chats with saved messages: the first ones, or more of them.
    pub fn load_saved_chats(&self, more: bool) {
        if !self.is_live() {
            return self.change(Part::CHATS, Store::gather_saved);
        }
        if more && self.store.borrow().saved_complete || !self.first_time(ASKED) {
            return;
        }
        let last = match more {
            true => self.store.borrow().saved_list().into_iter().rev().find_map(|chat| Some((chat.peer, chat.top?))),
            false => None,
        };
        let peer = last.as_ref().map_or(tl("inputPeerEmpty"), |(peer, _)| self.input_peer(*peer));
        let (date, id) = last.map_or((0, 0), |(_, top)| (top.date as i32, top.id.server_id().unwrap_or(0)));
        let query = call("messages.getSavedDialogs")
            .arg("offset_date", date)
            .arg("offset_id", id)
            .arg("offset_peer", peer)
            .arg("limit", 100)
            .arg("hash", 0_i64);
        self.try_ask(query, move |client, answer| {
            client.forget_asked(ASKED);
            match answer {
                Ok(value) => {
                    if let Some(object) = value.as_obj() {
                        client.take_saved_chats(object, more);
                    }
                }
                Err(error) => client.complain(explain(&error)),
            }
        });
    }

    fn take_saved_chats(&self, object: &TlObject, more: bool) {
        let messages = self.take_messages(object);
        let found: Vec<SavedChat> = objects(object, "dialogs")
            .filter_map(|entry| {
                let (peer, top) = (peer_of(entry, "peer")?, entry.int("top_message")?);
                let top = messages.iter().find(|message| message.id.server_id() == Some(top)).cloned().map(MessageRef::new);
                Some(SavedChat { peer, top, pinned: entry.flag("pinned") })
            })
            .collect();
        self.change(Part::CHATS, |store| {
            if !more {
                store.saved_chats.clear();
            }
            store.saved_complete = object.name != "messages.savedDialogsSlice" || found.is_empty();
            for chat in found {
                if !store.saved_chats.iter().any(|known| known.peer == chat.peer) {
                    store.saved_chats.push(chat);
                }
            }
        });
    }

    /// Another device pinned a chat, or took one down. Nothing is asked for when the list was not seen.
    pub(crate) fn saved_chats_changed(&self) {
        if !self.store.borrow().saved_chats.is_empty() {
            self.load_saved_chats(false);
        }
    }

    pub fn pin_saved_chat(&self, from: PeerId, pinned: bool) {
        let set = move |client: &Client, pinned: bool| {
            client.change(Part::CHATS, |store| {
                // The one that was pinned last is the first.
                let Some(at) = store.saved_chats.iter().position(|chat| chat.peer == from) else { return };
                let mut chat = store.saved_chats.remove(at);
                chat.pinned = pinned;
                store.saved_chats.insert(0, chat);
            });
        };
        set(self, pinned);
        if self.is_live() {
            let peer = tl("inputDialogPeer").arg("peer", self.input_peer(from));
            self.try_ask(call("messages.toggleSavedDialogPin").flag("pinned", pinned).arg("peer", peer), move |client, answer| {
                if let Err(error) = answer {
                    set(client, !pinned);
                    client.complain(explain(&error));
                }
            });
        }
    }

    /// Deletes everything that was saved from a chat. The chat itself stays as it is.
    pub fn delete_saved_chat(&self, from: PeerId) {
        self.change(Part::ALL, |store| {
            let me = store.self_peer();
            let of_me = store.threads.iter().filter(|(key, _)| key.peer == me);
            let ids: Vec<_> = of_me
                .flat_map(|(_, thread)| thread.messages.values())
                .filter(|message| message.saved_from == Some(from))
                .map(|message| message.id)
                .collect();
            store.remove_messages(me, &ids);
            store.threads.remove(&ThreadKey::saved(me, from));
            store.saved_chats.retain(|chat| chat.peer != from);
        });
        if self.is_live() {
            self.delete_saved_history(from);
        }
    }

    fn delete_saved_history(&self, from: PeerId) {
        let query = call("messages.deleteSavedHistory").arg("peer", self.input_peer(from)).arg("max_id", 0);
        self.try_ask(query, move |client, answer| match answer {
            Ok(value) => {
                let me = PeerId::user(client.me());
                client.used_numbers(me, &value);
                // The server deletes long histories in steps.
                if value.as_obj().and_then(|object| object.int("offset")).unwrap_or(0) > 0 {
                    client.delete_saved_history(from);
                }
            }
            Err(error) => {
                client.complain(explain(&error));
                client.load_saved_chats(false);
            }
        });
    }

    // ---- Tags -------------------------------------------------------------------------------

    pub fn load_saved_tags(&self) {
        if !self.is_live() {
            return self.change(Part::ACCOUNT, Store::count_tags);
        }
        self.try_ask(call("messages.getSavedReactionTags").arg("hash", 0_i64), |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj().filter(|object| object.name == "messages.savedReactionTags") else { return };
            let tags = objects(object, "tags")
                .filter_map(|tag| {
                    let kind = convert::reaction_kind(tag.obj("reaction")?)?;
                    Some(SavedTag { kind, title: text(tag, "title"), count: tag.int("count").unwrap_or(0) })
                })
                .filter(|tag| tag.count > 0)
                .collect();
            client.change(Part::ACCOUNT, |store| store.saved_tags = tags);
        });
    }

    /// Gives a tag a name, or takes the name away.
    pub fn name_tag(&self, kind: ReactionKind, title: &str) {
        let title: String = title.trim().chars().take(TAG_NAME).collect();
        self.change(Part::ACCOUNT, |store| {
            if let Some(tag) = store.saved_tags.iter_mut().find(|tag| tag.kind == kind) {
                tag.title = title.clone();
            }
        });
        if self.is_live() {
            let query = call("messages.updateSavedReactionTag")
                .arg("reaction", convert::reaction_tl(&kind))
                .arg("title", Some(title).filter(|title| !title.is_empty()));
            self.try_ask(query, |client, answer| {
                if let Err(error) = answer {
                    client.complain(explain(&error));
                    client.load_saved_tags();
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{message, none, ok, refused, team as team_chat, user, Bench, ADA, ME, TEAM};
    use ferrogram_core::MessageId;
    use ferrogram_mtproto::Tl;

    fn own() -> Tl {
        tl("peerUser").arg("user_id", ME)
    }

    fn saved(id: i32, from: Tl, text: &str) -> Tl {
        message(id, own(), ME, text).arg("saved_peer_id", from)
    }

    fn of_team() -> Tl {
        tl("peerChannel").arg("channel_id", TEAM)
    }

    fn list(name: &'static str, entries: &[(Tl, i32, bool)], messages: Vec<Tl>) -> Tl {
        let dialogs: Vec<Tl> = entries
            .iter()
            .map(|(peer, top, pinned)| tl("savedDialog").flag("pinned", *pinned).arg("peer", peer.clone()).arg("top_message", *top))
            .collect();
        let count = (name == "messages.savedDialogsSlice").then_some(9);
        tl(name).arg("count", count).arg("dialogs", dialogs).arg("messages", messages).arg("chats", vec![team_chat()]).arg("users", vec![user(ADA, "Ada")])
    }

    fn peers(bench: &Bench) -> Vec<(PeerId, bool)> {
        bench.client.store.borrow().saved_list().into_iter().map(|chat| (chat.peer, chat.pinned)).collect()
    }

    fn loaded() -> Bench {
        let bench = Bench::live();
        bench.client.load_saved_chats(false);
        let messages = vec![saved(7, own(), "A note"), saved(9, of_team(), "A post")];
        bench.answer("messages.getSavedDialogs", ok(list("messages.savedDialogsSlice", &[(of_team(), 9, false), (own(), 7, false)], messages)));
        bench
    }

    #[test]
    fn saved_messages_are_listed_by_their_chats() {
        let bench = loaded();
        let (me, team) = (PeerId::user(ME), PeerId::channel(TEAM));
        assert_eq!(vec![(team, false), (me, false)], peers(&bench));
        bench.client.load_saved_chats(true);
        bench.client.load_saved_chats(true);
        bench.answer("messages.getSavedDialogs", ok(list("messages.savedDialogs", &[(tl("peerUser").arg("user_id", ADA), 3, false)], vec![saved(3, tl("peerUser").arg("user_id", ADA), "Old")])));
        assert_eq!(3, peers(&bench).len());
        bench.client.load_saved_chats(true);
        assert!(!bench.open_calls().iter().any(|name| *name == "messages.getSavedDialogs"), "all of them are known");
    }

    #[test]
    fn a_saved_chat_is_pinned_and_comes_back_when_that_is_refused() {
        let bench = loaded();
        let (me, team) = (PeerId::user(ME), PeerId::channel(TEAM));
        bench.client.pin_saved_chat(me, true);
        assert_eq!(vec![(me, true), (team, false)], peers(&bench));
        bench.answer("messages.toggleSavedDialogPin", refused(400, "PINNED_DIALOGS_TOO_MUCH"));
        assert_eq!(vec![(team, false), (me, false)], peers(&bench));
    }

    #[test]
    fn the_history_of_a_saved_chat_is_its_own() {
        let bench = loaded();
        let (me, team) = (PeerId::user(ME), PeerId::channel(TEAM));
        let key = ThreadKey::saved(me, team);
        bench.client.open(key);
        let page = tl("messages.messages").arg("messages", vec![saved(9, of_team(), "A post")]).arg("chats", vec![team_chat()]).arg("users", none());
        bench.answer("messages.getSavedHistory", ok(page));
        assert_eq!(vec!["A post"], bench.texts(key));
        bench.client.search_chat(key, "post", None, None, |_| {});
        assert!(bench.open_calls().iter().any(|name| *name == "messages.search"));
        bench.client.delete_saved_chat(team);
        assert_eq!(vec![(me, false)], peers(&bench));
        bench.answer("messages.deleteSavedHistory", ok(tl("messages.affectedHistory").arg("pts", 1).arg("pts_count", 1).arg("offset", 5)));
        bench.answer("messages.deleteSavedHistory", ok(tl("messages.affectedHistory").arg("pts", 2).arg("pts_count", 1).arg("offset", 0)));
        assert!(!bench.open_calls().iter().any(|name| *name == "messages.deleteSavedHistory"));
        assert!(bench.client.message(me, MessageId::server(9)).is_none());
    }

    #[test]
    fn tags_have_names() {
        let bench = Bench::live();
        let heart = || tl("reactionEmoji").arg("emoticon", "❤");
        bench.client.load_saved_tags();
        let tags = vec![
            tl("savedReactionTag").arg("reaction", heart()).arg("title", "Ideas").arg("count", 3),
            tl("savedReactionTag").arg("reaction", tl("reactionEmoji").arg("emoticon", "👍")).arg("count", 0),
        ];
        bench.answer("messages.getSavedReactionTags", ok(tl("messages.savedReactionTags").arg("tags", tags).arg("hash", 1_i64)));
        let names = || bench.client.store.borrow().saved_tags.iter().map(|tag| (tag.title.clone(), tag.count)).collect::<Vec<_>>();
        assert_eq!(vec![("Ideas".to_string(), 3)], names());
        bench.client.name_tag(ReactionKind::emoji("❤"), " Things to read ");
        assert_eq!(vec![("Things to re".to_string(), 3)], names());
        bench.answer("messages.updateSavedReactionTag", refused(403, "PREMIUM_ACCOUNT_REQUIRED"));
        bench.answer("messages.getSavedReactionTags", ok(tl("messages.savedReactionTags").arg("tags", none()).arg("hash", 1_i64)));
        assert!(names().is_empty());
    }
}
