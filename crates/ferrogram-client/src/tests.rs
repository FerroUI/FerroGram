//! The client against a server that is played by the test.

use crate::host::{set_host, set_timer, Host};
use crate::{Client, FileState, GroupSwitch, InviteRules, LoginStep, Mode, SendOptions, Unseen, WebApp, WebAppDoor, WebAppPage};
use ferrogram_core::*;
use ferrogram_mtproto::{tl, MtProtoSession, RpcError, Tl, TlValue};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::time::Duration;

#[derive(Default)]
pub(crate) struct TestHost {
    pub kept: RefCell<HashMap<String, String>>,
    opened: RefCell<Vec<String>>,
    /// The window is not in front.
    pub away: Cell<bool>,
    /// How often a sound was played.
    pub played: Cell<usize>,
    pub unread: Cell<i32>,
}

impl Host for TestHost {
    fn socket_open(&self, _: u64, _: i32, _: crate::host::SocketEvents) {}
    fn load(&self, key: &str) -> Option<String> {
        self.kept.borrow().get(key).cloned()
    }
    fn save(&self, key: &str, value: &str) {
        self.kept.borrow_mut().insert(key.into(), value.into());
    }
    fn remove(&self, key: &str) {
        self.kept.borrow_mut().remove(key);
    }
    fn open_url(&self, url: &str) {
        self.opened.borrow_mut().push(url.into());
    }
    fn is_visible(&self) -> bool {
        !self.away.get()
    }
    fn plays_tones(&self) -> bool {
        true
    }
    fn play_tone(&self, _: Option<(Rc<[u8]>, &str)>) {
        self.played.set(self.played.get() + 1);
    }
    fn set_unread(&self, count: i32) {
        self.unread.set(count);
    }
    fn notice_address(&self, name: &str, mime: &str, _: &[u8]) -> Option<String> {
        Some(format!("memory:{name}:{mime}"))
    }
}

type Timers = Rc<RefCell<VecDeque<Box<dyn FnOnce()>>>>;

pub(crate) struct Bench {
    pub client: Rc<Client>,
    timers: Timers,
    pub host: Rc<TestHost>,
}

pub(crate) const ME: i64 = 100;
pub(crate) const ADA: i64 = 200;
pub(crate) const TEAM: i64 = 300;

pub(crate) fn ok(value: Tl) -> crate::net::Answer {
    Ok(TlValue::Object(value.into_object()))
}

pub(crate) fn refused(code: i32, message: &str) -> crate::net::Answer {
    Err(RpcError { code, message: message.into() })
}

pub(crate) fn user(id: i64, name: &str) -> Tl {
    tl("user").arg("id", id).arg("access_hash", id + 1).arg("first_name", name).flag("self", id == ME)
}

pub(crate) fn team() -> Tl {
    tl("channel")
        .flag("megagroup", true)
        .arg("id", TEAM)
        .arg("access_hash", 9i64)
        .arg("title", "Team")
        .arg("photo", tl("chatPhotoEmpty"))
        .arg("date", 1)
}

fn team_without_me() -> Tl {
    team().flag("left", true)
}

pub(crate) fn message(id: i32, peer: Tl, from: i64, text: &str) -> Tl {
    tl("message")
        .flag("out", from == ME)
        .arg("id", id)
        .arg("peer_id", peer)
        .arg("from_id", tl("peerUser").arg("user_id", from))
        .arg("date", 1000 + id)
        .arg("message", text)
}

pub(crate) fn with_ada() -> Tl {
    tl("peerUser").arg("user_id", ADA)
}

pub(crate) fn in_team() -> Tl {
    tl("peerChannel").arg("channel_id", TEAM)
}

pub(crate) fn dialog(peer: Tl, top: i32, unread: i32) -> Tl {
    tl("dialog")
        .arg("peer", peer)
        .arg("top_message", top)
        .arg("read_inbox_max_id", top - unread)
        .arg("read_outbox_max_id", 0)
        .arg("unread_count", unread)
        .arg("unread_mentions_count", 0)
        .arg("unread_reactions_count", 0)
        .arg("notify_settings", tl("peerNotifySettings"))
}

pub(crate) fn none() -> Vec<Tl> {
    Vec::new()
}

impl Bench {
    pub(crate) fn new(signed_in: bool) -> Self {
        let host = Rc::new(TestHost::default());
        set_host(host.clone());
        let timers: Timers = Rc::default();
        let queue = timers.clone();
        set_timer(Some(Rc::new(move |_: Duration, action| queue.borrow_mut().push_back(action))));
        let client = Client::new();
        let mut session = MtProtoSession::new(1, "0123456789abcdef0123456789abcdef");
        session.authorized = signed_in;
        session.user_id = signed_in.then_some(ME);
        session.user_name = signed_in.then(|| "Me".to_string());
        *client.net.session.borrow_mut() = session;
        Self { client, timers, host }
    }

    /// What is written down on the device.
    pub(crate) fn kept(&self, name: &str) -> Option<String> {
        self.host.kept.borrow().get(name).cloned()
    }

    /// An account with two chats: Ada with one unread message, and a team.
    pub(crate) fn live() -> Self {
        let bench = Self::new(true);
        bench.client.start_live();
        bench.client.catch_up();
        bench.answer(
            "updates.getState",
            ok(tl("updates.state").arg("pts", 10).arg("qts", 0).arg("date", 1).arg("seq", 0).arg("unread_count", 1)),
        );
        let list = tl("messages.dialogs")
            .arg("dialogs", vec![dialog(with_ada(), 5, 1), dialog(in_team(), 7, 0).arg("pts", 50)])
            .arg("messages", vec![message(5, with_ada(), ADA, "Hello"), message(7, in_team(), ADA, "News")])
            .arg("chats", vec![team()])
            .arg("users", vec![user(ME, "Me"), user(ADA, "Ada")]);
        bench.answer("messages.getDialogs", ok(list));
        bench
    }

    pub(crate) fn answer(&self, name: &str, answer: crate::net::Answer) {
        self.client.net.answer_call(name, answer);
    }

    /// The last call of a function, with its arguments.
    pub(crate) fn asked(&self, name: &str) -> ferrogram_mtproto::TlObject {
        self.client.net.asked(name)
    }

    pub(crate) fn run_timers(&self) {
        let due: Vec<_> = self.timers.borrow_mut().drain(..).collect();
        for action in due {
            action();
        }
    }

    pub(crate) fn open_calls(&self) -> Vec<&'static str> {
        self.client.net.open_calls()
    }

    pub(crate) fn texts(&self, key: ThreadKey) -> Vec<String> {
        let store = self.client.store.borrow();
        store.thread(key).map(|t| t.messages.values().map(|m| m.body.text.clone()).collect()).unwrap_or_default()
    }

    pub(crate) fn open(&self, peer: PeerId, messages: Vec<Tl>) -> ThreadKey {
        let key = ThreadKey::chat(peer);
        self.client.open(key);
        let page =
            tl("messages.messages").arg("messages", messages).arg("topics", none()).arg("chats", none()).arg("users", none());
        self.answer("messages.getHistory", ok(page));
        key
    }
}

#[test]
fn a_phone_number_leads_to_the_code_and_the_password() {
    let bench = Bench::new(false);
    bench.client.begin_login();
    bench.client.choose_login(LoginStep::Phone);
    bench.client.send_phone("12");
    assert!(!bench.client.login.get_untracked().error.is_empty());
    bench.client.send_phone("+48 600 100 200");
    assert!(bench.client.login.get_untracked().busy);
    let sent = tl("auth.sentCode")
        .arg("type", tl("auth.sentCodeTypeApp").arg("length", 5))
        .arg("phone_code_hash", "hash")
        .arg("timeout", 60);
    bench.answer("auth.sendCode", ok(sent));
    let step = bench.client.login.get_untracked().step;
    assert!(matches!(step, LoginStep::Code { length: 5, ref phone, .. } if phone == "+48600100200"), "{step:?}");
    bench.client.submit_code("11111");
    bench.answer("auth.signIn", refused(400, "PHONE_CODE_INVALID"));
    assert!(bench.client.login.get_untracked().error.contains("wrong"));
    bench.client.submit_code("22222");
    bench.answer("auth.signIn", refused(401, "SESSION_PASSWORD_NEEDED"));
    let password = tl("account.password")
        .flag("has_recovery", true)
        .arg("hint", "the usual")
        .arg("new_algo", tl("passwordKdfAlgoUnknown"))
        .arg("new_secure_algo", tl("securePasswordKdfAlgoUnknown"))
        .arg("secure_random", vec![0u8]);
    bench.answer("account.getPassword", ok(password));
    let step = bench.client.login.get_untracked().step;
    assert_eq!(LoginStep::Password { hint: "the usual".into(), can_recover: true }, step);
}

#[test]
fn signing_in_opens_the_account() {
    let bench = Bench::new(false);
    bench.client.begin_login();
    bench.client.choose_login(LoginStep::Bot);
    bench.client.sign_in_bot("123:ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghi");
    bench.answer("auth.importBotAuthorization", ok(tl("auth.authorization").arg("user", user(ME, "Me"))));
    assert_eq!(Mode::Live, bench.client.mode.get_untracked());
    assert!(bench.client.net.session.borrow().authorized);
    assert_eq!(ME, bench.client.me());
}

#[test]
fn a_password_check_needs_the_published_prime() {
    let algorithm = tl("passwordKdfAlgoSHA256SHA256PBKDF2HMACSHA512iter100000SHA256ModPow")
        .arg("salt1", vec![1u8])
        .arg("salt2", vec![2u8])
        .arg("g", 3)
        .arg("p", vec![7u8; 256]);
    let object = tl("account.password")
        .flag("has_password", true)
        .arg("current_algo", algorithm)
        .arg("srp_B", vec![5u8; 256])
        .arg("srp_id", 1i64)
        .arg("new_algo", tl("passwordKdfAlgoUnknown"))
        .arg("new_secure_algo", tl("securePasswordKdfAlgoUnknown"))
        .arg("secure_random", vec![0u8])
        .into_object();
    assert!(crate::login::password_check(&object, "secret").is_err());
}

#[test]
fn the_list_shows_the_chats_of_the_account() {
    let bench = Bench::live();
    let store = bench.client.store.borrow();
    let list = store.chat_list(FOLDER_ALL, time::now());
    assert_eq!(vec![PeerId::channel(TEAM), PeerId::user(ADA)], list);
    assert_eq!(1, store.chats[&PeerId::user(ADA)].unread);
    assert_eq!("News", store.chats[&PeerId::channel(TEAM)].top_message.as_ref().unwrap().body.text);
    assert_eq!(50, store.chats[&PeerId::channel(TEAM)].pts);
}

#[test]
fn updates_are_applied_in_their_order() {
    let bench = Bench::live();
    let peer = PeerId::user(ADA);
    let key = bench.open(peer, vec![message(5, with_ada(), ADA, "Hello")]);
    let update = |id: i32, pts: i32, text: &str| {
        let update = tl("updateNewMessage")
            .arg("message", message(id, with_ada(), ADA, text))
            .arg("pts", pts)
            .arg("pts_count", 1);
        TlValue::Object(tl("updateShort").arg("update", update).arg("date", 1).into_object())
    };
    bench.client.apply_updates(&update(6, 11, "one"));
    bench.client.apply_updates(&update(6, 11, "one"));
    assert_eq!(vec!["Hello", "one"], bench.texts(key));
    assert_eq!(2, bench.client.store.borrow().chats[&peer].unread);
    // Number 12 is missing: the difference brings both messages.
    bench.client.apply_updates(&update(8, 13, "three"));
    assert_eq!(2, bench.texts(key).len());
    bench.run_timers();
    let difference = tl("updates.difference")
        .arg("new_messages", vec![message(7, with_ada(), ADA, "two"), message(8, with_ada(), ADA, "three")])
        .arg("new_encrypted_messages", none())
        .arg("other_updates", none())
        .arg("chats", none())
        .arg("users", none())
        .arg(
            "state",
            tl("updates.state").arg("pts", 13).arg("qts", 0).arg("date", 2).arg("seq", 0).arg("unread_count", 4),
        );
    bench.answer("updates.getDifference", ok(difference));
    assert_eq!(vec!["Hello", "one", "two", "three"], bench.texts(key));
    bench.client.apply_updates(&update(9, 14, "four"));
    assert_eq!(5, bench.texts(key).len());
}

#[test]
fn a_sent_text_gets_its_place_from_the_server() {
    let bench = Bench::live();
    let key = bench.open(PeerId::user(ADA), vec![message(5, with_ada(), ADA, "Hello")]);
    bench.client.send_text(key, "Hi **Ada**", SendOptions::default());
    {
        let store = bench.client.store.borrow();
        let last = store.thread(key).unwrap().newest().unwrap().clone();
        assert_eq!((SendState::Sending, "Hi Ada"), (last.state, last.body.text.as_str()));
    }
    let sent = tl("updateShortSentMessage")
        .flag("out", true)
        .arg("id", 6)
        .arg("pts", 11)
        .arg("pts_count", 1)
        .arg("date", 2000)
        .arg("entities", vec![tl("messageEntityBold").arg("offset", 3).arg("length", 3)]);
    bench.answer("messages.sendMessage", ok(sent));
    let store = bench.client.store.borrow();
    let last = store.thread(key).unwrap().newest().unwrap().clone();
    assert_eq!((MessageId::server(6), SendState::Sent, 2000), (last.id, last.state, last.date));
    assert_eq!(1, last.body.entities.len());
    assert_eq!(0, store.chats[&PeerId::user(ADA)].unread.saturating_sub(1));
}

#[test]
fn a_refused_text_can_be_sent_again() {
    let bench = Bench::live();
    let key = bench.open(PeerId::user(ADA), vec![]);
    bench.client.send_text(key, "Hi", SendOptions::default());
    bench.answer("messages.sendMessage", refused(403, "CHAT_WRITE_FORBIDDEN"));
    let id = bench.client.store.borrow().thread(key).unwrap().newest().unwrap().id;
    assert_eq!(SendState::Failed, bench.client.message(key.peer, id).unwrap().state);
    assert!(bench.client.notice.get_untracked().is_some_and(|notice| notice.error));
    bench.client.send_again(key.peer, id);
    assert!(bench.open_calls().contains(&"messages.sendMessage"));
}

#[test]
fn messages_of_a_channel_have_their_own_numbers() {
    let bench = Bench::live();
    let peer = PeerId::channel(TEAM);
    let key = bench.open(peer, vec![message(7, in_team(), ADA, "News")]);
    let update = |id: i32, pts: i32| {
        let update = tl("updateNewChannelMessage")
            .arg("message", message(id, in_team(), ADA, "more"))
            .arg("pts", pts)
            .arg("pts_count", 1);
        TlValue::Object(tl("updateShort").arg("update", update).arg("date", 1).into_object())
    };
    bench.client.apply_updates(&update(8, 51));
    assert_eq!(2, bench.texts(key).len());
    bench.client.apply_updates(&update(11, 54));
    let difference = tl("updates.channelDifference")
        .flag("final", true)
        .arg("pts", 54)
        .arg("new_messages", vec![message(9, in_team(), ADA, "a"), message(11, in_team(), ADA, "b")])
        .arg("other_updates", none())
        .arg("chats", none())
        .arg("users", none());
    bench.answer("updates.getChannelDifference", ok(difference));
    assert_eq!(vec!["News", "more", "a", "b"], bench.texts(key));
    assert_eq!(54, bench.client.store.borrow().chats[&peer].pts);
}

#[test]
fn older_messages_are_loaded_page_by_page() {
    let bench = Bench::live();
    let key = ThreadKey::chat(PeerId::user(ADA));
    bench.client.open(key);
    let page = |ids: std::ops::Range<i32>| {
        let messages: Vec<Tl> = ids.map(|id| message(id, with_ada(), ADA, "text")).collect();
        tl("messages.messagesSlice")
            .arg("count", 100)
            .arg("messages", messages)
            .arg("topics", none())
            .arg("chats", none())
            .arg("users", none())
    };
    bench.answer("messages.getHistory", ok(page(50..100)));
    bench.client.load_older(key);
    bench.client.load_older(key);
    assert_eq!(1, bench.open_calls().iter().filter(|name| **name == "messages.getHistory").count());
    bench.answer("messages.getHistory", ok(page(45..50)));
    let store = bench.client.store.borrow();
    let thread = store.thread(key).unwrap();
    assert_eq!(55, thread.messages.len());
    assert!(!thread.has_older);
}

#[test]
fn files_are_put_together_from_their_parts() {
    let bench = Bench::live();
    let size = 700 * 1024;
    let file = FileRef {
        key: "document/1".into(),
        source: FileSource::Document { id: 1, access_hash: 2, reference: Rc::from([1u8]), thumb: String::new() },
        dc: 2,
        size,
    };
    bench.client.load_file(&file, None);
    let part = |byte: u8, length: usize| {
        ok(tl("upload.file").arg("type", tl("storage.fileUnknown")).arg("mtime", 0).arg("bytes", vec![byte; length]))
    };
    assert_eq!(2, bench.open_calls().iter().filter(|name| **name == "upload.getFile").count());
    bench.answer("upload.getFile", part(1, 512 * 1024));
    assert!(bench.client.file(&file).get_untracked().progress().is_some_and(|done| done > 0.5 && done < 1.0));
    bench.answer("upload.getFile", part(2, 188 * 1024));
    match bench.client.file(&file).get_untracked() {
        FileState::Ready(blob) => {
            assert_eq!(size as usize, blob.0.len());
            assert_eq!((1, 2), (blob.0[0], *blob.0.last().unwrap()));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_reaction_is_shown_at_once_and_taken_back_when_refused() {
    let bench = Bench::live();
    let peer = PeerId::user(ADA);
    bench.open(peer, vec![message(5, with_ada(), ADA, "Hello")]);
    let id = MessageId::server(5);
    bench.client.react(peer, id, ReactionKind::emoji("👍"));
    assert_eq!(1, bench.client.message(peer, id).unwrap().reactions.len());
    bench.answer("messages.sendReaction", refused(400, "REACTION_INVALID"));
    assert!(bench.client.message(peer, id).unwrap().reactions.is_empty());
}

#[test]
fn every_action_builds_a_call_the_server_knows() {
    let bench = Bench::live();
    let client = &bench.client;
    let (ada, team) = (PeerId::user(ADA), PeerId::channel(TEAM));
    let id = MessageId::server(5);
    bench.open(ada, vec![message(5, with_ada(), ADA, "Hello"), message(6, with_ada(), ME, "Mine")]);
    let errors_before = client.notice.get_untracked();
    assert_eq!(None, errors_before);
    let key = ThreadKey::chat(ada);
    let options = || SendOptions { reply_to: Some(id), quote: "Hel".into(), silent: true, ..SendOptions::default() };

    client.edit(ada, MessageId::server(6), "Mine, changed");
    client.forward(ada, &[id], &[team], true, "look");
    client.pin(ada, id, true, false);
    client.unpin_all(ada);
    client.writing(key);
    client.save_draft(key, "later", Some(id));
    client.read_up_to(key, id);
    client.press_callback(ada, id, vec![1], |_| {});
    client.start_bot(ADA, "x");
    client.load_scheduled(ada);
    client.delete_scheduled(ada, id);
    client.send_scheduled_now(ada, id);
    client.search_chat(key, "a", None, None, |_| {});
    client.search_everywhere("abc", |_| {});
    client.reactions_of(ada, id, |_| {});
    client.send_location(key, 1.0, 2.0, options());
    client.send_dice(key, "🎲", options());
    let option = |text: &str, correct| PollOption { text: text.into(), data: vec![], voters: 0, chosen: false, correct };
    let poll = Poll {
        id: 0,
        question: "?".into(),
        options: vec![option("a", true), option("b", false)],
        total_voters: 0,
        closed: false,
        quiz: true,
        multiple: false,
        public_voters: false,
        solution: "a".into(),
        close_date: 0,
    };
    client.send_poll(key, poll, options());
    client.vote(ada, id, vec![vec![1]]);
    client.delete(ada, &[id], true);

    client.pin_chat(ada, 0, true);
    client.move_pinned(ada, 0);
    client.mute(ada, i64::MAX);
    client.archive(ada, true);
    client.mark_unread(ada, true);
    client.set_auto_delete(ada, 86_400);
    client.save_folder(Folder { title: "New".into(), include: vec![ada, team], ..Folder::default() });
    client.move_folder(2, 1);
    client.set_in_folder(ada, 2, false);
    client.delete_folder(2);
    client.load_topics(team);
    client.create_topic(team, "Topic");
    client.close_topic(team, 1, true);
    client.open_comments(team, MessageId::server(7), |_| {});
    client.create_group("G", &[ADA], |_| {});
    client.create_channel("C", "about", true, |_| {});
    client.edit_chat_info(team, "Team 2", "About");
    client.set_chat_photo(team, None);
    client.set_chat_username(team, "team_two");
    for what in [GroupSwitch::Signatures, GroupSwitch::HiddenHistory, GroupSwitch::JoinByRequest, GroupSwitch::JoinToSend, GroupSwitch::Topics] {
        client.set_group_switch(team, what, true);
    }
    client.set_allowed_reactions(team, AllowedReactions::Some(vec![ReactionKind::emoji("👍")]));
    client.set_allowed_reactions(team, AllowedReactions::None);
    client.load_sites();
    client.leave_site(Some(1));
    client.leave_site(None);
    client.load_timers();
    client.set_account_days(365);
    client.set_new_chats_delete(86_400);
    client.profile_photos(ADA, |_| {});
    client.discussion_groups(|_| {});
    client.set_discussion(team, None);
    client.set_discussion(team, Some(team));
    client.write_as(team, team);
    let list = Checklist { title: "List".into(), tasks: vec![Task { id: 1, text: "One".into(), ..Task::default() }], ..Checklist::default() };
    client.send_checklist(key, list, SendOptions::default());
    client.voters_of(team, MessageId::server(5), b"1", Some("next".into()), |_, _| {});
    client.next_unseen(key, Unseen::Reactions, |_| {});
    client.see_all(key, Unseen::Mentions);
    client.see_all(key, Unseen::Reactions);
    client.add_members(team, &[ADA]);
    client.remove_member(team, ADA, false);
    client.restrict_member(team, ADA, Restrictions { send_media: true, ..Restrictions::default() });
    client.set_admin(team, ADA, AdminRights::ALL, "boss");
    client.set_permissions(team, Restrictions::default());
    client.set_slow_mode(team, 10);
    client.renew_invite_link(team);
    client.load_invites(team);
    let rules = InviteRules { title: "Guests".into(), expires: 2_000_000_000, limit: 5, approval: false };
    client.save_invite(team, None, rules.clone());
    client.save_invite(team, Some("https://t.me/+a".into()), rules);
    client.revoke_invite(team, "https://t.me/+a");
    client.delete_invite(team, "https://t.me/+a");
    client.load_requests(team);
    client.answer_request(team, ADA, true);
    client.load_members(team, "a", 0);
    client.load_profile(team);
    client.load_profile(ada);
    client.common_chats(ADA, |_| {});
    client.report(team, "spam", "");
    client.join(team);
    client.clear_history(team, false);
    client.clear_history(ada, true);

    client.add_contact_by_phone("+48600100200", "A", "B", |_| {});
    client.add_contact(ADA, "Ada", "L", false);
    client.delete_contact(ADA);
    client.block(ada, true);
    client.load_blocked();
    client.update_profile("Me", "", "bio");
    client.set_username("me_myself");
    client.check_username("me_myself", |_| {});
    client.delete_profile_photo();
    client.load_privacy();
    client.set_privacy(PrivacyKey::LastSeen, PrivacyRule::Contacts);
    client.load_sessions();
    client.end_session(5);
    client.end_other_sessions();
    client.load_stickers();
    client.load_sticker_set(1, 2, |_, _| {});
    client.saw_story(ada, 1);
    client.react_to_story(ada, 1, "👍");
    client.story_viewers(1, |_| {});
    client.delete_story(1);
    client.add_bot_to(ADA, team, "x");
    client.protect(team, true);
    client.recent_actions(team, 0, |_| {});
    client.find_sticker_sets("", |_| {});
    client.find_sticker_sets("cat", |_| {});
    client.stickers_of("👍", |_| {});
    client.confirm_password_email("12345", |_| {});
    client.cancel_password_email(|_| {});
    client.next_unseen(key, Unseen::Mentions, |_| {});
    client.follow("https://t.me/+abc", |_| {});
    client.accept_invite("abc", |_| {});
    client.find_peer("somebody", |_| {});
    client.delete_chat(team, false);
    client.delete_chat(ada, false);

    // A call that cannot be written fails at once and is not among the open ones.
    let notice = client.notice.get_untracked();
    assert!(notice.as_ref().is_none_or(|notice| !notice.error), "{notice:?}");
    let open = bench.open_calls();
    for name in [
        "messages.editMessage",
        "messages.forwardMessages",
        "messages.sendMedia",
        "messages.sendVote",
        "messages.updateDialogFilter",
        "messages.updateDialogFiltersOrder",
        "messages.getForumTopics",
        "messages.editForumTopic",
        "channels.editAdmin",
        "channels.editBanned",
        "channels.createChannel",
        "messages.createChat",
        "account.setPrivacy",
        "contacts.resolveUsername",
        "messages.checkChatInvite",
        "channels.leaveChannel",
        "messages.deleteHistory",
        "stories.getStoryViewsList",
        "stories.deleteStories",
        "messages.startBot",
        "messages.toggleNoForwards",
        "channels.getAdminLog",
        "messages.getFeaturedStickers",
        "messages.searchStickerSets",
        "messages.getStickers",
        "messages.getUnreadMentions",
    ] {
        assert!(open.contains(&name), "{name} was not called");
    }
}

#[test]
fn a_message_is_shown_in_another_language_and_again_as_it_was() {
    let bench = Bench::live();
    let ada = PeerId::user(ADA);
    bench.open(ada, vec![message(5, with_ada(), ADA, "Dzien dobry")]);
    let id = MessageId::server(5);
    bench.client.translate(ada, id, true);
    let text = tl("textWithEntities").arg("text", "Good morning").arg("entities", none());
    bench.answer("messages.translateText", ok(tl("messages.translateResult").arg("result", vec![text])));
    let shown = || bench.client.store.borrow().translations.get(&(ada, id)).map(|text| text.text.clone());
    assert_eq!(Some("Good morning".to_string()), shown());
    assert_eq!(vec!["Dzien dobry"], bench.texts(ThreadKey::chat(ada)));
    bench.client.translate(ada, id, false);
    assert_eq!(None, shown());
}

#[test]
fn readers_of_a_message_are_named_with_their_time() {
    let bench = Bench::live();
    let found: Rc<RefCell<Vec<(PeerId, i64)>>> = Rc::default();
    let take = || {
        let found = found.clone();
        move |readers| *found.borrow_mut() = readers
    };
    let ada = PeerId::user(ADA);
    bench.client.readers(ada, MessageId::server(6), take());
    bench.answer("messages.getOutboxReadDate", ok(tl("outboxReadDate").arg("date", 777)));
    assert_eq!(vec![(ada, 777)], *found.borrow());
    bench.client.readers(ada, MessageId::server(6), take());
    bench.answer("messages.getOutboxReadDate", refused(403, "USER_PRIVACY_RESTRICTED"));
    assert_eq!(vec![(ada, 0)], *found.borrow());
    bench.client.readers(PeerId::channel(TEAM), MessageId::server(7), take());
    let reader = tl("readParticipantDate").arg("user_id", ADA).arg("date", 888).into_object();
    bench.answer("messages.getMessageReadParticipants", Ok(TlValue::Vec(vec![TlValue::Object(reader)])));
    assert_eq!(vec![(ada, 888)], *found.borrow());
}

#[test]
fn a_bot_offers_what_is_sent_in_its_name() {
    let bench = Bench::live();
    let client = &bench.client;
    let ada = PeerId::user(ADA);
    let key = bench.open(ada, vec![message(5, with_ada(), ADA, "Hello")]);
    assert_eq!(None, client.inline_bot("@gif cats"));
    client.look_up_bot("@gif cats");
    client.look_up_bot("@gif cats and dogs");
    let bot = tl("user")
        .flag("bot", true)
        .arg("id", 900i64)
        .arg("access_hash", 1i64)
        .arg("first_name", "GIFs")
        .arg("username", "gif")
        .arg("bot_info_version", 1)
        .arg("bot_inline_placeholder", "Search GIFs");
    let peer = tl("peerUser").arg("user_id", 900i64);
    bench.answer(
        "contacts.resolveUsername",
        ok(tl("contacts.resolvedPeer").arg("peer", peer).arg("chats", none()).arg("users", vec![bot])),
    );
    assert!(!client.net.open_calls().contains(&"contacts.resolveUsername"));
    assert_eq!(Some((900, "Search GIFs".to_string(), "cats".to_string())), client.inline_bot("@gif cats"));

    let found: Rc<RefCell<Option<InlineAnswer>>> = Rc::default();
    let slot = found.clone();
    client.ask_inline(ada, 900, "cats", "", move |answer| *slot.borrow_mut() = answer.ok());
    let result = tl("botInlineResult")
        .arg("id", "first")
        .arg("type", "article")
        .arg("title", "Cats")
        .arg("description", "All about cats")
        .arg("send_message", tl("botInlineMessageText").arg("message", "Cats are fine"));
    let answer = tl("messages.botResults")
        .arg("query_id", 44i64)
        .arg("next_offset", "2")
        .arg("results", vec![result])
        .arg("cache_time", 1)
        .arg("users", none());
    bench.answer("messages.getInlineBotResults", ok(answer));
    let answer = found.borrow_mut().take().expect("the bot answered");
    assert_eq!((44, "2", 1), (answer.query_id, answer.next.as_str(), answer.results.len()));
    assert_eq!("All about cats", answer.results[0].description);

    client.send_inline(key, &answer, &answer.results[0], SendOptions::default());
    assert!(client.net.open_calls().contains(&"messages.sendInlineBotResult"));
    assert_eq!(vec!["Hello", "Cats are fine"], bench.texts(key));
    let store = client.store.borrow();
    assert_eq!("gif", store.thread(key).unwrap().messages.values().next_back().unwrap().via_bot);
}

#[test]
fn a_mini_app_opens_only_at_a_safe_address() {
    let bench = Bench::live();
    let ada = PeerId::user(ADA);
    let open = |door: WebAppDoor| {
        let found: Rc<RefCell<Option<WebApp>>> = Rc::default();
        let slot = found.clone();
        bench.client.open_web_app(ada, ADA, door, "{}", false, move |app| *slot.borrow_mut() = Some(app));
        found
    };
    let url = "https://example.com".to_string();
    let app = open(WebAppDoor::Message { url: url.clone() });
    let result = tl("webViewResultUrl").arg("url", "https://example.com/#data").arg("query_id", 5i64).flag("fullsize", true);
    bench.answer("messages.requestWebView", ok(result));
    let app = app.borrow_mut().take().expect("the page opened");
    assert_eq!((WebAppPage::Address("https://example.com/#data".into()), true, false), (app.page.clone(), app.tall, app.full));

    let other = open(WebAppDoor::Keyboard { url, text: "Open".into() });
    bench.answer("messages.requestSimpleWebView", ok(tl("webViewResultUrl").arg("url", "javascript:alert(1)")));
    assert!(other.borrow().is_none() && bench.host.opened.borrow().is_empty());

    // The server hears that the page is open, and the page closes when the server took its answer.
    bench.client.keep_web_app(&app, || {});
    assert!(bench.open_calls().contains(&"messages.prolongWebView"));
    assert!(!bench.client.is_web_app_answered(&app));
    bench.client.web_app_answered(5);
    assert!(bench.client.is_web_app_answered(&app));
    // Only a page from a button of the keyboard may send data.
    assert!(!bench.client.send_web_app_data(&app, "{}"));
}

#[test]
fn a_game_opens_at_the_address_its_bot_answers_with() {
    let bench = Bench::live();
    let ada = PeerId::user(ADA);
    let open = || {
        let found: Rc<RefCell<Option<WebApp>>> = Rc::default();
        let slot = found.clone();
        let door = WebAppDoor::Game { message: MessageId::server(7), title: "Steps".into() };
        bench.client.open_web_app(ada, ADA, door, "{}", false, move |app| *slot.borrow_mut() = Some(app));
        found
    };
    let answer = |url: &str| ok(tl("messages.botCallbackAnswer").flag("has_url", true).arg("url", url).arg("cache_time", 0));
    let app = open();
    let asked = bench.asked("messages.getBotCallbackAnswer");
    assert_eq!((true, Some(7)), (asked.flag("game"), asked.int("msg_id")));
    bench.answer("messages.getBotCallbackAnswer", answer("https://example.com/steps#one"));
    let app = app.borrow_mut().take().expect("the game opened");
    assert_eq!((WebAppPage::Address("https://example.com/steps#one".into()), "Steps"), (app.page, app.title.as_str()));

    // No other address is opened, and it is said.
    let other = open();
    bench.answer("messages.getBotCallbackAnswer", answer("http://example.com/steps"));
    assert!(other.borrow().is_none());
    assert!(bench.client.notice.get_untracked().is_some());
}

#[test]
fn a_mini_app_keeps_its_values_apart_from_others() {
    let bench = Bench::live();
    let client = &bench.client;
    assert!(client.keep_web_app_value(1, "name", Some("one")));
    assert!(client.keep_web_app_value(2, "name", Some("two")));
    assert_eq!(Some("one".to_string()), client.web_app_value(1, "name"));
    assert!(!client.keep_web_app_value(1, "much", Some(&"x".repeat(300_000))));
    assert_eq!(None, client.web_app_value(1, "much"));
    client.forget_web_app_values(1);
    assert_eq!((None, Some("two".to_string())), (client.web_app_value(1, "name"), client.web_app_value(2, "name")));
    // Nothing of them stays when the account leaves the device.
    client.forget_account();
    let left: Vec<String> = bench.host.kept.borrow().keys().filter(|key| key.starts_with("app")).cloned().collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn the_page_behind_a_link_is_known_before_it_is_sent() {
    let bench = Bench::live();
    let found: Rc<RefCell<Option<WebPage>>> = Rc::default();
    let slot = found.clone();
    bench.client.link_preview("https://example.com", move |page| *slot.borrow_mut() = page);
    let page = tl("webPage")
        .arg("id", 1i64)
        .arg("url", "https://example.com")
        .arg("display_url", "example.com")
        .arg("hash", 0)
        .arg("title", "Example");
    let media = tl("messageMediaWebPage").arg("webpage", page);
    bench.answer(
        "messages.getWebPagePreview",
        ok(tl("messages.webPagePreview").arg("media", media).arg("chats", none()).arg("users", none())),
    );
    assert_eq!("Example", found.borrow().as_ref().expect("a page").title);
}

#[test]
fn recent_actions_say_what_changed() {
    let bench = Bench::live();
    let found: Rc<RefCell<Vec<LogEntry>>> = Rc::default();
    let slot = found.clone();
    bench.client.recent_actions(PeerId::channel(TEAM), 0, move |entries| *slot.borrow_mut() = entries);
    let action = tl("channelAdminLogEventActionChangeTitle").arg("prev_value", "Old").arg("new_value", "New");
    let event = tl("channelAdminLogEvent").arg("id", 3i64).arg("date", 50).arg("user_id", ADA).arg("action", action);
    bench.answer(
        "channels.getAdminLog",
        ok(tl("channels.adminLogResults").arg("events", vec![event]).arg("chats", none()).arg("users", none())),
    );
    let entries = found.borrow();
    assert_eq!((3, ADA, 50), (entries[0].id, entries[0].user, entries[0].date));
    assert!(entries[0].text.contains("New"), "{}", entries[0].text);
}

#[test]
fn a_mention_is_found_and_counted_as_seen() {
    let bench = Bench::live();
    let client = &bench.client;
    let team = PeerId::channel(TEAM);
    let mention = |id| message(id, in_team(), ADA, "@me look").flag("mentioned", true).flag("media_unread", true);
    let page = tl("messages.channelMessages")
        .arg("pts", 50)
        .arg("count", 2)
        .arg("messages", vec![mention(6), mention(7)])
        .arg("topics", none())
        .arg("chats", none())
        .arg("users", none());
    let key = ThreadKey::chat(team);
    client.open(key);
    bench.answer("messages.getHistory", ok(page));
    client.change(crate::Part::CHATS, |store| store.chats.get_mut(&team).unwrap().unread_mentions = 2);
    client.heard(team, &[MessageId::server(6)]);
    assert!(client.net.open_calls().contains(&"channels.readMessageContents"));
    assert_eq!(1, client.store.borrow().chats[&team].unread_mentions);
    // A second look at the same message changes nothing.
    client.heard(team, &[MessageId::server(6)]);
    assert_eq!(1, client.store.borrow().chats[&team].unread_mentions);

    let found: Rc<RefCell<Option<MessageId>>> = Rc::default();
    let slot = found.clone();
    client.next_unseen(key, Unseen::Mentions, move |id| *slot.borrow_mut() = Some(id));
    let page = tl("messages.channelMessages")
        .arg("pts", 50)
        .arg("count", 1)
        .arg("messages", vec![mention(7)])
        .arg("topics", none())
        .arg("chats", none())
        .arg("users", none());
    bench.answer("messages.getUnreadMentions", ok(page));
    assert_eq!(Some(MessageId::server(7)), *found.borrow());
}

#[test]
fn a_reaction_waits_until_it_is_seen() {
    let bench = Bench::live();
    let client = &bench.client;
    let team = PeerId::channel(TEAM);
    let key = bench.open(team, vec![message(6, in_team(), ME, "Done"), message(7, in_team(), ADA, "News")]);
    let unread = || client.store.borrow().chats[&team].unread_reactions;
    let react = |new: bool| {
        let recent = tl("messagePeerReaction")
            .flag("unread", new)
            .arg("peer_id", with_ada())
            .arg("date", 5)
            .arg("reaction", tl("reactionEmoji").arg("emoticon", "👍"));
        let reactions = tl("messageReactions")
            .arg("results", vec![tl("reactionCount").arg("reaction", tl("reactionEmoji").arg("emoticon", "👍")).arg("count", 1)])
            .arg("recent_reactions", vec![recent]);
        let update = tl("updateMessageReactions").arg("peer", in_team()).arg("msg_id", 6).arg("reactions", reactions);
        client.apply_updates(&TlValue::Object(tl("updateShort").arg("update", update).arg("date", 1).into_object()));
    };
    react(true);
    react(true);
    assert_eq!(1, unread());
    // What is not on the screen is not seen, also when the chat is read to its end.
    client.read_up_to(key, MessageId::server(7));
    client.saw(key, MessageId::server(7), MessageId::server(7));
    assert_eq!(1, unread());
    client.saw(key, MessageId::server(6), MessageId::server(7));
    assert_eq!(0, unread());
    assert!(bench.open_calls().contains(&"channels.readMessageContents"));
    react(true);
    client.see_all(key, Unseen::Reactions);
    assert_eq!(0, unread());
    assert!(bench.open_calls().contains(&"messages.readReactions"));
}

#[test]
fn tasks_are_ticked_off_together() {
    let bench = Bench::live();
    let client = &bench.client;
    let team = PeerId::channel(TEAM);
    let words = |text: &str| tl("textWithEntities").arg("text", text).arg("entities", none());
    let item = |id: i32, text: &str| tl("todoItem").arg("id", id).arg("title", words(text));
    let list = tl("todoList")
        .flag("others_can_complete", true)
        .arg("title", words("Trip"))
        .arg("list", vec![item(1, "Map"), item(2, "Food")]);
    let done = tl("todoCompletion").arg("id", 1).arg("completed_by", with_ada()).arg("date", 9);
    let media = tl("messageMediaToDo").arg("todo", list).arg("completions", vec![done]);
    bench.open(team, vec![message(6, in_team(), ADA, "").arg("media", media)]);
    let id = MessageId::server(6);
    let tasks = || match &client.message(team, id).unwrap().media {
        Some(Media::Checklist(list)) => list.tasks.iter().map(|task| (task.text.clone(), task.done_by)).collect::<Vec<_>>(),
        other => panic!("{other:?}"),
    };
    let (ada, me) = (Some(PeerId::user(ADA)), Some(PeerId::user(ME)));
    assert_eq!([("Map".to_string(), ada), ("Food".to_string(), None)], tasks()[..]);
    let shown = client.message(team, id).unwrap();
    assert!(client.can_change_tasks(&shown, false) && !client.can_change_tasks(&shown, true));

    // A task is done at once, and open again when the server refuses.
    client.mark_task(team, id, 2, true);
    assert_eq!(me, tasks()[1].1);
    bench.answer("messages.toggleTodoCompleted", refused(403, "PREMIUM_ACCOUNT_REQUIRED"));
    assert_eq!(None, tasks()[1].1);

    // Others tell what they did in a message about the list.
    let told = |id: i32, action: Tl| {
        let note = tl("messageService")
            .arg("id", id)
            .arg("from_id", with_ada())
            .arg("peer_id", in_team())
            .arg("reply_to", tl("messageReplyHeader").arg("reply_to_msg_id", 6))
            .arg("date", 2000)
            .arg("action", action);
        let update = tl("updateNewChannelMessage").arg("message", note).arg("pts", 43 + id).arg("pts_count", 1);
        client.apply_updates(&TlValue::Object(tl("updateShort").arg("update", update).arg("date", 1).into_object()));
    };
    told(8, tl("messageActionTodoCompletions").arg("completed", vec![2]).arg("incompleted", vec![1]));
    assert_eq!([("Map".to_string(), None), ("Food".to_string(), ada)], tasks()[..]);
    told(9, tl("messageActionTodoAppendTasks").arg("list", vec![item(3, "Tent")]));
    assert_eq!(("Tent".to_string(), None), tasks()[2]);
    let note = client.message(team, MessageId::server(9)).unwrap().service.clone();
    assert_eq!(Some("Ada added a task"), note.as_deref());
}

#[test]
fn settings_of_the_account_come_back_when_they_are_refused() {
    let bench = Bench::live();
    let client = &bench.client;
    client.load_timers();
    bench.answer("account.getAccountTTL", ok(tl("accountDaysTTL").arg("days", 365)));
    bench.answer("messages.getDefaultHistoryTTL", ok(tl("defaultHistoryTTL").arg("period", 0)));
    client.set_account_days(30);
    client.set_new_chats_delete(86_400);
    bench.answer("account.setAccountTTL", refused(400, "TTL_DAYS_INVALID"));
    bench.answer("messages.setDefaultHistoryTTL", Ok(TlValue::Bool(true)));
    assert_eq!((365, 86_400), { let store = client.store.borrow(); (store.account_days, store.new_chats_delete) });

    client.load_sites();
    let site = tl("webAuthorization")
        .arg("hash", 5i64)
        .arg("bot_id", ADA)
        .arg("domain", "example.org")
        .arg("browser", "Safari")
        .arg("platform", "macOS")
        .arg("date_created", 1)
        .arg("date_active", 2)
        .arg("ip", "")
        .arg("region", "Poland");
    bench.answer("account.getWebAuthorizations", ok(tl("account.webAuthorizations").arg("authorizations", vec![site]).arg("users", vec![user(ADA, "Ada")])));
    let first = client.store.borrow().sites[0].clone();
    assert_eq!(("example.org", "Ada", "Safari, macOS"), (first.domain.as_str(), first.bot.as_str(), first.browser.as_str()));
    client.leave_site(Some(5));
    assert!(client.store.borrow().sites.is_empty());
}

#[test]
fn voters_come_page_by_page() {
    let bench = Bench::live();
    let team = PeerId::channel(TEAM);
    let found: Rc<RefCell<(Vec<PeerId>, Option<String>)>> = Rc::default();
    let slot = found.clone();
    bench.client.voters_of(team, MessageId::server(6), b"1", None, move |people, next| *slot.borrow_mut() = (people, next));
    let vote = tl("messagePeerVote").arg("peer", with_ada()).arg("option", vec![b'1']).arg("date", 5);
    let page = tl("messages.votesList")
        .arg("count", 40)
        .arg("votes", vec![vote])
        .arg("chats", none())
        .arg("users", vec![user(ADA, "Ada")])
        .arg("next_offset", "more");
    bench.answer("messages.getPollVotes", ok(page));
    assert_eq!((vec![PeerId::user(ADA)], Some("more".to_string())), *found.borrow());
}

#[test]
fn a_small_group_grows_for_what_it_cannot_do() {
    let bench = Bench::live();
    let client = &bench.client;
    let small = PeerId::group(12);
    let old = |moved: bool| {
        let chat = tl("chat")
            .flag("creator", true)
            .flag("deactivated", moved)
            .arg("id", 12i64)
            .arg("title", "Trip")
            .arg("photo", tl("chatPhotoEmpty"))
            .arg("participants_count", 2)
            .arg("date", 1)
            .arg("version", 1);
        match moved {
            true => chat.arg("migrated_to", tl("inputChannel").arg("channel_id", TEAM).arg("access_hash", 9i64)),
            false => chat,
        }
    };
    let people = tl("contacts.resolvedPeer").arg("chats", vec![old(false)]).arg("users", none()).into_object();
    client.take_people(&people);
    client.set_group_switch(small, GroupSwitch::HiddenHistory, true);
    let updates = tl("updates")
        .arg("updates", none())
        .arg("users", none())
        .arg("chats", vec![old(true), team()])
        .arg("date", 1)
        .arg("seq", 0);
    bench.answer("messages.migrateChat", ok(updates));
    let team = PeerId::channel(TEAM);
    assert_eq!(Some(team), client.store.borrow().chats[&small].moved_to);
    assert!(!client.store.borrow().chats[&small].listed && client.store.borrow().chats[&team].hidden_history);
    bench.answer("channels.togglePreHistoryHidden", refused(400, "CHAT_ADMIN_REQUIRED"));
    assert!(!client.store.borrow().chats[&team].hidden_history);
}

#[test]
fn a_group_is_written_to_in_another_name() {
    let bench = Bench::live();
    let client = &bench.client;
    let team = PeerId::channel(TEAM);
    client.change(crate::Part::CHATS, |store| store.chats.get_mut(&team).unwrap().username = "team".into());
    client.load_profile(team);
    let full = tl("channelFull")
        .arg("id", TEAM)
        .arg("about", "")
        .arg("read_inbox_max_id", 0)
        .arg("read_outbox_max_id", 0)
        .arg("unread_count", 0)
        .arg("chat_photo", tl("photoEmpty").arg("id", 0i64))
        .arg("notify_settings", tl("peerNotifySettings"))
        .arg("bot_info", none())
        .arg("pts", 50)
        .arg("default_send_as", in_team())
        .arg("available_reactions", tl("chatReactionsSome").arg("reactions", vec![tl("reactionEmoji").arg("emoticon", "👍")]));
    let answer = tl("messages.chatFull").arg("full_chat", full).arg("chats", none()).arg("users", none());
    bench.answer("channels.getFullChannel", ok(answer));
    let one = |peer: Tl| tl("sendAsPeer").arg("peer", peer);
    let list = tl("channels.sendAsPeers")
        .arg("peers", vec![one(tl("peerUser").arg("user_id", ME)), one(in_team())])
        .arg("chats", none())
        .arg("users", none());
    bench.answer("channels.getSendAs", ok(list));
    {
        let store = client.store.borrow();
        let chat = &store.chats[&team];
        assert_eq!((2, Some(team)), (chat.send_as.len(), chat.writes_as));
        assert!(chat.reactions.allows(&ReactionKind::emoji("👍")) && !chat.reactions.allows(&ReactionKind::emoji("👎")));
    }
    let sender = |text: &str| {
        client.send_text(ThreadKey::chat(team), text, SendOptions::default());
        let store = client.store.borrow();
        let sender = store.thread(ThreadKey::chat(team)).unwrap().newest().unwrap().sender;
        sender
    };
    bench.open(team, vec![message(7, in_team(), ADA, "News")]);
    assert_eq!(Some(team), sender("as the group"));
    client.write_as(team, PeerId::user(ME));
    assert_eq!(Some(PeerId::user(ME)), sender("as me"));
}

#[test]
fn a_story_is_posted_with_its_audience() {
    let bench = Bench::live();
    let file = crate::host::PickedFile {
        name: "sun.jpg".into(),
        mime: "image/jpeg".into(),
        bytes: vec![1_u8; 900].into(),
        width: 9,
        height: 16,
        duration: 0.0,
    };
    bench.client.post_story(file, "The **sun**", Audience::CloseFriends, 12, false);
    bench.answer("upload.saveFilePart", Ok(TlValue::Bool(true)));
    assert!(bench.client.net.open_calls().contains(&"stories.sendStory"));
    bench.answer("stories.sendStory", refused(400, "STORIES_TOO_MUCH"));
    let notice = bench.client.notice.get_untracked().expect("a notice");
    assert!(notice.error && !notice.text.contains("STORIES_TOO_MUCH"), "{notice:?}");
}

#[test]
fn comments_are_read_and_written_apart_from_their_group() {
    let bench = Bench::live();
    let team = PeerId::channel(TEAM);
    let opened = Rc::new(std::cell::Cell::new(None));
    let slot = opened.clone();
    bench.client.open_comments(PeerId::channel(77), MessageId::server(3), move |key| slot.set(Some(key)));
    let page = |messages: Vec<Tl>| {
        tl("messages.messages").arg("messages", messages).arg("topics", none()).arg("chats", none()).arg("users", none())
    };
    let post = tl("messages.discussionMessage")
        .arg("messages", vec![message(40, in_team(), ADA, "The post")])
        .arg("read_inbox_max_id", 41)
        .arg("unread_count", 1)
        .arg("chats", vec![team_without_me()])
        .arg("users", vec![user(ADA, "Ada")]);
    bench.answer("messages.getDiscussionMessage", ok(post));
    let key = ThreadKey::part(team, Some(40));
    assert_eq!(Some(key), opened.get());
    bench.client.open(key);
    let answer = message(42, in_team(), ADA, "Second").arg(
        "reply_to",
        tl("messageReplyHeader").arg("reply_to_msg_id", 41).arg("reply_to_top_id", 40),
    );
    bench.answer("messages.getReplies", ok(page(vec![answer, message(41, in_team(), ADA, "First")])));
    // The post stands above its comments, and an answer shows what it answers.
    assert_eq!(["The post", "First", "Second"], bench.texts(key)[..]);
    let quoted = bench.client.store.borrow().message(team, MessageId::server(42)).unwrap().reply.clone().unwrap();
    assert_eq!(("Ada", "First"), (quoted.sender.as_str(), quoted.excerpt.as_str()));

    let before = bench.client.store.borrow().reading(ThreadKey::chat(team));
    bench.client.read_up_to(key, MessageId::server(42));
    assert!(bench.open_calls().contains(&"messages.readDiscussion"));
    let store = bench.client.store.borrow();
    assert_eq!((0, 42), store.reading(key));
    assert_eq!(before, store.reading(ThreadKey::chat(team)));
    let group = &store.chats[&team];
    assert!(group.left && group.can_send_in(key) && !group.can_send());
    assert_eq!(Some(ThreadKey::chat(PeerId::channel(77))), store.parent(key));
    drop(store);

    // The server sends nothing of a group without the user, so it is asked while it is open.
    let asked = || bench.open_calls().iter().filter(|name| **name == "updates.getChannelDifference").count();
    bench.client.set_active(Some(key));
    bench.client.tick();
    assert_eq!(0, asked());
    for _ in 0..3 {
        bench.client.tick();
    }
    assert_eq!(1, asked());
    let third = message(43, in_team(), ADA, "Third")
        .arg("reply_to", tl("messageReplyHeader").arg("reply_to_msg_id", 40));
    let news = tl("updates.channelDifference")
        .flag("final", true)
        .arg("pts", 51)
        .arg("timeout", 20)
        .arg("new_messages", vec![third])
        .arg("other_updates", none())
        .arg("chats", none())
        .arg("users", none());
    bench.answer("updates.getChannelDifference", ok(news));
    assert_eq!("Third", bench.texts(key)[3]);
    for _ in 0..19 {
        bench.client.tick();
    }
    assert_eq!(0, asked());
    bench.client.tick();
    assert_eq!(1, asked());
    bench.client.set_active(None);
}

#[test]
fn the_demo_answers() {
    let bench = Bench::new(false);
    bench.client.open_demo();
    let key = ThreadKey::chat(demo::DEMO_TEAM);
    bench.client.open(key);
    let before = bench.texts(key).len();
    bench.client.send_text(key, "Shall we ship it?", SendOptions::default());
    for _ in 0..3 {
        bench.run_timers();
    }
    let store = bench.client.store.borrow();
    let messages: Vec<&MessageRef> = store.thread(key).unwrap().messages.values().collect();
    assert_eq!(before + 2, messages.len());
    let sent = messages[messages.len() - 2];
    assert_eq!((SendState::Sent, true), (sent.state, sent.outgoing));
    assert!(!messages[messages.len() - 1].outgoing);
    assert!(store.chats[&key.peer].typing.is_empty());
}

#[test]
fn the_demo_knows_who_reacted() {
    let bench = Bench::live();
    bench.client.open_demo();
    let team = ferrogram_core::demo::DEMO_TEAM;
    let messages: Vec<_> = {
        let store = bench.client.store.borrow();
        store.threads[&ThreadKey::chat(team)].messages.values().filter(|message| !message.reactions.is_empty()).cloned().collect()
    };
    assert!(!messages.is_empty());
    for message in messages {
        let found = Rc::new(RefCell::new(Vec::new()));
        let slot = found.clone();
        bench.client.reactions_of(team, message.id, move |people| *slot.borrow_mut() = people);
        for reaction in &message.reactions {
            let people: Vec<PeerId> = found.borrow().iter().filter(|(_, kind)| *kind == reaction.kind).map(|(who, _)| *who).collect();
            assert!(!people.is_empty() && people.len() <= reaction.count as usize, "{reaction:?}: {people:?}");
            assert!(people.iter().enumerate().all(|(at, who)| !people[..at].contains(who)), "{people:?}");
        }
    }
}

#[test]
fn a_new_group_of_the_demo_starts_with_its_note() {
    let bench = Bench::new(false);
    bench.client.open_demo();
    let made = Rc::new(std::cell::Cell::new(None));
    let slot = made.clone();
    bench.client.create_group("Hiking", &[1001], move |peer| slot.set(Some(peer)));
    let store = bench.client.store.borrow();
    let thread = store.thread(ThreadKey::chat(made.get().expect("a group"))).expect("its history");
    let notes: Vec<_> = thread.messages.values().filter_map(|message| message.service.clone()).collect();
    assert_eq!(notes, ["You created the group “Hiking”"]);
}

#[test]
fn the_pictures_of_a_chat_are_asked_for_at_once() {
    let bench = Bench::live();
    let client = &bench.client;
    let (first, second) = (client.custom_emoji(70), client.custom_emoji(71));
    client.custom_emoji(70);
    assert!(!bench.open_calls().contains(&"messages.getCustomEmojiDocuments"));
    bench.run_timers();
    assert_eq!(1, bench.open_calls().iter().filter(|name| **name == "messages.getCustomEmojiDocuments").count());
    let picture = |id: i64, outline: bool| {
        let attribute = tl("documentAttributeCustomEmoji").flag("text_color", outline).arg("alt", "😎").arg("stickerset", tl("inputStickerSetEmpty"));
        tl("document")
            .arg("id", id)
            .arg("access_hash", 1i64)
            .arg("file_reference", vec![1u8])
            .arg("date", 1)
            .arg("mime_type", "application/x-tgsticker")
            .arg("size", 10i64)
            .arg("dc_id", 2)
            .arg("attributes", vec![attribute])
    };
    let answer: Vec<TlValue> = [picture(70, false), picture(71, true)].into_iter().map(|one| TlValue::Object(one.into_object())).collect();
    bench.answer("messages.getCustomEmojiDocuments", Ok(TlValue::Vec(answer)));
    assert_eq!(Some(70), first.with_untracked(|document| document.as_ref().map(|document| document.id)));
    // One that is only an outline stays an emoji.
    assert!(second.with_untracked(Option::is_none));
}

#[test]
fn links_are_listed_and_people_who_ask_are_let_in() {
    let bench = Bench::live();
    let (client, peer) = (&bench.client, PeerId::channel(TEAM));
    let link = |link: &str| tl("chatInviteExported").arg("link", link).arg("admin_id", ME).arg("date", 5);
    let list = |links: Vec<Tl>| ok(tl("messages.exportedChatInvites").arg("count", links.len() as i32).arg("invites", links).arg("users", none()));
    client.load_invites(peer);
    bench.answer("messages.getExportedChatInvites", list(vec![link("main").flag("permanent", true), link("few").arg("usage_limit", 3).arg("usage", 1)]));
    bench.answer("messages.getExportedChatInvites", list(vec![link("old").flag("revoked", true)]));
    let store = client.store.borrow();
    let links = &store.invites[&peer];
    assert_eq!(vec!["main", "few", "old"], links.iter().map(|link| link.link.as_str()).collect::<Vec<_>>());
    assert_eq!("main", store.chats[&peer].invite_link);
    assert_eq!((3, 1, false), (links[1].limit, links[1].used, links[1].is_over(10)));
    assert!(links[2].is_over(10));
    drop(store);

    // The server tells how many wait, and the list is asked for.
    let asks = |users: &[i64]| {
        let people: Vec<Tl> = users.iter().map(|id| tl("chatInviteImporter").flag("requested", true).arg("user_id", *id).arg("date", 9).arg("about", "Hi")).collect();
        ok(tl("messages.chatInviteImporters").arg("count", people.len() as i32).arg("importers", people).arg("users", none()))
    };
    client.load_requests(peer);
    bench.answer("messages.getChatInviteImporters", asks(&[ADA, 300]));
    let waiting = || {
        let store = client.store.borrow();
        (store.chats[&peer].join_requests, store.requests[&peer].iter().map(|request| request.user).collect::<Vec<_>>())
    };
    assert_eq!((2, vec![ADA, 300]), waiting());
    client.answer_request(peer, ADA, true);
    assert_eq!((1, vec![300]), waiting());
    // An answer the server does not take brings the request back.
    bench.answer("messages.hideChatJoinRequest", Err(RpcError { code: 400, message: "CHAT_ADMIN_REQUIRED".into() }));
    bench.answer("messages.getChatInviteImporters", asks(&[ADA, 300]));
    assert_eq!((2, vec![ADA, 300]), waiting());
}

#[test]
fn the_demo_has_links_and_requests_that_work() {
    let bench = Bench::new(false);
    let client = &bench.client;
    client.open_demo();
    let team = ferrogram_core::demo::DEMO_TEAM;
    let links = || client.store.borrow().invites[&team].clone();
    let before = links().len();
    client.save_invite(team, None, InviteRules { title: "Guests".into(), limit: 5, approval: true, ..InviteRules::default() });
    // A link that asks an administrator has no number of uses.
    assert_eq!((before + 1, "Guests", 0, true), (links().len(), links()[0].title.as_str(), links()[0].limit, links()[0].approval));
    let main = client.store.borrow().chats[&team].invite_link.clone();
    client.revoke_invite(team, &main);
    assert_ne!(main, client.store.borrow().chats[&team].invite_link);
    client.delete_invite(team, &main);
    assert!(links().iter().all(|link| link.link != main));

    let asks = client.store.borrow().requests[&team][0].user;
    let members = client.store.borrow().chats[&team].members.len();
    client.answer_request(team, asks, true);
    let store = client.store.borrow();
    assert_eq!((members + 1, 1), (store.chats[&team].members.len(), store.chats[&team].join_requests));
}

#[test]
fn accounts_are_added_switched_and_taken_away() {
    let bench = Bench::live();
    let client = &bench.client;
    let names = || client.accounts.with_untracked(|accounts| accounts.list.iter().map(|one| one.name.clone()).collect::<Vec<_>>());
    client.net.save_session();
    assert_eq!(vec!["Me".to_string()], names());

    // The sign-in of a second one has the API id of the first, and can be given up.
    client.add_account();
    assert_eq!(Mode::Login, client.mode.get_untracked());
    assert!(client.net.has_credentials() && !client.net.session.borrow().authorized);
    assert!(client.store.borrow().chats.is_empty());
    client.cancel_sign_in();
    assert_eq!((Mode::Live, ME), (client.mode.get_untracked(), client.me()));

    client.add_account();
    let second = client.net.slot();
    let ada = tl("user").arg("id", ADA).arg("first_name", "Ada").flag("self", true);
    client.signed_in(&tl("auth.authorization").arg("user", ada).into_object());
    assert_eq!((Mode::Live, ADA), (client.mode.get_untracked(), client.me()));
    assert_eq!(vec!["Me".to_string(), "Ada".to_string()], names());

    client.switch_account(0);
    assert_eq!((Mode::Live, ME, 0), (client.mode.get_untracked(), client.me(), client.net.slot()));
    // The next start opens the one that was open.
    assert_eq!(0, crate::Accounts::load().active);
    client.switch_account(second);
    assert_eq!(ADA, client.me());

    // Signing out opens the one that is left, and nothing of the other stays on the device.
    client.forget_account();
    assert_eq!((Mode::Live, ME), (client.mode.get_untracked(), client.me()));
    assert_eq!(vec!["Me".to_string()], names());
    assert!(crate::net::Net::load_session(second).is_none());
    client.forget_account();
    assert_eq!(Mode::Login, client.mode.get_untracked());
    assert!(names().is_empty());
}

#[test]
fn signing_out_of_the_demo_leaves_nothing() {
    let bench = Bench::new(false);
    bench.client.open_demo();
    bench.client.sign_out();
    assert_eq!(Mode::Login, bench.client.mode.get_untracked());
    assert!(bench.client.store.borrow().chats.is_empty());
}

/// The demo answers at once, in the middle of what asked it: nothing may still hold the store then.
#[test]
fn every_chat_of_the_demo_can_be_looked_at() {
    use ferrogram_core::stats::{GraphState, StatsOf};
    use ferrogram_core::Shelf;
    let bench = Bench::new(false);
    let client = &bench.client;
    client.open_demo();
    let peers: Vec<PeerId> = client.store.borrow().chats.keys().copied().collect();
    assert!(peers.len() > 10);
    let mut counted = 0;
    for peer in peers {
        client.load_similar(peer);
        for shelf in [Shelf::Profile, Shelf::Archive] {
            client.load_shelf(peer, shelf, false);
        }
        let of = StatsOf::Chat(peer);
        client.load_stats(of);
        let graphs = client.store.borrow().stats[&of].graphs.len();
        for at in 0..graphs {
            client.load_graph(of, at);
            client.zoom_graph(of, at, 0);
            client.leave_zoom(of, at);
            counted += usize::from(matches!(client.store.borrow().stats[&of].graphs[at].state, GraphState::Ready(_)));
        }
        let post = client.store.borrow().stats[&of].posts.first().map(|post| post.id);
        if let Some(id) = post {
            client.load_stats(StatsOf::Post(peer, MessageId::server(id)));
        }
        let said: Vec<MessageId> = client.store.borrow().thread(ThreadKey::chat(peer)).map(|thread| thread.messages.values().map(|message| message.id).collect()).unwrap_or_default();
        for id in said {
            client.write_out(peer, id, true);
        }
    }
    assert!(counted > 0, "some graphs are there");
    client.load_saved_chats(false);
    client.load_saved_tags();
    client.load_global_privacy();
    let folders: Vec<i32> = client.store.borrow().folders.iter().map(|folder| folder.id).collect();
    for folder in folders {
        client.load_folder_links(folder);
        client.look_for_folder_news(folder);
    }
    bench.run_timers();
}

#[test]
fn a_chat_has_its_own_background_and_theme() {
    let bench = Bench::live();
    let client = &bench.client;
    let ada = PeerId::user(ADA);
    let paper = || {
        let settings = tl("wallPaperSettings").arg("background_color", 0x112233).arg("second_background_color", 0x445566).arg("rotation", 90);
        tl("wallPaperNoFile").arg("id", 7i64).arg("settings", settings)
    };
    // Somebody changes it: the chat has it, and the message shows it.
    let update = tl("updatePeerWallpaper").arg("peer", tl("peerUser").arg("user_id", ADA)).arg("wallpaper", paper());
    client.apply_updates(&TlValue::Object(tl("updateShort").arg("update", update).arg("date", 1).into_object()));
    let backdrop = client.store.borrow().chats[&ada].backdrop.clone().expect("the background of the chat");
    assert_eq!((backdrop.id, backdrop.colors.as_slice(), backdrop.rotation), (7, &[0x112233, 0x445566][..], 90));

    // A theme is set by its emoji, and taken away.
    client.set_style(ada, "🌱");
    let asked = bench.asked("messages.setChatTheme");
    assert_eq!(asked.obj("theme").and_then(|theme| theme.str("emoticon")), Some("🌱"));
    client.set_style(ada, "");
    assert_eq!(bench.asked("messages.setChatTheme").obj("theme").map(|theme| theme.name), Some("inputChatThemeEmpty"));

    // Colours need no file. A refused change shows what the server has.
    client.set_backdrop(ada, &ferrogram_core::Backdrop::fill(&[0xAABBCC]), false);
    let asked = bench.asked("messages.setChatWallPaper");
    assert_eq!(asked.obj("wallpaper").map(|paper| paper.name), Some("inputWallPaperNoFile"));
    assert_eq!(asked.obj("settings").and_then(|settings| settings.int("background_color")), Some(0xAABBCC));
    assert!(!asked.flag("for_both") && !asked.flag("revert"));
    bench.answer("messages.setChatWallPaper", refused(400, "WALLPAPER_INVALID"));
    assert!(bench.open_calls().contains(&"users.getFullUser"));

    // One that the other side chose for both is taken back to the own one.
    client.change(crate::Part::CHATS, |store| store.chats.get_mut(&ada).unwrap().backdrop_theirs = true);
    client.remove_backdrop(ada);
    assert!(bench.asked("messages.setChatWallPaper").flag("revert"));
    assert!(client.store.borrow().chats[&ada].backdrop.is_none());
}

#[test]
fn an_effect_plays_once_for_a_new_message() {
    let bench = Bench::live();
    let client = &bench.client;
    let ada = PeerId::user(ADA);

    // The list names its files by the ids of documents. One effect is hidden behind its sticker.
    client.load_effects();
    let document = |id: i64| {
        tl("document").arg("id", id).arg("access_hash", 5i64).arg("file_reference", vec![1u8]).arg("date", 1).arg("mime_type", "application/x-tgsticker")
            .arg("size", 900i64).arg("dc_id", 2).arg("attributes", Vec::<Tl>::new())
    };
    let hidden = document(31).arg("video_thumbs", vec![tl("videoSize").arg("type", "f").arg("w", 512).arg("h", 512).arg("size", 70)]);
    let effect = |id: i64, emoji: &str, sticker: i64| tl("availableEffect").arg("id", id).arg("emoticon", emoji).arg("effect_sticker_id", sticker);
    let effects = vec![effect(1, "🎉", 30).arg("effect_animation_id", 32i64), effect(2, "🔥", 31).flag("premium_required", true), effect(3, "?", 99)];
    bench.answer(
        "messages.getAvailableEffects",
        ok(tl("messages.availableEffects").arg("hash", 1).arg("effects", effects).arg("documents", vec![document(30), hidden, document(32)])),
    );
    let known = client.store.borrow().effects.clone();
    assert_eq!(known.iter().map(|effect| (effect.id, effect.premium, &*effect.animation.key)).collect::<Vec<_>>(), [
        (1, false, "document/32"),
        (2, true, "document/31/f"),
    ]);
    assert_eq!(known[1].animation.size, 70);

    // What is sent carries it, in the first part only, and shows it at once.
    client.send_text(ThreadKey::chat(ada), "Happy birthday!", SendOptions { effect: 1, ..SendOptions::default() });
    assert_eq!(bench.asked("messages.sendMessage").long("effect"), Some(1));
    let own = client.store.borrow().chats[&ada].top_message.clone().unwrap();
    assert_eq!(own.effect, 1);
    assert!(client.take_effect(ada, own.id) && !client.take_effect(ada, own.id));
    client.send_text(ThreadKey::chat(ada), "And a word without.", SendOptions::default());
    assert_eq!(bench.asked("messages.sendMessage").long("effect"), None);

    // A message that arrives waits until it is seen.
    let peer = || tl("peerUser").arg("user_id", ADA);
    let update = tl("updateNewMessage").arg("message", message(900, peer(), ADA, "Thanks").arg("effect", 2i64)).arg("pts", 11).arg("pts_count", 1);
    client.apply_updates(&TlValue::Object(tl("updateShort").arg("update", update).arg("date", 1).into_object()));
    assert!(client.take_effect(ada, MessageId::server(900)) && !client.take_effect(ada, MessageId::server(900)));
}

#[test]
fn a_video_message_is_sent_with_a_picture_of_it() {
    let bench = Bench::live();
    let film = || crate::host::PickedFile {
        name: "video.mp4".into(),
        mime: "video/mp4".into(),
        bytes: vec![1_u8; 900].into(),
        width: 384,
        height: 384,
        duration: 4.5,
    };
    let key = bench.open(PeerId::user(ADA), Vec::new());
    let once = SendOptions { lasts: Some(Lasts::Once), ..SendOptions::default() };
    bench.client.send_round(key, film(), Some(vec![2_u8; 90].into()), once);
    // First the picture, and then the video.
    bench.answer("upload.saveFilePart", Ok(TlValue::Bool(true)));
    assert!(!bench.open_calls().contains(&"messages.sendMedia"));
    bench.answer("upload.saveFilePart", Ok(TlValue::Bool(true)));
    let asked = bench.asked("messages.sendMedia");
    let media = asked.obj("media").expect("the media");
    assert_eq!(("inputMediaUploadedDocument", Some("video/mp4")), (media.name, media.str("mime_type")));
    assert!(media.obj("thumb").is_some() && media.int("ttl_seconds").is_some());
    let video = crate::convert::objects(media, "attributes").find(|known| known.name == "documentAttributeVideo").expect("a video").clone();
    assert_eq!((true, Some(384), Some(384)), (video.flag("round_message"), video.int("w"), video.int("h")));

    // Without a picture it is a message as well.
    bench.client.send_round(key, film(), None, SendOptions::default());
    bench.answer("upload.saveFilePart", Ok(TlValue::Bool(true)));
    let asked = bench.asked("messages.sendMedia");
    assert!(asked.obj("media").is_some_and(|media| media.obj("thumb").is_none() && media.int("ttl_seconds").is_none()));
}

#[test]
fn the_app_of_a_bot_is_added_to_the_menus_and_opened_in_a_chat() {
    use ferrogram_core::{AppPlaces, MenuApp};
    let bench = Bench::live();
    let client = &bench.client;
    let ada = PeerId::user(ADA);
    let app = |inactive: bool| {
        let places = [tl("attachMenuPeerTypePM"), tl("attachMenuPeerTypeChat")].to_vec();
        tl("attachMenuBot")
            .flag("inactive", inactive)
            .flag("request_write_access", true)
            .flag("show_in_attach_menu", true)
            .flag("show_in_side_menu", true)
            .flag("side_menu_disclaimer_needed", inactive)
            .arg("bot_id", ADA)
            .arg("short_name", "Notes")
            .arg("peer_types", places)
            .arg("icons", Vec::<Tl>::new())
    };
    let found: Rc<RefCell<Option<MenuApp>>> = Rc::default();
    let slot = found.clone();
    client.look_at_menu_app(ADA, move |app| *slot.borrow_mut() = Some(app));
    bench.answer("messages.getAttachMenuBot", ok(tl("attachMenuBotsBot").arg("bot", app(true)).arg("users", Vec::<Tl>::new())));
    let known = found.borrow_mut().take().expect("the bot has an app");
    let places = AppPlaces { people: true, groups: true, ..AppPlaces::default() };
    assert_eq!((Some(places), true, true, false), (known.places, known.main, known.terms, known.added));
    assert!(known.fits(&client.store.borrow(), PeerId::user(ME)) && !known.fits(&client.store.borrow(), ada), "the chat with the bot itself is not among them");

    let added = Rc::new(Cell::new(false));
    let done = added.clone();
    client.put_menu_app(&known, true, move || done.set(true));
    assert!(client.store.borrow().menu_apps.is_empty(), "the server has to agree first");
    bench.answer("messages.toggleBotInAttachMenu", ok(tl("boolTrue")));
    assert!(added.get());
    assert!(client.store.borrow().menu_apps.iter().any(|app| app.bot == ADA && app.added && !app.terms));

    let opened = Rc::new(Cell::new(false));
    let done = opened.clone();
    client.open_web_app(ada, ADA, WebAppDoor::Attach { start: "abc".into() }, "{}", false, move |_| done.set(true));
    let query = bench.asked("messages.requestWebView");
    assert_eq!((Some("abc"), None), (query.str("start_param"), query.str("url")));
    bench.answer("messages.requestWebView", ok(tl("webViewResultUrl").arg("url", "https://example.com/").arg("query_id", 5i64)));
    assert!(opened.get());

    // Another device took it out.
    client.load_menu_apps();
    bench.answer("messages.getAttachMenuBots", ok(tl("attachMenuBots").arg("hash", 0i64).arg("bots", vec![app(true)]).arg("users", Vec::<Tl>::new())));
    assert!(client.store.borrow().menu_apps.is_empty());
}

#[test]
fn a_story_is_counted_and_names_who_shared_it() {
    use ferrogram_core::stats::StatsOf;
    let bench = Bench::live();
    let client = &bench.client;
    let of = StatsOf::Story(PeerId::channel(TEAM), 4);
    client.load_stats(of);
    let told = tl("publicForwardStory").arg("peer", tl("peerUser").arg("user_id", ADA)).arg("story", tl("storyItemDeleted").arg("id", 9));
    let shares = tl("stats.publicForwards").arg("count", 3).arg("forwards", vec![told]).arg("chats", Vec::<Tl>::new()).arg("users", Vec::<Tl>::new());
    bench.answer("stats.getStoryPublicForwards", ok(shares));
    let nothing = || tl("statsGraphError").arg("error", "none");
    bench.answer("stats.getStoryStats", ok(tl("stats.storyStats").arg("views_graph", nothing()).arg("reactions_by_emotion_graph", nothing())));
    let store = client.store.borrow();
    let stats = &store.stats[&of];
    assert_eq!((3, vec![(PeerId::user(ADA), 9)]), (stats.shared_count, stats.shared_stories.clone()));
}

#[test]
fn a_whole_chat_is_written_down_page_by_page() {
    use crate::ExportStep;
    use ferrogram_core::export::ExportWishes;
    let bench = Bench::live();
    let client = &bench.client;
    let ada = PeerId::user(ADA);
    client.change(crate::Part::CHATS, |store| store.ensure_private_chat(ADA));
    assert!(client.can_export(ada));
    let message = |id: i32, date: i32| {
        tl("message").arg("id", id).arg("peer_id", tl("peerUser").arg("user_id", ADA)).arg("date", date).arg("message", format!("Number {id}"))
    };
    let page = |ids: &[i32]| {
        let messages: Vec<Tl> = ids.iter().map(|&id| message(id, 1_700_000_000 + id)).collect();
        tl("messages.messagesSlice").arg("count", 5).arg("messages", messages).arg("chats", Vec::<Tl>::new()).arg("users", Vec::<Tl>::new())
    };
    let over = Rc::new(Cell::new(0));
    let done = over.clone();
    client.start_export(ada, ExportWishes { since: Some(1_700_000_002), ..ExportWishes::default() }, Rc::new(move || done.set(done.get() + 1)));
    bench.answer("messages.getHistory", ok(page(&[5, 4])));
    assert_eq!(Some(ExportStep::Messages { done: 2, of: 5 }), client.export.get_untracked().map(|export| export.step));
    assert!(!bench.open_calls().contains(&"messages.getHistory"), "there is a pause between two pages");
    bench.run_timers();
    assert_eq!(Some(4), bench.asked("messages.getHistory").int("offset_id"));
    // The last one is older than what is wanted, so no more is asked for.
    bench.answer("messages.getHistory", ok(page(&[3, 2, 1])));
    bench.run_timers();
    let Some(ExportStep::Ready { name, archive, messages, files, .. }) = client.export.get_untracked().map(|export| export.step) else { panic!("it is not ready") };
    assert_eq!((1, 4, 0), (over.get(), messages, files));
    assert!(name.ends_with(".zip") && archive.0.starts_with(b"PK\x03\x04"));
    let text = String::from_utf8_lossy(&archive.0);
    assert!(text.contains("Number 2") && !text.contains("Number 1"));
    client.stop_export();
    assert!(client.export.get_untracked().is_none());
}
