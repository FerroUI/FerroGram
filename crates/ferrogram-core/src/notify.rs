//! Which news the user is told about, and how.
//!
//! Telegram keeps these settings for the account, in levels: all private chats, all groups and all
//! channels, one chat, and one topic of a forum. What a level leaves open is taken from the level
//! above it. The rules that follow from them are here, apart from how a notification looks.

use crate::model::*;
use crate::store::Store;

/// How long ago something may have happened to be news: after a pause the chats say what was missed.
pub const NEWS_SECONDS: i64 = 120;
/// A chat that is muted for good.
pub const FOREVER: i64 = i32::MAX as i64;
/// The story notifications that nobody decided about are those of so many people.
pub const TOP_PEOPLE: usize = 5;

/// The sound of a notification.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Default,
    None,
    /// A sound the account keeps, by the id of its file.
    Ringtone(i64),
    /// A sound of another application of the account, which is not on this device.
    Elsewhere { title: String, data: String },
}

/// The chats that share their settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NotifyScope {
    Private,
    Groups,
    Channels,
}

impl NotifyScope {
    pub const ALL: [Self; 3] = [Self::Private, Self::Groups, Self::Channels];

    pub fn of(kind: ChatKind) -> Self {
        match kind {
            ChatKind::Group | ChatKind::Supergroup => Self::Groups,
            ChatKind::Channel => Self::Channels,
            _ => Self::Private,
        }
    }

    pub fn of_peer(peer: PeerId, store: &Store) -> Self {
        match store.chats.get(&peer) {
            Some(chat) => Self::of(chat.kind),
            None if peer.is_user() => Self::Private,
            None => Self::Groups,
        }
    }
}

/// What settings are about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NotifyPlace {
    Scope(NotifyScope),
    Chat(PeerId),
    Topic(PeerId, i32),
}

impl NotifyPlace {
    pub fn of(key: ThreadKey) -> Self {
        match key.topic {
            Some(topic) => Self::Topic(key.peer, topic),
            None => Self::Chat(key.peer),
        }
    }
}

/// The settings of one level. What is `None` is as in the level above.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotifySettings {
    pub muted_until: Option<i64>,
    pub preview: Option<bool>,
    /// Shown, but without a sound.
    pub silent: Option<bool>,
    pub tone: Option<Tone>,
    pub stories_muted: Option<bool>,
    /// A notification of a story does not say whose it is.
    pub stories_hidden: Option<bool>,
    pub stories_tone: Option<Tone>,
}

impl NotifySettings {
    /// These settings, with what they leave open from the level above.
    pub fn over(&self, above: &Self) -> Self {
        Self {
            muted_until: self.muted_until.or(above.muted_until),
            preview: self.preview.or(above.preview),
            silent: self.silent.or(above.silent),
            tone: self.tone.clone().or_else(|| above.tone.clone()),
            stories_muted: self.stories_muted.or(above.stories_muted),
            stories_hidden: self.stories_hidden.or(above.stories_hidden),
            stories_tone: self.stories_tone.clone().or_else(|| above.stories_tone.clone()),
        }
    }

    /// Whether a chat has something of its own here. A mute that is over is nothing.
    pub fn is_exception(&self, now: i64) -> bool {
        let muted = self.muted_until.is_some_and(|until| until == 0 || until > now);
        let rest = Self { muted_until: None, ..self.clone() };
        muted || rest != Self::default()
    }

    pub fn is_muted(&self, now: i64) -> bool {
        self.muted_until.is_some_and(|until| until > now)
    }
}

/// Whose reactions the user is told about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReactionsFrom {
    Nobody,
    #[default]
    Contacts,
    Everyone,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReactionSettings {
    pub messages: ReactionsFrom,
    pub stories: ReactionsFrom,
    pub preview: bool,
    pub tone: Tone,
}

impl Default for ReactionSettings {
    fn default() -> Self {
        Self { messages: ReactionsFrom::Contacts, stories: ReactionsFrom::Contacts, preview: true, tone: Tone::Default }
    }
}

/// The settings of the account that belong to no single chat.
#[derive(Clone, Debug, PartialEq)]
pub struct NotifyBook {
    private: NotifySettings,
    groups: NotifySettings,
    channels: NotifySettings,
    pub reactions: ReactionSettings,
    /// Tells when somebody from the contacts joins Telegram.
    pub contact_joined: bool,
    /// The sounds the account keeps.
    pub ringtones: Vec<Document>,
    /// Who the user writes to most.
    pub top: Vec<PeerId>,
    pub loaded: bool,
}

impl Default for NotifyBook {
    fn default() -> Self {
        Self {
            private: NotifySettings::default(),
            groups: NotifySettings::default(),
            channels: NotifySettings::default(),
            reactions: ReactionSettings::default(),
            contact_joined: true,
            ringtones: Vec::new(),
            top: Vec::new(),
            loaded: false,
        }
    }
}

impl NotifyBook {
    pub fn scope(&self, scope: NotifyScope) -> &NotifySettings {
        match scope {
            NotifyScope::Private => &self.private,
            NotifyScope::Groups => &self.groups,
            NotifyScope::Channels => &self.channels,
        }
    }

    fn scope_mut(&mut self, scope: NotifyScope) -> &mut NotifySettings {
        match scope {
            NotifyScope::Private => &mut self.private,
            NotifyScope::Groups => &mut self.groups,
            NotifyScope::Channels => &mut self.channels,
        }
    }
}

/// What the user wants to be told on this device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wishes {
    /// A message that is pinned for everybody counts like a mention.
    pub pinned: bool,
}

/// Why the user is not told about something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quiet {
    /// The user did it.
    Own,
    /// It happened before the connection was made again.
    Old,
    /// The chat is not one of the user.
    Left,
    /// The user looks at it.
    Watched,
    Muted,
    Archived,
    /// There is nothing to say about it.
    Empty,
}

/// How the user is told.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Alert {
    /// What was written is shown.
    pub preview: bool,
    pub loud: bool,
    pub tone: Tone,
    /// Who it is from stays out.
    pub hidden: bool,
}

impl Store {
    // ---- Settings ---------------------------------------------------------------------------

    /// The settings of a level as they were made, without the levels above.
    pub fn notify_at(&self, place: NotifyPlace) -> NotifySettings {
        match place {
            NotifyPlace::Scope(scope) => self.notify.scope(scope).clone(),
            NotifyPlace::Chat(peer) => self.chats.get(&peer).map(|chat| chat.notify.clone()).unwrap_or_default(),
            NotifyPlace::Topic(peer, id) => {
                let topics = self.chats.get(&peer).map(|chat| &chat.topics);
                topics.and_then(|topics| topics.iter().find(|topic| topic.id == id)).map(|topic| topic.notify.clone()).unwrap_or_default()
            }
        }
    }

    /// The settings that hold at a place, with what the levels above say.
    pub fn notify_in(&self, place: NotifyPlace) -> NotifySettings {
        let own = self.notify_at(place);
        match place {
            NotifyPlace::Scope(_) => own,
            NotifyPlace::Chat(peer) => own.over(self.notify.scope(NotifyScope::of_peer(peer, self))),
            NotifyPlace::Topic(peer, _) => own.over(&self.notify_in(NotifyPlace::Chat(peer))),
        }
    }

    /// Takes new settings of a level, and gives back what was there.
    pub fn set_notify(&mut self, place: NotifyPlace, settings: NotifySettings) -> NotifySettings {
        let old = match place {
            NotifyPlace::Scope(scope) => std::mem::replace(self.notify.scope_mut(scope), settings),
            NotifyPlace::Chat(peer) => match self.chats.get_mut(&peer) {
                Some(chat) => std::mem::replace(&mut chat.notify, settings),
                None => NotifySettings::default(),
            },
            NotifyPlace::Topic(peer, id) => {
                let topics = self.chats.get_mut(&peer).map(|chat| &mut chat.topics);
                match topics.and_then(|topics| topics.iter_mut().find(|topic| topic.id == id)) {
                    Some(topic) => std::mem::replace(&mut topic.notify, settings),
                    None => NotifySettings::default(),
                }
            }
        };
        self.settle_mutes();
        old
    }

    /// Every chat knows until when it is muted, whichever level says so.
    pub fn settle_mutes(&mut self) {
        let Self { chats, notify, .. } = self;
        for chat in chats.values_mut() {
            let scope = notify.scope(NotifyScope::of(chat.kind));
            chat.muted_until = chat.notify.muted_until.or(scope.muted_until).unwrap_or(0);
        }
    }

    /// Whether a chat or a topic is muted.
    pub fn is_muted_in(&self, key: ThreadKey, now: i64) -> bool {
        self.notify_in(NotifyPlace::of(key)).is_muted(now)
    }

    /// The chats of a scope that have settings of their own, in the order of their names.
    pub fn exceptions(&self, scope: NotifyScope, now: i64) -> Vec<PeerId> {
        let mut found: Vec<(String, PeerId)> = self
            .chats
            .values()
            .filter(|chat| NotifyScope::of(chat.kind) == scope && chat.moved_to.is_none() && chat.notify.is_exception(now))
            .map(|chat| (self.title(chat.id).to_lowercase(), chat.id))
            .collect();
        found.sort();
        found.into_iter().map(|(_, peer)| peer).collect()
    }

    // ---- Rules ------------------------------------------------------------------------------

    /// Who a message in a group is meant for: what it says to the user goes by the settings of
    /// the chat with who wrote it.
    fn speaks_to_me(&self, message: &Message, wishes: Wishes) -> Option<PeerId> {
        let counts = message.mentioned && (message.news != Some(News::Pinned) || wishes.pinned);
        (counts && !message.peer.is_user()).then_some(message.sender)?
    }

    /// The settings a piece of news goes by: those of its place, or of who it is from when the
    /// place is muted and it is for the user.
    fn heard_through(&self, place: NotifyPlace, from: Option<PeerId>, archived: bool, now: i64) -> Result<NotifySettings, Quiet> {
        let here = self.notify_in(place);
        if !here.is_muted(now) && !archived {
            return Ok(here);
        }
        let quiet = if archived { Quiet::Archived } else { Quiet::Muted };
        let theirs = self.notify_in(NotifyPlace::Chat(from.ok_or(quiet)?));
        if theirs.is_muted(now) { Err(quiet) } else { Ok(theirs) }
    }

    fn alert(settings: &NotifySettings, loud: bool) -> Alert {
        let tone = settings.tone.clone().unwrap_or_default();
        Alert {
            preview: settings.preview.unwrap_or(true),
            loud: loud && settings.silent != Some(true) && tone != Tone::None,
            tone,
            hidden: false,
        }
    }

    /// Whether the user is told about a new message. `watched` is the place in front of the user.
    pub fn message_alert(&self, message: &Message, watched: Option<ThreadKey>, wishes: Wishes, now: i64) -> Result<Alert, Quiet> {
        let scheduled = message.news == Some(News::Scheduled);
        // What is in the saved messages comes from the user too.
        if (message.outgoing || message.peer == self.self_peer()) && !scheduled {
            return Err(Quiet::Own);
        }
        if message.date <= now - NEWS_SECONDS {
            return Err(Quiet::Old);
        }
        let Some(chat) = self.chats.get(&message.peer).filter(|chat| !chat.left && chat.moved_to.is_none()) else {
            return Err(Quiet::Left);
        };
        if message.service.as_ref().is_some_and(String::is_empty) {
            return Err(Quiet::Empty);
        }
        if message.news == Some(News::ContactJoined) && !self.notify.contact_joined {
            return Err(Quiet::Muted);
        }
        if watched.is_some_and(|key| key.peer == message.peer && key.topic.is_none_or(|topic| message.topic == Some(topic))) {
            return Err(Quiet::Watched);
        }
        let place = match message.topic.filter(|_| chat.forum) {
            Some(topic) => NotifyPlace::Topic(message.peer, topic),
            None => NotifyPlace::Chat(message.peer),
        };
        let settings = self.heard_through(place, self.speaks_to_me(message, wishes), chat.archived, now)?;
        // What was planned comes at its time, and nobody has to look up because of it.
        Ok(Self::alert(&settings, !message.silent && !scheduled))
    }

    /// Whether the user is told about a reaction to one of their messages.
    pub fn reaction_alert(&self, key: ThreadKey, from: PeerId, date: i64, watched: Option<ThreadKey>, now: i64) -> Result<Alert, Quiet> {
        if from == self.self_peer() {
            return Err(Quiet::Own);
        }
        if date <= now - NEWS_SECONDS {
            return Err(Quiet::Old);
        }
        let chat = self.chats.get(&key.peer).filter(|chat| !chat.left).ok_or(Quiet::Left)?;
        if watched.is_some_and(|open| open.peer == key.peer && (open.topic.is_none() || open.topic == key.topic)) {
            return Err(Quiet::Watched);
        }
        if !self.told_of_reactions(self.notify.reactions.messages, from) {
            return Err(Quiet::Muted);
        }
        let place = NotifyPlace::of(ThreadKey { topic: key.topic.filter(|_| chat.forum), ..key });
        self.heard_through(place, Some(from), chat.archived, now)?;
        Ok(self.reaction_looks())
    }

    /// Whether the user is told about a reaction to one of their stories.
    pub fn story_reaction_alert(&self, from: PeerId, now: i64) -> Result<Alert, Quiet> {
        if from == self.self_peer() {
            return Err(Quiet::Own);
        }
        if !self.told_of_reactions(self.notify.reactions.stories, from) || self.notify_in(NotifyPlace::Chat(from)).is_muted(now) {
            return Err(Quiet::Muted);
        }
        Ok(self.reaction_looks())
    }

    fn told_of_reactions(&self, whose: ReactionsFrom, from: PeerId) -> bool {
        match whose {
            ReactionsFrom::Nobody => false,
            ReactionsFrom::Contacts => from.is_user() && self.users.get(&from.bare()).is_some_and(|user| user.is_contact),
            ReactionsFrom::Everyone => true,
        }
    }

    fn reaction_looks(&self) -> Alert {
        let ReactionSettings { preview, tone, .. } = &self.notify.reactions;
        Alert { preview: *preview, loud: *tone != Tone::None, tone: tone.clone(), hidden: false }
    }

    /// Whether the user is told about a new story. Where nobody decided, those of the people they
    /// write to most are worth it.
    pub fn story_alert(&self, peer: PeerId, date: i64, now: i64) -> Result<Alert, Quiet> {
        if peer == self.self_peer() {
            return Err(Quiet::Own);
        }
        if date <= now - NEWS_SECONDS {
            return Err(Quiet::Old);
        }
        let settings = self.notify_in(NotifyPlace::Chat(peer));
        let close = self.notify.top.iter().take(TOP_PEOPLE).any(|known| *known == peer);
        if settings.stories_muted.unwrap_or(!close) {
            return Err(Quiet::Muted);
        }
        let tone = settings.stories_tone.unwrap_or_default();
        Ok(Alert { preview: true, loud: tone != Tone::None, tone, hidden: settings.stories_hidden.unwrap_or(false) })
    }

    // ---- The badge --------------------------------------------------------------------------

    /// The number on the icon: unread messages, or the chats that have some, with or without the
    /// muted ones. What is meant for the user counts in a muted chat too.
    pub fn badge(&self, muted: bool, chats: bool, now: i64) -> i32 {
        self.chats
            .values()
            .filter(|chat| chat.listed && chat.moved_to.is_none())
            .map(|chat| {
                let unread = chat.unread.max(i32::from(chat.unread_mark));
                let count = match chat.archived || chat.is_muted(now) {
                    true if !muted => chat.unread_mentions.min(unread),
                    _ => unread,
                };
                if chats { count.min(1) } else { count }
            })
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_000_000;
    const ME: i64 = 1;
    const ADA: i64 = 2;
    const BEN: i64 = 3;
    const WISHES: Wishes = Wishes { pinned: true };

    fn team() -> PeerId {
        PeerId::channel(10)
    }

    fn news() -> PeerId {
        PeerId::channel(11)
    }

    fn store() -> Store {
        let mut store = Store { me: ME, ..Store::default() };
        for (id, name, contact) in [(ME, "Me", false), (ADA, "Ada", true), (BEN, "Ben", false)] {
            store.upsert_user(User { id, first_name: name.into(), is_contact: contact, is_self: id == ME, ..User::default() });
        }
        store.ensure_private_chat(ADA);
        store.ensure_private_chat(BEN);
        store.chats.insert(team(), Chat::new(team(), ChatKind::Supergroup, "Team"));
        store.chats.insert(news(), Chat::new(news(), ChatKind::Channel, "News"));
        store.chats.values_mut().for_each(|chat| chat.listed = true);
        store
    }

    fn message(peer: PeerId, from: i64) -> Message {
        let mut message = Message::new(MessageId::server(50), peer, NOW - 1);
        message.sender = Some(PeerId::user(from));
        message.body = RichText::plain("Hello");
        message
    }

    fn told(store: &Store, message: &Message) -> Result<Alert, Quiet> {
        store.message_alert(message, None, WISHES, NOW)
    }

    fn mute(store: &mut Store, place: NotifyPlace, until: i64) {
        let settings = NotifySettings { muted_until: Some(until), ..store.notify_at(place) };
        store.set_notify(place, settings);
    }

    #[test]
    fn a_message_of_somebody_is_news() {
        let store = store();
        let alert = told(&store, &message(PeerId::user(ADA), ADA)).expect("news");
        assert_eq!(alert, Alert { preview: true, loud: true, tone: Tone::Default, hidden: false });
        assert!(told(&store, &message(team(), BEN)).is_ok());
    }

    #[test]
    fn what_needs_no_notification() {
        let mut store = store();
        let mut own = message(PeerId::user(ADA), ME);
        own.outgoing = true;
        assert_eq!(told(&store, &own), Err(Quiet::Own));

        let mut old = message(PeerId::user(ADA), ADA);
        old.date = NOW - NEWS_SECONDS;
        assert_eq!(told(&store, &old), Err(Quiet::Old));

        let mut nothing = message(team(), ADA);
        nothing.service = Some(String::new());
        assert_eq!(told(&store, &nothing), Err(Quiet::Empty));

        store.chats.get_mut(&team()).expect("the team").left = true;
        assert_eq!(told(&store, &message(team(), ADA)), Err(Quiet::Left));
        assert_eq!(told(&store, &message(PeerId::channel(99), ADA)), Err(Quiet::Left));
    }

    #[test]
    fn the_chat_in_front_is_watched() {
        let mut store = store();
        store.chats.get_mut(&team()).expect("the team").forum = true;
        let mut message = message(team(), ADA);
        message.topic = Some(7);
        let at = |topic| store.message_alert(&message, Some(ThreadKey { peer: team(), topic }), WISHES, NOW);
        assert_eq!(at(None), Err(Quiet::Watched));
        assert_eq!(at(Some(7)), Err(Quiet::Watched));
        assert!(at(Some(8)).is_ok(), "another topic is in front");
        assert!(store.message_alert(&message, Some(ThreadKey::chat(news())), WISHES, NOW).is_ok());
    }

    #[test]
    fn a_muted_chat_speaks_only_to_the_user() {
        let mut store = store();
        mute(&mut store, NotifyPlace::Chat(team()), FOREVER);
        let mut message = message(team(), ADA);
        assert_eq!(told(&store, &message), Err(Quiet::Muted));
        message.mentioned = true;
        assert!(told(&store, &message).is_ok(), "a mention or an answer");
        mute(&mut store, NotifyPlace::Chat(PeerId::user(ADA)), FOREVER);
        assert_eq!(told(&store, &message), Err(Quiet::Muted), "not from somebody who is muted");
        mute(&mut store, NotifyPlace::Chat(PeerId::user(ADA)), NOW - 5);
        assert!(told(&store, &message).is_ok(), "the mute is over");
    }

    #[test]
    fn a_mention_sounds_like_the_chat_with_its_writer() {
        let mut store = store();
        mute(&mut store, NotifyPlace::Chat(team()), FOREVER);
        store.set_notify(
            NotifyPlace::Chat(PeerId::user(ADA)),
            NotifySettings { preview: Some(false), tone: Some(Tone::Ringtone(4)), ..NotifySettings::default() },
        );
        let mut message = message(team(), ADA);
        message.mentioned = true;
        let alert = told(&store, &message).expect("a mention");
        assert_eq!((alert.preview, alert.tone), (false, Tone::Ringtone(4)));
    }

    #[test]
    fn the_archive_stays_quiet() {
        let mut store = store();
        store.chats.get_mut(&team()).expect("the team").archived = true;
        let mut message = message(team(), ADA);
        assert_eq!(told(&store, &message), Err(Quiet::Archived));
        message.mentioned = true;
        assert!(told(&store, &message).is_ok());
    }

    #[test]
    fn a_pinned_message_can_be_left_out() {
        let mut store = store();
        mute(&mut store, NotifyPlace::Chat(team()), FOREVER);
        let mut message = message(team(), ADA);
        message.mentioned = true;
        message.news = Some(News::Pinned);
        message.service = Some("Ada pinned a message".into());
        assert!(told(&store, &message).is_ok());
        assert_eq!(store.message_alert(&message, None, Wishes { pinned: false }, NOW), Err(Quiet::Muted));
    }

    #[test]
    fn levels_fill_in_what_is_open() {
        let mut store = store();
        let topic = NotifyPlace::Topic(team(), 7);
        let chat = store.chats.get_mut(&team()).expect("the team");
        chat.forum = true;
        chat.topics.push(Topic { id: 7, ..Topic::default() });
        store.set_notify(
            NotifyPlace::Scope(NotifyScope::Groups),
            NotifySettings { muted_until: Some(FOREVER), preview: Some(false), tone: Some(Tone::Ringtone(1)), ..NotifySettings::default() },
        );
        assert!(store.chats[&team()].is_muted(NOW), "the groups are muted");
        assert!(!store.chats[&news()].is_muted(NOW));
        mute(&mut store, NotifyPlace::Chat(team()), 0);
        assert!(!store.chats[&team()].is_muted(NOW), "but not this one");
        mute(&mut store, topic, NOW + 60);
        let mut message = message(team(), BEN);
        message.topic = Some(7);
        assert_eq!(told(&store, &message), Err(Quiet::Muted));
        message.topic = Some(8);
        let alert = told(&store, &message).expect("the other topics");
        assert_eq!((alert.preview, alert.tone), (false, Tone::Ringtone(1)));
        assert!(store.is_muted_in(ThreadKey { peer: team(), topic: Some(7) }, NOW));
        assert!(!store.is_muted_in(ThreadKey { peer: team(), topic: Some(7) }, NOW + 60));
    }

    #[test]
    fn silence_is_shown_without_a_sound() {
        let mut store = store();
        let mut quiet = message(PeerId::user(ADA), ADA);
        quiet.silent = true;
        assert!(!told(&store, &quiet).expect("news").loud);

        let mut planned = message(PeerId::user(ADA), ME);
        planned.outgoing = true;
        planned.news = Some(News::Scheduled);
        assert!(!told(&store, &planned).expect("a message that was planned").loud);

        for settings in [
            NotifySettings { silent: Some(true), ..NotifySettings::default() },
            NotifySettings { tone: Some(Tone::None), ..NotifySettings::default() },
        ] {
            store.set_notify(NotifyPlace::Chat(PeerId::user(ADA)), settings);
            assert!(!told(&store, &message(PeerId::user(ADA), ADA)).expect("news").loud);
        }
    }

    #[test]
    fn a_contact_that_joins_can_be_left_out() {
        let mut store = store();
        let mut joined = message(PeerId::user(ADA), ADA);
        joined.news = Some(News::ContactJoined);
        joined.service = Some("Ada joined Telegram".into());
        assert!(told(&store, &joined).is_ok());
        store.notify.contact_joined = false;
        assert_eq!(told(&store, &joined), Err(Quiet::Muted));
    }

    #[test]
    fn reactions_go_by_whose_they_are() {
        let mut store = store();
        let key = ThreadKey::chat(team());
        let from = |store: &Store, who| store.reaction_alert(key, PeerId::user(who), NOW, None, NOW);
        assert!(from(&store, ADA).is_ok(), "a contact");
        assert_eq!(from(&store, BEN), Err(Quiet::Muted));
        assert_eq!(from(&store, ME), Err(Quiet::Own));
        store.notify.reactions.messages = ReactionsFrom::Everyone;
        assert!(from(&store, BEN).is_ok());
        store.notify.reactions.messages = ReactionsFrom::Nobody;
        assert_eq!(from(&store, ADA), Err(Quiet::Muted));
        store.notify.reactions = ReactionSettings { preview: false, tone: Tone::None, ..ReactionSettings::default() };
        let alert = from(&store, ADA).expect("a contact");
        assert!(!alert.preview && !alert.loud);
        assert_eq!(store.reaction_alert(key, PeerId::user(ADA), NOW, Some(key), NOW), Err(Quiet::Watched));
        assert_eq!(store.reaction_alert(key, PeerId::user(ADA), NOW - 500, None, NOW), Err(Quiet::Old));
        mute(&mut store, NotifyPlace::Chat(PeerId::user(ADA)), FOREVER);
        assert!(from(&store, ADA).is_ok(), "the group is not muted");
        mute(&mut store, NotifyPlace::Chat(team()), FOREVER);
        assert_eq!(from(&store, ADA), Err(Quiet::Muted));
        assert_eq!(store.story_reaction_alert(PeerId::user(ADA), NOW), Err(Quiet::Muted));
    }

    #[test]
    fn stories_of_close_people_are_news() {
        let mut store = store();
        let (ada, ben) = (PeerId::user(ADA), PeerId::user(BEN));
        store.notify.top = vec![ada];
        assert!(store.story_alert(ada, NOW, NOW).is_ok());
        assert_eq!(store.story_alert(ben, NOW, NOW), Err(Quiet::Muted));
        assert_eq!(store.story_alert(ada, NOW - 1000, NOW), Err(Quiet::Old));
        let all = NotifySettings { stories_muted: Some(false), stories_hidden: Some(true), stories_tone: Some(Tone::None), ..NotifySettings::default() };
        store.set_notify(NotifyPlace::Scope(NotifyScope::Private), all);
        let alert = store.story_alert(ben, NOW, NOW).expect("the stories of everybody");
        assert!(alert.hidden && !alert.loud);
        store.set_notify(NotifyPlace::Chat(ben), NotifySettings { stories_muted: Some(true), ..NotifySettings::default() });
        assert_eq!(store.story_alert(ben, NOW, NOW), Err(Quiet::Muted));
    }

    #[test]
    fn chats_with_settings_of_their_own() {
        let mut store = store();
        assert!(store.exceptions(NotifyScope::Private, NOW).is_empty());
        mute(&mut store, NotifyPlace::Chat(PeerId::user(BEN)), NOW + 60);
        store.set_notify(NotifyPlace::Chat(PeerId::user(ADA)), NotifySettings { preview: Some(false), ..NotifySettings::default() });
        assert_eq!(store.exceptions(NotifyScope::Private, NOW), [PeerId::user(ADA), PeerId::user(BEN)]);
        assert_eq!(store.exceptions(NotifyScope::Private, NOW + 60), [PeerId::user(ADA)], "the mute is over");
        mute(&mut store, NotifyPlace::Chat(team()), 0);
        assert_eq!(store.exceptions(NotifyScope::Groups, NOW), [team()], "a chat that is always on");
    }

    #[test]
    fn the_badge_counts_messages_or_chats() {
        let mut store = store();
        for (peer, unread, mentions) in [(PeerId::user(ADA), 3, 0), (team(), 5, 1), (news(), 2, 0)] {
            let chat = store.chats.get_mut(&peer).expect("a chat");
            (chat.unread, chat.unread_mentions) = (unread, mentions);
        }
        store.chats.get_mut(&PeerId::user(BEN)).expect("a chat").unread_mark = true;
        assert_eq!((store.badge(false, false, NOW), store.badge(false, true, NOW)), (11, 4));
        mute(&mut store, NotifyPlace::Chat(team()), FOREVER);
        store.chats.get_mut(&news()).expect("the news").archived = true;
        assert_eq!((store.badge(false, false, NOW), store.badge(false, true, NOW)), (5, 3), "the mention counts");
        assert_eq!((store.badge(true, false, NOW), store.badge(true, true, NOW)), (11, 4));
    }
}
