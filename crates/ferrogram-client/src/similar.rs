//! Channels and bots that are like another one.

use crate::convert::objects;
use crate::{Client, Part};
use ferrogram_core::{ChatKind, PeerId, Similar};
use ferrogram_mtproto::call;

impl Client {
    /// Asks once per session which channels or bots are like this one.
    pub fn load_similar(&self, peer: PeerId) {
        let kind = self.store.borrow().chats.get(&peer).map(|chat| chat.kind);
        let bot = match kind {
            Some(ChatKind::Channel) => false,
            Some(ChatKind::Bot) => true,
            _ => return,
        };
        if !self.is_live() || !self.first_time(format!("similar {}", peer.0)) {
            return;
        }
        let query = match bot {
            true => call("bots.getBotRecommendations").arg("bot", self.input_user(peer.bare())),
            false => call("channels.getChannelRecommendations").arg("channel", self.input_channel(peer)),
        };
        // Nothing is said when there is no answer: nobody asked for it.
        self.try_ask(query, move |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj() else { return };
            client.take_people(object);
            let list: Vec<PeerId> = match bot {
                true => objects(object, "users").filter_map(|user| user.long("id")).map(PeerId::user).collect(),
                false => objects(object, "chats").filter_map(|chat| chat.long("id")).map(PeerId::channel).collect(),
            };
            let hidden = (object.int("count").unwrap_or(0) - list.len() as i32).max(0);
            client.change(Part::CHATS, |store| store.similar.insert(peer, Similar { list, hidden }));
        });
    }

    /// Somebody who joins a channel sees others like it, until this is closed.
    pub(crate) fn joined_channel(&self, peer: PeerId) {
        self.load_similar(peer);
        self.change(Part::CHATS, |store| store.just_joined = Some(peer));
    }

    pub fn hide_similar(&self) {
        self.change(Part::CHATS, |store| store.just_joined = None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{none, ok, Bench};
    use ferrogram_core::Chat;
    use ferrogram_mtproto::tl;

    #[test]
    fn a_channel_has_others_that_are_like_it() {
        let bench = Bench::live();
        let news = PeerId::channel(900);
        bench.client.change(Part::CHATS, |store| store.upsert_chat(Chat::new(news, ChatKind::Channel, "News"), false));
        bench.client.join(news);
        let joined = tl("updates").arg("updates", none()).arg("users", none()).arg("chats", none()).arg("date", 1).arg("seq", 0);
        bench.answer("channels.joinChannel", ok(joined));
        bench.client.load_similar(news);
        let other = tl("channel").flag("broadcast", true).flag("left", true).arg("id", 901_i64).arg("access_hash", 1_i64).arg("title", "More news").arg("photo", tl("chatPhotoEmpty")).arg("date", 1);
        bench.answer("channels.getChannelRecommendations", ok(tl("messages.chatsSlice").arg("count", 12).arg("chats", vec![other])));
        assert!(!bench.open_calls().iter().any(|name| *name == "channels.getChannelRecommendations"), "asked once");
        let store = bench.client.store.borrow();
        assert_eq!(Some(&Similar { list: vec![PeerId::channel(901)], hidden: 11 }), store.similar.get(&news));
        assert_eq!(Some(news), store.just_joined);
        assert!(!store.chats[&PeerId::channel(901)].listed);
        drop(store);
        bench.client.hide_similar();
        assert_eq!(None, bench.client.store.borrow().just_joined);
    }
}
