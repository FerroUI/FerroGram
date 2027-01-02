//! Notifications against a service that only writes down what it is told.

use super::*;
use crate::tests::{dialog, in_team, none, ok, refused, team, user, with_ada, Bench, ADA, ME, TEAM};
use crate::{Account, Mode};
use ferrogram_mtproto::{tl, Tl, TlValue};
use ferroui_base::platform::notifications::{
    register_app_notification_manager_impl, AppNotification, AppNotificationActivatedEventArgs, AppNotificationError,
    AppNotificationManager, IAppNotificationManagerImpl,
};
use std::collections::BTreeMap;

/// The notifications that are on the screen.
struct Board {
    setting: Cell<AppNotificationSetting>,
    there: RefCell<Vec<AppNotification>>,
    shown: Cell<usize>,
}

impl IAppNotificationManagerImpl for Board {
    fn is_supported(&self) -> bool {
        true
    }
    fn register(&self) {}
    fn show(&self, notification: &AppNotification) -> Result<(), AppNotificationError> {
        let mut there = self.there.borrow_mut();
        there.retain(|known| known.tag() != notification.tag());
        there.push(notification.clone());
        self.shown.set(self.shown.get() + 1);
        Ok(())
    }
    fn remove_by_id(&self, _: u32) {}
    fn remove_by_tag(&self, tag: &str, group: Option<&str>) {
        self.there.borrow_mut().retain(|known| known.tag() != tag || group.is_some_and(|group| known.group() != group));
    }
    fn remove_by_group(&self, group: &str) {
        self.there.borrow_mut().retain(|known| known.group() != group);
    }
    fn remove_all(&self) {
        self.there.borrow_mut().clear();
    }
    fn setting(&self) -> AppNotificationSetting {
        self.setting.get()
    }
}

impl Board {
    fn new() -> Rc<Self> {
        let board = Rc::new(Self { setting: Cell::new(AppNotificationSetting::Enabled), there: RefCell::default(), shown: Cell::new(0) });
        register_app_notification_manager_impl(board.clone());
        board
    }

    fn texts(&self) -> Vec<(String, String)> {
        self.there.borrow().iter().map(|one| (one.title().to_string(), one.body())).collect()
    }

    fn only(&self) -> AppNotification {
        let there = self.there.borrow();
        assert_eq!(there.len(), 1, "{:?}", there.iter().map(|one| one.tag().to_string()).collect::<Vec<_>>());
        there[0].clone()
    }

    /// Chooses a button of the only notification, or the notification itself.
    fn press(&self, button: Option<&str>, answer: &str) {
        let one = self.only();
        let arguments = match button {
            Some(content) => one.buttons().iter().find(|known| known.content() == content).expect(content).argument_string(),
            None => one.argument_string(),
        };
        let input = BTreeMap::from([(show::ANSWER.to_string(), answer.to_string())]);
        AppNotificationManager::raise_notification_invoked(&AppNotificationActivatedEventArgs::new(arguments, input));
    }
}

fn said(title: &str, text: &str) -> (String, String) {
    (title.into(), text.into())
}

/// A message that was written just now.
fn news(id: i32, peer: Tl, from: i64, text: &str) -> Tl {
    tl("message")
        .flag("out", from == ME)
        .arg("id", id)
        .arg("peer_id", peer)
        .arg("from_id", tl("peerUser").arg("user_id", from))
        .arg("date", time::now() as i32)
        .arg("message", text)
}

struct Scene {
    bench: Bench,
    board: Rc<Board>,
    opened: Rc<RefCell<Vec<Target>>>,
    pts: Cell<i32>,
}

impl Scene {
    /// The account of the other tests, with its window behind others.
    fn new() -> Self {
        let board = Board::new();
        let scene = Self { bench: Bench::live(), board, opened: Rc::default(), pts: Cell::new(10) };
        scene.bench.host.away.set(true);
        scene.follow();
        scene
    }

    fn follow(&self) {
        let opened = self.opened.clone();
        self.bench.client.start_notifications();
        self.bench.client.on_notification(move |target| opened.borrow_mut().push(target));
    }

    fn update(&self, update: Tl) {
        let update = tl("updateShort").arg("update", update).arg("date", 1);
        self.bench.client.apply_updates(&TlValue::Object(update.into_object()));
    }

    /// The next change of the account in its order.
    fn next(&self, name: &'static str) -> Tl {
        self.pts.set(self.pts.get() + 1);
        tl(name).arg("pts", self.pts.get()).arg("pts_count", 1)
    }

    fn writes(&self, id: i32, text: &str) {
        self.update(self.next("updateNewMessage").arg("message", news(id, with_ada(), ADA, text)));
    }

    fn writes_in_team(&self, message: Tl) {
        // Without numbers of its own it is applied as it comes.
        self.update(tl("updateNewChannelMessage").arg("message", message));
    }

    fn wait(&self) {
        for _ in 0..3 {
            self.bench.run_timers();
        }
    }

    fn set_team(&self, change: impl FnOnce(&mut Chat)) {
        change(self.bench.client.store.borrow_mut().chats.get_mut(&PeerId::channel(TEAM)).expect("the team"));
    }
}

#[test]
fn a_chat_has_one_notification() {
    let scene = Scene::new();
    scene.writes(6, "Are you there?");
    assert!(scene.board.texts().is_empty(), "what comes together is shown together");
    scene.writes(7, "Hello?");
    scene.wait();
    assert_eq!(scene.board.texts(), [said("Ada (2 messages)", "Are you there?\nHello?")]);
    assert_eq!((scene.board.shown.get(), scene.bench.host.played.get()), (1, 1));
    scene.writes(8, "I am here");
    scene.wait();
    assert_eq!(scene.board.texts(), [said("Ada (3 messages)", "Are you there?\nHello?\nI am here")]);
    assert_eq!(scene.board.shown.get(), 2);
    let one = scene.board.only();
    assert!(one.time_stamp().is_some() && one.is_audio_muted(), "the window plays the sound");
    let buttons: Vec<String> = one.buttons().iter().map(|button| button.content().to_string()).collect();
    assert_eq!(buttons, ["Reply", "Mark as read", "Mute for 1 hour"]);
    scene.writes_in_team(news(8, in_team(), ADA, "Lunch?"));
    scene.wait();
    assert_eq!(scene.board.texts()[1], said("Team", "Ada: Lunch?"));
}

#[test]
fn what_is_read_elsewhere_goes_away() {
    let scene = Scene::new();
    scene.writes(6, "one");
    scene.writes(7, "two");
    scene.wait();
    let read = |max: i32, rest: i32| scene.next("updateReadHistoryInbox").arg("peer", with_ada()).arg("max_id", max).arg("still_unread_count", rest);
    scene.update(read(6, 1));
    assert_eq!(scene.board.texts(), [said("Ada", "two")]);
    assert!(scene.board.only().suppress_display(), "nobody has to look up for it");
    scene.update(read(7, 0));
    assert!(scene.board.texts().is_empty());
    assert!(!scene.bench.host.kept.borrow()[KEY].contains("chat."), "nothing is remembered");
}

#[test]
fn what_is_read_before_it_is_shown_never_comes() {
    let scene = Scene::new();
    scene.writes(6, "one");
    scene.bench.client.read_up_to(ThreadKey::chat(PeerId::user(ADA)), MessageId::server(6));
    scene.wait();
    assert_eq!(scene.board.shown.get(), 0);
}

#[test]
fn a_notification_follows_its_message() {
    let scene = Scene::new();
    scene.writes(6, "Tomorow");
    scene.writes(7, "At nine");
    scene.wait();
    let sounds = scene.bench.host.played.get();
    scene.update(scene.next("updateEditMessage").arg("message", news(6, with_ada(), ADA, "Tomorrow")));
    assert_eq!(scene.board.texts(), [said("Ada (2 messages)", "Tomorrow\nAt nine")]);
    let delete = |id: i32| scene.next("updateDeleteMessages").arg("messages", vec![id]);
    scene.update(delete(7));
    assert_eq!(scene.board.texts(), [said("Ada", "Tomorrow")]);
    assert!(scene.board.only().argument_string().contains("message=6000"), "{}", scene.board.only().argument_string());
    scene.update(delete(6));
    assert!(scene.board.texts().is_empty());
    assert_eq!(scene.bench.host.played.get(), sounds);
}

#[test]
fn muted_and_silent_chats() {
    let scene = Scene::new();
    let client = &scene.bench.client;
    client.mute(PeerId::channel(TEAM), FOREVER);
    scene.writes_in_team(news(8, in_team(), ADA, "Lunch?"));
    scene.wait();
    assert!(scene.board.texts().is_empty());
    scene.writes_in_team(news(9, in_team(), ADA, "@me Lunch?").flag("mentioned", true));
    scene.wait();
    assert_eq!(scene.board.texts(), [said("Team", "Ada mentioned you: Lunch?".replace("Lunch", "@me Lunch").as_str())]);
    let sounds = scene.bench.host.played.get();
    scene.update(scene.next("updateNewMessage").arg("message", news(6, with_ada(), ADA, "Good night").flag("silent", true)));
    scene.wait();
    assert_eq!(scene.board.texts().len(), 2);
    assert_eq!(scene.bench.host.played.get(), sounds);
    scene.update(scene.next("updateNewMessage").arg("message", news(7, with_ada(), ME, "Good night")));
    scene.wait();
    assert_eq!(scene.board.texts()[1], said("Ada", "Good night"), "not for what the user writes elsewhere");
}

#[test]
fn a_muted_topic_is_asked_for_first() {
    let scene = Scene::new();
    scene.set_team(|team| team.forum = true);
    let in_topic = |id: i32, topic: i32| {
        let reply = tl("messageReplyHeader").flag("forum_topic", true).arg("reply_to_msg_id", topic);
        news(id, in_team(), ADA, "Lunch?").arg("reply_to", reply)
    };
    let topic = |id: i32, title: &str, settings: Tl| {
        tl("forumTopic")
            .arg("id", id)
            .arg("date", 1)
            .arg("peer", in_team())
            .arg("title", title)
            .arg("icon_color", 0)
            .arg("top_message", 7)
            .arg("read_inbox_max_id", 7)
            .arg("read_outbox_max_id", 0)
            .arg("unread_count", 1)
            .arg("unread_mentions_count", 0)
            .arg("unread_reactions_count", 0)
            .arg("from_id", with_ada())
            .arg("notify_settings", settings)
    };
    let answer = |topic: Tl| {
        ok(tl("messages.forumTopics").arg("count", 1).arg("topics", vec![topic]).arg("messages", none()).arg("chats", none()).arg("users", none()).arg("pts", 1))
    };
    scene.writes_in_team(in_topic(8, 2));
    scene.bench.answer("messages.getForumTopicsByID", answer(topic(2, "Food", tl("peerNotifySettings").arg("mute_until", i32::MAX))));
    scene.wait();
    assert!(scene.board.texts().is_empty(), "the topic is muted");
    scene.writes_in_team(in_topic(9, 3));
    scene.bench.answer("messages.getForumTopicsByID", answer(topic(3, "Trips", tl("peerNotifySettings"))));
    scene.wait();
    assert_eq!(scene.board.texts(), [said("Trips (Team)", "Ada: Lunch?")]);
    scene.writes_in_team(in_topic(10, 3));
    scene.wait();
    assert_eq!(scene.board.texts().len(), 1, "each topic has one");
    scene.board.press(Some("Mute for 1 hour"), "");
    assert!(scene.board.texts().is_empty());
    let key = ThreadKey { peer: PeerId::channel(TEAM), topic: Some(3) };
    let store = scene.bench.client.store.borrow();
    assert!(store.is_muted_in(key, time::now()) && !store.chats[&key.peer].is_muted(time::now()));
}

#[test]
fn the_buttons_do_what_they_say() {
    let scene = Scene::new();
    let client = &scene.bench.client;
    let ada = PeerId::user(ADA);
    scene.writes(6, "one");
    scene.wait();
    scene.board.press(None, "");
    assert_eq!(*scene.opened.borrow(), [Target::Message(ThreadKey::chat(ada), MessageId::server(6))]);
    assert!(scene.board.texts().is_empty());

    scene.writes(7, "two");
    scene.wait();
    scene.board.press(Some("Mark as read"), "");
    assert_eq!(client.store.borrow().chats[&ada].unread, 0);
    assert!(scene.bench.open_calls().contains(&"messages.readHistory"));

    scene.writes(8, "three");
    scene.wait();
    scene.board.press(Some("Reply"), " On my way ");
    assert!(scene.bench.open_calls().contains(&"messages.sendMessage"));
    assert!(scene.board.texts().is_empty());

    scene.writes(9, "four");
    scene.wait();
    scene.board.press(Some("Reply"), " ");
    assert_eq!(scene.opened.borrow().len(), 2, "without words the chat is opened");

    scene.writes(10, "five");
    scene.wait();
    scene.board.press(Some("Mute for 1 hour"), "");
    let until = client.store.borrow().chats[&ada].muted_until;
    assert!((3590..=3600).contains(&(until - time::now())), "{until}");
}

#[test]
fn a_click_waits_for_the_account() {
    let board = Board::new();
    let bench = Bench::new(true);
    bench.client.accounts.set(crate::Accounts {
        active: 0,
        list: vec![Account { slot: 0, id: ME, name: "Me".into(), phone: String::new() }],
    });
    let scene = Scene { bench, board, opened: Rc::default(), pts: Cell::new(10) };
    scene.follow();
    let target = Target::Message(ThreadKey::chat(PeerId::user(ADA)), MessageId::server(5));
    let arguments: Vec<String> = Activation::new(ME, target).arguments("open").iter().map(|(name, value)| format!("{name}={value}")).collect();
    AppNotificationManager::raise_notification_invoked(&AppNotificationActivatedEventArgs::new(arguments.join(";"), BTreeMap::new()));
    let client = &scene.bench.client;
    client.start_live();
    client.catch_up();
    assert!(scene.opened.borrow().is_empty());
    let list = tl("messages.dialogs")
        .arg("dialogs", vec![dialog(with_ada(), 5, 1)])
        .arg("messages", none())
        .arg("chats", vec![team()])
        .arg("users", vec![user(ME, "Me"), user(ADA, "Ada")]);
    scene.bench.answer("messages.getDialogs", ok(list));
    assert_eq!(*scene.opened.borrow(), [target]);
}

#[test]
fn an_address_that_somebody_wrote_only_opens_the_chat() {
    let scene = Scene::new();
    let client = &scene.bench.client;
    let target = Target::Message(ThreadKey::chat(PeerId::user(ADA)), MessageId::server(5));
    let press = |arguments: Vec<(&str, String)>| {
        let arguments: Vec<String> = arguments.iter().map(|(name, value)| format!("{name}={value}")).collect();
        AppNotificationManager::raise_notification_invoked(&AppNotificationActivatedEventArgs::new(arguments.join(";"), BTreeMap::new()));
    };
    let muted = || client.store.borrow().chats[&PeerId::user(ADA)].muted_until;
    let before = muted();
    let own = Activation::new(ME, target).arguments("mute");
    let strange = |secret: Option<&str>| {
        own.iter().filter(|(name, _)| *name != "secret").cloned().chain(secret.map(|secret| ("secret", secret.to_string()))).collect::<Vec<_>>()
    };
    press(strange(None));
    press(strange(Some("")));
    press(strange(Some("0123456789abcdef")));
    assert_eq!((muted(), scene.opened.borrow().len()), (before, 3));
    press(own.clone());
    assert!(muted() > time::now(), "the button of the own notification works");
    assert_eq!(scene.opened.borrow().len(), 3);
}

#[test]
fn a_click_on_the_demo_opens_it_again() {
    let board = Board::new();
    let scene = Scene { bench: Bench::new(false), board, opened: Rc::default(), pts: Cell::new(0) };
    scene.follow();
    let target = Target::Message(ThreadKey::chat(demo::DEMO_TEAM), MessageId::server(5));
    let arguments: Vec<String> =
        Activation::new(actions::DEMO, target).arguments("open").iter().map(|(name, value)| format!("{name}={value}")).collect();
    let click = || AppNotificationManager::raise_notification_invoked(&AppNotificationActivatedEventArgs::new(arguments.join(";"), BTreeMap::new()));
    click();
    assert_eq!(scene.bench.client.mode.get_untracked(), Mode::Demo);
    assert_eq!(*scene.opened.borrow(), [target]);
}

#[test]
fn notifications_of_an_earlier_run_go_when_they_are_read() {
    let scene = Scene::new();
    scene.writes(6, "one");
    scene.wait();
    let kept = scene.bench.host.kept.borrow()[KEY].clone();
    let there = scene.board.only();
    // The application starts again, and the notification is still there.
    let next = Scene::new();
    next.board.there.borrow_mut().push(there);
    *next.bench.client.notifier.kept.borrow_mut() = serde_json::from_str(&kept).expect("what was kept");
    next.update(next.next("updateNewMessage").arg("message", news(6, with_ada(), ADA, "one").arg("edit_date", 1)));
    next.bench.client.read_up_to(ThreadKey::chat(PeerId::user(ADA)), MessageId::server(6));
    assert!(next.board.texts().is_empty());
    assert!(next.bench.client.notifier.kept.borrow().is_empty());
}

#[test]
fn a_window_in_front_tells_it_itself() {
    let scene = Scene::new();
    let client = &scene.bench.client;
    let banner = || client.banner().get_untracked();
    scene.bench.host.away.set(false);
    client.set_active(Some(ThreadKey::chat(PeerId::user(ADA))));
    scene.writes(6, "one");
    assert_eq!(banner(), None, "the chat is open");
    assert_eq!(scene.bench.host.played.get(), 0);
    scene.writes_in_team(news(8, in_team(), ADA, "Lunch?"));
    let shown = banner().expect("a banner");
    assert_eq!((shown.title.as_str(), shown.text.as_str(), shown.face), ("Team", "Ada: Lunch?", PeerId::user(ADA)));
    assert_eq!((scene.board.shown.get(), scene.bench.host.played.get()), (0, 1));
    client.use_banner(&shown);
    assert_eq!(banner(), None);
    assert_eq!(*scene.opened.borrow(), [Target::Message(ThreadKey::chat(PeerId::channel(TEAM)), MessageId::server(8))]);

    client.set(|settings| settings.in_app_text = false);
    scene.writes_in_team(news(9, in_team(), ADA, "Lunch?"));
    assert_eq!(banner().expect("a banner").text, "Ada: New message");
    scene.update(tl("updateDeleteChannelMessages").arg("channel_id", TEAM).arg("messages", vec![9]));
    assert_eq!(banner(), None, "the message is gone");

    // Its time begins when it is on the screen, and is not the time of the next one.
    scene.writes_in_team(news(10, in_team(), ADA, "Lunch?"));
    let first = banner().expect("a banner");
    scene.wait();
    assert_eq!(banner(), Some(first.clone()), "not drawn yet");
    client.banner_is_drawn(first.id);
    scene.writes_in_team(news(11, in_team(), ADA, "Or dinner?"));
    let second = banner().expect("a banner");
    scene.wait();
    assert_eq!(banner(), Some(second.clone()), "the newer one stays");
    client.banner_is_drawn(second.id);
    scene.wait();
    assert_eq!(banner(), None);

    client.set(|settings| settings.in_app_banners = false);
    scene.writes_in_team(news(12, in_team(), ADA, "Lunch?"));
    assert_eq!(banner(), None);
}

#[test]
fn opening_a_chat_takes_its_notification_away() {
    let scene = Scene::new();
    let client = &scene.bench.client;
    client.set_active(Some(ThreadKey::chat(PeerId::user(ADA))));
    scene.writes(6, "one");
    scene.wait();
    assert_eq!(scene.board.texts().len(), 1, "the window is behind others");
    scene.bench.host.away.set(false);
    client.sees();
    assert!(scene.board.texts().is_empty());
}

#[test]
fn the_device_decides_what_may_be_seen() {
    let scene = Scene::new();
    let client = &scene.bench.client;
    client.set(|settings| settings.notification_text = false);
    scene.writes(6, "secret");
    scene.wait();
    assert_eq!(scene.board.texts(), [said("Ada", "New message")]);
    client.set(|settings| settings.notification_names = false);
    scene.writes(7, "secret");
    scene.wait();
    assert_eq!(scene.board.texts(), [said("FerroGram", "You have 2 new messages")]);
    let one = scene.board.only();
    assert!(one.buttons().is_empty() && one.app_logo_override().is_none());
    client.set(|settings| settings.notifications = false);
    let shown = scene.board.shown.get();
    scene.writes(8, "secret");
    scene.wait();
    assert_eq!(scene.board.shown.get(), shown);
    client.set(|settings| settings.notifications = true);
    scene.board.setting.set(AppNotificationSetting::DisabledForApplication);
    scene.writes(9, "secret");
    scene.wait();
    assert_eq!(scene.board.shown.get(), shown);
    assert_eq!(client.permission().get_untracked(), Permission::Blocked);
}

#[test]
fn a_reaction_is_told_once() {
    let scene = Scene::new();
    scene.bench.client.store.borrow_mut().users.get_mut(&ADA).expect("Ada").is_contact = true;
    scene.bench.open(PeerId::user(ADA), vec![news(4, with_ada(), ME, "On it")]);
    let reacted = |unread: bool| {
        let one = tl("messagePeerReaction").flag("unread", unread).arg("peer_id", with_ada()).arg("date", time::now() as i32).arg("reaction", tl("reactionEmoji").arg("emoticon", "🔥"));
        let all = tl("messageReactions")
            .arg("results", vec![tl("reactionCount").arg("reaction", tl("reactionEmoji").arg("emoticon", "🔥")).arg("count", 1)])
            .arg("recent_reactions", vec![one]);
        tl("updateMessageReactions").arg("peer", with_ada()).arg("msg_id", 4).arg("reactions", all)
    };
    scene.update(reacted(true));
    scene.update(reacted(true));
    scene.wait();
    assert_eq!(scene.board.texts(), [said("Ada", "Reacted 🔥 to “On it”")]);
    assert_eq!(scene.board.shown.get(), 1);
    scene.writes(6, "And now?");
    assert_eq!(scene.board.texts().len(), 1, "the message itself is read, and the reaction is not");
    scene.update(reacted(false));
    assert!(scene.board.texts().is_empty(), "it was seen");
}

#[test]
fn stories_go_by_their_settings() {
    let scene = Scene::new();
    let story = |id: i32| {
        let item = tl("storyItem")
            .arg("id", id)
            .arg("date", time::now() as i32)
            .arg("expire_date", time::now() as i32 + 86_400)
            .arg("media", tl("messageMediaUnsupported"));
        tl("updateStory").arg("peer", with_ada()).arg("story", item)
    };
    scene.update(story(1));
    scene.wait();
    assert!(scene.board.texts().is_empty(), "nobody asked for them");
    let top = tl("topPeerCategoryPeers")
        .arg("category", tl("topPeerCategoryCorrespondents"))
        .arg("count", 1)
        .arg("peers", vec![tl("topPeer").arg("peer", with_ada()).arg("rating", 1.0)]);
    scene.bench.answer("contacts.getTopPeers", ok(tl("contacts.topPeers").arg("categories", vec![top]).arg("chats", none()).arg("users", none())));
    scene.update(story(2));
    scene.update(story(2));
    scene.wait();
    assert_eq!((scene.board.texts(), scene.board.shown.get()), (vec![said("Ada", "Posted a story")], 1));
    let reaction = tl("reactionEmoji").arg("emoticon", "❤");
    scene.bench.client.store.borrow_mut().users.get_mut(&ADA).expect("Ada").is_contact = true;
    scene.update(tl("updateNewStoryReaction").arg("story_id", 5).arg("peer", with_ada()).arg("reaction", reaction));
    scene.wait();
    assert_eq!(scene.board.texts()[1], said("Ada", "Reacted ❤ to your story"));
}

#[test]
fn settings_come_from_the_account_and_go_back() {
    let scene = Scene::new();
    let client = &scene.bench.client;
    let settings = |place| client.store.borrow().notify_at(place);
    let peer = NotifyPlace::Chat(PeerId::user(ADA));
    let full = tl("peerNotifySettings")
        .arg("show_previews", false)
        .arg("silent", true)
        .arg("mute_until", i32::MAX)
        .arg("ios_sound", tl("notificationSoundNone"))
        .arg("other_sound", tl("notificationSoundRingtone").arg("id", 7i64))
        .arg("stories_muted", false)
        .arg("stories_hide_sender", true)
        .arg("stories_other_sound", tl("notificationSoundDefault"));
    let expected = NotifySettings {
        muted_until: Some(FOREVER),
        preview: Some(false),
        silent: Some(true),
        tone: Some(Tone::Ringtone(7)),
        stories_muted: Some(false),
        stories_hidden: Some(true),
        stories_tone: Some(Tone::Default),
    };
    scene.update(tl("updateNotifySettings").arg("peer", tl("notifyPeer").arg("peer", with_ada())).arg("notify_settings", full.clone()));
    assert_eq!(settings(peer), expected);
    for (name, scope) in [("notifyUsers", NotifyScope::Private), ("notifyChats", NotifyScope::Groups), ("notifyBroadcasts", NotifyScope::Channels)] {
        scene.update(tl("updateNotifySettings").arg("peer", tl(name)).arg("notify_settings", full.clone()));
        assert_eq!(settings(NotifyPlace::Scope(scope)), expected);
    }
    assert!(client.store.borrow().chats[&PeerId::channel(TEAM)].is_muted(time::now()));

    // To let one chat sound in spite of the others it says so itself.
    client.mute(PeerId::channel(TEAM), 0);
    assert_eq!(settings(NotifyPlace::Chat(PeerId::channel(TEAM))).muted_until, Some(0));
    client.mute_at(NotifyPlace::Scope(NotifyScope::Groups), 0);
    client.mute(PeerId::channel(TEAM), 0);
    assert_eq!(settings(NotifyPlace::Chat(PeerId::channel(TEAM))).muted_until, None, "like all others");

    for _ in 0..3 {
        scene.bench.answer("account.updateNotifySettings", ok(tl("boolTrue")));
    }
    client.change_notify(peer, |settings| settings.preview = None);
    assert_eq!(settings(peer).preview, None);
    scene.bench.answer("account.updateNotifySettings", refused(400, "PEER_ID_INVALID"));
    assert_eq!(settings(peer), expected, "the server refused");
}

#[test]
fn every_setting_is_a_call_the_server_knows() {
    let scene = Scene::new();
    let client = &scene.bench.client;
    let team = PeerId::channel(TEAM);
    let all = NotifySettings {
        muted_until: Some(FOREVER),
        preview: Some(true),
        silent: Some(false),
        tone: Some(Tone::Elsewhere { title: "Chime".into(), data: "chime".into() }),
        stories_muted: Some(true),
        stories_hidden: Some(false),
        stories_tone: Some(Tone::None),
    };
    for place in [NotifyPlace::Scope(NotifyScope::Private), NotifyPlace::Scope(NotifyScope::Groups), NotifyPlace::Scope(NotifyScope::Channels), NotifyPlace::Chat(team), NotifyPlace::Topic(team, 3)] {
        client.set_notify(place, all.clone());
        client.set_notify(place, NotifySettings::default());
    }
    for (messages, stories) in [(ReactionsFrom::Nobody, ReactionsFrom::Everyone), (ReactionsFrom::Contacts, ReactionsFrom::Nobody)] {
        client.set_reaction_settings(ReactionSettings { messages, stories, preview: false, tone: Tone::Ringtone(3) });
    }
    client.set_contact_joined(false);
    client.load_notify_details();
    client.reset_notify();
    let document = tl("document")
        .arg("id", 5i64)
        .arg("access_hash", 6i64)
        .arg("file_reference", vec![1u8])
        .arg("date", 1)
        .arg("mime_type", "audio/ogg")
        .arg("size", 10i64)
        .arg("dc_id", 2)
        .arg("attributes", none());
    scene.bench.answer("account.getSavedRingtones", ok(tl("account.savedRingtones").arg("hash", 1i64).arg("ringtones", vec![document])));
    assert_eq!(client.store.borrow().notify.ringtones.len(), 1);
    client.remove_ringtone(5);
    assert!(client.store.borrow().notify.ringtones.is_empty());
    assert_eq!(client.notice.get_untracked(), None);
    let calls = scene.bench.open_calls();
    for name in [
        "account.getNotifySettings",
        "account.getReactionsNotifySettings",
        "account.getContactSignUpNotification",
        "contacts.getTopPeers",
        "account.getNotifyExceptions",
        "account.updateNotifySettings",
        "account.setReactionsNotifySettings",
        "account.setContactSignUpNotification",
        "account.resetNotifySettings",
        "account.saveRingtone",
    ] {
        assert!(calls.contains(&name), "{name} is not among {calls:?}");
    }
}

#[test]
fn a_sound_has_to_be_small() {
    let scene = Scene::new();
    let client = &scene.bench.client;
    let file = |mime: &str, bytes: usize, duration: f64| crate::host::PickedFile {
        name: "tone".into(),
        mime: mime.into(),
        bytes: vec![0u8; bytes].into(),
        width: 0,
        height: 0,
        duration,
    };
    for wrong in [file("audio/wav", 10, 1.0), file("audio/ogg", TONE_BYTES + 1, 1.0), file("audio/mpeg", 10, 20.0)] {
        client.add_ringtone(wrong);
        assert!(client.notice.get_untracked().is_some_and(|notice| notice.error));
        client.notice.set(None);
    }
    client.add_ringtone(file("audio/mpeg", 10, 1.0));
    assert!(scene.bench.open_calls().contains(&"upload.saveFilePart"));
}

#[test]
fn a_message_of_telegram_is_kept_and_told() {
    let scene = Scene::new();
    let notice = tl("updateServiceNotification")
        .arg("inbox_date", time::now() as i32)
        .arg("type", "ANNOUNCEMENT")
        .arg("message", "New terms")
        .arg("media", tl("messageMediaEmpty"))
        .arg("entities", none());
    scene.update(notice);
    scene.wait();
    assert_eq!(scene.board.only().body(), "New terms");
    let store = scene.bench.client.store.borrow();
    assert!(store.chats[&PeerId::user(777_000)].top_message.is_some());
}

#[test]
fn the_title_and_the_icon_count() {
    let scene = Scene::new();
    let client = &scene.bench.client;
    assert_eq!(scene.bench.host.unread.get(), 1);
    scene.writes(6, "one");
    assert_eq!(scene.bench.host.unread.get(), 2);
    client.set(|settings| settings.badge_chats = true);
    assert_eq!(scene.bench.host.unread.get(), 1);
    client.mute(PeerId::user(ADA), FOREVER);
    assert_eq!(scene.bench.host.unread.get(), 0);
    client.set(|settings| settings.badge_muted = true);
    assert_eq!(scene.bench.host.unread.get(), 1);
}

#[test]
fn signing_out_takes_everything_away() {
    let scene = Scene::new();
    scene.writes(6, "one");
    scene.wait();
    assert_eq!(scene.board.texts().len(), 1);
    scene.bench.client.forget_account();
    assert!(scene.board.texts().is_empty());
    assert_eq!(scene.bench.host.unread.get(), 0);
}

#[test]
fn the_demo_lets_everything_happen() {
    let board = Board::new();
    let scene = Scene { bench: Bench::new(false), board, opened: Rc::default(), pts: Cell::new(0) };
    scene.bench.host.away.set(true);
    scene.follow();
    let client = &scene.bench.client;
    client.open_demo();
    client.demo_edits();
    assert!(client.notice.get_untracked().is_some(), "nothing has arrived yet");
    let happens = |what| {
        client.demo_happens(what, 5);
        scene.bench.run_timers();
        scene.wait();
    };
    happens(demo::Happening::Message);
    assert_eq!(scene.board.texts(), [said("Maya Chen", "Are you coming on Saturday?")]);
    client.demo_edits();
    assert_eq!(scene.board.texts(), [said("Maya Chen", "Are you coming on Saturday? (corrected)")]);
    client.demo_deletes();
    assert!(scene.board.texts().is_empty());
    happens(demo::Happening::Picture);
    assert!(scene.board.only().hero_image().is_some());
    client.demo_reads();
    assert!(scene.board.texts().is_empty());
    for (count, what) in [demo::Happening::Mention, demo::Happening::Reaction, demo::Happening::Story].into_iter().enumerate() {
        happens(what);
        assert_eq!(scene.board.texts().len(), count + 1, "{what:?}: {:?}", scene.board.texts());
    }
}
