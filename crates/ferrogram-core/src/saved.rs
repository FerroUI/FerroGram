//! Saved Messages by the chats they come from, and the tags on them.

use crate::{MessageId, MessageRef, PeerId, ReactionKind, Store, ThreadKey};
use std::cmp::Reverse;

/// The messages of people who hide who they are when they are forwarded.
pub const HIDDEN_AUTHOR: PeerId = PeerId::user(2_666_000);

/// What was saved from one chat.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedChat {
    pub peer: PeerId,
    pub top: Option<MessageRef>,
    pub pinned: bool,
}

/// A reaction that marks saved messages. It may have a name.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedTag {
    pub kind: ReactionKind,
    pub title: String,
    pub count: i32,
}

impl Store {
    pub fn saved_title(&self, from: PeerId) -> String {
        match self.peer_name(from) {
            _ if from == self.self_peer() => "My Notes".into(),
            _ if from == HIDDEN_AUTHOR => "Hidden authors".into(),
            name if name.is_empty() => "Deleted chat".into(),
            name => name,
        }
    }

    /// The pinned ones in their order, then those with the newest messages.
    pub fn saved_list(&self) -> Vec<SavedChat> {
        let mut list = self.saved_chats.clone();
        list.sort_by_key(|chat| {
            let newest = chat.top.as_ref().filter(|_| !chat.pinned).map_or((0, MessageId(0)), |top| (top.date, top.id));
            (!chat.pinned, Reverse(newest))
        });
        list
    }

    pub(crate) fn note_saved(&mut self, message: &MessageRef) {
        let Some(from) = message.saved_from else { return };
        match self.saved_chats.iter_mut().find(|chat| chat.peer == from) {
            Some(chat) if chat.top.as_ref().is_none_or(|top| top.id <= message.id) => chat.top = Some(message.clone()),
            Some(_) => {}
            None => self.saved_chats.push(SavedChat { peer: from, top: Some(message.clone()), pinned: false }),
        }
    }

    /// Finds what is the newest in the saved chats after messages were deleted.
    pub(crate) fn forget_saved(&mut self, ids: &[MessageId]) {
        let me = self.self_peer();
        for chat in &mut self.saved_chats {
            if chat.top.as_ref().is_some_and(|top| ids.contains(&top.id)) {
                let left = self.threads.iter().filter(|(key, _)| key.peer == me).flat_map(|(_, thread)| thread.messages.values());
                chat.top = left.filter(|message| message.saved_from == Some(chat.peer)).max_by_key(|message| message.id).cloned();
            }
        }
        self.saved_chats.retain(|chat| chat.top.is_some());
    }

    /// Sorts all saved messages that are loaded by the chats they come from.
    pub fn gather_saved(&mut self) {
        let messages: Vec<MessageRef> =
            self.thread(ThreadKey::chat(self.self_peer())).map(|thread| thread.messages.values().cloned().collect()).unwrap_or_default();
        for message in &messages {
            self.note_saved(message);
        }
        self.saved_complete = true;
    }

    /// Counts the tags of the saved messages that are loaded. Their names stay.
    pub fn count_tags(&mut self) {
        let mut tags: Vec<SavedTag> = self.saved_tags.iter().map(|tag| SavedTag { count: 0, ..tag.clone() }).collect();
        if let Some(thread) = self.thread(ThreadKey::chat(self.self_peer())) {
            for reaction in thread.messages.values().flat_map(|message| &message.reactions).filter(|reaction| reaction.chosen) {
                match tags.iter_mut().find(|tag| tag.kind == reaction.kind) {
                    Some(tag) => tag.count += 1,
                    None => tags.push(SavedTag { kind: reaction.kind.clone(), title: String::new(), count: 1 }),
                }
            }
        }
        tags.retain(|tag| tag.count > 0);
        tags.sort_by_key(|tag| Reverse(tag.count));
        self.saved_tags = tags;
    }

    /// The loaded messages of a part of a chat with a text, a tag or both, the newest first.
    pub fn search_thread(&self, key: ThreadKey, text: &str, tag: Option<&ReactionKind>) -> Vec<MessageRef> {
        let text = text.trim().to_lowercase();
        if text.is_empty() && tag.is_none() {
            return Vec::new();
        }
        let Some(thread) = self.thread(key) else { return Vec::new() };
        let fits = |message: &&MessageRef| {
            message.service.is_none()
                && (message.body.text.to_lowercase().contains(&text) || message.media_label().to_lowercase().contains(&text))
                && tag.is_none_or(|tag| message.reactions.iter().any(|reaction| reaction.chosen && reaction.kind == *tag))
        };
        thread.messages.values().rev().filter(fits).cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LoadedPart, Message, Reaction};

    const ME: PeerId = PeerId::user(1);
    const NEWS: PeerId = PeerId::channel(7);

    fn saved(id: i32, from: PeerId, text: &str) -> Message {
        let mut message = Message::new(MessageId::server(id), ME, id as i64);
        message.saved_from = Some(from);
        message.body.text = text.into();
        message
    }

    fn store() -> Store {
        let mut store = Store { me: 1, ..Store::default() };
        store.ensure_private_chat(1);
        let messages = vec![saved(1, NEWS, "A post"), saved(2, ME, "A note"), saved(3, NEWS, "Another post")];
        store.load(ThreadKey::chat(ME), messages, LoadedPart::Latest { complete: true });
        store.gather_saved();
        store
    }

    fn order(store: &Store) -> Vec<(PeerId, i64)> {
        store.saved_list().into_iter().map(|chat| (chat.peer, chat.top.map_or(0, |top| top.date))).collect()
    }

    #[test]
    fn what_was_saved_is_sorted_by_its_chats() {
        let mut store = store();
        assert_eq!(vec![(NEWS, 3), (ME, 2)], order(&store));
        store.add_message(saved(4, ME, "One more"), 9);
        assert_eq!(vec![(ME, 4), (NEWS, 3)], order(&store));
        store.saved_chats.iter_mut().find(|chat| chat.peer == NEWS).unwrap().pinned = true;
        assert_eq!(vec![(NEWS, 3), (ME, 4)], order(&store));
        store.remove_messages(ME, &[MessageId::server(3)]);
        assert_eq!(vec![(NEWS, 1), (ME, 4)], order(&store));
        store.remove_messages(ME, &[MessageId::server(1)]);
        assert_eq!(vec![(ME, 4)], order(&store));
    }

    #[test]
    fn a_new_message_lies_in_the_part_it_belongs_to() {
        let mut store = store();
        let notes = ThreadKey::saved(ME, ME);
        store.load(notes, vec![saved(2, ME, "A note")], LoadedPart::Latest { complete: true });
        store.add_message(saved(4, NEWS, "A third post"), 9);
        store.add_message(saved(5, ME, "One more"), 9);
        assert_eq!(2, store.thread(notes).unwrap().messages.len());
        assert_eq!(5, store.thread(ThreadKey::chat(ME)).unwrap().messages.len());
        assert_eq!(Some(ThreadKey::chat(ME)), store.parent(notes));
    }

    #[test]
    fn messages_are_found_by_their_tags() {
        let mut store = store();
        let heart = ReactionKind::emoji("❤");
        for id in [1, 2] {
            store.update_message(ME, MessageId::server(id), |message| {
                message.reactions = vec![Reaction { kind: ReactionKind::emoji("❤"), count: 1, chosen: true }];
            });
        }
        store.count_tags();
        assert_eq!(vec![SavedTag { kind: heart.clone(), title: String::new(), count: 2 }], store.saved_tags);
        let found = |text: &str, tag| store.search_thread(ThreadKey::chat(ME), text, tag).iter().map(|message| message.date).collect::<Vec<_>>();
        assert_eq!(vec![2, 1], found("", Some(&heart)));
        assert_eq!(vec![1], found("post", Some(&heart)));
        assert_eq!(vec![3, 1], found("post", None));
        assert!(found("", None).is_empty());
    }
}
