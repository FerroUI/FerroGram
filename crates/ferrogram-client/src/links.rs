//! Links to Telegram: what they say, and where they lead.

use crate::convert::{self, peer_of};
use crate::peer_actions::Invite;
use crate::{explain, Client, Part};
use ferrogram_core::*;
use ferrogram_mtproto::{call, random_i64, tl, TlValue};

/// The topic of a forum that is there from the start.
const GENERAL: i32 = 1;

/// Where a link to a chat leads within it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Within {
    pub message: Option<i32>,
    /// The topic of a forum.
    pub topic: Option<i32>,
    /// A comment on the message.
    pub comment: Option<i32>,
    /// What a bot is started with.
    pub start: String,
    /// What is put where the user writes, and not sent.
    pub text: String,
    pub profile: bool,
    pub story: Option<i32>,
    /// An album of stories.
    pub album: Option<i32>,
}

/// A bot that a link adds to a group or a channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotGuest {
    pub bot: PeerId,
    pub start: String,
    /// It becomes an administrator who may do this.
    pub rights: Option<AdminRights>,
    pub channel: bool,
}

/// A part of the application that a link opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppPage {
    /// The path of a page of the settings.
    Settings(String),
    Contacts,
    NewGroup,
    NewChannel,
    Search,
}

/// Where a link to Telegram leads.
#[derive(Clone, Debug, PartialEq)]
pub enum LinkTarget {
    Chat { peer: PeerId, within: Within },
    /// The page of a bot: one with a name of its own, or its main page.
    Page { bot: PeerId, name: Option<String>, start: String },
    /// The app of a bot in the menus: for the chat in front, for another one, or for one to choose.
    MenuApp { bot: PeerId, chat: Option<PeerId>, start: String, choose: Option<AppPlaces> },
    AddBot(BotGuest),
    /// The game of a bot, for a chat that is chosen.
    Game { bot: PeerId, name: String },
    /// Words for a chat that is chosen.
    Share(String),
    Invite(Invite),
    /// A folder that somebody shares.
    Folder(crate::FolderInvite),
    App(AppPage),
    /// A link that is not one of Telegram, or a feature that is not here.
    Outside(String),
}

/// The parts of a link to Telegram.
#[derive(Clone, Debug, PartialEq, Eq)]
enum TelegramLink {
    Name { name: String, within: Within },
    Page { name: String, page: Option<String>, start: String },
    MenuApp { bot: String, chat: Option<String>, start: String, choose: Option<AppPlaces> },
    AddBot { bot: String, start: String, rights: Option<AdminRights>, channel: bool },
    Game { bot: String, name: String },
    Private { channel: i64, within: Within },
    Invite(String),
    Folder(String),
    Stickers(String),
    Share(String),
    /// Somebody who showed their contact for a while.
    Contact(String),
    /// A chat with a business, and the first words of it.
    Business(String),
    Person(i64),
    App(AppPage),
}

/// Turns `%2F` and the like into what they stand for.
fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = bytes.get(at + 1..at + 3).filter(|_| bytes[at] == b'%').and_then(|hex| std::str::from_utf8(hex).ok());
        match hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What follows the question mark of a link.
#[derive(Clone, Copy)]
struct Query<'a>(&'a str);

impl Query<'_> {
    fn raw(&self, name: &str) -> Option<&str> {
        self.0.split('&').filter_map(|pair| pair.split_once('=')).find(|(key, _)| *key == name).map(|(_, value)| value)
    }

    fn get(&self, name: &str) -> Option<String> {
        self.raw(name).map(decoded).filter(|value| !value.is_empty())
    }

    /// Words, where a plus is a space.
    fn words(&self, name: &str) -> String {
        self.raw(name).map(|value| decoded(&value.replace('+', " "))).unwrap_or_default()
    }

    fn number(&self, name: &str) -> Option<i32> {
        self.raw(name)?.parse().ok()
    }

    /// Whether a name is there, with a value or without.
    fn has(&self, name: &str) -> bool {
        self.0.split('&').any(|pair| pair.split('=').next() == Some(name))
    }
}

fn is_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether the second part of a link names a page of a bot, and not a message.
fn is_page(name: &str) -> bool {
    name.len() >= 3 && is_name(name) && !is_number(name)
}

/// Words for an input. A name of a bot at the start would ask that bot at once, so a space comes first.
fn for_input(text: String) -> String {
    match text.starts_with('@') {
        true => format!(" {text}"),
        false => text,
    }
}

fn rights_of(words: &str) -> AdminRights {
    let mut rights = AdminRights::default();
    for word in words.split(['+', ' ']) {
        match word {
            "change_info" => rights.change_info = true,
            "post_messages" => rights.post_messages = true,
            "edit_messages" => rights.edit_messages = true,
            "delete_messages" => rights.delete_messages = true,
            "restrict_members" => rights.ban_users = true,
            "invite_users" => rights.invite_users = true,
            "pin_messages" => rights.pin_messages = true,
            "promote_members" => rights.add_admins = true,
            "manage_video_chats" => rights.manage_call = true,
            "manage_topics" => rights.manage_topics = true,
            _ => {}
        }
    }
    rights
}

/// What a link to a name means, when its query asks for more than the chat.
fn asked_of(name: &str, query: Query) -> Option<TelegramLink> {
    let name = name.to_string();
    if let Some(bot) = query.get("attach") {
        let start = query.get("startattach").unwrap_or_default();
        return Some(TelegramLink::MenuApp { bot, chat: Some(name), start, choose: None });
    }
    if query.has("startattach") {
        let choose = query.get("choose").map(|words| AppPlaces::parse(&words)).filter(|places| *places != AppPlaces::default());
        return Some(TelegramLink::MenuApp { bot: name, chat: None, start: query.get("startattach").unwrap_or_default(), choose });
    }
    for (word, channel) in [("startgroup", false), ("startchannel", true)] {
        if query.has(word) {
            let rights = query.get("admin").map(|words| rights_of(&words)).or(channel.then(AdminRights::default));
            return Some(TelegramLink::AddBot { bot: name, start: query.get(word).unwrap_or_default(), rights, channel });
        }
    }
    query.get("game").map(|game| TelegramLink::Game { bot: name, name: game })
}

/// What both kinds of links say with their query about a place in a chat.
fn within(query: Query) -> Within {
    Within {
        message: query.number("post"),
        topic: query.number("thread"),
        comment: query.number("comment"),
        start: query.get("start").unwrap_or_default(),
        text: for_input(query.words("text")),
        profile: query.has("profile"),
        story: query.number("story"),
        album: query.number("album"),
    }
}

fn share(query: Query) -> Option<TelegramLink> {
    let parts = [query.words("url"), query.words("text")];
    let words = parts.iter().map(|part| part.trim()).filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n");
    (!words.is_empty()).then(|| TelegramLink::Share(for_input(words)))
}

/// A link of the kind `tg://action/path?query`.
fn parse_action(rest: &str) -> Option<TelegramLink> {
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let query = Query(query);
    let (action, path) = path.split_once('/').unwrap_or((path, ""));
    let path = path.trim_matches('/');
    Some(match action {
        "resolve" if query.has("appname") || query.has("startapp") => TelegramLink::Page {
            name: query.get("domain")?,
            page: query.get("appname"),
            start: query.get("startapp").unwrap_or_default(),
        },
        "resolve" => {
            let name = query.get("domain").or_else(|| Some(format!("+{}", query.get("phone")?.trim_start_matches('+'))))?;
            asked_of(&name, query).unwrap_or_else(|| TelegramLink::Name { name, within: within(query) })
        }
        "join" => TelegramLink::Invite(query.get("invite")?),
        "privatepost" => TelegramLink::Private {
            channel: query.raw("channel")?.parse().ok()?,
            within: Within { message: Some(query.number("post")?), ..within(query) },
        },
        "addstickers" | "addemoji" => TelegramLink::Stickers(query.get("set")?),
        "addlist" => TelegramLink::Folder(query.get("slug")?),
        "msg_url" | "msg" | "share" => share(query)?,
        "contact" => TelegramLink::Contact(query.get("token")?),
        "message" => TelegramLink::Business(query.get("slug")?),
        "user" => TelegramLink::Person(query.raw("id")?.parse().ok()?),
        "settings" => TelegramLink::App(AppPage::Settings(path.to_string())),
        "contacts" => TelegramLink::App(AppPage::Contacts),
        "new" => TelegramLink::App(match path {
            "group" => AppPage::NewGroup,
            "channel" => AppPage::NewChannel,
            _ => AppPage::Contacts,
        }),
        "chats" if path == "search" => TelegramLink::App(AppPage::Search),
        _ => return None,
    })
}

/// First words of a link that are no names, and what they stand for is not here.
const ELSEWHERE: [&str; 20] = [
    "proxy", "socks", "login", "addtheme", "addstyle", "setlanguage", "boost", "iv", "bg", "nft", "giftcode", "invoice", "call",
    "auction", "newbot", "confirmphone", "passport", "premium_offer", "stars_topup", "joinchannel",
];

fn parse_link(link: &str) -> Option<TelegramLink> {
    if let Some(rest) = link.strip_prefix("tg://").or_else(|| link.strip_prefix("tg:")) {
        return parse_action(rest);
    }
    let rest = link.strip_prefix("https://").or_else(|| link.strip_prefix("http://")).unwrap_or(link);
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    let path = match ["t.me/", "telegram.me/", "telegram.dog/"].iter().find_map(|host| rest.strip_prefix(host)) {
        Some(path) => path.to_string(),
        // The name may stand before the host as well.
        None => {
            let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            let name = rest[..end].strip_suffix(".t.me").filter(|name| is_name(name))?;
            format!("{name}{}", &rest[end..])
        }
    };
    let (path, query) = path.split_once('?').unwrap_or((&path, ""));
    let path = path.split('#').next().unwrap_or(path);
    let query = Query(query.split('#').next().unwrap_or(query));
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let (first, second, last) = (*parts.first()?, parts.get(1).copied(), parts.last().copied());
    let number = |part: Option<&str>| part.and_then(|part| part.parse::<i32>().ok());
    // Of `name/topic/message` the message is the last one.
    let thread = |at: usize| number(parts.get(at).copied().filter(|_| parts.len() > at + 1));
    Some(match first {
        "joinchat" => TelegramLink::Invite(second?.to_string()),
        "addstickers" | "addemoji" => TelegramLink::Stickers(second?.to_string()),
        "addlist" => TelegramLink::Folder(second?.to_string()),
        "share" | "msg" => share(query)?,
        "contact" => TelegramLink::Contact(second?.to_string()),
        "m" => TelegramLink::Business(second?.to_string()),
        "c" => TelegramLink::Private {
            channel: second?.parse().ok()?,
            within: Within { message: Some(number(last.filter(|_| parts.len() > 2))?), topic: thread(2).or(query.number("thread")), ..within(query) },
        },
        "s" => TelegramLink::Name { name: second?.to_string(), within: Within { message: number(parts.get(2).copied()), ..Within::default() } },
        word if ELSEWHERE.contains(&word) => return None,
        // A number is the one of a phone.
        phone if phone.strip_prefix('+').is_some_and(is_number) => {
            asked_of(phone, query).unwrap_or_else(|| TelegramLink::Name { name: phone.to_string(), within: within(query) })
        }
        _ if first.starts_with('+') => TelegramLink::Invite(first[1..].to_string()),
        name if !is_name(name) => return None,
        name if query.has("startapp") || second.is_some_and(is_page) => TelegramLink::Page {
            name: name.to_string(),
            page: second.map(str::to_string),
            start: query.get("startapp").unwrap_or_default(),
        },
        name => {
            let more = second.is_none().then(|| asked_of(name, query)).flatten();
            more.unwrap_or_else(|| {
                let mut within = within(query);
                match second {
                    Some("s") => within.story = number(last.filter(|_| parts.len() > 2)),
                    Some("a") => within.album = number(last.filter(|_| parts.len() > 2)),
                    _ => {
                        within.message = number(last.filter(|_| parts.len() > 1));
                        within.topic = thread(1).or(within.topic);
                    }
                }
                TelegramLink::Name { name: name.to_string(), within }
            })
        }
    })
}

impl Client {
    /// Finds out where a link leads. Links outside of Telegram come back as they are.
    pub fn follow(&self, link: &str, done: impl FnOnce(LinkTarget) + 'static) {
        let Some(target) = parse_link(link) else {
            return done(LinkTarget::Outside(text::with_scheme(link)));
        };
        match target {
            TelegramLink::Name { name, within } => self.find_peer(&name, move |peer| done(LinkTarget::Chat { peer, within })),
            TelegramLink::Page { name, page, start } => {
                self.find_peer(&name, move |bot| done(LinkTarget::Page { bot, name: page, start }));
            }
            TelegramLink::MenuApp { bot, chat, start, choose } => self.find_peer(&bot, move |bot| match chat {
                Some(chat) => crate::client().find_peer(&chat, move |chat| done(LinkTarget::MenuApp { bot, chat: Some(chat), start, choose })),
                None => done(LinkTarget::MenuApp { bot, chat: None, start, choose }),
            }),
            TelegramLink::AddBot { bot, start, rights, channel } => {
                self.find_peer(&bot, move |bot| done(LinkTarget::AddBot(BotGuest { bot, start, rights, channel })));
            }
            TelegramLink::Game { bot, name } => self.find_peer(&bot, move |bot| done(LinkTarget::Game { bot, name })),
            TelegramLink::Private { channel, within } => {
                let peer = PeerId::channel(channel);
                if self.store.borrow().chats.contains_key(&peer) {
                    done(LinkTarget::Chat { peer, within });
                } else {
                    self.complain("You are not a member of this chat.");
                }
            }
            TelegramLink::Person(id) => {
                let known = self.store.borrow().users.contains_key(&id);
                match known {
                    true => done(LinkTarget::Chat { peer: PeerId::user(id), within: Within { profile: true, ..Within::default() } }),
                    false => self.complain("Nothing is known about this person here."),
                }
            }
            TelegramLink::Invite(hash) => self.check_invite(hash, done),
            TelegramLink::Folder(slug) => self.find_folder_link(slug, |invite| done(LinkTarget::Folder(invite))),
            TelegramLink::Share(words) => done(LinkTarget::Share(words)),
            TelegramLink::App(page) => done(LinkTarget::App(page)),
            TelegramLink::Contact(token) => self.find_contact(token, done),
            TelegramLink::Business(slug) => self.find_business(slug, done),
            TelegramLink::Stickers(name) => {
                if !self.is_live() {
                    return done(LinkTarget::Outside(format!("https://t.me/addstickers/{name}")));
                }
                let set = tl("inputStickerSetShortName").arg("short_name", name);
                self.ask_sticker_set(set, |set, installed| {
                    if !installed {
                        crate::client().install_sticker_set(&set, true);
                    }
                    crate::client().say(format!("The stickers “{}” were added.", set.title));
                });
            }
        }
    }

    fn find_contact(&self, token: String, done: impl FnOnce(LinkTarget) + 'static) {
        if !self.is_live() {
            return self.say("The demo has no links to contacts.");
        }
        self.ask(call("contacts.importContactToken").arg("token", token), move |client, value| {
            let Some(user) = value.as_obj().and_then(convert::user) else { return };
            let peer = user.peer();
            client.change(Part::CHATS, |store| {
                store.upsert_user(user);
                store.ensure_private_chat(peer.bare());
            });
            done(LinkTarget::Chat { peer, within: Within { profile: true, ..Within::default() } });
        });
    }

    fn find_business(&self, slug: String, done: impl FnOnce(LinkTarget) + 'static) {
        if !self.is_live() {
            return self.say("The demo has no links to businesses.");
        }
        self.ask(call("account.resolveBusinessChatLink").arg("slug", slug), move |client, value| {
            let Some(object) = value.as_obj() else { return };
            client.take_people(object);
            let Some(peer) = peer_of(object, "peer") else { return };
            if peer.is_user() {
                client.change(Part::CHATS, |store| store.ensure_private_chat(peer.bare()));
            }
            let words = convert::rich_text(object.str("message").unwrap_or_default(), object.vec("entities"));
            done(LinkTarget::Chat { peer, within: Within { text: text::to_markup(&words), ..Within::default() } });
        });
    }

    /// Finds the part of a chat that holds what a link names. In a forum that is a topic, and the
    /// number of a message may be the one of a topic itself.
    pub fn find_part(&self, peer: PeerId, within: &Within, done: impl FnOnce(ThreadKey, Option<MessageId>) + 'static) {
        let (message, topic) = (within.message, within.topic);
        let id = message.map(MessageId::server);
        let (forum, names_topic) = {
            let store = self.store.borrow();
            let chat = store.chats.get(&peer);
            let known = |id: i32| id == GENERAL || chat.is_some_and(|chat| chat.topics.iter().any(|topic| topic.id == id));
            (chat.is_some_and(|chat| chat.forum), message.is_some_and(known))
        };
        match (topic, id) {
            _ if !forum => done(ThreadKey::chat(peer), id),
            (Some(topic), _) => self.know_topic(peer, topic, move |_| done(ThreadKey::part(peer, Some(topic)), id.filter(|_| message != Some(topic)))),
            (None, None) => done(ThreadKey::chat(peer), None),
            (None, Some(_)) if names_topic => done(ThreadKey::part(peer, message), None),
            (None, Some(id)) => {
                let known = self.store.borrow().message(peer, id);
                let found = move |client: &Client, found: Option<(Option<i32>, bool)>| match found {
                    // The first message of a topic says that it was made, and has its number.
                    Some((None, true)) => client.know_topic(peer, message.unwrap_or(GENERAL), move |_| done(ThreadKey::part(peer, message), None)),
                    Some((topic, _)) => {
                        let topic = topic.unwrap_or(GENERAL);
                        client.know_topic(peer, topic, move |_| done(ThreadKey::part(peer, Some(topic)), Some(id)));
                    }
                    None => client.complain("This message is no longer there."),
                };
                let about = |message: &Message| (message.topic, message.service.is_some());
                match known {
                    Some(message) => found(self, Some(about(&message))),
                    None => self.fetch_messages(peer, vec![id], move |messages| found(&crate::client(), messages.first().map(about))),
                }
            }
        }
    }

    fn know_topic(&self, peer: PeerId, topic: i32, then: impl FnOnce(&Client) + 'static) {
        let known = self.store.borrow().chats.get(&peer).is_some_and(|chat| chat.topics.iter().any(|known| known.id == topic));
        match known || !self.is_live() {
            true => then(self),
            false => self.learn_topic(peer, topic, then),
        }
    }

    /// Adds a bot to a group or a channel, as its link asks for.
    pub fn bring_bot(&self, guest: &BotGuest, peer: PeerId) {
        let bot = guest.bot.bare();
        let Some(rights) = guest.rights else { return self.add_bot_to(bot, peer, &guest.start) };
        let names = {
            let store = self.store.borrow();
            (store.peer_name(guest.bot), store.peer_name(peer))
        };
        let (start, channel) = (guest.start.clone(), guest.channel);
        let added = move |client: &Client| {
            client.say(format!("{} is an administrator of {} now.", names.0, names.1));
            client.reload_profile(peer);
            // In a channel nobody can start it.
            if !start.is_empty() && !channel {
                client.start_bot_in(bot, peer, &start);
            }
        };
        if !self.is_live() {
            self.add_members(peer, &[bot]);
            self.set_admin(peer, bot, rights, "");
            return added(self);
        }
        if peer.is_channel() {
            // An administrator without any right still has to be one.
            let query = call("channels.editAdmin")
                .arg("channel", self.input_channel(peer))
                .arg("user_id", self.input_user(bot))
                .arg("admin_rights", convert::admin_rights_tl(&rights).flag("other", true))
                .arg("rank", "");
            return self.ask(query, move |client, value| {
                client.apply_updates(&value);
                added(client);
            });
        }
        let add = call("messages.addChatUser").arg("chat_id", peer.bare()).arg("user_id", self.input_user(bot)).arg("fwd_limit", 0);
        self.try_ask(add, move |client, answer| {
            match answer {
                Ok(value) => {
                    if let Some(updates) = value.as_obj().and_then(|object| object.obj("updates")) {
                        client.apply_updates(&TlValue::Object(updates.clone()));
                    }
                }
                Err(error) if error.message == "USER_ALREADY_PARTICIPANT" => {}
                Err(error) => return client.complain(explain(&error)),
            }
            let query = call("messages.editChatAdmin").arg("chat_id", peer.bare()).arg("user_id", client.input_user(bot)).arg("is_admin", true);
            client.ask(query, move |client, _| added(client));
        });
    }

    fn start_bot_in(&self, bot: i64, peer: PeerId, parameter: &str) {
        let query = call("messages.startBot")
            .arg("bot", self.input_user(bot))
            .arg("peer", self.input_peer(peer))
            .arg("random_id", random_i64())
            .arg("start_param", parameter);
        self.act(query);
    }

    /// Starts a bot in a group, as its links do.
    pub fn add_bot_to(&self, bot: i64, peer: PeerId, parameter: &str) {
        match self.is_live() {
            true => self.start_bot_in(bot, peer, parameter),
            false => self.add_members(peer, &[bot]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{none, ok, user, Bench, ADA, TEAM};
    use std::cell::RefCell;
    use std::rc::Rc;

    fn name(name: &str, within: Within) -> Option<TelegramLink> {
        Some(TelegramLink::Name { name: name.into(), within })
    }

    fn at(message: i32) -> Within {
        Within { message: Some(message), ..Within::default() }
    }

    #[test]
    fn links_to_chats_are_understood() {
        let start = Within { start: "abc".into(), ..Within::default() };
        assert_eq!(name("durov", Within::default()), parse_link("https://t.me/durov"));
        assert_eq!(name("durov", Within::default()), parse_link("https://durov.t.me"));
        assert_eq!(name("durov", at(12)), parse_link("t.me/durov/12"));
        assert_eq!(name("durov", at(12)), parse_link("https://durov.t.me/12?single"));
        assert_eq!(name("durov", at(12)), parse_link("https://t.me/s/durov/12"));
        assert_eq!(name("SomeBot", start), parse_link("https://t.me/SomeBot?start=abc"));
        assert_eq!(name("durov", at(5)), parse_link("tg://resolve?domain=durov&post=5"));
        assert_eq!(name("+4912", Within::default()), parse_link("https://t.me/+4912"));
        assert_eq!(name("+4912", Within::default()), parse_link("tg://resolve?phone=4912"));
        assert_eq!(Some(TelegramLink::Invite("AbC".into())), parse_link("https://t.me/+AbC"));
        assert_eq!(Some(TelegramLink::Invite("AbC".into())), parse_link("https://t.me/joinchat/AbC"));
        assert_eq!(Some(TelegramLink::Invite("4912aB".into())), parse_link("https://t.me/+4912aB"));
        assert_eq!(Some(TelegramLink::Private { channel: 77, within: at(9) }), parse_link("https://t.me/c/77/9"));
        assert_eq!(None, parse_link("https://ferroui.com/durov"));
        assert_eq!(None, parse_link("https://t.me/nft/Gift-1"));
        assert_eq!(None, parse_link("https://t.me/$invoice"));
    }

    #[test]
    fn links_lead_to_topics_comments_and_stories() {
        let topic = Within { topic: Some(3), ..at(12) };
        assert_eq!(name("rust", topic.clone()), parse_link("https://t.me/rust/3/12"));
        assert_eq!(name("rust", topic.clone()), parse_link("https://t.me/rust/12?thread=3"));
        assert_eq!(name("rust", topic.clone()), parse_link("tg://resolve?domain=rust&post=12&thread=3"));
        assert_eq!(Some(TelegramLink::Private { channel: 77, within: topic.clone() }), parse_link("https://t.me/c/77/3/12"));
        assert_eq!(Some(TelegramLink::Private { channel: 77, within: topic }), parse_link("tg://privatepost?channel=77&post=12&thread=3"));
        assert_eq!(name("news", Within { comment: Some(4), ..at(12) }), parse_link("https://t.me/news/12?comment=4"));
        let story = Within { story: Some(8), ..Within::default() };
        assert_eq!(name("ada", story.clone()), parse_link("https://t.me/ada/s/8"));
        assert_eq!(name("ada", story), parse_link("tg://resolve?domain=ada&story=8"));
        let album = Within { album: Some(2), ..Within::default() };
        assert_eq!(name("ada", album.clone()), parse_link("https://t.me/ada/a/2"));
        assert_eq!(name("ada", album), parse_link("tg://resolve?domain=ada&album=2"));
        assert_eq!(name("ada", Within { profile: true, ..Within::default() }), parse_link("https://t.me/ada?profile"));
    }

    #[test]
    fn links_bring_words_along() {
        let text = |text: &str| Within { text: text.into(), ..Within::default() };
        assert_eq!(name("ada", text("Hi there, Ada & co")), parse_link("https://t.me/ada?text=Hi+there%2C%20Ada%20%26%20co"));
        // A bot would be asked at once otherwise.
        assert_eq!(name("ada", text(" @gif cat")), parse_link("https://t.me/ada?text=@gif+cat"));
        let share = |words: &str| Some(TelegramLink::Share(words.into()));
        assert_eq!(share("https://ferroui.com/?a=1\nLook"), parse_link("https://t.me/share/url?url=https%3A%2F%2Fferroui.com%2F%3Fa%3D1&text=Look"));
        assert_eq!(share("https://ferroui.com"), parse_link("https://t.me/share?url=https://ferroui.com"));
        assert_eq!(share("x\ny"), parse_link("tg://msg_url?url=x&text=y"));
        assert_eq!(None, parse_link("https://t.me/share"));
        assert_eq!(Some(TelegramLink::Business("aBc".into())), parse_link("https://t.me/m/aBc"));
        assert_eq!(Some(TelegramLink::Contact("t:k".into())), parse_link("tg://contact?token=t%3Ak"));
    }

    #[test]
    fn links_to_bots_are_understood() {
        let page = |page: Option<&str>, start: &str| {
            Some(TelegramLink::Page { name: "SomeBot".into(), page: page.map(str::to_string), start: start.into() })
        };
        assert_eq!(page(Some("shop"), "abc"), parse_link("https://t.me/SomeBot/shop?startapp=abc"));
        assert_eq!(page(Some("shop"), ""), parse_link("t.me/SomeBot/shop"));
        assert_eq!(page(None, ""), parse_link("https://t.me/SomeBot?startapp"));
        assert_eq!(page(None, "abc"), parse_link("https://t.me/SomeBot?startapp=abc"));
        assert_eq!(page(Some("shop"), "abc"), parse_link("tg://resolve?domain=SomeBot&appname=shop&startapp=abc"));
        let app = |chat: Option<&str>, start: &str, choose: Option<&str>| {
            Some(TelegramLink::MenuApp { bot: "SomeBot".into(), chat: chat.map(str::to_string), start: start.into(), choose: choose.map(AppPlaces::parse) })
        };
        assert_eq!(app(None, "", None), parse_link("https://t.me/SomeBot?startattach"));
        assert_eq!(app(None, "abc", Some("users+groups")), parse_link("https://t.me/SomeBot?startattach=abc&choose=users+groups"));
        assert_eq!(app(Some("ada"), "abc", None), parse_link("https://t.me/ada?attach=SomeBot&startattach=abc"));
        assert_eq!(app(Some("+4912"), "", None), parse_link("tg://resolve?phone=4912&attach=SomeBot"));
        let add = |start: &str, rights: Option<AdminRights>, channel: bool| {
            Some(TelegramLink::AddBot { bot: "SomeBot".into(), start: start.into(), rights, channel })
        };
        let rights = AdminRights { ban_users: true, pin_messages: true, ..AdminRights::default() };
        assert_eq!(add("", None, false), parse_link("https://t.me/SomeBot?startgroup"));
        assert_eq!(add("abc", Some(rights), false), parse_link("https://t.me/SomeBot?startgroup=abc&admin=restrict_members+pin_messages"));
        assert_eq!(add("", Some(AdminRights::default()), true), parse_link("tg://resolve?domain=SomeBot&startchannel"));
        let game = TelegramLink::Game { bot: "SomeBot".into(), name: "chess".into() };
        assert_eq!(Some(game), parse_link("https://t.me/SomeBot?game=chess"));
    }

    #[test]
    fn links_open_parts_of_the_application() {
        let page = |page: AppPage| Some(TelegramLink::App(page));
        assert_eq!(page(AppPage::Settings(String::new())), parse_link("tg://settings"));
        assert_eq!(page(AppPage::Settings("privacy/2sv".into())), parse_link("tg://settings/privacy/2sv"));
        assert_eq!(page(AppPage::Contacts), parse_link("tg://contacts/new"));
        assert_eq!(page(AppPage::NewGroup), parse_link("tg://new/group"));
        assert_eq!(page(AppPage::Search), parse_link("tg:chats/search"));
        assert_eq!(None, parse_link("tg://login?token=x"));
    }

    type Place = (ThreadKey, Option<MessageId>);

    fn part_of(bench: &Bench, within: Within) -> Rc<RefCell<Option<Place>>> {
        let found = Rc::new(RefCell::new(None));
        let told = found.clone();
        bench.client.find_part(PeerId::channel(TEAM), &within, move |key, id| *told.borrow_mut() = Some((key, id)));
        found
    }

    #[test]
    fn a_message_of_a_forum_opens_in_its_topic() {
        let bench = Bench::live();
        let team = PeerId::channel(TEAM);
        assert_eq!(Some((ThreadKey::chat(team), Some(MessageId::server(12)))), *part_of(&bench, at(12)).borrow());
        bench.client.change(Part::CHATS, |store| {
            let chat = store.chats.get_mut(&team).unwrap();
            chat.forum = true;
            chat.topics = vec![Topic { id: 3, ..Topic::default() }];
        });
        let topic = |id| ThreadKey::part(team, Some(id));
        assert_eq!(Some((topic(3), None)), *part_of(&bench, at(3)).borrow());
        assert_eq!(Some((topic(3), Some(MessageId::server(12)))), *part_of(&bench, Within { topic: Some(3), ..at(12) }).borrow());
        // The server knows the topic of a message that is not here.
        let found = part_of(&bench, at(12));
        assert_eq!(None, *found.borrow());
        let reply = tl("messageReplyHeader").flag("forum_topic", true).arg("reply_to_msg_id", 3);
        let message = tl("message").arg("id", 12).arg("peer_id", tl("peerChannel").arg("channel_id", TEAM)).arg("reply_to", reply).arg("date", 1).arg("message", "x");
        let answer = tl("messages.messages").arg("messages", vec![message]).arg("topics", none()).arg("chats", none()).arg("users", none());
        bench.answer("channels.getMessages", ok(answer));
        assert_eq!(Some((topic(3), Some(MessageId::server(12)))), *found.borrow());
    }

    #[test]
    fn a_link_of_a_business_opens_its_chat_with_words() {
        let bench = Bench::live();
        let found = Rc::new(RefCell::new(None));
        let told = found.clone();
        bench.client.follow("https://t.me/m/abc", move |target| *told.borrow_mut() = Some(target));
        let bold = tl("messageEntityBold").arg("offset", 0).arg("length", 2);
        let answer = tl("account.resolvedBusinessChatLinks")
            .arg("peer", tl("peerUser").arg("user_id", ADA))
            .arg("message", "Hi there")
            .arg("entities", vec![bold])
            .arg("chats", none())
            .arg("users", vec![user(ADA, "Ada")]);
        bench.answer("account.resolveBusinessChatLink", ok(answer));
        let within = Within { text: "**Hi** there".into(), ..Within::default() };
        assert_eq!(Some(LinkTarget::Chat { peer: PeerId::user(ADA), within }), *found.borrow());
    }

    #[test]
    fn a_bot_comes_to_a_channel_as_its_administrator() {
        let bench = Bench::live();
        let rights = AdminRights { post_messages: true, ..AdminRights::default() };
        let guest = BotGuest { bot: PeerId::user(ADA), start: "abc".into(), rights: Some(rights), channel: false };
        bench.client.bring_bot(&guest, PeerId::channel(TEAM));
        let asked = bench.asked("channels.editAdmin");
        let given = asked.obj("admin_rights").unwrap();
        assert!(given.flag("post_messages") && given.flag("other") && !given.flag("ban_users"));
        assert!(!bench.open_calls().contains(&"messages.startBot"));
        let updates = tl("updates").arg("updates", none()).arg("users", none()).arg("chats", none()).arg("date", 1).arg("seq", 0);
        bench.answer("channels.editAdmin", ok(updates));
        assert!(bench.open_calls().contains(&"messages.startBot"));
    }
}
