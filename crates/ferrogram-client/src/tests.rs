//! The client against a server that is played by the test.

use crate::host::{set_host, set_timer, Host};
use crate::{Client, FileState, LoginStep, Mode, SendOptions};
use ferrogram_core::*;
use ferrogram_mtproto::{tl, MtProtoSession, RpcError, Tl, TlValue};
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::time::Duration;

#[derive(Default)]
struct TestHost {
    kept: RefCell<HashMap<String, String>>,
}

impl Host for TestHost {
    fn socket_open(&self, _: u64, _: i32, _: crate::host::SocketEvents) {}
    fn load(&self, key: &str) -> Option<String> {
        self.kept.borrow().get(key).cloned()
    }
    fn save(&self, key: &str, value: &str) {
        self.kept.borrow_mut().insert(key.into(), value.into());
    }
}

type Timers = Rc<RefCell<VecDeque<Box<dyn FnOnce()>>>>;

struct Bench {
    client: Rc<Client>,
    timers: Timers,
}

const ME: i64 = 100;
const ADA: i64 = 200;
const TEAM: i64 = 300;

fn ok(value: Tl) -> crate::net::Answer {
    Ok(TlValue::Object(value.into_object()))
}

fn refused(code: i32, message: &str) -> crate::net::Answer {
    Err(RpcError { code, message: message.into() })
}

fn user(id: i64, name: &str) -> Tl {
    tl("user").arg("id", id).arg("access_hash", id + 1).arg("first_name", name).flag("self", id == ME)
}

fn team() -> Tl {
    tl("channel")
        .flag("megagroup", true)
        .arg("id", TEAM)
        .arg("access_hash", 9i64)
        .arg("title", "Team")
        .arg("photo", tl("chatPhotoEmpty"))
        .arg("date", 1)
}

fn message(id: i32, peer: Tl, from: i64, text: &str) -> Tl {
    tl("message")
        .flag("out", from == ME)
        .arg("id", id)
        .arg("peer_id", peer)
        .arg("from_id", tl("peerUser").arg("user_id", from))
        .arg("date", 1000 + id)
        .arg("message", text)
}

fn with_ada() -> Tl {
    tl("peerUser").arg("user_id", ADA)
}

fn in_team() -> Tl {
    tl("peerChannel").arg("channel_id", TEAM)
}

fn dialog(peer: Tl, top: i32, unread: i32) -> Tl {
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

fn none() -> Vec<Tl> {
    Vec::new()
}

impl Bench {
    fn new(signed_in: bool) -> Self {
        set_host(Rc::new(TestHost::default()));
        let timers: Timers = Rc::default();
        let queue = timers.clone();
        set_timer(Some(Rc::new(move |_: Duration, action| queue.borrow_mut().push_back(action))));
        let client = Client::new();
        let mut session = MtProtoSession::new(1, "0123456789abcdef0123456789abcdef");
        session.authorized = signed_in;
        session.user_id = signed_in.then_some(ME);
        *client.net.session.borrow_mut() = session;
        Self { client, timers }
    }

    /// An account with two chats: Ada with one unread message, and a team.
    fn live() -> Self {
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

    fn answer(&self, name: &str, answer: crate::net::Answer) {
        self.client.net.answer_call(name, answer);
    }

    fn run_timers(&self) {
        let due: Vec<_> = self.timers.borrow_mut().drain(..).collect();
        for action in due {
            action();
        }
    }

    fn open_calls(&self) -> Vec<&'static str> {
        self.client.net.open_calls()
    }

    fn texts(&self, key: ThreadKey) -> Vec<String> {
        let store = self.client.store.borrow();
        store.thread(key).map(|t| t.messages.values().map(|m| m.body.text.clone()).collect()).unwrap_or_default()
    }

    fn open(&self, peer: PeerId, messages: Vec<Tl>) -> ThreadKey {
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
    bench.client.react(peer, id, ReactionKind::Emoji("👍".into()));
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
    client.press_callback(ada, id, vec![1]);
    client.start_bot(ADA, "x");
    client.load_scheduled(ada);
    client.delete_scheduled(ada, id);
    client.send_scheduled_now(ada, id);
    client.search_chat(key, "a", None, |_| {});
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
    client.add_members(team, &[ADA]);
    client.remove_member(team, ADA, false);
    client.restrict_member(team, ADA, Restrictions { send_media: true, ..Restrictions::default() });
    client.set_admin(team, ADA, AdminRights::ALL, "boss");
    client.set_permissions(team, Restrictions::default());
    client.set_slow_mode(team, 10);
    client.renew_invite_link(team);
    client.load_members(team, "a", 0);
    client.load_profile(team);
    client.load_profile(ada);
    client.common_chats(ADA, |_| {});
    client.report(team, "spam", "");
    client.join(team);
    client.clear_history(team, false);
    client.clear_history(ada, true);

    client.add_contact_by_phone("+48600100200", "A", "B", |_| {});
    client.add_contact(ADA, "Ada", "L");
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
    ] {
        assert!(open.contains(&name), "{name} was not called");
    }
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
fn signing_out_of_the_demo_leaves_nothing() {
    let bench = Bench::new(false);
    bench.client.open_demo();
    bench.client.sign_out();
    assert_eq!(Mode::Login, bench.client.mode.get_untracked());
    assert!(bench.client.store.borrow().chats.is_empty());
}
