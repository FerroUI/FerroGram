//! Tells the user what arrives: with the notifications of the system while the window is not in
//! front, and with a banner and a sound inside of it.
//!
//! What is worth it and what it says is decided in the core (`notify` and `notice`). Here every
//! chat has one notification, which is changed when more arrives, when a message is edited or
//! deleted and when a part is read, and goes away when all of it was read, here or elsewhere.

mod actions;
mod settings;
mod show;
#[cfg(test)]
mod tests;

pub(crate) use settings::notify_settings;
pub use settings::{MOST_TONES, TONE_BYTES, TONE_SECONDS};

use crate::host::{after, host};
use crate::{convert, Client, Part};
use actions::Activation;
use ferrogram_core::notice::{self, Line, Lines, Words};
use ferrogram_core::*;
use ferrogram_mtproto::TlObject;
use ferroui_base::platform::notifications::AppNotificationSetting;
use ferroui_base::reactive::Subscription;
use ferroui_view::{signal, Signal};
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

/// Where the notifications that are on the screen are remembered, for the next start.
const KEY: &str = "ferrogram_notified_v1";
/// How many of them.
const KEPT: usize = 64;
/// What arrives together is shown together.
const TOGETHER: Duration = Duration::from_millis(300);
/// How often a notification waits that long for the picture of who wrote.
const WAITS: u32 = 4;
/// For so long a notification that was seen is brought up to date. Later that would show it again
/// after it was closed.
const FRESH: i64 = 600;
/// A banner inside of the window stays for so long.
const BANNER: Duration = Duration::from_secs(6);

/// The account Telegram itself writes from.
const SERVICE: i64 = 777_000;

/// What a notification is about. Each has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Subject {
    Thread(ThreadKey),
    Reaction(ThreadKey, MessageId),
    Story(PeerId),
    StoryReaction(i32),
}

impl Subject {
    fn tag(self) -> String {
        let place = |key: ThreadKey| match key.topic {
            Some(topic) => format!("{}.{topic}", key.peer.0),
            None => key.peer.0.to_string(),
        };
        match self {
            Self::Thread(key) => format!("chat.{}", place(key)),
            Self::Reaction(key, id) => format!("reaction.{}.{}", place(key), id.0),
            Self::Story(peer) => format!("story.{}", peer.0),
            Self::StoryReaction(id) => format!("story-reaction.{id}"),
        }
    }
}

/// Where a notification leads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Message(ThreadKey, MessageId),
    Stories(PeerId),
}

/// A message inside of the window about another chat.
#[derive(Clone, Debug, PartialEq)]
pub struct Banner {
    pub id: u64,
    /// Whose picture it has.
    pub face: PeerId,
    pub title: String,
    pub text: String,
    pub picture: Option<FileRef>,
    pub target: Target,
}

/// Whether the system lets the application show notifications.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Allowed,
    /// The user was not asked yet.
    Open,
    Blocked,
    /// This system or browser has none.
    Unsupported,
}

impl Permission {
    fn of(setting: AppNotificationSetting) -> Self {
        match setting {
            AppNotificationSetting::Enabled => Self::Allowed,
            AppNotificationSetting::NotDetermined => Self::Open,
            AppNotificationSetting::Unsupported => Self::Unsupported,
            _ => Self::Blocked,
        }
    }
}

enum Said {
    Line(Line),
    Words(Words),
}

/// Something that is worth a notification.
struct Event {
    subject: Subject,
    said: Said,
    face: PeerId,
    alert: Alert,
    date: i64,
    picture: Option<FileRef>,
    target: Target,
}

/// A notification of the system, or one that will be shown in a moment.
struct Shown {
    subject: Subject,
    lines: Lines,
    /// What it says when it is not about messages.
    words: Option<Words>,
    face: PeerId,
    alert: Alert,
    /// When the last of it happened.
    date: i64,
    picture: Option<FileRef>,
    target: Target,
    /// How often it has waited for its picture, until it is shown.
    waiting: Option<u32>,
}

impl Shown {
    /// It is about the last message that is left.
    fn settle(&mut self) {
        if let (Subject::Thread(key), Some(last)) = (self.subject, self.lines.all.last()) {
            self.face = last.face;
            self.picture = last.picture.clone();
            self.target = Target::Message(key, last.id);
        }
    }
}

/// A notification that is on the screen, also after the application was started again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Kept {
    tag: String,
    account: i64,
    peer: i64,
    topic: Option<i32>,
    /// The last message it is about.
    message: i64,
}

type Opener = Rc<dyn Fn(Target)>;

pub(crate) struct Notifier {
    shown: RefCell<Vec<Shown>>,
    kept: RefCell<Vec<Kept>>,
    /// When the last sound was played.
    sounded: Cell<i64>,
    /// What the user chose in a notification, until the account is there.
    chosen: RefCell<Option<Activation>>,
    opener: RefCell<Option<Opener>>,
    invoked: RefCell<Option<Subscription>>,
    /// The number on the icon, once it is known.
    badge: Cell<Option<i32>>,
    banners: Cell<u64>,
    banner: Signal<Option<Banner>>,
    permission: Signal<Permission>,
    /// The last message that arrived in the demo workspace on demand.
    happened: Cell<Option<(ThreadKey, MessageId)>>,
}

impl Notifier {
    pub fn new() -> Self {
        let kept = host().load(KEY).and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default();
        Self {
            shown: RefCell::default(),
            kept: RefCell::new(kept),
            sounded: Cell::new(0),
            chosen: RefCell::default(),
            opener: RefCell::default(),
            invoked: RefCell::default(),
            badge: Cell::new(None),
            banners: Cell::new(0),
            banner: signal(None),
            permission: signal(Permission::Unsupported),
            happened: Cell::new(None),
        }
    }

    fn keep(&self, change: impl FnOnce(&mut Vec<Kept>)) {
        let mut kept = self.kept.borrow_mut();
        let before = kept.clone();
        change(&mut kept);
        let surplus = kept.len().saturating_sub(KEPT);
        kept.drain(..surplus);
        if *kept != before {
            host().save(KEY, &serde_json::to_string(&*kept).unwrap_or_default());
        }
    }
}

impl Client {
    /// The message inside of the window about another chat.
    pub fn banner(&self) -> Signal<Option<Banner>> {
        self.notifier.banner
    }

    /// Whether the system shows the notifications.
    pub fn permission(&self) -> Signal<Permission> {
        self.notifier.permission
    }

    /// Says how to open what a notification is about.
    pub fn on_notification(&self, open: impl Fn(Target) + 'static) {
        *self.notifier.opener.borrow_mut() = Some(Rc::new(open));
        self.use_chosen();
    }

    // ---- What happens -----------------------------------------------------------------------

    /// Whether the user sees the chats: the window is in front and not locked.
    pub fn is_seen(&self) -> bool {
        host().is_visible() && !self.locked.get_untracked()
    }

    /// Whether a notification may tell who wrote, and what. A locked application tells neither.
    pub(crate) fn may_name(&self) -> (bool, bool) {
        if self.locked.get_untracked() {
            return (false, false);
        }
        self.settings.with_untracked(|settings| (settings.notification_names, settings.notification_text))
    }

    /// The chat or topic in front of the user.
    fn watched(&self) -> Option<ThreadKey> {
        self.active.get().filter(|_| self.is_seen())
    }

    /// Tells about a message that has just arrived.
    pub(crate) fn tell_message(&self, message: &Message) {
        let now = time::now();
        let wishes = self.settings.with_untracked(|settings| Wishes { pinned: settings.notify_pinned });
        let verdict = self.store.borrow().message_alert(message, self.watched(), wishes, now);
        let Ok(alert) = verdict else { return };
        let forum = self.store.borrow().chats.get(&message.peer).filter(|chat| chat.forum).map(|chat| chat.topics.iter().any(|topic| Some(topic.id) == message.topic));
        if forum == Some(false) && self.is_live() {
            // The topic may be muted or have another sound. Nothing of it is known yet.
            let message = message.clone();
            return self.learn_topic(message.peer, message.topic.unwrap_or(1), move |client| client.tell_message(&message));
        }
        let key = ThreadKey { peer: message.peer, topic: message.topic.filter(|_| forum.is_some()) };
        let line = notice::line(&self.store.borrow(), message, alert.preview);
        self.tell(Event {
            subject: Subject::Thread(key),
            picture: line.picture.clone(),
            face: line.face,
            said: Said::Line(line),
            alert,
            date: message.date,
            target: Target::Message(key, message.id),
        });
    }

    /// Tells about a reaction to a message of the user.
    pub(crate) fn tell_reaction(&self, peer: PeerId, id: MessageId, from: PeerId, kind: &ReactionKind, date: i64) {
        let message = self.message(peer, id);
        let store = self.store.borrow();
        let forum = store.chats.get(&peer).is_some_and(|chat| chat.forum);
        let key = ThreadKey { peer, topic: message.as_ref().and_then(|message| message.topic).filter(|_| forum) };
        let Ok(alert) = store.reaction_alert(key, from, date, self.watched(), time::now()) else { return };
        if !self.first_time(format!("reaction {peer:?} {id:?} {from:?} {kind:?}")) {
            return;
        }
        let words = notice::reacted(&store, key, from, kind, message.as_deref(), alert.preview && self.shows_text());
        drop(store);
        self.tell(Event {
            subject: Subject::Reaction(key, id),
            said: Said::Words(words),
            face: from,
            alert,
            date,
            picture: None,
            target: Target::Message(key, id),
        });
    }

    pub(crate) fn tell_story_reaction(&self, id: i32, from: PeerId, kind: &ReactionKind) {
        let store = self.store.borrow();
        let Ok(alert) = store.story_reaction_alert(from, time::now()) else { return };
        let words = notice::story_reacted(&store, from, kind, alert.preview && self.shows_text());
        let target = Target::Stories(store.self_peer());
        drop(store);
        self.tell(Event {
            subject: Subject::StoryReaction(id),
            said: Said::Words(words),
            face: from,
            alert,
            date: time::now(),
            picture: None,
            target,
        });
    }

    /// Tells about a story that was posted.
    pub(crate) fn tell_story(&self, peer: PeerId, story: &Story) {
        let store = self.store.borrow();
        let Ok(alert) = store.story_alert(peer, story.date, time::now()) else { return };
        // A story that is changed arrives again.
        if story.seen || !self.first_time(format!("story {peer:?} {}", story.id)) {
            return;
        }
        let words = notice::posted(&store, peer, alert.hidden);
        drop(store);
        self.tell(Event {
            subject: Subject::Story(peer),
            said: Said::Words(words),
            face: if alert.hidden { PeerId(0) } else { peer },
            alert,
            date: story.date,
            picture: None,
            target: Target::Stories(peer),
        });
    }

    fn shows_text(&self) -> bool {
        self.is_seen() || self.may_name().1
    }

    fn tell(&self, event: Event) {
        if self.is_seen() {
            return self.tell_inside(event);
        }
        self.refresh_permission();
        let settings = self.settings.get_untracked();
        if !settings.notifications || self.notifier.permission.get_untracked() != Permission::Allowed {
            if event.alert.loud && settings.sounds && self.may_sound() {
                self.play_tone(&event.alert.tone);
            }
            return;
        }
        let subject = event.subject;
        let mut shown = self.notifier.shown.borrow_mut();
        let place = shown.iter().position(|known| known.subject == subject).unwrap_or_else(|| {
            shown.push(Shown {
                subject,
                lines: Lines::default(),
                words: None,
                face: event.face,
                alert: event.alert.clone(),
                date: event.date,
                picture: None,
                target: event.target,
                waiting: None,
            });
            shown.len() - 1
        });
        let entry = &mut shown[place];
        let waits = entry.waiting.is_some();
        // What makes a sound does so, whatever arrives silently in the same moment.
        let loud = event.alert.loud || waits && entry.alert.loud;
        entry.alert = Alert { loud, ..event.alert };
        entry.face = event.face;
        entry.date = event.date;
        entry.picture = event.picture;
        entry.target = event.target;
        match event.said {
            Said::Line(line) => {
                entry.lines.push(line);
            }
            Said::Words(words) => entry.words = Some(words),
        }
        if !waits {
            entry.waiting = Some(0);
            drop(shown);
            self.load_face(event.face);
            self.show_later(subject);
        }
    }

    fn show_later(&self, subject: Subject) {
        let client = self.rc();
        after(TOGETHER, move || client.show_when_ready(subject));
    }

    /// Shows a notification, once the picture of who wrote is here or has taken too long.
    fn show_when_ready(&self, subject: Subject) {
        let mut shown = self.notifier.shown.borrow_mut();
        // It may have been read or deleted meanwhile.
        let Some(entry) = shown.iter_mut().find(|entry| entry.subject == subject) else { return };
        let waited = entry.waiting.unwrap_or(0);
        if waited < WAITS && self.face_is_coming(entry.face) {
            entry.waiting = Some(waited + 1);
            drop(shown);
            return self.show_later(subject);
        }
        entry.waiting = None;
        self.put_up(entry, false);
    }

    // ---- Inside of the window ---------------------------------------------------------------

    fn tell_inside(&self, event: Event) {
        let settings = self.settings.get_untracked();
        if event.alert.loud && settings.sounds && settings.in_app_sounds && self.may_sound() {
            self.play_tone(&event.alert.tone);
        }
        if !settings.in_app_banners {
            return;
        }
        let store = self.store.borrow();
        let (title, text, picture) = match event.said {
            Said::Line(mut line) => {
                line.preview &= settings.in_app_text;
                let place = match event.subject {
                    Subject::Thread(key) => show::place(&store, key),
                    _ => String::new(),
                };
                let picture = line.picture.clone().filter(|_| line.preview);
                let words = Lines { all: vec![line] }.words(&place);
                (words.title, words.text, picture)
            }
            Said::Words(words) => (words.title, words.text, None),
        };
        drop(store);
        let id = self.notifier.banners.get() + 1;
        self.notifier.banners.set(id);
        self.notifier.banner.set(Some(Banner { id, face: event.face, title, text, picture, target: event.target }));
    }

    /// Counts the time of a banner, from when it is on the screen: a slow device may take long for that.
    pub fn banner_is_drawn(&self, id: u64) {
        let client = self.rc();
        after(BANNER, move || client.close_banner(id));
    }

    /// Takes the banner away, unless there is a newer one.
    pub fn close_banner(&self, id: u64) {
        if self.notifier.banner.with_untracked(|banner| banner.as_ref().is_some_and(|banner| banner.id == id)) {
            self.notifier.banner.set(None);
        }
    }

    pub fn use_banner(&self, banner: &Banner) {
        self.close_banner(banner.id);
        self.open_target(banner.target);
    }

    fn open_target(&self, target: Target) {
        let opener = self.notifier.opener.borrow().clone();
        if let Some(open) = opener {
            open(target);
        }
    }

    // ---- Changes of what is shown -----------------------------------------------------------

    /// Takes out what was read, wherever that was. This runs after every change of the chats.
    pub(crate) fn drop_read(&self) {
        if self.notifier.shown.borrow().is_empty() && self.notifier.kept.borrow().is_empty() && self.notifier.banner.with_untracked(Option::is_none) {
            return;
        }
        let account = self.account();
        let store = self.store.borrow();
        let now = time::now();
        let is_read = |key: ThreadKey, id: MessageId| {
            let (unread, read) = store.reading(key);
            id <= MessageId::server(read) || key.topic.is_some() && unread == 0
        };
        let gone = |peer: PeerId| store.chats.get(&peer).is_none_or(|chat| chat.left || chat.moved_to.is_some());
        let mut done = Vec::new();
        for entry in self.notifier.shown.borrow_mut().iter_mut() {
            let over = match entry.subject {
                Subject::Thread(key) => {
                    let changed = entry.lines.drop_if(|line| gone(key.peer) || is_read(key, line.id));
                    entry.settle();
                    if changed && !entry.lines.all.is_empty() && entry.waiting.is_none() && entry.date > now - FRESH {
                        self.put_up(entry, true);
                    }
                    entry.lines.all.is_empty()
                }
                Subject::Reaction(key, id) => {
                    gone(key.peer)
                        || store.chats[&key.peer].unread_reactions == 0
                        || store.message(key.peer, id).is_some_and(|message| !message.new_reaction)
                }
                Subject::Story(peer) => store.stories.iter().any(|entry| entry.peer == peer && entry.all_seen()),
                Subject::StoryReaction(_) => false,
            };
            if over {
                done.push(entry.subject);
            }
        }
        // Those of an earlier run are known only by their last message.
        let mut old = Vec::new();
        let shown: Vec<String> = self.notifier.shown.borrow().iter().map(|entry| entry.subject.tag()).collect();
        for kept in self.notifier.kept.borrow().iter().filter(|kept| kept.account == account && !shown.contains(&kept.tag)) {
            let (key, id) = (ThreadKey { peer: PeerId(kept.peer), topic: kept.topic }, MessageId(kept.message));
            let Some(chat) = store.chats.get(&key.peer) else { continue };
            let over = if kept.tag == Subject::Reaction(key, id).tag() { chat.unread_reactions == 0 } else { is_read(key, id) };
            if over {
                old.push(kept.tag.clone());
            }
        }
        let banner = self.notifier.banner.with_untracked(|banner| match banner {
            Some(Banner { id, target: Target::Message(key, message), .. }) if is_read(*key, *message) => Some(*id),
            _ => None,
        });
        drop(store);
        for subject in done {
            self.take_down(subject);
        }
        for tag in old {
            self.take_down_tag(&tag);
        }
        if let Some(id) = banner {
            self.close_banner(id);
        }
    }

    /// Takes out messages that were deleted. Without a channel they are of any other chat.
    pub(crate) fn news_deleted(&self, channel: Option<PeerId>, ids: &[MessageId]) {
        let of_it = |peer: PeerId| channel.map_or(!peer.is_channel(), |channel| channel == peer);
        let now = time::now();
        let mut done = Vec::new();
        for entry in self.notifier.shown.borrow_mut().iter_mut() {
            match entry.subject {
                Subject::Thread(key) if of_it(key.peer) => {
                    if entry.lines.drop_if(|line| ids.contains(&line.id)) {
                        entry.settle();
                        let stays = !entry.lines.all.is_empty() && entry.date > now - FRESH;
                        if !stays {
                            done.push(entry.subject);
                        } else if entry.waiting.is_none() {
                            self.put_up(entry, true);
                        }
                    }
                }
                Subject::Reaction(key, id) if of_it(key.peer) && ids.contains(&id) => done.push(entry.subject),
                _ => {}
            }
        }
        for subject in done {
            self.take_down(subject);
        }
        let kept: Vec<String> = {
            let kept = self.notifier.kept.borrow();
            let shown = self.notifier.shown.borrow();
            let known = |tag: &str| shown.iter().any(|entry| entry.subject.tag() == tag);
            kept.iter()
                .filter(|kept| of_it(PeerId(kept.peer)) && ids.contains(&MessageId(kept.message)) && !known(&kept.tag))
                .map(|kept| kept.tag.clone())
                .collect()
        };
        for tag in kept {
            self.take_down_tag(&tag);
        }
        let banner = self.notifier.banner.with_untracked(|banner| match banner {
            Some(Banner { id, target: Target::Message(key, message), .. }) if of_it(key.peer) && ids.contains(message) => Some(*id),
            _ => None,
        });
        if let Some(id) = banner {
            self.close_banner(id);
        }
    }

    /// Writes a message again that was changed.
    pub(crate) fn news_edited(&self, message: &Message) {
        let store = self.store.borrow();
        let now = time::now();
        for entry in self.notifier.shown.borrow_mut().iter_mut() {
            let Subject::Thread(key) = entry.subject else { continue };
            if key.peer != message.peer {
                continue;
            }
            let Some(preview) = entry.lines.all.iter().find(|line| line.id == message.id).map(|line| line.preview) else { continue };
            let line = notice::line(&store, message, preview);
            if entry.lines.edit(&line) && entry.waiting.is_none() && entry.date > now - FRESH {
                self.put_up(entry, true);
            }
        }
    }

    /// The user looks at the window: what the open chat is about is no news any more.
    pub fn sees(&self) {
        self.refresh_permission();
        self.sees_chat();
    }

    pub(crate) fn sees_chat(&self) {
        let Some(subject) = self.watched().map(Subject::Thread) else { return };
        let tag = subject.tag();
        if self.notifier.shown.borrow().iter().any(|entry| entry.subject == subject) || self.notifier.kept.borrow().iter().any(|kept| kept.tag == tag) {
            self.take_down(subject);
        }
    }

    /// Takes a message of Telegram itself, which is kept only here.
    pub(crate) fn take_service_notice(&self, update: &TlObject) {
        let Some(date) = update.int("inbox_date") else { return };
        let peer = PeerId::user(SERVICE);
        self.change(Part::CHATS, |store| store.ensure_private_chat(SERVICE));
        let mut message = Message::new(self.store.borrow().next_pending_id(peer), peer, date.into());
        message.sender = Some(peer);
        message.sender_name = self.store.borrow().peer_name(peer);
        message.body = convert::rich_text(update.str("message").unwrap_or_default(), update.vec("entities"));
        message.media = update.obj("media").and_then(|media| convert::media(media, date.into()));
        self.arrived(message);
    }

    /// Takes away what is shown about something.
    fn take_down(&self, subject: Subject) {
        self.notifier.shown.borrow_mut().retain(|entry| entry.subject != subject);
        self.take_down_tag(&subject.tag());
    }

    /// The notifications stay when another account is opened, and lead back to this one.
    pub(crate) fn leave_notifications(&self) {
        self.notifier.shown.borrow_mut().clear();
        self.notifier.banner.set_if_changed(None);
    }
}

impl Client {
    // ---- The demo workspace -----------------------------------------------------------------

    /// Lets something happen in the demo workspace after some seconds.
    pub fn demo_happens(&self, what: demo::Happening, seconds: u64) {
        let client = self.rc();
        after(Duration::from_secs(seconds), move || {
            if client.is_demo() {
                ferroui_view::batch(|| client.demo_happens_now(what));
            }
        });
    }

    fn demo_happens_now(&self, what: demo::Happening) {
        let now = time::now();
        let turn = self.turn.replace(self.turn.get() + 1);
        let message = demo::happening(&self.store.borrow(), what, turn, now);
        match what {
            demo::Happening::Reaction => {
                let Some(mine) = demo::own_message(&self.store.borrow()) else { return };
                let kind = ReactionKind::emoji(["🔥", "❤", "👏"][turn % 3]);
                self.change(Part::MESSAGES.and(Part::CHATS), |store| {
                    if let Some(chat) = store.chats.get_mut(&mine.peer) {
                        chat.unread_reactions += i32::from(!mine.new_reaction);
                    }
                    store.update_message(mine.peer, mine.id, |message| {
                        message.new_reaction = true;
                        match message.reactions.iter_mut().find(|known| known.kind == kind) {
                            Some(known) => known.count += 1,
                            None => message.reactions.push(Reaction { kind: kind.clone(), count: 1, chosen: false }),
                        }
                    })
                });
                // Another reaction of the same kind is news here.
                let from = PeerId::user(self.store.borrow().contacts[turn % 2]);
                self.forget_asked(&format!("reaction {:?} {:?} {from:?} {kind:?}", mine.peer, mine.id));
                self.tell_reaction(mine.peer, mine.id, from, &kind, now);
            }
            demo::Happening::Story => {
                let (peer, story) = demo::new_story(&self.store.borrow(), now);
                self.change(Part::ACCOUNT, |store| match store.stories.iter_mut().find(|entry| entry.peer == peer) {
                    Some(entry) => entry.stories.push(story.clone()),
                    None => store.stories.push(PeerStories { peer, stories: vec![story.clone()] }),
                });
                self.tell_story(peer, &story);
            }
            _ => {
                let Some(message) = message else { return };
                self.notifier.happened.set(Some((message.key(), message.id)));
                self.arrived(message);
                self.publish_unread();
            }
        }
    }

    /// Whether there is a message that arrived on demand and was not read.
    fn demo_last(&self) -> Option<(ThreadKey, MessageId)> {
        let last = self.notifier.happened.get().filter(|(key, id)| self.message(key.peer, *id).is_some());
        if last.is_none() {
            self.say("Let a message arrive first.");
        }
        last
    }

    /// Its author writes the last message that arrived on demand again.
    pub fn demo_edits(&self) {
        let Some((key, id)) = self.demo_last() else { return };
        let Some(known) = self.message(key.peer, id) else { return };
        let mut message = (*known.0).clone();
        message.body = RichText::plain(format!("{} (corrected)", message.body.text.trim_end_matches(" (corrected)")));
        message.edited = Some(time::now());
        self.change(Part::CHATS.and(Part::MESSAGES), |store| store.edit_message(message.clone()));
        self.news_edited(&message);
    }

    /// Its author deletes that message.
    pub fn demo_deletes(&self) {
        let Some((key, id)) = self.demo_last() else { return };
        self.change(Part::ALL, |store| store.remove_messages(key.peer, &[id]));
        self.news_deleted(Some(key.peer), &[id]);
        self.publish_unread();
    }

    /// Another device of the user reads the chat with that message.
    pub fn demo_reads(&self) {
        let Some((key, id)) = self.demo_last() else { return };
        self.read_up_to(key, id);
    }
}
