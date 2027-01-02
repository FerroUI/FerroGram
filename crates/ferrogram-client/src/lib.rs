//! The client behind the views: the connection, the sign-in, the updates, the files and every
//! action of the user.
//!
//! [`Client`] holds the [`Store`] and a few signals that count its changes. A view reads the store
//! through [`Client::read`], which makes it depend on the parts it names, and changes it only by
//! the actions. The demo workspace uses the same store and the same actions; only the calls to the
//! server are left out.

mod account_settings;
mod accounts;
mod actions;
mod articles;
mod backdrops;
mod bots;
mod chat_actions;
pub mod convert;
mod custom_emoji;
mod effects;
mod demo;
mod export;
mod folder_links;
mod global_privacy;
mod files;
mod group_settings;
pub mod host;
mod invites;
mod links;
mod login;
mod menu_apps;
pub mod net;
mod notify;
mod passcode;
mod passing;
mod password;
mod peer_actions;
mod peer_bar;
mod reading;
mod saved;
mod settings;
mod shelf;
mod similar;
mod spoken;
mod sponsored;
mod stats;
mod stories;
mod tasks;
#[cfg(test)]
mod tests;
mod updates;
mod web_apps;

pub use accounts::{Account, Accounts, MOST_ACCOUNTS};
pub use actions::{upload_key, MediaKind, SearchResult, SendOptions};
pub use articles::ArticleState;
pub use export::{Export, ExportStep};
pub use files::{FileState, Files};
pub use group_settings::GroupSwitch;
pub use invites::InviteRules;
pub use login::{CodeKind, LoginState, LoginStep};
pub use net::LinkState;
pub use notify::{Banner, Permission, Target, MOST_TONES, TONE_BYTES, TONE_SECONDS};
pub use passcode::{LOCK_AFTER, SHORTEST_PASSCODE};
pub use password::PasswordState;
pub use links::{AppPage, BotGuest, LinkTarget, Within};
pub use peer_actions::Invite;
pub use reading::{Unseen, LANGUAGES};
pub use folder_links::FolderInvite;
pub use saved::TAG_NAME;
pub use settings::{Contrast, Motion, PanelPlace, Settings, ThemeChoice};
pub use sponsored::ReportStep;
pub use stories::StoryViewer;
pub use tasks::{MOST_TASKS, TASK_LENGTH};
pub use web_apps::{WebApp, WebAppDoor, WebAppPage};

use ferrogram_core::{time, MessageId, PeerId, Store, ThreadKey};
use ferrogram_mtproto::{MtProtoSession, RpcError, Tl, TlValue};
use ferroui_base::ferro_thread_local;
use ferroui_view::{signal, Owner, Signal};
use host::after;
use net::{Net, NetEvent};
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

/// The parts of the store that change together.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Part(u8);

impl Part {
    /// The chats: the list, people, unread counts, who is typing.
    pub const CHATS: Part = Part(1);
    /// The messages of the open chats.
    pub const MESSAGES: Part = Part(2);
    /// The account: folders, contacts, sessions, stickers, stories.
    pub const ACCOUNT: Part = Part(4);
    /// The messages that are shown in another language, and the voice messages that are shown as text.
    pub const TRANSLATIONS: Part = Part(8);
    pub const ALL: Part = Part(15);

    pub const fn and(self, other: Part) -> Part {
        Part(self.0 | other.0)
    }

    const fn has(self, other: Part) -> bool {
        self.0 & other.0 != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Nobody is signed in.
    Login,
    /// The workspace with invented content, without a network.
    Demo,
    Live,
}

/// A short message about what happened, shown above the views for a while.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub id: u64,
    pub text: String,
    pub error: bool,
}

pub struct Client {
    weak: Weak<Client>,
    pub net: Rc<Net>,
    pub store: RefCell<Store>,
    parts: [Signal<u64>; 4],
    pub mode: Signal<Mode>,
    pub link: Signal<LinkState>,
    /// The chats and messages are being brought up to date after a pause.
    pub updating: Signal<bool>,
    pub login: Signal<LoginState>,
    pub settings: Signal<Settings>,
    /// The accounts of this device.
    pub accounts: Signal<Accounts>,
    pub notice: Signal<Option<Notice>>,
    /// The time, once a minute: for what says how long ago something was.
    pub minute: Signal<i64>,
    pub files: Files,
    emoji: custom_emoji::CustomEmoji,
    notifier: notify::Notifier,
    position: RefCell<updates::Position>,
    /// The chat the user is looking at, which needs no notifications.
    active: Cell<Option<ThreadKey>>,
    /// When the open chat is asked for news, if the server sends none of it.
    watch_at: Cell<u32>,
    seconds: Cell<u32>,
    turn: Cell<usize>,
    notices: Cell<u64>,
    code_hash: RefCell<String>,
    asked: RefCell<std::collections::HashSet<String>>,
    /// New messages whose effect has not been seen.
    waiting_effects: RefCell<std::collections::HashSet<(PeerId, MessageId)>>,
    typing_sent: Cell<i64>,
    /// The page of a bot whose answer the server took last.
    answered: Signal<Option<i64>>,
    /// A chat that is written down.
    pub export: Signal<Option<Export>>,
    export_job: RefCell<Option<Rc<export::Job>>>,
    /// What passes and was opened here, with the time when it is gone. What is opened once has none.
    opened: RefCell<std::collections::HashMap<(PeerId, MessageId), i64>>,
    articles: RefCell<std::collections::HashMap<String, Signal<ArticleState>>>,
    /// The minutes until the application locks itself, when it has a passcode.
    passcode: Signal<Option<u32>>,
    locked: Signal<bool>,
    touched_at: Cell<i64>,
    /// How many wrong passcodes were tried, and when the next may be.
    tries: Cell<u32>,
    try_at: Cell<i64>,
}

ferro_thread_local! {
    static CLIENT: RefCell<Option<Rc<Client>>> = const { RefCell::new(None) };
}

/// The client of the application. It is made when it is first asked for, after the host is set.
pub fn client() -> Rc<Client> {
    if let Some(client) = CLIENT.with(|slot| slot.borrow().clone()) {
        return client;
    }
    let client = Client::new();
    CLIENT.with(|slot| *slot.borrow_mut() = Some(client.clone()));
    client
}

impl Client {
    pub fn new() -> Rc<Self> {
        let owner = Owner::new_root();
        let accounts = Accounts::load();
        let session = Net::load_session(accounts.active).unwrap_or_else(|| MtProtoSession::new(0, ""));
        let net = Net::new(session, accounts.active);
        let client = owner.with(|| {
            Rc::new_cyclic(|weak: &Weak<Client>| Client {
                weak: weak.clone(),
                net,
                store: RefCell::new(Store::default()),
                parts: [signal(0), signal(0), signal(0), signal(0)],
                mode: signal(Mode::Login),
                link: signal(LinkState::Offline),
                updating: signal(false),
                login: signal(LoginState::default()),
                settings: signal(Settings::load()),
                accounts: signal(accounts),
                notice: signal(None),
                minute: signal(time::now()),
                files: Files::new(owner.clone()),
                emoji: custom_emoji::CustomEmoji::new(owner.clone()),
                notifier: notify::Notifier::new(),
                position: RefCell::default(),
                active: Cell::new(None),
                watch_at: Cell::new(0),
                seconds: Cell::new(0),
                turn: Cell::new(0),
                notices: Cell::new(0),
                code_hash: RefCell::default(),
                asked: RefCell::default(),
                waiting_effects: RefCell::default(),
                typing_sent: Cell::new(0),
                answered: signal(None),
                export: signal(None),
                export_job: RefCell::default(),
                opened: RefCell::default(),
                articles: RefCell::default(),
                passcode: signal(None),
                locked: signal(false),
                touched_at: Cell::new(time::now()),
                tries: Cell::new(0),
                try_at: Cell::new(0),
            })
        });
        let weak = client.weak.clone();
        client.net.listen(Rc::new(move |event| {
            if let Some(client) = weak.upgrade() {
                client.net_event(event);
            }
        }));
        client
    }

    pub(crate) fn rc(&self) -> Rc<Client> {
        self.weak.upgrade().expect("the client is alive while it is used")
    }

    /// Starts the clock, and the account that was signed in before.
    pub fn start(&self) {
        self.tick_later();
        self.start_notifications();
        self.refresh_lock();
        if passcode::is_sealed() {
            // The accounts are read when the passcode is known.
            self.locked.set(true);
        } else if !self.is_demo() {
            self.open_account();
        }
    }

    /// Goes on with the account whose session was read, or to the sign-in.
    fn open_account(&self) {
        if self.net.session.borrow().authorized {
            self.start_live();
        } else {
            self.begin_login();
        }
    }

    fn tick_later(&self) {
        let weak = self.weak.clone();
        after(Duration::from_secs(1), move || {
            if let Some(client) = weak.upgrade() {
                client.tick();
                client.tick_later();
            }
        });
    }

    fn tick(&self) {
        let second = self.seconds.get().wrapping_add(1);
        self.seconds.set(second);
        let now = time::now();
        ferroui_view::batch(|| {
            self.net.tick();
            self.login_tick(now);
            self.lock_when_left(now);
            self.watch_open(second);
            if self.store.borrow_mut().expire(now) {
                self.touch(Part::CHATS);
            }
            if second % 30 == 0 {
                self.minute.set(now);
            }
        });
    }

    // ---- The store --------------------------------------------------------------------------

    /// Tells the views that parts of the store changed.
    pub fn touch(&self, parts: Part) {
        for (index, signal) in self.parts.iter().enumerate() {
            if parts.has(Part(1 << index)) {
                signal.update(|count| *count += 1);
            }
        }
        if parts.has(Part::CHATS.and(Part::ACCOUNT)) {
            self.drop_read();
        }
    }

    /// Makes the caller depend on parts of the store.
    pub fn track(&self, parts: Part) {
        for (index, signal) in self.parts.iter().enumerate() {
            if parts.has(Part(1 << index)) {
                signal.with(|_| ());
            }
        }
    }

    /// Reads the store and makes the caller depend on the parts it names.
    pub fn read<R>(&self, parts: Part, read: impl FnOnce(&Store) -> R) -> R {
        self.track(parts);
        read(&self.store.borrow())
    }

    /// Changes the store and tells the views.
    pub fn change<R>(&self, parts: Part, change: impl FnOnce(&mut Store) -> R) -> R {
        let result = change(&mut self.store.borrow_mut());
        self.touch(parts);
        result
    }

    pub fn me(&self) -> i64 {
        self.store.borrow().me
    }

    pub fn is_live(&self) -> bool {
        self.mode.get_untracked() == Mode::Live
    }

    pub fn is_demo(&self) -> bool {
        self.mode.get_untracked() == Mode::Demo
    }

    /// Changes the settings of the device and keeps them.
    pub fn set(&self, change: impl FnOnce(&mut Settings)) {
        let mut settings = self.settings.get_untracked();
        let badge = |settings: &Settings| (settings.badge, settings.badge_muted, settings.badge_chats);
        let before = badge(&settings);
        change(&mut settings);
        settings.save();
        let counts = badge(&settings) != before;
        self.settings.set_if_changed(settings);
        if counts {
            self.publish_unread();
        }
    }

    /// The chat the user is looking at.
    pub fn set_active(&self, key: Option<ThreadKey>) {
        if self.active.replace(key) != key {
            self.watch_at.set(self.seconds.get() + 3);
            self.sees_chat();
        }
    }

    /// The server sends nothing from a channel or group the user is no member of. While such a chat
    /// is open, it is asked for news as often as the server allows.
    fn watch_open(&self, second: u32) {
        let Some(key) = self.active.get().filter(|key| key.peer.is_channel()) else { return };
        if second < self.watch_at.get() || !self.is_live() || !self.is_seen() {
            return;
        }
        let left = self.store.borrow().chats.get(&key.peer).is_some_and(|chat| chat.left);
        if left {
            self.watch_at.set(second + 15);
            self.channel_difference(key.peer);
        }
    }

    // ---- Notices ----------------------------------------------------------------------------

    pub fn say(&self, text: impl Into<String>) {
        self.show_notice(text.into(), false);
    }

    pub fn complain(&self, text: impl Into<String>) {
        self.show_notice(text.into(), true);
    }

    fn show_notice(&self, text: String, error: bool) {
        let id = self.notices.get() + 1;
        self.notices.set(id);
        self.notice.set(Some(Notice { id, text, error }));
        let weak = self.weak.clone();
        after(Duration::from_secs(if error { 6 } else { 4 }), move || {
            let Some(client) = weak.upgrade() else { return };
            if client.notice.with_untracked(|notice| notice.as_ref().is_some_and(|notice| notice.id == id)) {
                client.notice.set(None);
            }
        });
    }

    // ---- Calls ------------------------------------------------------------------------------

    /// Calls a function of the server and hands the answer over. Failures are shown.
    pub(crate) fn ask(&self, query: Tl, done: impl FnOnce(&Client, TlValue) + 'static) {
        let weak = self.weak.clone();
        self.net.call(query, move |answer| {
            let Some(client) = weak.upgrade() else { return };
            ferroui_view::batch(|| match answer {
                Ok(value) => done(&client, value),
                Err(error) => client.complain(explain(&error)),
            });
        });
    }

    /// Calls a function of the server and hands over the answer or the error.
    pub(crate) fn try_ask(&self, query: Tl, done: impl FnOnce(&Client, Result<TlValue, RpcError>) + 'static) {
        let weak = self.weak.clone();
        self.net.call(query, move |answer| {
            if let Some(client) = weak.upgrade() {
                ferroui_view::batch(|| done(&client, answer));
            }
        });
    }

    /// Calls a function whose answer is a set of updates.
    pub(crate) fn act(&self, query: Tl) {
        self.ask(query, |client, value| client.apply_updates(&value));
    }

    /// Asks for something once per session.
    pub(crate) fn first_time(&self, what: impl Into<String>) -> bool {
        self.asked.borrow_mut().insert(what.into())
    }

    pub(crate) fn forget_asked(&self, what: &str) {
        self.asked.borrow_mut().remove(what);
    }

    fn net_event(&self, event: NetEvent) {
        ferroui_view::batch(|| match event {
            NetEvent::State(state) => self.link.set_if_changed(state),
            NetEvent::Ready => {
                if self.net.session.borrow().authorized {
                    self.catch_up();
                } else {
                    self.login_connected();
                }
            }
            NetEvent::SessionCreated => {
                if self.net.session.borrow().authorized {
                    self.catch_up();
                }
            }
            NetEvent::Update(update) => self.apply_updates(&update),
            NetEvent::SessionChanged => self.net.save_session(),
            NetEvent::SignedOut => {
                self.forget_account();
                self.complain("This device was signed out. Sign in again to go on.");
            }
        });
    }

    /// Drops everything about the account and shows the sign-in.
    pub(crate) fn forget_account(&self) {
        self.net.shut_down();
        self.forget_notifications();
        self.forget_web_apps();
        {
            let mut session = self.net.session.borrow_mut();
            let (api_id, api_hash, dc) = (session.api_id, session.api_hash.clone(), session.active_dc);
            *session = MtProtoSession::new(api_id, api_hash);
            session.active_dc = dc;
        }
        self.net.save_session();
        self.leave_account();
        self.drop_account();
    }

    /// Clears what was loaded for an account, and lets the interface close what it shows of it.
    fn leave_account(&self) {
        self.leave_notifications();
        self.reset_store();
        self.publish_unread();
        self.mode.set_if_changed(Mode::Login);
    }

    fn reset_store(&self) {
        self.change(Part::ALL, Store::clear);
        *self.position.borrow_mut() = Default::default();
        self.asked.borrow_mut().clear();
        self.waiting_effects.borrow_mut().clear();
        self.opened.borrow_mut().clear();
        self.articles.borrow_mut().clear();
        self.stop_export();
        self.files.clear();
        self.emoji.clear();
        self.active.set(None);
    }

    /// A message by its place, wherever it is loaded.
    pub fn message(&self, peer: PeerId, id: MessageId) -> Option<ferrogram_core::MessageRef> {
        self.store.borrow().message(peer, id)
    }
}

/// An error of the server in words.
pub fn explain(error: &RpcError) -> String {
    if let Some(seconds) = net::flood_wait(error) {
        let wait = match seconds {
            ..=90 => format!("{seconds} seconds"),
            91..=5400 => format!("{} minutes", seconds.div_ceil(60)),
            _ => format!("{} hours", seconds.div_ceil(3600)),
        };
        return format!("Too many attempts. Telegram asks to wait {wait}.");
    }
    match error.message.as_str() {
        "API_ID_INVALID" => "Telegram does not know this API id and hash. Check them at my.telegram.org.",
        "API_ID_PUBLISHED_FLOOD" => "This API id is blocked because it was published. Use one of your own.",
        "PHONE_NUMBER_INVALID" => "This is not a valid phone number. Include the country code.",
        "PHONE_NUMBER_BANNED" => "This phone number is banned from Telegram.",
        "PHONE_NUMBER_FLOOD" => "Too many attempts with this phone number. Try again later.",
        "PHONE_CODE_INVALID" | "CODE_INVALID" => "The code is wrong. Check it and try again.",
        "PHONE_CODE_EXPIRED" => "The code has expired. Ask for a new one.",
        "PHONE_CODE_EMPTY" => "Enter the code.",
        "PASSWORD_HASH_INVALID" => "The password is wrong. Try again.",
        "PASSWORD_RECOVERY_NA" => "This account has no e-mail address to recover the password with.",
        "ACCESS_TOKEN_INVALID" | "ACCESS_TOKEN_EXPIRED" => "Telegram does not know this bot token.",
        "SESSION_REVOKED" => "This session was ended from another device.",
        "USER_PRIVACY_RESTRICTED" => "The privacy settings of this person do not allow it.",
        "USER_NOT_MUTUAL_CONTACT" => "This is possible only when both of you are contacts.",
        "USER_CHANNELS_TOO_MUCH" => "This person is in too many groups and channels.",
        "CHANNELS_TOO_MUCH" => "You are in too many groups and channels.",
        "USER_ALREADY_PARTICIPANT" => "You are a member already.",
        "INVITE_HASH_EXPIRED" | "INVITE_HASH_INVALID" => "This invite link is no longer valid.",
        "INVITE_REQUEST_SENT" => "The request to join was sent.",
        "USERNAME_INVALID" => "A username has 5 to 32 letters, digits or underscores and starts with a letter.",
        "USERNAME_OCCUPIED" | "USERNAME_PURCHASE_AVAILABLE" => "This username is taken.",
        "USERNAME_NOT_OCCUPIED" => "Nobody has this username.",
        "USERNAME_NOT_MODIFIED" | "CHAT_NOT_MODIFIED" | "MESSAGE_NOT_MODIFIED" => "Nothing was changed.",
        "CHAT_ADMIN_REQUIRED" | "RIGHT_FORBIDDEN" => "Only administrators with this right can do it.",
        "CHAT_WRITE_FORBIDDEN" | "USER_BANNED_IN_CHANNEL" => "You may not write here.",
        "CHAT_SEND_MEDIA_FORBIDDEN" | "CHAT_SEND_PHOTOS_FORBIDDEN" | "CHAT_SEND_DOCS_FORBIDDEN" => {
            "Files may not be sent here."
        }
        "CHAT_SEND_STICKERS_FORBIDDEN" | "CHAT_SEND_GIFS_FORBIDDEN" => "Stickers and GIFs may not be sent here.",
        "CHAT_SEND_POLL_FORBIDDEN" => "Polls may not be sent here.",
        "CHAT_SEND_VOICES_FORBIDDEN" => "Voice messages may not be sent here.",
        "CHAT_FORWARDS_RESTRICTED" => "Messages of this chat may not be forwarded.",
        "MESSAGE_EDIT_TIME_EXPIRED" => "This message is too old to be edited.",
        "MESSAGE_AUTHOR_REQUIRED" => "Only the author can edit this message.",
        "MESSAGE_DELETE_FORBIDDEN" => "This message cannot be deleted.",
        "MESSAGE_TOO_LONG" | "MEDIA_CAPTION_TOO_LONG" => "The text is too long.",
        "PEER_FLOOD" => "Telegram limits messages of this account to strangers for now.",
        "REACTION_INVALID" | "REACTIONS_TOO_MANY" => "This reaction is not allowed here.",
        "BOT_RESPONSE_TIMEOUT" => "The bot did not answer in time.",
        "FILE_PARTS_INVALID" | "FILE_PART_TOO_BIG" => "The file is too large.",
        "IMAGE_PROCESS_FAILED" | "PHOTO_INVALID_DIMENSIONS" | "PHOTO_EXT_INVALID" => {
            "Telegram could not read the picture. Send it as a file."
        }
        "FILTERS_TOO_MUCH" => "There are too many folders.",
        "PINNED_DIALOGS_TOO_MUCH" => "Too many chats are pinned.",
        "TAKEOUT_INIT_DELAY" | "FRESH_RESET_AUTHORISATION_FORBIDDEN" => {
            "A new session cannot do this in its first 24 hours."
        }
        "SCHEDULE_DATE_INVALID" | "SCHEDULE_DATE_TOO_LATE" => "This time cannot be used. Choose one within a year.",
        "STORIES_TOO_MUCH" => "You have posted as many stories as Telegram allows at once.",
        "STORY_PERIOD_INVALID" => "This time is only for Telegram Premium.",
        name if name.starts_with("STORY_SEND_FLOOD") => "You have posted as many stories as Telegram allows for now.",
        "TODO_ITEMS_EMPTY" | "TODO_ITEM_INVALID" => "A checklist needs at least one task.",
        "TODO_NOT_MODIFIED" => "Nothing was changed.",
        "CHAT_DISCUSSION_UNALLOWED" | "CHAT_TODO_FORBIDDEN" => "This is not allowed here.",
        "MEGAGROUP_PREHISTORY_HIDDEN" => "New members have to see the earlier messages of the group first.",
        "LINK_NOT_MODIFIED" => "Nothing was changed.",
        "SEND_AS_PEER_INVALID" => "You cannot write as this here.",
        "PREMIUM_ACCOUNT_REQUIRED" => "This is only for Telegram Premium.",
        "TRANSLATE_REQ_QUOTA_EXCEEDED" => "Too many translations. Try again later.",
        "TRANSLATIONS_DISABLED" | "TO_LANG_INVALID" => "Telegram cannot translate to this language.",
        "TRANSLATE_REQ_FAILED" | "INPUT_TEXT_EMPTY" => "This message could not be translated.",
        "TRANSCRIPTION_FAILED" | "MSG_VOICE_MISSING" => "Telegram could not write this message out.",
        "NEW_SETTINGS_INVALID" | "NEW_SALT_INVALID" => "This password cannot be used.",
        "EMAIL_INVALID" => "This is not a valid e-mail address.",
        "EMAIL_HASH_EXPIRED" => "The code has expired. Start again.",
        "INLINE_RESULT_EXPIRED" | "QUERY_ID_INVALID" => "These results are too old. Write to the bot again.",
        "BOT_INLINE_DISABLED" | "BOT_INVALID" => "This bot offers nothing here.",
        "CHAT_SEND_INLINE_FORBIDDEN" => "Bots may not be used here.",
        "MSG_TOO_OLD" | "CHAT_TOO_BIG" => "Telegram does not tell who has read this message.",
        other => {
            let words = other.replace('_', " ").to_lowercase();
            return match error.code {
                0 => other.to_string(),
                _ => format!("Telegram answered: {words}."),
            };
        }
    }
    .to_string()
}
