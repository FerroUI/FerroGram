//! A workspace with invented people that shows what the client can do without an account.

use crate::art::{self, Art, Mood};
use crate::backdrop::Backdrop;
use crate::bar::{HelperBot, PeerBar, Stranger};
use crate::model::*;
use crate::saved::{SavedTag, HIDDEN_AUTHOR};
use crate::notify::{NotifyPlace, NotifySettings};
use crate::sample_pdfs;
use crate::shelf::{Shelf, StoryAlbum, StoryShelf};
use crate::sponsored::{SponsorInfo, Sponsored, SponsoredList};
use crate::store::{LoadedPart, Store};
use crate::text::parse_markup;
use std::rc::Rc;

mod articles;
pub use articles::article;

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// The user of the demo workspace.
pub const DEMO_ME: i64 = 1000;

const ADA: i64 = 1001;
const MAYA: i64 = 1002;
const NOAH: i64 = 1003;
const INES: i64 = 1004;
const LEO: i64 = 1005;
const SARA: i64 = 1006;
const OMAR: i64 = 1007;
const YUKI: i64 = 1008;
/// Two people who ask to join the team.
const ASKS_FIRST: i64 = 1009;
const ASKS_SECOND: i64 = 1010;
pub const DEMO_BOT: i64 = 1020;
/// The bot that answers in a chat for the user.
const DEMO_HELPER: i64 = 1012;
const SERVICE: i64 = 777_000;

pub const DEMO_TEAM: PeerId = PeerId::channel(2001);
const NEWS: PeerId = PeerId::channel(2002);
const FORUM: PeerId = PeerId::channel(2003);
const TRIP: PeerId = PeerId::group(2004);
const PHOTOS: PeerId = PeerId::channel(2005);
const TALK: PeerId = PeerId::channel(2006);

pub fn picture(key: &str, art: Art) -> Picture {
    Picture {
        width: art.width,
        height: art.height,
        file: FileRef::memory(format!("demo/{key}"), art.png),
        tiny: None,
    }
}

fn photo(seed: u32, width: usize, height: usize) -> Photo {
    let preview = picture(&format!("photo-{seed}-{width}x{height}"), art::landscape(seed, width, height));
    Photo { id: 5000 + seed as i64, full: preview.clone(), preview, spoiler: false }
}

/// A photo with the small picture that is shown before it is opened.
fn covered(mut photo: Photo, seed: u32) -> Photo {
    photo.preview.tiny = Some(Blob(art::landscape(seed, 24, 18).png.into()));
    photo
}

/// A sponsored message as a channel could have one. Nobody pays for it: it leads to the site of the
/// library this application is made with.
pub fn advert() -> Sponsored {
    Sponsored {
        id: std::rc::Rc::from(*b"demo"),
        url: "https://ferroui.com".into(),
        title: "FerroUI".into(),
        body: parse_markup("One interface in Rust for the desktop, the phone and the browser. This is how a **sponsored message** looks in the demo."),
        button: "Open the site".into(),
        recommended: false,
        can_report: true,
        sponsor: SponsorInfo { who: "The demo of FerroGram.".into(), more: "Nobody paid for this message. https://ferroui.com".into() },
        photo: Some(photo(3, 120, 120)),
        media: None,
        color: None,
        seconds: (4, 20),
    }
}

/// The sponsored messages of the demo: one in its channel.
pub fn sponsored(peer: PeerId, now: i64) -> Option<SponsoredList> {
    (peer == NEWS).then(|| SponsoredList { loaded: now, delays: (2, 10), messages: vec![std::rc::Rc::new(advert())], ..SponsoredList::default() })
}

/// The same with a picture or with a video.
pub fn advert_with(video: bool) -> Sponsored {
    let media = match video {
        false => Media::Photo(photo(4, 640, 320)),
        true => Media::Document(film(6031, "sintel-sample.mp4", 423_728, (640, 360), 12.0, DocumentKind::Video { round: false })),
    };
    Sponsored { id: std::rc::Rc::from([video as u8, 1]), media: Some(media), ..advert() }
}

fn document(id: i64, name: &str, mime: &str, bytes: impl Into<std::rc::Rc<[u8]>>) -> Document {
    Document {
        id,
        file: FileRef::memory(format!("demo/file-{id}"), bytes),
        name: name.into(),
        mime: mime.into(),
        width: 0,
        height: 0,
        duration: 0.0,
        thumb: None,
        kind: DocumentKind::File,
        spoiler: false,
    }
}

fn sticker_id(mood: Mood) -> i64 {
    7000 + mood as i64
}

/// A sticker in place of an emoji of a text.
fn in_text(mood: Mood) -> String {
    let (_, emoji) = Mood::ALL.into_iter().find(|(known, _)| *known == mood).expect("every mood has an emoji");
    format!("![{emoji}](tg://emoji?id={})", sticker_id(mood))
}

pub fn sticker(mood: Mood) -> Document {
    let (_, emoji) = Mood::ALL.into_iter().find(|(known, _)| *known == mood).expect("every mood has an emoji");
    let art = art::sticker(mood, 256);
    let (width, height) = (art.width, art.height);
    let moving = crate::robot::moving_sticker(mood);
    let mut document = document(sticker_id(mood), "sticker.tgs", "application/x-tgsticker", moving);
    document.thumb = Some(picture(&format!("sticker-{}", mood as i64), art));
    document.width = width;
    document.height = height;
    document.kind = DocumentKind::Sticker {
        emoji: emoji.into(),
        set_id: 1,
        set_hash: 0,
        format: StickerFormat::Animated,
    };
    document
}

/// A file that lies beside the application.
fn beside(name: &str, size: i64) -> FileRef {
    FileRef { key: format!("demo/{name}").into(), source: FileSource::Url(format!("media/{name}").into()), dc: 0, size }
}

/// A sticker made of video, with an alpha channel.
pub fn planet() -> Document {
    let mut planet = document(7100, "sticker.webm", "video/webm", Vec::new());
    planet.file = beside("planet.webm", 60_556);
    (planet.width, planet.height) = (320, 320);
    planet.duration = 2.0;
    planet.thumb = Some(Picture { width: 320, height: 320, file: beside("planet.webp", 8_066), tiny: None });
    planet.kind = DocumentKind::Sticker { emoji: "🪐".into(), set_id: 2, set_hash: 0, format: StickerFormat::Video };
    planet
}

fn voice(id: i64, notes: &[u32], seconds: f32) -> Media {
    let (wav, waveform) = art::melody(notes, seconds);
    let mut document = document(id, "voice.wav", "audio/wav", wav);
    document.duration = seconds as f64;
    document.kind = DocumentKind::Voice { waveform: waveform.into() };
    Media::Document(document)
}

fn user(id: i64, name: &str, username: &str, presence: Presence) -> User {
    let (first, last) = name.split_once(' ').unwrap_or((name, ""));
    User {
        id,
        access_hash: 1,
        first_name: first.into(),
        last_name: last.into(),
        username: username.into(),
        presence,
        is_contact: true,
        is_mutual: true,
        color: (id % 7) as i32,
        ..User::default()
    }
}

struct Talk {
    peer: PeerId,
    next: i32,
    now: i64,
    messages: Vec<Message>,
}

impl Talk {
    fn new(peer: PeerId, now: i64) -> Self {
        Self { peer, next: 1, now, messages: Vec::new() }
    }

    /// Adds a message sent `ago` seconds ago and returns it for more changes.
    fn say(&mut self, sender: i64, ago: i64, text: &str) -> &mut Message {
        let mut message = Message::new(MessageId::server(self.next), self.peer, self.now - ago);
        self.next += 1;
        message.sender = (sender != 0).then_some(PeerId::user(sender));
        message.outgoing = sender == DEMO_ME;
        message.body = parse_markup(text);
        self.messages.push(message);
        self.messages.last_mut().expect("a message was added")
    }

    fn event(&mut self, ago: i64, text: &str) -> &mut Message {
        let message = self.say(0, ago, "");
        message.service = Some(text.into());
        message
    }

    /// Something that was forwarded to Saved Messages.
    fn saved(&mut self, from: PeerId, name: &str, ago: i64, text: &str) -> &mut Message {
        let date = self.now - ago - HOUR;
        let message = self.say(DEMO_ME, ago, text);
        message.outgoing = false;
        message.saved_from = Some(from);
        message.forward = Some(ForwardInfo { name: name.into(), peer: Some(from).filter(|&from| from != HIDDEN_AUTHOR), message: None, date });
        message
    }

    fn reply_to(&self, id: i32) -> Option<ReplyInfo> {
        Some(ReplyInfo {
            message: MessageId::server(id),
            peer: None,
            quote: String::new(),
            sender: String::new(),
            excerpt: String::new(),
        })
    }

    fn finish(self, store: &mut Store, unread: i32) {
        let key = ThreadKey::chat(self.peer);
        let last = self.messages.last().cloned();
        let pinned: Vec<MessageRef> =
            self.messages.iter().filter(|message| message.pinned).rev().cloned().map(MessageRef::new).collect();
        let newest = self.next - 1;
        let reactions = self.messages.iter().filter(|message| message.new_reaction).count() as i32;
        store.load(key, self.messages, LoadedPart::Latest { complete: true });
        if let Some(chat) = store.chats.get_mut(&self.peer) {
            chat.listed = true;
            chat.top_message = last.map(MessageRef::new);
            chat.unread = unread;
            chat.unread_reactions = reactions;
            chat.read_inbox_max = newest - unread;
            chat.read_outbox_max = newest;
            chat.pinned_messages = pinned;
        }
    }
}

fn reaction(emoji: &str, count: i32, chosen: bool) -> Reaction {
    Reaction { kind: ReactionKind::emoji(emoji), count, chosen }
}

fn option(text: &str, voters: i32, chosen: bool) -> PollOption {
    PollOption { text: text.into(), data: text.as_bytes().to_vec(), voters, chosen, correct: false }
}

const SAMPLE_CODE: &str = r#"//! A counter with a derived value.

use ferroui_view::prelude::*;

#[component]
pub fn Counter(start: i32) -> Element {
    let count = signal(start);
    let double = memo(move || count.get() * 2);

    rsx! {
        StackPanel {
            spacing: 12.0,
            TextBlock { text: format!("{count} times two is {double}") }
            Button {
                content: "Add one",
                on_click: move |_| count.update(|value| *value += 1),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_double_follows_the_count() {
        let count = signal(2);
        let double = memo(move || count.get() * 2);
        count.set(5);
        assert_eq!(10, double.get());
    }
}
"#;

const SAMPLE_NOTES: &str = r#"# Release checklist

The desktop and the browser version ship **from the same commit**.

| Step | Owner | State |
| --- | --- | --- |
| Freeze the branch | Maya | Done |
| Measure start-up | Noah | Done |
| Update the site | Ines | Open |

## Before the tag

- [x] Every test is green
- [x] The start-up time is below the limit
- [ ] The notes name each change

## Commands

```rust
fn main() {
    println!("ship it");
}
```

> A release that nobody notices is a good release.
"#;

const SAMPLE_CONFIG: &str = r#"{
  "window": { "width": 1280, "height": 820, "theme": "system" },
  "network": { "retries": 5, "timeout_ms": 8000 },
  "features": ["folders", "topics", "stories", "previews"]
}
"#;

/// Fills an empty store.
pub fn fill(store: &mut Store, now: i64) {
    store.clear();
    let mut me = user(DEMO_ME, "Alex Morgan", "alex_morgan", Presence::Online { until: now + 300 });
    me.is_self = true;
    me.is_contact = false;
    me.phone = "15550100".into();
    me.bio = "Building small, fast tools.".into();
    store.upsert_user(me);

    let people = [
        (ADA, "Ada Lovett", "ada_lovett", Presence::Online { until: now + 240 }, "Graphics and shaders."),
        (MAYA, "Maya Chen", "maya_chen", Presence::Online { until: now + 400 }, "Releases, tea, long walks."),
        (NOAH, "Noah Berg", "noahberg", Presence::Offline { was_online: now - 12 * MINUTE }, "Performance."),
        (INES, "Ines Duarte", "ines_d", Presence::Offline { was_online: now - 3 * HOUR }, "Designer in Porto."),
        (LEO, "Leo Novak", "leonovak", Presence::Recently, ""),
        (SARA, "Sara Lind", "saralind", Presence::Online { until: now + 90 }, "Mountains first."),
        (OMAR, "Omar Haddad", "", Presence::LastWeek, ""),
        (YUKI, "Yuki Tanaka", "yukitanaka", Presence::Offline { was_online: now - 2 * DAY }, "Type and layout."),
    ];
    for (index, (id, name, username, presence, bio)) in people.into_iter().enumerate() {
        let mut person = user(id, name, username, presence);
        person.bio = bio.into();
        person.phone = format!("155501{:02}", 1 + index);
        person.is_premium = matches!(id, MAYA | ADA);
        person.status = (id == ADA).then(|| sticker_id(Mood::Love));
        store.upsert_user(person);
        store.contacts.push(id);
    }
    for (id, name, seen) in [(ASKS_FIRST, "Nina Kovacs", 20 * MINUTE), (ASKS_SECOND, "Pavel Horak", 5 * HOUR)] {
        let mut person = user(id, name, "", Presence::Offline { was_online: now - seen });
        (person.is_contact, person.is_mutual) = (false, false);
        store.upsert_user(person);
    }
    let mut bot = user(DEMO_BOT, "Build Bot", "ferro_build_bot", Presence::Hidden);
    bot.is_bot = true;
    bot.is_contact = false;
    bot.bio = "Starts builds and reports their results.".into();
    bot.inline_hint = Some("Number or branch of a build".into());
    bot.menu = Some(BotMenu { text: "New build".into(), url: String::new() });
    bot.has_page = true;
    bot.has_menu_app = true;
    bot.commands = [
        ("start", "Show what the bot can do"),
        ("build", "Start a build of the main branch"),
        ("status", "Show the last builds"),
        ("help", "List the commands"),
    ]
    .map(|(command, description)| BotCommand { command: command.into(), description: description.into() })
    .to_vec();
    store.upsert_user(bot);
    let mut helper = user(DEMO_HELPER, "Order Desk", "order_desk_bot", Presence::Hidden);
    (helper.is_bot, helper.is_contact) = (true, false);
    helper.bio = "Answers questions about orders while you are away.".into();
    store.upsert_user(helper);
    let mut service = user(SERVICE, "Telegram", "", Presence::Hidden);
    service.is_contact = false;
    service.is_verified = true;
    service.is_support = true;
    store.upsert_user(service);

    for id in [DEMO_ME, ADA, MAYA, NOAH, INES, LEO, SARA, DEMO_BOT, SERVICE] {
        let peer = store.ensure_private_chat(id);
        if let Some(chat) = store.chats.get_mut(&peer) {
            chat.full_loaded = true;
        }
    }
    add_groups(store, now);

    add_team_talk(store, now);
    add_news(store, now);
    add_forum(store, now);
    add_private_talks(store, now);
    add_bot_talk(store, now);
    add_small_talks(store, now);
    add_account_data(store, now);
    store.notify.top = [MAYA, ADA].map(PeerId::user).to_vec();
    store.notify.ringtones = [("Bells", [784, 988, 1175].as_slice(), 1.2), ("Two notes", &[587, 880], 0.7)]
        .into_iter()
        .enumerate()
        .map(|(at, (name, notes, seconds))| {
            let (wav, _) = art::melody(notes, seconds);
            let mut tone = document(6900 + at as i64, &format!("{name}.wav"), "audio/wav", wav);
            tone.duration = seconds as f64;
            tone.kind = DocumentKind::Audio { title: name.into(), performer: String::new() };
            tone
        })
        .collect();
    store.notify.loaded = true;
}

fn add_groups(store: &mut Store, now: i64) {
    let member = |user: i64, role: MemberRole, title: &str| Member {
        user,
        role,
        title: title.into(),
        joined: now - 200 * DAY,
        rights: if matches!(role, MemberRole::Owner | MemberRole::Admin) { AdminRights::ALL } else { AdminRights::default() },
    };
    let mut team = Chat::new(DEMO_TEAM, ChatKind::Supergroup, "FerroUI Team");
    team.about = "Work on the framework: rendering, controls, tools and releases.".into();
    team.username = "ferroui_team".into();
    team.creator = true;
    team.admin = Some(AdminRights::ALL);
    team.member_count = 7;
    team.full_loaded = true;
    team.pinned = true;
    team.invite_link = "https://t.me/+ferroui-team".into();
    team.members = vec![
        member(DEMO_ME, MemberRole::Owner, ""),
        member(MAYA, MemberRole::Admin, "release"),
        member(ADA, MemberRole::Admin, "graphics"),
        member(NOAH, MemberRole::Member, ""),
        member(INES, MemberRole::Member, ""),
        member(LEO, MemberRole::Member, ""),
        member(YUKI, MemberRole::Member, ""),
    ];
    team.join_requests = 2;
    team.has_stats = true;
    let link = |link: &str, title: &str, used: i32| InviteLink {
        link: format!("https://t.me/+{link}"),
        title: title.into(),
        creator: DEMO_ME,
        date: now - 20 * DAY,
        used,
        ..InviteLink::default()
    };
    store.invites.insert(
        DEMO_TEAM,
        vec![
            InviteLink { permanent: true, ..link("ferroui-team", "", 4) },
            InviteLink { approval: true, waiting: 2, ..link("ferroui-review", "For reviewers", 1) },
            InviteLink { expires: now + 3 * DAY, limit: 10, ..link("ferroui-sprint", "Sprint guests", 6) },
            InviteLink { revoked: true, ..link("ferroui-meetup", "Meetup in May", 12) },
        ],
    );
    store.requests.insert(
        DEMO_TEAM,
        vec![
            JoinRequest { user: ASKS_FIRST, about: "I wrote the text shaping tests and would like to help with reviews.".into(), date: now - 2 * HOUR },
            JoinRequest { user: ASKS_SECOND, about: String::new(), date: now - 26 * HOUR },
        ],
    );
    store.upsert_chat(team, false);

    let mut news = Chat::new(NEWS, ChatKind::Channel, "FerroUI News");
    news.about = "Releases and articles about the Rust UI framework. https://ferroui.com".into();
    news.username = "ferroui".into();
    news.verified = true;
    news.member_count = 12_480;
    news.full_loaded = true;
    news.linked_chat = Some(TALK);
    news.admin = Some(AdminRights::ALL);
    news.signatures = true;
    news.has_stats = true;
    store.upsert_chat(news, false);

    let mut talk = Chat::new(TALK, ChatKind::Supergroup, "FerroUI Talk");
    talk.about = "Comments on the articles of FerroUI News.".into();
    talk.username = "ferroui_talk".into();
    talk.left = true;
    talk.member_count = 2_148;
    talk.online_count = 96;
    talk.full_loaded = true;
    talk.linked_chat = Some(NEWS);
    talk.send_as = vec![PeerId::user(DEMO_ME), NEWS];
    talk.members = vec![
        member(ADA, MemberRole::Owner, ""),
        member(SARA, MemberRole::Member, ""),
        member(NOAH, MemberRole::Member, ""),
        member(YUKI, MemberRole::Member, ""),
        member(OMAR, MemberRole::Member, ""),
    ];
    store.upsert_chat(talk, false);

    let mut forum = Chat::new(FORUM, ChatKind::Supergroup, "Rust Graphics");
    forum.about = "Everything that draws: shaders, text, layout.".into();
    forum.username = "rust_graphics".into();
    forum.forum = true;
    forum.member_count = 3_214;
    forum.online_count = 184;
    forum.full_loaded = true;
    forum.members = vec![
        member(ADA, MemberRole::Owner, ""),
        member(NOAH, MemberRole::Admin, ""),
        member(DEMO_ME, MemberRole::Member, ""),
        member(SARA, MemberRole::Member, ""),
    ];
    store.upsert_chat(forum, false);

    let mut trip = Chat::new(TRIP, ChatKind::Group, "Tatra weekend");
    trip.about = "Friday to Sunday, huts are booked.".into();
    trip.member_count = 4;
    trip.full_loaded = true;
    trip.members = vec![
        member(SARA, MemberRole::Owner, ""),
        member(DEMO_ME, MemberRole::Member, ""),
        member(LEO, MemberRole::Member, ""),
        member(INES, MemberRole::Member, ""),
    ];
    store.upsert_chat(trip, false);

    let mut photos = Chat::new(PHOTOS, ChatKind::Channel, "Landscape of the Day");
    photos.about = "One generated landscape every morning.".into();
    photos.username = "landscape_of_the_day".into();
    photos.member_count = 48_900;
    photos.full_loaded = true;
    photos.notify.muted_until = Some(now + 365 * DAY);
    store.upsert_chat(photos, false);
    add_similar(store);
}

/// Channels the user has not joined, and that are like those they have.
fn add_similar(store: &mut Store) {
    let others = [
        (2011, "Rust in Practice", "rust_in_practice", "Small programs, explained line by line.", 61_200),
        (2012, "Letters and Layout", "letters_and_layout", "Typography for people who build interfaces.", 23_800),
        (2013, "Open Source Weekly", "open_source_weekly", "What was released this week.", 118_000),
        (2014, "Colour of the Day", "colour_of_the_day", "One palette every morning.", 9_400),
    ];
    for (id, title, username, about, members) in others {
        let mut chat = Chat::new(PeerId::channel(id), ChatKind::Channel, title);
        (chat.username, chat.about, chat.member_count) = (username.into(), about.into(), members);
        (chat.left, chat.listed, chat.full_loaded) = (true, false, true);
        store.upsert_chat(chat, false);
    }
    let of = |ids: &[i64], hidden| Similar { list: ids.iter().map(|&id| PeerId::channel(id)).collect(), hidden };
    store.similar.insert(NEWS, of(&[2011, 2012, 2013], 24));
    store.similar.insert(PHOTOS, of(&[2014, 2012], 0));
    store.similar.insert(PeerId::channel(2011), of(&[2013, 2012, 2014, 2002], 0));
}

fn add_team_talk(store: &mut Store, now: i64) {
    let mut talk = Talk::new(DEMO_TEAM, now);
    talk.event(3 * DAY + 2 * HOUR, "Alex Morgan created the group “FerroUI Team”");
    talk.event(3 * DAY + 2 * HOUR - 60, "Maya Chen, Ada Lovett and Noah Berg joined the group");
    talk.say(MAYA, 2 * DAY + 5 * HOUR, "Good morning. The plan for this week is in the notes, **please read it before the call**.");
    let plan = talk.next;
    let notes = talk.say(MAYA, 2 * DAY + 5 * HOUR - 40, "");
    notes.media = Some(Media::Document(document(6001, "release-checklist.md", "text/markdown", SAMPLE_NOTES.as_bytes())));
    notes.pinned = true;
    notes.reactions = vec![reaction("👍", 4, true), reaction("🔥", 1, false)];
    let agree = talk.reply_to(plan);
    let mine = talk.say(DEMO_ME, 2 * DAY + 4 * HOUR, "Read it. I take the browser build.");
    mine.reply = agree;
    mine.reactions = vec![reaction("👍", 1, false)];
    mine.new_reaction = true;
    talk.say(NOAH, DAY + 6 * HOUR, "First frame is now at `41 ms` on the laptop, down from `58 ms`. Details:\n- pipelines are compiled at build time\n- glyphs are uploaded once\n- the layout pass runs only for what changed");
    let numbers = talk.next - 1;
    let wow = talk.reply_to(numbers);
    let text = talk.say(ADA, DAY + 6 * HOUR - 300, "That is a big step. 🎉");
    text.reply = wow;
    text.reactions = vec![reaction("❤️", 3, false)];
    talk.say(ADA, DAY + 5 * HOUR, "The component I showed yesterday, cleaned up:").media =
        Some(Media::Document(document(6002, "counter.rs", "text/x-rust", SAMPLE_CODE.as_bytes())));
    talk.say(
        ADA,
        DAY + 5 * HOUR - 60,
        "The part that matters:\n```rust\nlet count = signal(start);\nlet double = memo(move || count.get() * 2);\n```\nNothing else runs when `count` changes.",
    );
    talk.say(DEMO_ME, DAY + 4 * HOUR, "Nice and short. Can we use it in the docs?");
    talk.say(ADA, DAY + 4 * HOUR - 100, "Sure, go ahead.");
    let paper = sample_pdfs::release_plan();
    talk.say(NOAH, 7 * HOUR, "The release plan, third revision. Comments welcome.").media =
        Some(Media::Document(document(6003, &paper.filename, "application/pdf", paper.bytes)));
    for (index, seed) in [1u32, 3, 4].into_iter().enumerate() {
        let shot = talk.say(INES, 5 * HOUR - index as i64, if index == 0 { "Three directions for the new wallpaper. Which one do you like?" } else { "" });
        shot.media = Some(Media::Photo(photo(seed, 480, 320)));
        shot.album = Some(1);
    }
    let vote = talk.say(INES, 5 * HOUR - 120, "");
    vote.media = Some(Media::Poll(Poll {
        id: 1,
        question: "Which wallpaper goes into the release?".into(),
        options: vec![option("Morning lake", 2, false), option("Red evening", 3, false), option("Quiet fog", 1, false)],
        total_voters: 6,
        closed: false,
        quiz: false,
        multiple: false,
        public_voters: true,
        solution: String::new(),
        close_date: 0,
    }));
    talk.say(DEMO_ME, 4 * HOUR, "The second one works best with dark text.").reactions = vec![reaction("👍", 2, false)];
    talk.say(YUKI, 3 * HOUR + 20 * MINUTE, "新しい文字はとてもきれいです。明日の朝、もう一度比べましょうか？");
    let told = talk.say(MAYA, 3 * HOUR, "");
    told.media = Some(voice(6010, &[392, 440, 494, 523, 494, 440, 392, 330], 5.0));
    told.unheard = true;
    let call = talk.reply_to(talk.next - 1);
    talk.say(DEMO_ME, 2 * HOUR, "Heard it, moving the review to Thursday.").reply = call;
    let post = talk.say(MAYA, 55 * MINUTE, "The site is live: https://ferroui.com");
    post.media = Some(Media::WebPage(WebPage {
        url: "https://ferroui.com".into(),
        display_url: "ferroui.com".into(),
        site_name: "FerroUI".into(),
        title: "FerroUI – a cross-platform UI framework in Rust".into(),
        description: "Declarative components, more than a hundred controls and GPU rendering on the desktop, mobile and the web.".into(),
        photo: None,
        document: None,
        small: false,
        article: true,
    }));
    let named = talk.say(NOAH, 26 * MINUTE, "@alex_morgan can you look at the scroll test? It fails once in ~~ten~~ fifty runs. #flaky");
    named.mentioned = true;
    let asked = talk.reply_to(talk.next - 1);
    let sent = talk.say(DEMO_ME, 24 * MINUTE, "On it. I think it reads the position __before__ the layout has run.");
    sent.reply = asked;
    sent.edited = Some(now - 23 * MINUTE);
    talk.say(ADA, 9 * MINUTE, "").media = Some(Media::Document(sticker(Mood::Cool)));
    talk.say(ADA, 8 * MINUTE, "New shader for the blur is in, twice as fast on the small GPU.").reactions =
        vec![reaction("🔥", 5, true), reaction("👏", 2, false)];
    let ready = talk.say(MAYA, 3 * MINUTE, &format!("Then we can tag tonight {}. Anything still open?", in_text(Mood::Happy)));
    ready.reactions = vec![Reaction { kind: ReactionKind::Custom(sticker_id(Mood::Love)), count: 2, chosen: false }];
    talk.finish(store, 2);
}

fn add_news(store: &mut Store, now: i64) {
    let mut talk = Talk::new(NEWS, now);
    let posts: [(i64, &str, u32, i32, i32); 3] = [
        (
            9 * DAY,
            "**FerroUI 0.6 is out**\n\nFaster start-up, smaller programs and a new styling engine.\n\n- Web fonts on every platform\n- The ribbon and the code editor\n- Native text menus on phones\n\nRead more: https://ferroui.com/docs",
            1,
            18_200,
            214,
        ),
        (
            4 * DAY,
            "**How the GPU text pipeline works**\n\nA long read about glyph atlases, subpixel positions and why the second frame is cheaper than the first. ||Spoiler: caching.||",
            2,
            9_640,
            88,
        ),
        (
            6 * HOUR,
            "**This client is a sample**\n\nFerroGram is written in Rust from the protocol to the pixels: encrypted transport, layout, text and drawing run in one WebAssembly module.\n\n> The same code runs on the desktop.",
            5,
            4_310,
            41,
        ),
    ];
    for (ago, text, seed, views, forwards) in posts {
        let post = talk.say(0, ago, text);
        post.post = true;
        post.media = Some(Media::Photo(photo(seed, 640, 360)));
        post.views = views;
        post.forwards = forwards;
        post.reactions = vec![reaction("❤️", views / 40, false), reaction("🔥", views / 70, seed == 5), reaction("👍", views / 90, false)];
        post.sender_name = "FerroUI News".into();
    }
    add_comments(store, &mut talk.messages, now);
    talk.finish(store, 1);
}

/// The comments of the posts. They are written in the discussion group, each below a copy of its post.
fn add_comments(store: &mut Store, posts: &mut [Message], now: i64) {
    /// Who wrote it, how long after the post, what, and the number of the comment it answers.
    type Comment = (i64, i64, &'static str, usize);
    let all: [&[Comment]; 3] = [
        &[
            (NOAH, 20 * 60, "Updated this morning, the start-up difference is easy to see.", 0),
            (YUKI, 45 * 60, "Web fonts on every platform! Does that include variable fonts?", 0),
            (ADA, 50 * 60, "Yes, with all their axes.", 2),
            (OMAR, 3 * HOUR, "Is there a guide for moving from 0.5?", 0),
            (ADA, 3 * HOUR + 300, "It is in the docs under **Releases**: https://ferroui.com/docs", 4),
            (OMAR, 4 * HOUR, "Found it, thanks!", 5),
            (SARA, 9 * HOUR, "The ribbon is exactly what our editor needed 🎉", 0),
        ],
        &[
            (SARA, HOUR, "Best explanation of glyph atlases I have read so far.", 0),
            (NOAH, 2 * HOUR, "How large do you let the atlas grow before you throw glyphs out?", 0),
            (ADA, 2 * HOUR + 600, "Four pages, and then the ones that were not used for the longest time.", 2),
            (YUKI, 20 * HOUR, "I came for the spoiler 😄", 0),
        ],
        &[
            (OMAR, 15 * 60, "So this whole chat is one WebAssembly file?", 0),
            (ADA, 22 * 60, "One file, and the same code runs as a desktop program.", 1),
            (YUKI, HOUR, "Text selection feels native, nice work.", 0),
            (NOAH, 2 * HOUR, "Time to read the source 👀", 0),
            (SARA, 3 * HOUR, "And it is quick on my old phone, too.", 0),
        ],
    ];
    let mut group = Talk::new(TALK, now);
    for (post, comments) in posts.iter_mut().zip(all) {
        post.comments = Some(comments.len() as i32);
        let topic = post.id.server_id().unwrap_or(0) * TOPIC_STEP;
        let key = ThreadKey::part(TALK, Some(topic));
        let copy = Message { id: MessageId::server(topic), peer: TALK, sender: Some(NEWS), comments: None, reactions: Vec::new(), ..post.clone() };
        store.comments.insert(key, Comments { posts: vec![MessageRef::new(copy.clone())], read: topic, channel: Some(NEWS) });
        group.next = topic + 1;
        let first = group.messages.len();
        group.messages.push(copy);
        for &(sender, after, text, answers) in comments {
            let reply = (answers > 0).then(|| group.reply_to(topic + answers as i32)).flatten();
            let comment = group.say(sender, now - post.date - after, text);
            comment.topic = Some(topic);
            comment.reply = reply;
        }
        store.load(key, group.messages[first + 1..].to_vec(), LoadedPart::Latest { complete: true });
    }
    group.finish(store, 0);
    if let Some(chat) = store.chats.get_mut(&TALK) {
        chat.listed = false;
    }
}

/// The distance between the numbers of two posts in the discussion group.
const TOPIC_STEP: i32 = 1000;

/// The thread with the comments of a post.
pub fn comments_of(store: &Store, peer: PeerId, id: MessageId) -> Option<ThreadKey> {
    let key = ThreadKey::part(TALK, Some(id.server_id()? * TOPIC_STEP));
    (peer == NEWS && store.comments.contains_key(&key)).then_some(key)
}

/// Counts a comment that was written just now below its post.
pub fn count_comment(store: &mut Store, key: ThreadKey) {
    if let (TALK, Some(topic)) = (key.peer, key.topic) {
        store.update_message(NEWS, MessageId::server(topic / TOPIC_STEP), |post| {
            post.comments = post.comments.map(|count| count + 1);
        });
    }
}

fn add_forum(store: &mut Store, now: i64) {
    let topics = [
        (1, "General", 0x6fb9f0u32, 3, true),
        (20, "Shaders", 0xff93b2, 0, false),
        (40, "Text and fonts", 0xffd67e, 12, false),
        (60, "Show your work", 0x8eee98, 1, false),
    ];
    let mut all = Vec::new();
    let mut made = Vec::new();
    for (index, (id, title, color, unread, pinned)) in topics.into_iter().enumerate() {
        let lines: [(i64, &str); 4] = match index {
            0 => [
                (SARA, "Welcome to everyone who joined this week."),
                (NOAH, "Please use the topics, this one is for everything else."),
                (ADA, "The next meeting is on Tuesday at 18:00."),
                (SARA, "I will be there."),
            ],
            1 => [
                (NOAH, "How do you store the rounded corners, one instance per corner or a distance field?"),
                (ADA, "Distance field. One rectangle per shape, the corner radii are in the instance data."),
                (DEMO_ME, "Same here, and it also gives the shadow almost for free."),
                (NOAH, "That settles it, thanks."),
            ],
            2 => [
                (ADA, "Variable fonts: do you cache by axis value or round to steps?"),
                (SARA, "We round the weight to steps of ten. Nobody has noticed."),
                (ADA, "And for optical size?"),
                (SARA, "Exact for headlines, rounded below 24 px."),
            ],
            _ => [
                (SARA, "A terrain viewer with 4 million triangles:"),
                (ADA, "Beautiful. What does one frame cost?"),
                (SARA, "About 3 ms on integrated graphics."),
                (NOAH, "Impressive."),
            ],
        };
        let mut last = None;
        for (line, (sender, text)) in lines.into_iter().enumerate() {
            let number = id + 1 + line as i32;
            let mut message = Message::new(
                MessageId::server(number),
                FORUM,
                now - (index as i64 * 5 + 1) * HOUR - (4 - line as i64) * 11 * MINUTE,
            );
            message.topic = Some(id);
            message.sender = Some(PeerId::user(sender));
            message.outgoing = sender == DEMO_ME;
            message.body = parse_markup(text);
            if index == 3 && line == 0 {
                message.media = Some(Media::Photo(photo(2, 480, 320)));
                message.reactions = vec![reaction("🤯", 14, false), reaction("👏", 9, true)];
            }
            last = Some(MessageRef::new(message.clone()));
            all.push(message);
        }
        let own: Vec<Message> = all.iter().filter(|message| message.topic == Some(id)).cloned().collect();
        store.load(ThreadKey::part(FORUM, Some(id)), own, LoadedPart::Latest { complete: true });
        made.push(Topic {
            id,
            title: title.into(),
            color,
            unread,
            pinned,
            closed: false,
            read_inbox_max: id + 5 - unread.min(4),
            read_outbox_max: id + 5,
            top_message: last,
            ..Topic::default()
        });
    }
    all.sort_by_key(|message| message.id);
    let newest = made.iter().filter_map(|topic| topic.top_message.clone()).max_by_key(|message| message.date);
    store.load(ThreadKey::chat(FORUM), all, LoadedPart::Latest { complete: true });
    if let Some(chat) = store.chats.get_mut(&FORUM) {
        chat.listed = true;
        chat.unread = made.iter().map(|topic| topic.unread).sum();
        chat.topics = made;
        chat.top_message = newest;
        chat.read_outbox_max = 100;
    }
    store.set_notify(NotifyPlace::Chat(FORUM), NotifySettings { muted_until: Some(now + 30 * DAY), ..NotifySettings::default() });
}

/// A scene of the sample film.
fn film(id: i64, name: &str, size: i64, (width, height): (i32, i32), duration: f64, kind: DocumentKind) -> Document {
    let mut film = document(id, name, "video/mp4", Vec::new());
    film.file = beside(name, size);
    (film.width, film.height) = (width, height);
    film.duration = duration;
    film.thumb = Some(picture("film-thumb", art::landscape(2, 480, 270)));
    film.kind = kind;
    film
}

fn add_private_talks(store: &mut Store, now: i64) {
    let mut talk = Talk::new(PeerId::user(ADA), now);
    talk.say(ADA, 2 * DAY, "Hi! Do you have the numbers from the last run?");
    talk.say(DEMO_ME, 2 * DAY - 200, "Here they are.").media =
        Some(Media::Document(document(6020, "settings.json", "application/json", SAMPLE_CONFIG.as_bytes())));
    let thanks = talk.say(ADA, 2 * DAY - 400, "Perfect, thank you 🙏");
    thanks.reactions = vec![reaction("❤️", 1, true)];
    thanks.effect = 1;
    talk.say(ADA, 31 * MINUTE, "").media = Some(Media::Photo(photo(0, 420, 560)));
    talk.say(ADA, 30 * MINUTE, "View from the office today");
    talk.say(DEMO_ME, 28 * MINUTE, "Wow. I only see the car park.");
    talk.say(ADA, 27 * MINUTE, "😂");
    talk.say(ADA, 5 * MINUTE, "Lunch at one?");
    talk.finish(store, 1);

    let mut talk = Talk::new(PeerId::user(MAYA), now);
    talk.say(MAYA, DAY + 3 * HOUR, "Could you check the notes for the release?");
    talk.say(DEMO_ME, DAY + 2 * HOUR, "Done, two small changes. The rest reads well.");
    talk.say(MAYA, DAY + HOUR, "").media = Some(voice(6030, &[523, 494, 440, 392, 440, 523], 3.6));
    let trailer = talk.say(MAYA, 80 * MINUTE, "This is the film I told you about: Sintel, © Blender Foundation, CC BY 3.0. https://durian.blender.org/");
    trailer.media = Some(Media::Document(film(
        6031,
        "sintel-sample.mp4",
        423_728,
        (640, 360),
        12.0,
        DocumentKind::Video { round: false },
    )));
    talk.say(DEMO_ME, 70 * MINUTE, "Watching it tonight!");
    talk.say(MAYA, 66 * MINUTE, "").media = Some(Media::Document(sticker(Mood::Love)));
    talk.say(DEMO_ME, 64 * MINUTE, "").media = Some(Media::Document(planet()));
    talk.finish(store, 0);

    let mut talk = Talk::new(PeerId::user(NOAH), now);
    talk.say(NOAH, 4 * HOUR, "Forwarding this, it belongs to our discussion:");
    let forwarded = talk.say(NOAH, 4 * HOUR - 20, "Distance field. One rectangle per shape, the corner radii are in the instance data.");
    forwarded.forward = Some(ForwardInfo {
        name: "Ada Lovett".into(),
        peer: Some(PeerId::user(ADA)),
        message: None,
        date: now - 6 * HOUR,
    });
    talk.say(DEMO_ME, 3 * HOUR, "Agreed. Let us meet here:").media = Some(Media::Location {
        latitude: 50.0614,
        longitude: 19.9366,
        title: "Main Market Square".into(),
        address: "Kraków".into(),
        live_until: 0,
    });
    talk.say(NOAH, 2 * HOUR + 40 * MINUTE, "").media = Some(Media::Dice { emoji: "🎲".into(), value: 5 });
    talk.say(NOAH, 2 * HOUR + 39 * MINUTE, "You pay for the coffee");
    for (ago, seed, lasts) in [(70 * MINUTE, 7, Lasts::Once), (69 * MINUTE, 8, Lasts::Seconds(10))] {
        let passing = talk.say(NOAH, ago, "");
        passing.media = Some(Media::Passing { media: Box::new(Media::Photo(covered(photo(seed, 480, 360), seed))), lasts });
        passing.protected = true;
        passing.unheard = true;
    }
    talk.finish(store, 0);
    if let Some(chat) = store.chats.get_mut(&PeerId::user(NOAH)) {
        chat.draft = Some(Draft { body: RichText::plain("Only if you bring the"), reply_to: None, date: now - 2 * HOUR });
    }

    let mut talk = Talk::new(TRIP, now);
    talk.event(6 * DAY, "Sara Lind created the group “Tatra weekend”");
    talk.say(SARA, 5 * DAY, "The hut confirmed four beds from Friday to Sunday.");
    talk.say(LEO, 5 * DAY - HOUR, "I bring the stove and the map.");
    talk.say(LEO, 4 * DAY, "Die Hütte ist gebucht. Bitte bringt warme Kleidung mit, nachts wird es **kalt**.");
    talk.say(INES, 2 * DAY + HOUR, "").media = Some(Media::Photo(photo(1, 560, 380)));
    talk.say(INES, 2 * DAY + HOUR - 30, "From last year. Same place?");
    talk.say(SARA, 2 * DAY, "Same place, better weather ☀️");
    talk.say(INES, DAY + 4 * HOUR, "").media = Some(Media::Document(film(
        6032,
        "sintel-round.mp4",
        106_461,
        (240, 240),
        2.5,
        DocumentKind::Video { round: true },
    )));
    talk.say(LEO, DAY + 3 * HOUR, "Me before the first coffee").media = Some(Media::Document(film(
        6033,
        "sintel-loop.mp4",
        61_259,
        (320, 134),
        1.5,
        DocumentKind::Gif,
    )));
    talk.say(SARA, 10 * HOUR, "").media = Some(Media::Contact {
        first_name: "Mountain".into(),
        last_name: "Hut".into(),
        phone: "+1 555 0199".into(),
        user: None,
    });
    let task = |id: i32, text: &str, done_by: Option<i64>| Task {
        id,
        text: text.into(),
        done_by: done_by.map(PeerId::user),
        done: if done_by.is_some() { now - 9 * HOUR } else { 0 },
    };
    talk.say(SARA, 9 * HOUR + 40 * MINUTE, "").media = Some(Media::Checklist(Checklist {
        title: "What we take with us".into(),
        tasks: vec![
            task(1, "Stove and gas", Some(LEO)),
            task(2, "Map of the trails", Some(LEO)),
            task(3, "Food for two days", None),
            task(4, "Headlamps", Some(INES)),
            task(5, "First aid kit", None),
        ],
        others_add: true,
        others_finish: true,
    }));
    talk.say(LEO, 9 * HOUR, "Train at 07:12, platform 3.").pinned = true;
    talk.finish(store, 1);

    let me = PeerId::user(DEMO_ME);
    let mut talk = Talk::new(me, now);
    let heart = || vec![reaction("❤", 1, true)];
    talk.saved(HIDDEN_AUTHOR, "A reader", 20 * DAY, "The dark theme is the one I use all day, please never remove it.");
    talk.saved(NEWS, "FerroUI News", 12 * DAY, "The first frame is now on the screen in less than 50 ms.").reactions = vec![reaction("🔥", 1, true)];
    talk.say(DEMO_ME, 8 * DAY, "Ideas for the next version:\n- offline search\n- a calendar for the history\n- shortcuts for folders").reactions = heart();
    talk.saved(PeerId::user(SARA), "Sara Lind", 5 * DAY, "The hut is called Zielony Staw. Book two rooms, they are small.");
    talk.say(DEMO_ME, 3 * DAY, "https://ferroui.com/docs/declarative-ui").reactions = vec![reaction("🔥", 1, true)];
    talk.saved(PeerId::user(SARA), "Sara Lind", 2 * DAY, "And take a lamp, the last part of the way is in the dark.").reactions = heart();
    let guide = sample_pdfs::design_notes();
    talk.say(DEMO_ME, DAY, "").media =
        Some(Media::Document(document(6040, &guide.filename, "application/pdf", guide.bytes)));
    for message in &mut talk.messages {
        message.saved_from = message.saved_from.or(Some(me));
    }
    talk.finish(store, 0);
    store.saved_tags = vec![SavedTag { kind: ReactionKind::emoji("❤"), title: "Ideas".into(), count: 2 }, SavedTag { kind: ReactionKind::emoji("🔥"), title: String::new(), count: 2 }];
    if let Some(chat) = store.chats.get_mut(&PeerId::user(DEMO_ME)) {
        chat.pinned = true;
        chat.pin_order = 1;
    }
}

/// The buttons below the greeting of the bot.
pub fn bot_keyboard() -> Keyboard {
    let button = |text: &str, data: &str| KeyboardButton {
        text: text.into(),
        action: ButtonAction::Callback(data.as_bytes().to_vec()),
    };
    Keyboard::Inline(vec![
        vec![button("Build main", "build"), button("Last builds", "status")],
        vec![KeyboardButton {
            text: "Open the documentation".into(),
            action: ButtonAction::Url("https://ferroui.com/docs/".into()),
        }],
    ])
}

fn add_bot_talk(store: &mut Store, now: i64) {
    let mut talk = Talk::new(PeerId::user(DEMO_BOT), now);
    talk.say(DEMO_ME, 20 * HOUR, "/start");
    talk.say(DEMO_BOT, 20 * HOUR - 2, "Hello! I build the project and tell you when it is ready.\nUse the buttons or send /build.").keyboard =
        Some(bot_keyboard());
    talk.say(DEMO_ME, 19 * HOUR, "/status");
    talk.say(
        DEMO_BOT,
        19 * HOUR - 2,
        "**Last builds**\n✅ `#1482` main, 6 min\n✅ `#1481` main, 6 min\n❌ `#1480` text-menu, 2 min",
    )
    .keyboard = Some(Keyboard::Reply {
        rows: vec![
            vec![KeyboardButton { text: "/build".into(), action: ButtonAction::Text }],
            vec![
                KeyboardButton { text: "/status".into(), action: ButtonAction::Text },
                KeyboardButton { text: "/help".into(), action: ButtonAction::Text },
            ],
        ],
        one_time: false,
        placeholder: "Choose a command".into(),
    });
    let game = talk.say(DEMO_BOT, 18 * HOUR, "");
    game.media = Some(Media::Game {
        title: "Sixteen Steps".into(),
        description: "Something for the minutes until the build is ready.".into(),
        photo: Some(photo(11, 480, 270)),
    });
    game.keyboard = Some(Keyboard::Inline(vec![vec![KeyboardButton { text: "Play Sixteen Steps".into(), action: ButtonAction::Game }]]));
    talk.finish(store, 0);
}

fn add_small_talks(store: &mut Store, now: i64) {
    let mut talk = Talk::new(PeerId::user(INES), now);
    talk.say(INES, 3 * DAY, "The icons are finished, 48 in two weights.");
    let sunset = Backdrop::fill(&[0xF3B98F, 0xF7DDA8, 0xD98A9B, 0xB79AD6]);
    talk.event(3 * DAY - 200, "Ines Duarte changed the background of the chat").backdrop = Some(Rc::new(sunset));
    talk.say(DEMO_ME, 3 * DAY - 500, "They look great!").reactions = vec![reaction("🥰", 1, false)];
    talk.finish(store, 0);

    // Somebody unknown, who wrote for the first time.
    store.ensure_private_chat(ASKS_FIRST);
    let mut talk = Talk::new(PeerId::user(ASKS_FIRST), now);
    talk.say(ASKS_FIRST, 4 * DAY, "Hello Alex! I saw your talk about text rendering, and wrote a few tests for it.");
    talk.say(ASKS_FIRST, 4 * DAY - 40, "May I show them to you?");
    talk.finish(store, 0);
    if let Some(chat) = store.chats.get_mut(&PeerId::user(ASKS_FIRST)) {
        chat.common_chats = 1;
        chat.bar = PeerBar {
            report: true,
            add: true,
            block: true,
            add_shares_number: true,
            about: Some(Stranger { joined: Some((3, 2019)), country: "HU".into(), name_changed: now - 400 * DAY, photo_changed: now - 20 * DAY }),
            ..PeerBar::default()
        };
    }

    let mut talk = Talk::new(PeerId::user(LEO), now);
    talk.say(LEO, 5 * DAY, "Did the parcel arrive?");
    talk.say(DEMO_ME, 5 * DAY - 900, "Yesterday, thanks a lot.");
    talk.finish(store, 0);
    // A bot answers in this chat for the user.
    if let Some(chat) = store.chats.get_mut(&PeerId::user(LEO)) {
        let helper = HelperBot { bot: DEMO_HELPER, manage: "https://t.me/order_desk_bot".into(), paused: false, answers: true };
        chat.bar.helper = Some(helper);
    }

    let mut talk = Talk::new(PeerId::user(SARA), now);
    talk.say(DEMO_ME, 12 * DAY, "How was the climb?");
    talk.say(SARA, 12 * DAY - 3000, "Cold, windy and wonderful.");
    talk.finish(store, 0);

    let mut talk = Talk::new(PeerId::user(SERVICE), now);
    talk.say(
        SERVICE,
        15 * DAY,
        "**New sign-in.** This is the demo workspace: everything you see here is invented and nothing leaves this device.",
    );
    talk.finish(store, 0);

    let mut talk = Talk::new(PHOTOS, now);
    for (index, seed) in [4u32, 3, 0].into_iter().enumerate() {
        let post = talk.say(0, (3 - index as i64) * DAY - 3 * HOUR, ["Fog over the hills", "Evening in red", "Before sunrise"][index]);
        post.post = true;
        post.sender_name = "Landscape of the Day".into();
        post.media = Some(Media::Photo(photo(seed, 640, 400)));
        post.views = 31_000 - index as i32 * 7000;
        post.reactions = vec![reaction("😍", 640 - index as i32 * 90, false), reaction("👍", 210, false)];
    }
    talk.finish(store, 3);
    if let Some(chat) = store.chats.get_mut(&PHOTOS) {
        chat.archived = true;
    }
}

/// The app of the bot of the demo, as it is before it is in the menus.
pub fn menu_app() -> crate::MenuApp {
    let places = crate::AppPlaces { own: true, people: true, groups: true, ..crate::AppPlaces::default() };
    crate::MenuApp { bot: DEMO_BOT, name: "Build Bot".into(), places: Some(places), main: true, writes: true, ..crate::MenuApp::default() }
}

fn add_account_data(store: &mut Store, now: i64) {
    store.menu_apps = vec![crate::MenuApp { added: true, ..menu_app() }];
    store.folders = vec![
        Folder {
            id: 2,
            title: "Work".into(),
            emoji: "💼".into(),
            include: vec![DEMO_TEAM, NEWS, FORUM, PeerId::user(DEMO_BOT), PeerId::user(NOAH)],
            ..Folder::default()
        },
        Folder {
            id: 3,
            title: "People".into(),
            emoji: "👤".into(),
            contacts: true,
            non_contacts: true,
            exclude_archived: true,
            ..Folder::default()
        },
        Folder {
            id: 4,
            title: "Unread".into(),
            emoji: "🔔".into(),
            contacts: true,
            non_contacts: true,
            groups: true,
            channels: true,
            bots: true,
            exclude_read: true,
            exclude_archived: true,
            ..Folder::default()
        },
    ];
    store.account_days = 365;
    store.sites = vec![Site {
        hash: 1,
        domain: "ferroui.com".into(),
        bot: "FerroUI".into(),
        browser: "Safari, macOS".into(),
        location: "Kraków, Poland".into(),
        active: now - 2 * DAY,
    }];
    store.sessions = vec![
        Session {
            hash: 0,
            current: true,
            app: "FerroGram".into(),
            device: "This device".into(),
            platform: "FerroUI".into(),
            location: "Poland".into(),
            ip: String::new(),
            active: now,
        },
        Session {
            hash: 11,
            current: false,
            app: "Telegram for phones".into(),
            device: "Phone".into(),
            platform: "Mobile".into(),
            location: "Poland".into(),
            ip: String::new(),
            active: now - 2 * HOUR,
        },
        Session {
            hash: 12,
            current: false,
            app: "Telegram Desktop".into(),
            device: "Workstation".into(),
            platform: "Linux".into(),
            location: "Portugal".into(),
            ip: String::new(),
            active: now - 9 * DAY,
        },
    ];
    for key in PrivacyKey::ALL {
        let rule = match key {
            PrivacyKey::PhoneNumber => PrivacyRule::Contacts,
            _ => PrivacyRule::Everybody,
        };
        store.privacy.insert(key, rule);
    }
    let stickers: Vec<Document> = Mood::ALL.into_iter().map(|(mood, _)| sticker(mood)).collect();
    store.recent_stickers = stickers.iter().take(3).cloned().collect();
    let set = |id: i64, title: &str, stickers: Vec<Document>| StickerSet {
        id,
        access_hash: 0,
        title: title.into(),
        short_name: title.replace(' ', ""),
        count: stickers.len() as i32,
        stickers,
        loaded: true,
    };
    store.sticker_sets = vec![set(1, "Small Robots", stickers), set(2, "Small Planets", vec![planet()])];
    let mine = PeerStories {
        peer: PeerId::user(DEMO_ME),
        stories: vec![Story {
            id: 1,
            date: now - 5 * HOUR,
            expires: now + 19 * HOUR,
            caption: RichText::plain("A clear night over the hills"),
            media: Some(Media::Photo(photo(2, 540, 960))),
            seen: true,
            loaded: true,
            kept: false,
            views: 5,
            reactions: 2,
            shares: 0,
            albums: Vec::new(),
        }],
    };
    let others = [(ADA, 0u32, "Morning light"), (SARA, 1, "Almost there"), (INES, 3, "Colours of today")]
        .into_iter()
        .map(|(id, seed, caption)| PeerStories {
            peer: PeerId::user(id),
            stories: vec![Story {
                id: 1,
                date: now - (seed as i64 + 1) * 2 * HOUR,
                expires: now + 12 * HOUR,
                caption: RichText::plain(caption),
                media: Some(Media::Photo(photo(seed, 540, 960))),
                seen: id == INES,
                loaded: true,
                kept: false,
                views: 24,
                reactions: 0,
                shares: 0,
                albums: Vec::new(),
            }],
        });
    // A channel has stories as well, and counts them.
    let told = PeerStories {
        peer: NEWS,
        stories: vec![Story {
            id: 1,
            date: now - 9 * HOUR,
            expires: now + 15 * HOUR,
            caption: RichText::plain("One interface, every screen"),
            media: Some(Media::Photo(photo(4, 540, 960))),
            seen: true,
            loaded: true,
            kept: false,
            views: 1840,
            reactions: 96,
            shares: 21,
            albums: Vec::new(),
        }],
    };
    store.stories = std::iter::once(mine).chain(others).chain([told]).collect();
    let kept = |id: i32, days: i64, seed: u32, caption: &str, views: i32, kept: bool| Story {
        id,
        date: now - days * DAY,
        expires: now - (days - 1) * DAY,
        caption: RichText::plain(caption),
        media: Some(Media::Photo(photo(seed, 540, 960))),
        seen: true,
        loaded: true,
        kept,
        views,
        reactions: views / 4,
        shares: views / 20,
        albums: Vec::new(),
    };
    let shelf = |stories: Vec<Story>| StoryShelf { count: stories.len() as i32, stories, complete: true, pins: Vec::new() };
    // Some of them, as an album on the profile.
    let album = |store: &mut Store, peer: PeerId, id: i32, title: &str, which: &[i32]| {
        store.story_albums.entry(peer).or_default().push(StoryAlbum { id, title: title.into() });
        store.shelves.insert((peer, Shelf::Album(id)), StoryShelf { complete: true, ..StoryShelf::default() });
        which.iter().rev().for_each(|story| store.put_in_album(peer, id, *story, true));
    };
    let me = PeerId::user(DEMO_ME);
    let archive: Vec<Story> = store.stories_on(me, Shelf::News).iter().rev().cloned().chain([
        kept(-1, 6, 5, "The first snow", 31, true),
        kept(-2, 15, 9, "Evening on the lake", 18, false),
        kept(-3, 29, 12, "A walk in the old town", 27, true),
        kept(-4, 44, 7, "", 9, false),
    ]).collect();
    store.shelves.insert((me, Shelf::Profile), shelf(archive.iter().filter(|story| story.kept).cloned().collect()));
    store.shelves.insert((me, Shelf::Archive), shelf(archive));
    let of_ada = [(0, 9, "Morning light"), (4, 21, "Above the clouds"), (8, 36, "The harbour at six"), (10, 52, "Blue hour"), (13, 80, "")];
    let of_ada = of_ada.into_iter().enumerate().map(|(at, (seed, days, caption))| kept(-1 - at as i32, days, seed, caption, 0, true)).collect();
    store.shelves.insert((PeerId::user(ADA), Shelf::Profile), shelf(of_ada));
    album(store, me, 1, "Winter", &[-1, -3]);
    album(store, PeerId::user(ADA), 1, "At the sea", &[-3, -1]);
    album(store, PeerId::user(ADA), 2, "From above", &[-2, -4]);
    if let Some(chat) = store.chats.get_mut(&PeerId::user(ADA)) {
        chat.kept_stories = true;
    }
    store.list_complete = true;
}

/// A folder that somebody shared: its name and its chats, none of which is joined.
pub fn shared_folder() -> (&'static str, Vec<PeerId>) {
    ("Design", vec![PeerId::channel(2012), PeerId::channel(2014)])
}

/// What is put into that folder later.
pub const SHARED_LATER: PeerId = PeerId::channel(2013);

/// The translations of the messages of the demo that are not in English.
pub fn translation(text: &str) -> Option<&'static str> {
    const KNOWN: [(&str, &str); 2] = [
        ("新しい文字", "The new letters look beautiful. Shall we compare them again tomorrow morning?"),
        ("Die Hütte", "The hut is booked. Please bring warm clothes, it gets **cold** at night."),
    ];
    KNOWN.iter().find(|(start, _)| text.starts_with(start)).map(|(_, translated)| *translated)
}

/// What is said in the voice and video messages of the demo.
pub fn spoken(document: i64) -> &'static str {
    match document {
        6010 => "Hi all, I walked the whole route today. The snow is gone below the lake, so light shoes are fine until the second hut.",
        6030 => "I have the tickets, see you at the station.",
        _ => "Good morning from the terrace, the coffee is ready.",
    }
}

/// What the demo knows about a link.
pub fn web_page(link: &str) -> Option<WebPage> {
    let rest = link.split_once("://")?.1;
    let host = rest.split(['/', '?', '#']).next()?.trim_start_matches("www.");
    let (title, description) = match host {
        "ferroui.com" => ("FerroUI", "A user interface framework in Rust for the desktop, phones and the browser."),
        "github.com" => ("FerroUI/FerroGram", "A Telegram client, written in Rust with FerroUI."),
        "durian.blender.org" => ("Sintel", "The third open movie of the Blender Foundation."),
        _ => return None,
    };
    Some(WebPage {
        url: link.to_string(),
        display_url: rest.trim_end_matches('/').to_string(),
        site_name: host.to_string(),
        title: title.to_string(),
        description: description.to_string(),
        photo: None,
        document: None,
        small: true,
        article: article(link).is_some(),
    })
}

/// What the administrators of a demo chat did.
pub fn recent_actions(store: &Store, peer: PeerId) -> Vec<LogEntry> {
    let Some(chat) = store.chats.get(&peer) else { return Vec::new() };
    let now = crate::time::now();
    let who = |at: usize| chat.members.get(at % chat.members.len().max(1)).map_or(store.me, |member| member.user);
    let name = |at: usize| store.peer_name(PeerId::user(who(at)));
    let pinned = store.thread(ThreadKey::chat(peer)).and_then(|thread| {
        thread.messages.values().find(|message| message.pinned).cloned()
    });
    let mut entries = vec![
        (2 * HOUR, 0, "turned slow mode off".to_string(), None),
        (9 * HOUR, 1, "changed the description".to_string(), None),
        (DAY, 0, format!("gave {} the right to pin messages", name(2)), None),
        (2 * DAY, 2, "joined with an invite link".to_string(), None),
    ];
    if pinned.is_some() {
        entries.insert(1, (5 * HOUR, 1, "pinned a message".to_string(), pinned));
    }
    let count = entries.len() as i64;
    entries
        .into_iter()
        .enumerate()
        .map(|(at, (ago, by, text, message))| LogEntry { id: count - at as i64, date: now - ago, user: who(by), text, message })
        .collect()
}

/// What the bot of the demo offers for the words after its name.
pub fn inline_answer(words: &str) -> InlineAnswer {
    let builds = [
        ("1483", "main", "running", "🛠"),
        ("1482", "main", "6 min", "✅"),
        ("1481", "main", "6 min", "✅"),
        ("1480", "text-menu", "2 min", "❌"),
    ];
    let words = words.trim().to_lowercase();
    let results = builds
        .into_iter()
        .filter(|(number, branch, _, _)| words.is_empty() || number.contains(&words) || branch.contains(&words))
        .map(|(number, branch, time, mark)| InlineResult {
            id: number.to_string(),
            title: format!("{mark} Build #{number}"),
            description: format!("{branch}, {time}"),
            photo: None,
            document: None,
            body: parse_markup(&format!("{mark} Build `#{number}` of **{branch}**: {time}")),
            media: None,
        })
        .collect();
    InlineAnswer {
        bot: DEMO_BOT,
        query_id: 1,
        switch: Some(("Start a build".into(), "build".into())),
        results,
        ..InlineAnswer::default()
    }
}

/// Something that happens in the demo workspace to see its notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Happening {
    Message,
    Picture,
    /// In a group that is muted.
    Mention,
    Reaction,
    Story,
}

/// The message that arrives. A reaction and a story are none.
pub fn happening(store: &Store, what: Happening, turn: usize, now: i64) -> Option<Message> {
    let (peer, sender, text) = match what {
        Happening::Message => {
            let lines = [
                "Are you coming on Saturday?",
                "The train leaves at **8:12**, I have your ticket.",
                "Bring a warm jacket, it will be windy up there 🏔",
                "And the map. Mine is ||still at your place||.",
            ];
            (PeerId::user(MAYA), MAYA, lines[turn % lines.len()].to_string())
        }
        Happening::Picture => (TRIP, SARA, "The view from the last hut".to_string()),
        Happening::Mention => (FORUM, NOAH, "@alex_morgan can you show how the shadow is drawn?".to_string()),
        Happening::Reaction | Happening::Story => return None,
    };
    let last = store.next_pending_id(peer).0.div_euclid(1000) as i32;
    let mut message = Message::new(MessageId::server(last + 1), peer, now);
    message.sender = Some(PeerId::user(sender));
    message.sender_name = store.peer_name(PeerId::user(sender));
    message.body = parse_markup(&text);
    match what {
        Happening::Picture => message.media = Some(Media::Photo(photo(7, 480, 320))),
        Happening::Mention => {
            message.topic = Some(20);
            message.mentioned = true;
        }
        _ => {}
    }
    Some(message)
}

/// The newest message of the user in the group of the team, for somebody to react to.
pub fn own_message(store: &Store) -> Option<MessageRef> {
    store.thread(ThreadKey::chat(DEMO_TEAM))?.messages.values().rev().find(|message| message.outgoing).cloned()
}

/// A story of somebody the user writes to, who has none yet.
pub fn new_story(store: &Store, now: i64) -> (PeerId, Story) {
    let peer = PeerId::user(ADA);
    let known = store.stories.iter().find(|entry| entry.peer == peer);
    let id = known.and_then(|entry| entry.stories.iter().map(|story| story.id).max()).unwrap_or(0) + 1;
    let story = Story {
        id,
        date: now,
        expires: now + DAY,
        caption: parse_markup("The new blur, on a real photo."),
        media: Some(Media::Photo(photo(11, 360, 640))),
        seen: false,
        loaded: true,
        kept: false,
        views: 0,
        reactions: 0,
        shares: 0,
        albums: Vec::new(),
    };
    (peer, story)
}

/// What the demo workspace answers to a text, and who answers.
pub fn answer(store: &Store, key: ThreadKey, text: &str, turn: usize) -> Option<(i64, RichText, Option<Keyboard>)> {
    let chat = store.chats.get(&key.peer)?;
    let lower = text.trim().to_lowercase();
    match chat.kind {
        ChatKind::Saved | ChatKind::Channel => None,
        ChatKind::Bot => {
            let (text, keyboard) = match lower.split(['@', ' ']).next().unwrap_or("") {
                "/build" => ("🛠 Build `#1483` of **main** started. I will write when it is ready.", None),
                "/status" => ("**Last builds**\n🛠 `#1483` main, running\n✅ `#1482` main, 6 min\n✅ `#1481` main, 6 min", None),
                "/start" => ("Hello! I build the project and tell you when it is ready.", Some(bot_keyboard())),
                "/help" => ("/build – start a build\n/status – show the last builds\n/help – this list", None),
                _ => ("I know only commands. Try /help.", None),
            };
            Some((chat.id.bare(), parse_markup(text), keyboard))
        }
        ChatKind::Private => {
            let lines = [
                "Sounds good to me.",
                "Let me look at it and come back to you.",
                "👍",
                "Could you send me the details?",
                "Haha, exactly what I was thinking!",
                "Yes, **tomorrow morning** works.",
            ];
            let text = if lower.ends_with('?') { "Good question. I think so, but let me check." } else { lines[turn % lines.len()] };
            Some((chat.id.bare(), parse_markup(text), None))
        }
        ChatKind::Group | ChatKind::Supergroup => {
            let others: Vec<i64> = chat.members.iter().map(|member| member.user).filter(|&id| id != store.me).collect();
            let sender = *others.get(turn % others.len().max(1))?;
            let lines = [
                "Thanks, that helps.",
                "I can take that one.",
                "Agreed 👍",
                "Shall we talk about it in the call?",
                "Looks right. Ship it!",
            ];
            let text = if lower.ends_with('?') { "I think so, let me look it up." } else { lines[turn % lines.len()] };
            Some((sender, parse_markup(text), None))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{thread_rows, Row};

    const NOW: i64 = 1_798_750_000;

    #[test]
    fn the_workspace_is_complete_and_consistent() {
        let mut store = Store::default();
        fill(&mut store, NOW);
        let list = store.chat_list(FOLDER_ALL, NOW);
        assert!(list.len() >= 11, "{}", list.len());
        assert_eq!(DEMO_TEAM, list[0]);
        for (key, thread) in &store.threads {
            assert!(!thread.messages.is_empty(), "{key:?}");
            for message in thread.messages.values() {
                assert_eq!(key.peer, message.peer);
                if let Some(sender) = message.sender {
                    assert!(store.users.contains_key(&sender.bare()) || store.chats.contains_key(&sender), "{sender:?}");
                }
                if let Some(reply) = &message.reply {
                    assert!(!reply.sender.is_empty() && !reply.excerpt.is_empty());
                }
            }
        }
        assert_eq!(1, store.chat_list(FOLDER_ARCHIVE, NOW).len());
        for folder in &store.folders {
            assert!(!store.chat_list(folder.id, NOW).is_empty(), "{}", folder.title);
        }
    }

    #[test]
    fn a_post_has_as_many_comments_as_it_says() {
        let mut store = Store::default();
        fill(&mut store, NOW);
        let posts: Vec<MessageRef> = store.thread(ThreadKey::chat(NEWS)).unwrap().messages.values().cloned().collect();
        for post in posts {
            let key = comments_of(&store, NEWS, post.id).unwrap();
            let thread = store.thread(key).unwrap();
            assert_eq!(post.comments.unwrap() as usize + 1, thread.messages.len());
            let times: Vec<i64> = thread.messages.values().map(|message| message.date).collect();
            assert!(times.is_sorted() && times[0] == post.date && times[times.len() - 1] < NOW, "{times:?}");
            count_comment(&mut store, key);
            assert_eq!(post.comments.map(|count| count + 1), store.message(NEWS, post.id).unwrap().comments);
        }
        // Nobody has to join for a comment, but the group itself is for its members.
        let group = &store.chats[&TALK];
        assert!(group.can_send_in(ThreadKey::part(group.id, Some(1000))) && !group.can_send());
        assert!(!store.chat_list(FOLDER_ALL, NOW).contains(&TALK));
    }

    #[test]
    fn the_team_chat_shows_an_album_as_one_bubble() {
        let mut store = Store::default();
        fill(&mut store, NOW);
        let thread = store.thread(ThreadKey::chat(DEMO_TEAM)).unwrap();
        let rows = thread_rows(thread, None, NOW);
        assert!(rows.iter().any(|row| matches!(row, Row::Bubble { messages, .. } if messages.len() == 3)));
    }

    #[test]
    fn what_happens_is_news() {
        let mut store = Store::default();
        fill(&mut store, NOW);
        let wishes = crate::notify::Wishes { pinned: true };
        for what in [Happening::Message, Happening::Picture, Happening::Mention] {
            for turn in 0..5 {
                let message = happening(&store, what, turn, NOW).expect("a message");
                assert!(store.message_alert(&message, None, wishes, NOW).is_ok(), "{what:?}");
                assert!(store.add_message(message, NOW), "{what:?} is new each time");
            }
        }
        assert!(store.chats[&FORUM].is_muted(NOW) && store.chats[&PHOTOS].is_muted(NOW));
        let mine = own_message(&store).expect("a message of the user");
        assert!(store.reaction_alert(mine.key(), PeerId::user(ADA), NOW, None, NOW).is_ok());
        let (peer, story) = new_story(&store, NOW);
        assert!(store.story_alert(peer, story.date, NOW).is_ok());
    }

    #[test]
    fn answers_come_from_somebody_in_the_chat() {
        let mut store = Store::default();
        fill(&mut store, NOW);
        let (sender, _, _) = answer(&store, ThreadKey::chat(DEMO_TEAM), "hello", 3).unwrap();
        assert!(store.users.contains_key(&sender) && sender != DEMO_ME);
        let (bot, body, _) = answer(&store, ThreadKey::chat(PeerId::user(DEMO_BOT)), "/build", 0).unwrap();
        assert_eq!(DEMO_BOT, bot);
        assert!(body.text.contains("started"));
        assert!(answer(&store, ThreadKey::chat(PeerId::user(DEMO_ME)), "note", 0).is_none());
    }
}
