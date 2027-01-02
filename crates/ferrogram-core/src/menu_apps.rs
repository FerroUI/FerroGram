//! The apps of bots that have an entry in the menus: the one beside the input, or the main one.

use crate::model::*;
use crate::store::Store;

/// The kinds of chats that an app can be opened in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AppPlaces {
    /// The chat with its own bot.
    pub own: bool,
    pub bots: bool,
    pub people: bool,
    pub groups: bool,
    pub channels: bool,
}

impl AppPlaces {
    /// Reads `users+bots+groups+channels` of a link.
    pub fn parse(words: &str) -> Self {
        let has = |name: &str| words.split(|letter: char| !letter.is_ascii_alphabetic()).any(|word| word == name);
        Self { own: has("bots"), bots: has("bots"), people: has("users"), groups: has("groups"), channels: has("channels") }
    }

    /// Whether a chat is of such a kind, for the app of this bot.
    pub fn hold(self, store: &Store, peer: PeerId, bot: i64) -> bool {
        if peer == PeerId::user(bot) {
            return self.own;
        }
        match store.chats.get(&peer).map(|chat| chat.kind) {
            Some(ChatKind::Bot) => self.bots,
            Some(ChatKind::Channel) => self.channels,
            Some(ChatKind::Group | ChatKind::Supergroup) => self.groups,
            Some(ChatKind::Private | ChatKind::Saved) => self.people,
            None => peer.is_user() && self.people,
        }
    }
}

/// The app of a bot as the menus know it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuApp {
    pub bot: i64,
    pub name: String,
    /// Where the menu beside the input offers it. None when it is not for that menu.
    pub places: Option<AppPlaces>,
    /// It is for the main menu.
    pub main: bool,
    /// The terms of such apps have to be accepted first.
    pub terms: bool,
    /// Its bot wants to send messages.
    pub writes: bool,
    /// The user has it in the menus.
    pub added: bool,
}

impl MenuApp {
    pub fn fits(&self, store: &Store, peer: PeerId) -> bool {
        self.places.is_some_and(|places| places.hold(store, peer, self.bot))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo;

    #[test]
    fn an_app_fits_only_into_the_kinds_of_chats_it_is_for() {
        let mut store = Store::default();
        demo::fill(&mut store, 1_800_000_000);
        let bot = demo::DEMO_BOT;
        let kinds = |places: AppPlaces| {
            let of = |kind: ChatKind| store.chats.values().find(|chat| chat.kind == kind && chat.id != PeerId::user(bot)).map(|chat| chat.id).unwrap();
            [PeerId::user(bot), of(ChatKind::Private), of(ChatKind::Supergroup), of(ChatKind::Channel)].map(|peer| places.hold(&store, peer, bot))
        };
        assert_eq!([false, true, true, false], kinds(AppPlaces::parse("users+groups")));
        assert_eq!([true, false, false, true], kinds(AppPlaces::parse("bots%20channels")));
        assert_eq!([false; 4], kinds(AppPlaces::parse("")));
        assert!(!MenuApp { bot, ..MenuApp::default() }.fits(&store, demo::DEMO_TEAM), "it is only for the main menu");
    }
}
