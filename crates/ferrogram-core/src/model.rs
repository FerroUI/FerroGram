//! The domain model: peers, chats, messages and their media, as the views show them.
//!
//! Nothing here knows the protocol. The service translates what the server sends into these types,
//! and the demo workspace makes them directly.

use crate::notify::NotifySettings;
use crate::backdrop::Backdrop;
use std::collections::BTreeMap;
use std::ops::Deref;
use std::rc::Rc;

/// What a [`PeerId`] names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PeerKind {
    User,
    Group,
    Channel,
}

/// A user, a basic group or a channel in one number: users are positive, basic groups negative and
/// channels (and supergroups) below `-1_000_000_000_000`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PeerId(pub i64);

const CHANNEL_BASE: i64 = 1_000_000_000_000;

impl PeerId {
    pub const fn user(id: i64) -> Self {
        Self(id)
    }

    pub const fn group(id: i64) -> Self {
        Self(-id)
    }

    pub const fn channel(id: i64) -> Self {
        Self(-CHANNEL_BASE - id)
    }

    pub fn kind(self) -> PeerKind {
        if self.0 >= 0 {
            PeerKind::User
        } else if self.0 > -CHANNEL_BASE {
            PeerKind::Group
        } else {
            PeerKind::Channel
        }
    }

    /// The id of the user, group or channel itself.
    pub fn bare(self) -> i64 {
        match self.kind() {
            PeerKind::User => self.0,
            PeerKind::Group => -self.0,
            PeerKind::Channel => -self.0 - CHANNEL_BASE,
        }
    }

    pub fn is_user(self) -> bool {
        self.kind() == PeerKind::User
    }

    pub fn is_channel(self) -> bool {
        self.kind() == PeerKind::Channel
    }
}

/// The place of a message in its chat. Messages of the server lie a thousand apart, so a message
/// that is still being sent has a place after the last one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MessageId(pub i64);

const ID_STEP: i64 = 1000;

impl MessageId {
    pub const fn server(id: i32) -> Self {
        Self(id as i64 * ID_STEP)
    }

    /// The `nth` message sent after this one that the server has not confirmed.
    pub fn pending_after(self, nth: i64) -> Self {
        Self(self.0 - self.0.rem_euclid(ID_STEP) + nth.clamp(1, ID_STEP - 1))
    }

    /// The id the server knows, unless the message is still being sent.
    pub fn server_id(self) -> Option<i32> {
        (self.0 > 0 && self.0 % ID_STEP == 0).then(|| (self.0 / ID_STEP) as i32)
    }
}

/// A chat, one topic of a forum, or what was saved from one chat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ThreadKey {
    pub peer: PeerId,
    pub topic: Option<i32>,
    /// In Saved Messages: only what was saved from this chat.
    pub from: Option<PeerId>,
}

impl ThreadKey {
    pub fn chat(peer: PeerId) -> Self {
        Self { peer, topic: None, from: None }
    }

    pub fn part(peer: PeerId, topic: Option<i32>) -> Self {
        Self { peer, topic, from: None }
    }

    pub fn saved(me: PeerId, from: PeerId) -> Self {
        Self { peer: me, topic: None, from: Some(from) }
    }

    /// It is a part of a chat, and something lies above it.
    pub fn is_part(self) -> bool {
        self.topic.is_some() || self.from.is_some()
    }
}

// ---------------------------------------------------------------------------------------------
// Files
// ---------------------------------------------------------------------------------------------

/// Where the bytes of a file come from.
#[derive(Clone, Debug, PartialEq)]
pub enum FileSource {
    /// One size of a photo.
    Photo { id: i64, access_hash: i64, reference: Rc<[u8]>, size: String },
    /// A document, or one of its thumbnails when `thumb` is not empty.
    Document { id: i64, access_hash: i64, reference: Rc<[u8]>, thumb: String },
    /// The picture of a user, a group or a channel.
    PeerPhoto { peer: PeerId, photo_id: i64, big: bool },
    /// Bytes that are in memory: what is being sent, and the files of the demo workspace.
    Memory(Blob),
    /// A file beside the application.
    Url(Rc<str>),
}

/// Bytes shared by everything that shows them. Two blobs are equal when they are the same bytes in
/// memory.
#[derive(Clone)]
pub struct Blob(pub Rc<[u8]>);

impl Blob {
    pub fn new(bytes: impl Into<Rc<[u8]>>) -> Self {
        Self(bytes.into())
    }
}

impl PartialEq for Blob {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for Blob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Blob({} bytes)", self.0.len())
    }
}

/// A file that can be downloaded, under the key of its place in the cache.
#[derive(Clone, Debug, PartialEq)]
pub struct FileRef {
    pub key: Rc<str>,
    pub source: FileSource,
    pub dc: i32,
    pub size: i64,
}

impl FileRef {
    pub fn memory(key: impl Into<Rc<str>>, bytes: impl Into<Rc<[u8]>>) -> Self {
        let blob = Blob::new(bytes);
        let size = blob.0.len() as i64;
        Self { key: key.into(), source: FileSource::Memory(blob), dc: 0, size }
    }

    /// The bytes, when they are in memory already.
    pub fn bytes(&self) -> Option<&Blob> {
        match &self.source {
            FileSource::Memory(blob) => Some(blob),
            _ => None,
        }
    }
}

/// A picture with what can be shown before it is downloaded.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub file: FileRef,
    pub width: i32,
    pub height: i32,
    /// A JPEG of a few dozen pixels that came with the message.
    pub tiny: Option<Blob>,
}

/// A photo in the sizes that are used: one for the chat and the largest for the viewer.
#[derive(Clone, Debug, PartialEq)]
pub struct Photo {
    pub id: i64,
    pub preview: Picture,
    pub full: Picture,
    pub spoiler: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StickerFormat {
    Image,
    /// A compressed Lottie animation.
    Animated,
    Video,
}

/// What a document is shown as.
#[derive(Clone, Debug, PartialEq)]
pub enum DocumentKind {
    File,
    Video { round: bool },
    Gif,
    Sticker { emoji: String, set_id: i64, set_hash: i64, format: StickerFormat },
    Voice { waveform: Rc<[u8]> },
    Audio { title: String, performer: String },
}

/// The channels or bots that are like another one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Similar {
    pub list: Vec<PeerId>,
    /// How many more there are for Premium.
    pub hidden: i32,
}

/// What is said in a voice or video message, written out by the server.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spoken {
    /// The number of the text, or 0 while it is asked for.
    pub id: i64,
    pub text: String,
    /// More of it will come.
    pub pending: bool,
    pub shown: bool,
    /// The user told whether it was right.
    pub rated: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub id: i64,
    pub file: FileRef,
    pub name: String,
    pub mime: String,
    pub width: i32,
    pub height: i32,
    pub duration: f64,
    pub thumb: Option<Picture>,
    pub kind: DocumentKind,
    pub spoiler: bool,
}

impl Document {
    /// A picture as a file, to save or to send it.
    pub fn of_photo(photo: &Photo, name: String) -> Self {
        Self {
            id: 0,
            file: photo.full.file.clone(),
            name,
            mime: "image/jpeg".into(),
            width: photo.full.width,
            height: photo.full.height,
            duration: 0.0,
            thumb: None,
            kind: DocumentKind::File,
            spoiler: false,
        }
    }
}

/// How a file opens inside of the application.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PreviewKind {
    Code,
    Markdown,
    Pdf,
    Image,
    None,
}

impl Document {
    /// What it is in words, for those who do not see its picture.
    pub fn spoken(&self) -> String {
        match &self.kind {
            DocumentKind::Sticker { emoji, .. } => format!("{emoji} Sticker").trim_start().to_string(),
            DocumentKind::Gif => "GIF".into(),
            DocumentKind::Video { round: false } => "Video".into(),
            DocumentKind::Video { round: true } => "Video message".into(),
            DocumentKind::Voice { .. } => "Voice message".into(),
            DocumentKind::Audio { title, .. } if !title.is_empty() => title.clone(),
            _ => self.name.clone(),
        }
    }

    pub fn extension(&self) -> String {
        match self.name.rsplit_once('.') {
            Some((stem, ext)) if !stem.is_empty() && ext.len() <= 10 => ext.to_lowercase(),
            _ => String::new(),
        }
    }

    pub fn preview_kind(&self) -> PreviewKind {
        let ext = self.extension();
        match ext.as_str() {
            "pdf" => PreviewKind::Pdf,
            "md" | "markdown" => PreviewKind::Markdown,
            "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" => PreviewKind::Image,
            _ if code_language(&self.name).is_some() => PreviewKind::Code,
            _ if self.mime == "application/pdf" => PreviewKind::Pdf,
            _ if self.mime.starts_with("image/") => PreviewKind::Image,
            _ if self.mime.starts_with("text/") => PreviewKind::Code,
            _ => PreviewKind::None,
        }
    }
}

/// The language of a source file by its name, for the files that open in the code viewer.
pub fn code_language(name: &str) -> Option<&'static str> {
    let lower = name.to_lowercase();
    let ext = lower.rsplit_once('.').map_or(lower.as_str(), |(_, ext)| ext);
    Some(match ext {
        "rs" => "rust",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" => "cpp",
        "cs" => "csharp",
        "js" | "mjs" | "cjs" | "jsx" => "javascript",
        "ts" | "tsx" => "typescript",
        "py" => "python",
        "go" => "go",
        "java" | "kt" | "kts" => "java",
        "swift" => "swift",
        "rb" => "ruby",
        "php" => "php",
        "sh" | "bash" | "zsh" => "shellscript",
        "ps1" => "powershell",
        "sql" => "sql",
        "html" | "htm" => "html",
        "css" | "scss" | "less" => "css",
        "json" | "jsonl" => "json",
        "yaml" | "yml" => "yaml",
        "toml" | "ini" | "cfg" | "conf" | "env" => "ini",
        "xml" | "xaml" | "svg" | "plist" => "xml",
        "wgsl" | "glsl" | "hlsl" | "metal" => "hlsl",
        "txt" | "log" | "csv" | "diff" | "patch" => "plaintext",
        "lua" => "lua",
        "dart" => "dart",
        "r" => "r",
        "makefile" | "dockerfile" | "cmake" => "makefile",
        _ => return None,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct WebPage {
    pub url: String,
    pub display_url: String,
    pub site_name: String,
    pub title: String,
    pub description: String,
    pub photo: Option<Photo>,
    pub document: Option<Box<Document>>,
    /// Whether the picture is shown small beside the text.
    pub small: bool,
    /// Whether it can be read here, as an article.
    pub article: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PollOption {
    pub text: String,
    pub data: Vec<u8>,
    pub voters: i32,
    pub chosen: bool,
    pub correct: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Poll {
    pub id: i64,
    pub question: String,
    pub options: Vec<PollOption>,
    pub total_voters: i32,
    pub closed: bool,
    pub quiz: bool,
    pub multiple: bool,
    pub public_voters: bool,
    pub solution: String,
    pub close_date: i64,
}

impl Poll {
    pub fn voted(&self) -> bool {
        self.options.iter().any(|option| option.chosen)
    }

    /// The share of an option in percent.
    pub fn percent(&self, option: &PollOption) -> i32 {
        if self.total_voters <= 0 {
            0
        } else {
            ((option.voters as f64 / self.total_voters as f64) * 100.0).round() as i32
        }
    }
}

/// One of the tasks of a checklist.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Task {
    pub id: i32,
    pub text: String,
    /// Who has done it, when somebody has.
    pub done_by: Option<PeerId>,
    pub done: i64,
}

/// A list of tasks that people tick off together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checklist {
    pub title: String,
    pub tasks: Vec<Task>,
    /// Others than the author may add tasks, and tick them off.
    pub others_add: bool,
    pub others_finish: bool,
}

impl Checklist {
    pub fn finished(&self) -> usize {
        self.tasks.iter().filter(|task| task.done_by.is_some()).count()
    }

    /// Ticks a task off for somebody, or opens it again.
    pub fn mark(&mut self, id: i32, who: Option<PeerId>, now: i64) {
        if let Some(task) = self.tasks.iter_mut().find(|task| task.id == id) {
            task.done_by = who;
            task.done = if who.is_some() { now } else { 0 };
        }
    }
}

/// Which reactions a chat allows.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum AllowedReactions {
    #[default]
    All,
    Some(Vec<ReactionKind>),
    None,
}

impl AllowedReactions {
    pub fn allows(&self, kind: &ReactionKind) -> bool {
        match self {
            Self::All => true,
            Self::Some(kinds) => kinds.contains(kind),
            Self::None => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Media {
    Photo(Photo),
    Document(Document),
    WebPage(WebPage),
    Poll(Poll),
    Checklist(Checklist),
    Contact { first_name: String, last_name: String, phone: String, user: Option<PeerId> },
    Location { latitude: f64, longitude: f64, title: String, address: String, live_until: i64 },
    Dice { emoji: String, value: i32 },
    Invoice { title: String, description: String, amount: String },
    Game { title: String, description: String, photo: Option<Photo> },
    Story { peer: PeerId, id: i32 },
    /// A photo, a video or a voice message that is there for a short time only. It is a kind of its
    /// own, so that whatever shows, saves, copies or forwards photos and files leaves it out.
    Passing { media: Box<Media>, lasts: Lasts },
    /// What was here and is no longer, with the words that say so.
    Gone(String),
    /// Something this version cannot show, with the words that say what it is.
    Unsupported(String),
}

/// How long something is there after it was opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lasts {
    /// It is opened once, and gone when it is closed.
    Once,
    Seconds(i32),
}

impl Lasts {
    /// The times the sender can choose.
    pub const CHOICES: [Lasts; 4] = [Self::Once, Self::Seconds(3), Self::Seconds(10), Self::Seconds(30)];

    /// What the server calls it.
    pub fn from_seconds(seconds: i32) -> Option<Self> {
        match seconds {
            i32::MAX => Some(Self::Once),
            1.. => Some(Self::Seconds(seconds)),
            _ => None,
        }
    }

    pub fn seconds(self) -> i32 {
        match self {
            Self::Once => i32::MAX,
            Self::Seconds(seconds) => seconds,
        }
    }

    /// As short as it stands on the cover.
    pub fn mark(self) -> String {
        match self {
            Self::Once => "1".into(),
            Self::Seconds(seconds) => format!("{seconds}s"),
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::Once => "View once".into(),
            Self::Seconds(1) => "1 second".into(),
            Self::Seconds(seconds) => format!("{seconds} seconds"),
        }
    }
}

impl Media {
    /// The name of what it is, or empty.
    pub fn label(&self) -> String {
        match self {
            Media::WebPage(_) => String::new(),
            Media::Photo(_) => "Photo".into(),
            Media::Document(document) => match &document.kind {
                DocumentKind::File => document.name.clone(),
                DocumentKind::Video { round: true } => "Video message".into(),
                DocumentKind::Video { .. } => "Video".into(),
                DocumentKind::Gif => "GIF".into(),
                DocumentKind::Sticker { emoji, .. } => format!("{emoji} Sticker").trim().to_string(),
                DocumentKind::Voice { .. } => "Voice message".into(),
                DocumentKind::Audio { title, performer } => match (title.is_empty(), performer.is_empty()) {
                    (false, false) => format!("{performer} – {title}"),
                    (false, true) => title.clone(),
                    _ => document.name.clone(),
                },
            },
            Media::Poll(poll) => format!("Poll: {}", poll.question),
            Media::Checklist(list) => format!("Checklist: {}", list.title),
            Media::Contact { first_name, last_name, .. } => {
                format!("Contact: {}", format!("{first_name} {last_name}").trim())
            }
            Media::Location { live_until, .. } if *live_until > 0 => "Live location".into(),
            Media::Location { title, .. } if !title.is_empty() => title.clone(),
            Media::Location { .. } => "Location".into(),
            Media::Dice { emoji, .. } => emoji.clone(),
            Media::Invoice { title, .. } => format!("Invoice: {title}"),
            Media::Game { title, .. } => format!("Game: {title}"),
            Media::Story { .. } => "Story".into(),
            Media::Passing { media, lasts } => {
                let what = media.label();
                let small = what.chars().take(1).flat_map(char::to_lowercase).chain(what.chars().skip(1));
                let first = if *lasts == Lasts::Once { "View-once" } else { "Disappearing" };
                format!("{first} {}", small.collect::<String>())
            }
            Media::Gone(what) | Media::Unsupported(what) => what.clone(),
        }
    }

    /// The words that stay when something passed.
    pub fn gone(&self) -> Media {
        let what = match self.label() {
            what if what.is_empty() => "File".to_string(),
            what => what,
        };
        Media::Gone(format!("{what} has expired"))
    }
}

// ---------------------------------------------------------------------------------------------
// Messages
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum EntityKind {
    Bold,
    Italic,
    Underline,
    Strike,
    Spoiler,
    Code,
    Pre(String),
    Quote,
    Url,
    TextUrl(String),
    Email,
    Phone,
    Mention,
    MentionUser(i64),
    Hashtag,
    Command,
    /// A picture stands in place of this emoji.
    CustomEmoji(i64),
    /// Looks that only articles have: as with a marker, and below or above the line.
    Marked,
    Lowered,
    Raised,
}

/// A part of a text with a meaning or a look. Offsets count bytes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TextEntity {
    pub start: usize,
    pub len: usize,
    pub kind: EntityKind,
}

impl TextEntity {
    pub fn end(&self) -> usize {
        self.start + self.len
    }
}

/// Text with its entities.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RichText {
    pub text: String,
    pub entities: Vec<TextEntity>,
}

impl RichText {
    pub fn plain(text: impl Into<String>) -> Self {
        Self { text: text.into(), entities: Vec::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// The text as it may be shown where nothing can be opened: with its hidden parts covered.
    pub fn covered(&self) -> String {
        let hidden = |at: usize| self.entities.iter().any(|entity| entity.kind == EntityKind::Spoiler && entity.start <= at && at < entity.end());
        self.text.char_indices().map(|(at, ch)| if !ch.is_whitespace() && hidden(at) { '\u{2022}' } else { ch }).collect()
    }

    /// The pictures of a text that is nothing but pictures, and not more than `most`.
    pub fn only_pictures(&self, most: usize) -> Option<Vec<i64>> {
        let mut found = Vec::new();
        let mut at = 0;
        for entity in &self.entities {
            let EntityKind::CustomEmoji(id) = entity.kind else { return None };
            if !self.text.get(at..entity.start)?.trim().is_empty() {
                return None;
            }
            at = entity.end();
            found.push(id);
        }
        let complete = !found.is_empty() && found.len() <= most && self.text.get(at..)?.trim().is_empty();
        complete.then_some(found)
    }

    /// The addresses of the links in the text.
    pub fn links(&self) -> Vec<String> {
        self.entities
            .iter()
            .filter_map(|entity| match &entity.kind {
                EntityKind::Url => self.text.get(entity.start..entity.end()).map(str::to_string),
                EntityKind::TextUrl(url) => Some(url.clone()),
                _ => None,
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReplyInfo {
    pub message: MessageId,
    /// The chat of the message when it is another one.
    pub peer: Option<PeerId>,
    /// The quoted part, or empty.
    pub quote: String,
    pub sender: String,
    pub excerpt: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ForwardInfo {
    pub name: String,
    pub peer: Option<PeerId>,
    pub message: Option<MessageId>,
    pub date: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ReactionKind {
    Emoji(String),
    Custom(i64),
    Paid,
}

impl ReactionKind {
    /// The reaction with an emoji. Telegram writes it without the mark that makes an old character
    /// a picture, and does not accept it with the mark.
    pub fn emoji(text: &str) -> Self {
        Self::Emoji(text.trim_end_matches('\u{FE0F}').into())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reaction {
    pub kind: ReactionKind,
    pub count: i32,
    pub chosen: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ButtonAction {
    /// Starts the game of the message.
    Game,
    Url(String),
    Callback(Vec<u8>),
    SwitchInline { query: String, same_chat: bool },
    /// The page of a bot. One of its keyboard may send the bot data.
    WebApp { url: String, keyboard: bool },
    Copy(String),
    Buy,
    /// A button of a reply keyboard: its text is sent.
    Text,
    RequestPhone,
    RequestLocation,
    RequestPoll,
    Unsupported,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KeyboardButton {
    pub text: String,
    pub action: ButtonAction,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Keyboard {
    Inline(Vec<Vec<KeyboardButton>>),
    Reply { rows: Vec<Vec<KeyboardButton>>, one_time: bool, placeholder: String },
    Hide,
    ForceReply { placeholder: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendState {
    Sending,
    Sent,
    Failed,
}

/// What a message tells apart from its text, where the notifications know a rule for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    /// A message was pinned for everybody.
    Pinned,
    /// Somebody from the contacts uses Telegram now.
    ContactJoined,
    /// The user wrote it earlier, for this time.
    Scheduled,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub id: MessageId,
    pub peer: PeerId,
    pub topic: Option<i32>,
    pub sender: Option<PeerId>,
    pub sender_name: String,
    pub date: i64,
    pub edited: Option<i64>,
    pub outgoing: bool,
    pub silent: bool,
    pub pinned: bool,
    pub mentioned: bool,
    /// The voice message was not played yet, or the mention not seen.
    pub unheard: bool,
    /// A message of a channel, which has no sender of its own.
    pub post: bool,
    pub signature: String,
    pub body: RichText,
    pub media: Option<Media>,
    pub reply: Option<ReplyInfo>,
    pub forward: Option<ForwardInfo>,
    pub via_bot: String,
    /// The chat a saved message comes from.
    pub saved_from: Option<PeerId>,
    /// The album the message belongs to.
    pub album: Option<i64>,
    pub reactions: Vec<Reaction>,
    /// Somebody reacted, and the user has not seen it yet.
    pub new_reaction: bool,
    pub views: i32,
    pub forwards: i32,
    /// The number of comments of a post, when it has a discussion.
    pub comments: Option<i32>,
    pub keyboard: Option<Keyboard>,
    /// The text of a message about the chat ("Ada joined the group").
    pub service: Option<String>,
    pub news: Option<News>,
    /// The effect that plays over it, or 0.
    pub effect: i64,
    /// The background that somebody chose for the chat.
    pub backdrop: Option<Rc<Backdrop>>,
    pub state: SendState,
    /// What the message was sent with, to find it when the server confirms it.
    pub random_id: i64,
    pub scheduled: bool,
    /// Whether the chat forbids to copy and forward.
    pub protected: bool,
    /// The number of the page that a link leads to and that the server is still looking at, or 0.
    pub page_to_come: i64,
}

impl Message {
    pub fn new(id: MessageId, peer: PeerId, date: i64) -> Self {
        Self {
            id,
            peer,
            topic: None,
            sender: None,
            sender_name: String::new(),
            date,
            edited: None,
            outgoing: false,
            silent: false,
            pinned: false,
            mentioned: false,
            unheard: false,
            post: false,
            signature: String::new(),
            body: RichText::default(),
            media: None,
            reply: None,
            forward: None,
            via_bot: String::new(),
            saved_from: None,
            album: None,
            reactions: Vec::new(),
            new_reaction: false,
            views: 0,
            forwards: 0,
            comments: None,
            keyboard: None,
            service: None,
            news: None,
            effect: 0,
            backdrop: None,
            state: SendState::Sent,
            random_id: 0,
            scheduled: false,
            protected: false,
            page_to_come: 0,
        }
    }

    /// The thread the message is in.
    pub fn key(&self) -> ThreadKey {
        ThreadKey::part(self.peer, self.topic)
    }

    /// A voice message or a round video, which is heard rather than read.
    pub fn is_voice(&self) -> bool {
        self.document().is_some_and(|document| {
            matches!(document.kind, DocumentKind::Voice { .. } | DocumentKind::Video { round: true })
        })
    }

    pub fn document(&self) -> Option<&Document> {
        match &self.media {
            Some(Media::Document(document)) => Some(document),
            _ => None,
        }
    }

    pub fn photo(&self) -> Option<&Photo> {
        match &self.media {
            Some(Media::Photo(photo)) => Some(photo),
            _ => None,
        }
    }

    /// The name of what the message carries, or empty.
    pub fn media_label(&self) -> String {
        self.media.as_ref().map(Media::label).unwrap_or_default()
    }

    /// The message with what it lets be seen for a short time, for the place that shows it, and how
    /// long that is. It is not to be kept, copied or passed on.
    pub fn looked_into(&self) -> Option<(Message, Lasts)> {
        let Some(Media::Passing { media, lasts }) = &self.media else { return None };
        Some((Message { media: Some((**media).clone()), protected: true, ..self.clone() }, *lasts))
    }

    /// The message in one line, for the chat list, replies and notifications.
    pub fn summary(&self) -> String {
        if let Some(service) = &self.service {
            return service.clone();
        }
        let label = self.media_label();
        let text = first_line(&self.body.covered());
        match (label.is_empty(), text.is_empty()) {
            (true, _) => text,
            (false, true) => label,
            (false, false) => match &self.media {
                Some(Media::Photo(_)) | Some(Media::Document(_)) => text,
                _ => label,
            },
        }
    }
}

/// The start of a text without line breaks, long enough for any line it is shown in.
pub fn first_line(text: &str) -> String {
    let mut out = String::new();
    let mut count = 0;
    for ch in text.chars() {
        if count == 160 {
            out.push('…');
            break;
        }
        out.push(if ch.is_whitespace() { ' ' } else { ch });
        count += 1;
    }
    out.trim().to_string()
}

/// A message shared by the store and the views. Two are equal when they are the same message in
/// the same version, which makes the comparison of a component's parameters cheap.
#[derive(Clone, Debug)]
pub struct MessageRef(pub Rc<Message>);

impl MessageRef {
    pub fn new(message: Message) -> Self {
        Self(Rc::new(message))
    }

    /// Whether both are one message, in whatever version.
    pub fn is_same(&self, other: &Self) -> bool {
        self.peer == other.peer && self.id == other.id
    }
}

impl PartialEq for MessageRef {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Deref for MessageRef {
    type Target = Message;

    fn deref(&self) -> &Message {
        &self.0
    }
}

// ---------------------------------------------------------------------------------------------
// Peers and chats
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Presence {
    Online { until: i64 },
    Offline { was_online: i64 },
    Recently,
    LastWeek,
    LastMonth,
    #[default]
    Hidden,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PeerPhoto {
    pub small: FileRef,
    pub big: FileRef,
    pub tiny: Option<Blob>,
}
/// The button of a bot beside the input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotMenu {
    pub text: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotCommand {
    pub command: String,
    pub description: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct User {
    pub id: i64,
    pub access_hash: i64,
    pub first_name: String,
    pub last_name: String,
    pub username: String,
    pub phone: String,
    pub bio: String,
    pub photo: Option<PeerPhoto>,
    pub presence: Presence,
    pub is_self: bool,
    pub is_contact: bool,
    pub is_mutual: bool,
    pub is_bot: bool,
    pub is_verified: bool,
    pub is_premium: bool,
    /// The picture beside the name.
    pub status: Option<i64>,
    pub is_scam: bool,
    pub is_deleted: bool,
    pub is_blocked: bool,
    pub is_support: bool,
    pub commands: Vec<BotCommand>,
    /// The page that the button beside the input opens.
    pub menu: Option<BotMenu>,
    /// The bot has a main page.
    pub has_page: bool,
    /// The bot has an app for the menus.
    pub has_menu_app: bool,
    /// The bot cannot be added to groups.
    pub stays_out: bool,
    /// What an inline bot expects after its name. Bots without inline answers have none.
    pub inline_hint: Option<String>,
    /// The index of the colour of the name.
    pub color: i32,
    /// What the server sent holds only the parts others may see.
    pub min: bool,
}

impl User {
    pub fn peer(&self) -> PeerId {
        PeerId::user(self.id)
    }

    pub fn name(&self) -> String {
        if self.is_deleted {
            return "Deleted Account".into();
        }
        let name = format!("{} {}", self.first_name, self.last_name);
        let name = name.trim();
        if !name.is_empty() {
            name.to_string()
        } else if !self.username.is_empty() {
            format!("@{}", self.username)
        } else if !self.phone.is_empty() {
            format!("+{}", self.phone)
        } else {
            format!("User {}", self.id)
        }
    }

    pub fn is_online(&self, now: i64) -> bool {
        matches!(self.presence, Presence::Online { until } if until > now)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChatKind {
    Private,
    Bot,
    Saved,
    Group,
    Supergroup,
    Channel,
}

/// What an administrator may do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AdminRights {
    pub change_info: bool,
    pub post_messages: bool,
    pub edit_messages: bool,
    pub delete_messages: bool,
    pub ban_users: bool,
    pub invite_users: bool,
    pub pin_messages: bool,
    pub add_admins: bool,
    pub manage_call: bool,
    pub manage_topics: bool,
}

impl AdminRights {
    pub const ALL: Self = Self {
        change_info: true,
        post_messages: true,
        edit_messages: true,
        delete_messages: true,
        ban_users: true,
        invite_users: true,
        pin_messages: true,
        add_admins: true,
        manage_call: true,
        manage_topics: true,
    };
}

/// What a member may not do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Restrictions {
    pub send_messages: bool,
    pub send_media: bool,
    pub send_stickers: bool,
    pub send_polls: bool,
    pub embed_links: bool,
    pub invite_users: bool,
    pub pin_messages: bool,
    pub change_info: bool,
    pub until: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Topic {
    pub id: i32,
    pub title: String,
    pub color: u32,
    pub unread: i32,
    pub pinned: bool,
    pub closed: bool,
    pub read_inbox_max: i32,
    pub read_outbox_max: i32,
    pub top_message: Option<MessageRef>,
    pub draft: Option<Draft>,
    /// The settings of its notifications, apart from those of the chat.
    pub notify: NotifySettings,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub body: RichText,
    pub reply_to: Option<MessageId>,
    pub date: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberRole {
    Owner,
    Admin,
    Member,
    Restricted,
    Banned,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub user: i64,
    pub role: MemberRole,
    pub title: String,
    pub joined: i64,
    pub rights: AdminRights,
}

impl Member {
    /// What stands beside the name: the own title of an administrator, or the role.
    pub fn badge(&self) -> String {
        match self.role {
            _ if !self.title.is_empty() => self.title.clone(),
            MemberRole::Owner => "owner".into(),
            MemberRole::Admin => "admin".into(),
            _ => String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Typing {
    pub user: i64,
    pub action: String,
    pub until: i64,
}

/// A chat with its place in the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Chat {
    pub id: PeerId,
    pub access_hash: i64,
    pub kind: ChatKind,
    pub title: String,
    pub username: String,
    pub photo: Option<PeerPhoto>,
    pub color: i32,
    pub verified: bool,
    /// The picture beside the name.
    pub status: Option<i64>,
    pub scam: bool,
    pub forum: bool,
    pub protected: bool,
    pub creator: bool,
    /// The user is no member (a channel that was opened from a link or the search).
    pub left: bool,
    /// The group became a larger one, which has another address.
    pub moved_to: Option<PeerId>,
    /// Only members may write, also below the posts this group discusses.
    pub join_to_send: bool,
    /// An administrator lets in who wants to join.
    pub join_by_request: bool,
    /// The posts of a channel carry the name of who wrote them.
    pub signatures: bool,
    pub admin: Option<AdminRights>,
    pub restrictions: Restrictions,
    pub default_restrictions: Restrictions,
    pub member_count: i32,
    pub online_count: i32,

    // What the full information adds.
    pub full_loaded: bool,
    /// There are stories on the profile.
    pub kept_stories: bool,
    /// The server counts for it, in the data centre with this number.
    pub has_stats: bool,
    pub stats_dc: i32,
    pub about: String,
    pub invite_link: String,
    /// How many people ask to join.
    pub join_requests: i32,
    pub linked_chat: Option<PeerId>,
    pub slow_mode: i32,
    pub reactions: AllowedReactions,
    /// New members do not see what was written before.
    pub hidden_history: bool,
    /// Who the user can write as, and who it is now.
    pub send_as: Vec<PeerId>,
    pub writes_as: Option<PeerId>,
    pub members: Vec<Member>,
    pub commands: Vec<BotCommand>,
    pub common_chats: i32,
    pub auto_delete: i32,
    /// What Telegram suggests about it.
    pub bar: crate::bar::PeerBar,
    /// Its own background, which the other side may have chosen for both, and the emoji of its theme.
    pub backdrop: Option<Rc<Backdrop>>,
    pub backdrop_theirs: bool,
    pub style: String,

    // The place in the list.
    pub listed: bool,
    pub pinned: bool,
    pub pin_order: i32,
    pub archived: bool,
    /// Until when the chat is muted, by its own settings or by those of all chats of its kind.
    pub muted_until: i64,
    /// The settings of its notifications, where they are not those of all chats of its kind.
    pub notify: NotifySettings,
    pub unread: i32,
    pub unread_mark: bool,
    pub unread_mentions: i32,
    pub unread_reactions: i32,
    pub read_inbox_max: i32,
    pub read_outbox_max: i32,
    pub top_message: Option<MessageRef>,
    pub draft: Option<Draft>,
    pub topics: Vec<Topic>,
    pub typing: Vec<Typing>,
    pub pinned_messages: Vec<MessageRef>,
    /// The position of the changes of a channel.
    pub pts: i32,
}

/// A link that lets people join a chat.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InviteLink {
    pub link: String,
    pub title: String,
    pub creator: i64,
    pub date: i64,
    /// When it ends, or 0.
    pub expires: i64,
    /// How many may use it, or 0.
    pub limit: i32,
    pub used: i32,
    /// An administrator has to agree, and so many wait for that.
    pub approval: bool,
    pub waiting: i32,
    /// The main link of its administrator, which never ends by itself.
    pub permanent: bool,
    pub revoked: bool,
}

impl InviteLink {
    /// Nobody can join with it any more.
    pub fn is_over(&self, now: i64) -> bool {
        self.revoked || self.expires > 0 && self.expires <= now || self.limit > 0 && self.used >= self.limit
    }
}

/// What stands beside a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameMark {
    Premium,
    Picture(i64),
}

/// Somebody who asks to join a chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinRequest {
    pub user: i64,
    pub about: String,
    pub date: i64,
}

impl Chat {
    pub fn new(id: PeerId, kind: ChatKind, title: impl Into<String>) -> Self {
        Self {
            id,
            access_hash: 0,
            kind,
            title: title.into(),
            username: String::new(),
            photo: None,
            color: (id.bare().rem_euclid(7)) as i32,
            backdrop: None,
            backdrop_theirs: false,
            style: String::new(),
            verified: false,
            status: None,
            scam: false,
            forum: false,
            protected: false,
            creator: false,
            left: false,
            moved_to: None,
            join_to_send: false,
            join_by_request: false,
            signatures: false,
            admin: None,
            restrictions: Restrictions::default(),
            default_restrictions: Restrictions::default(),
            member_count: 0,
            online_count: 0,
            full_loaded: false,
            kept_stories: false,
            has_stats: false,
            stats_dc: 0,
            about: String::new(),
            invite_link: String::new(),
            join_requests: 0,
            linked_chat: None,
            slow_mode: 0,
            reactions: AllowedReactions::All,
            hidden_history: false,
            send_as: Vec::new(),
            writes_as: None,
            members: Vec::new(),
            commands: Vec::new(),
            common_chats: 0,
            auto_delete: 0,
            bar: Default::default(),
            listed: false,
            pinned: false,
            pin_order: 0,
            archived: false,
            muted_until: 0,
            notify: NotifySettings::default(),
            unread: 0,
            unread_mark: false,
            unread_mentions: 0,
            unread_reactions: 0,
            read_inbox_max: 0,
            read_outbox_max: 0,
            top_message: None,
            draft: None,
            topics: Vec::new(),
            typing: Vec::new(),
            pinned_messages: Vec::new(),
            pts: 0,
        }
    }

    pub fn is_muted(&self, now: i64) -> bool {
        self.muted_until > now
    }

    pub fn is_group(&self) -> bool {
        matches!(self.kind, ChatKind::Group | ChatKind::Supergroup)
    }

    pub fn is_broadcast(&self) -> bool {
        self.kind == ChatKind::Channel
    }

    /// When the chat last changed: what it is sorted by.
    pub fn activity(&self) -> i64 {
        let message = self.top_message.as_ref().map_or(0, |message| message.date);
        let draft = self.draft.as_ref().map_or(0, |draft| draft.date);
        message.max(draft)
    }

    pub fn has_unread(&self) -> bool {
        self.unread > 0 || self.unread_mark
    }

    /// Whether the user may write here.
    pub fn can_send(&self) -> bool {
        self.can_send_in(ThreadKey::chat(self.id))
    }

    /// Whether the user may write in this part of the chat. The comments of a post are open to
    /// people who are no members of the group, unless the group asks them to join.
    pub fn can_send_in(&self, key: ThreadKey) -> bool {
        // New notes belong to the user, and not to a chat that something was saved from.
        if key.from.is_some_and(|from| from != key.peer) {
            return false;
        }
        let comments = self.kind == ChatKind::Supergroup && !self.forum && key.topic.is_some();
        if self.left && self.kind != ChatKind::Private && !(comments && !self.join_to_send) {
            return false;
        }
        match self.kind {
            ChatKind::Channel => self.creator || self.admin.is_some_and(|rights| rights.post_messages),
            ChatKind::Group | ChatKind::Supergroup => {
                self.creator
                    || self.admin.is_some()
                    || !(self.restrictions.send_messages || self.default_restrictions.send_messages)
            }
            _ => true,
        }
    }

    pub fn can_pin(&self) -> bool {
        match self.kind {
            ChatKind::Private | ChatKind::Bot | ChatKind::Saved => true,
            ChatKind::Channel => self.creator || self.admin.is_some_and(|rights| rights.edit_messages),
            _ => {
                self.creator
                    || self.admin.is_some_and(|rights| rights.pin_messages)
                    || !(self.default_restrictions.pin_messages || self.restrictions.pin_messages)
            }
        }
    }

    pub fn can_change_info(&self) -> bool {
        self.creator
            || self.admin.is_some_and(|rights| rights.change_info)
            || (self.is_group() && !self.default_restrictions.change_info)
    }

    pub fn can_invite(&self) -> bool {
        self.creator
            || self.admin.is_some_and(|rights| rights.invite_users)
            || (self.is_group() && !self.default_restrictions.invite_users)
    }

    /// May make links to join the chat, and let in those who ask.
    pub fn can_manage_links(&self) -> bool {
        !self.left && (self.is_group() || self.is_broadcast()) && (self.creator || self.admin.is_some_and(|rights| rights.invite_users))
    }

    pub fn can_delete_of_others(&self) -> bool {
        match self.kind {
            ChatKind::Private | ChatKind::Bot | ChatKind::Saved => true,
            _ => self.creator || self.admin.is_some_and(|rights| rights.delete_messages),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Folders, sessions, settings of the account
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Folder {
    pub id: i32,
    pub title: String,
    pub emoji: String,
    pub contacts: bool,
    pub non_contacts: bool,
    pub groups: bool,
    pub channels: bool,
    pub bots: bool,
    pub exclude_muted: bool,
    pub exclude_read: bool,
    pub exclude_archived: bool,
    pub pinned: Vec<PeerId>,
    pub include: Vec<PeerId>,
    pub exclude: Vec<PeerId>,
    /// It is shared by a link, or came by one.
    pub shared: bool,
    /// The links are those of the user.
    pub has_links: bool,
}

impl Folder {
    /// Only chosen chats can be shared, and not rules about which chats belong to the folder.
    pub fn can_be_shared(&self) -> bool {
        let kinds = self.contacts || self.non_contacts || self.groups || self.channels || self.bots;
        let rules = self.exclude_muted || self.exclude_read || self.exclude_archived || !self.exclude.is_empty();
        !kinds && !rules
    }
}

/// A link by which others can add a folder.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FolderLink {
    pub title: String,
    pub url: String,
    pub peers: Vec<PeerId>,
}

/// The switches of privacy that hold for all chats.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GlobalPrivacy {
    /// New chats with strangers are muted and archived.
    pub archive_new: bool,
    /// Archived chats stay in the archive when something new comes, even when they are not muted.
    pub keep_unmuted: bool,
    /// The same for chats that are in a folder.
    pub keep_in_folders: bool,
    /// Others do not see when their messages were read.
    pub hide_read: bool,
}

/// The folder of every chat, and the one of the archive.
pub const FOLDER_ALL: i32 = 0;
pub const FOLDER_ARCHIVE: i32 = -1;

#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub hash: i64,
    pub current: bool,
    pub app: String,
    pub device: String,
    pub platform: String,
    pub location: String,
    pub ip: String,
    pub active: i64,
}

/// A website where the account was used to sign in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Site {
    pub hash: i64,
    pub domain: String,
    pub bot: String,
    pub browser: String,
    pub location: String,
    pub active: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PrivacyKey {
    LastSeen,
    ProfilePhoto,
    PhoneNumber,
    Forwards,
    Calls,
    Groups,
    Bio,
}

impl PrivacyKey {
    pub const ALL: [PrivacyKey; 7] = [
        Self::PhoneNumber,
        Self::LastSeen,
        Self::ProfilePhoto,
        Self::Bio,
        Self::Forwards,
        Self::Calls,
        Self::Groups,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::LastSeen => "Last seen and online",
            Self::ProfilePhoto => "Profile photo",
            Self::PhoneNumber => "Phone number",
            Self::Forwards => "Forwarded messages",
            Self::Calls => "Calls",
            Self::Groups => "Groups and channels",
            Self::Bio => "Bio",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PrivacyRule {
    #[default]
    Everybody,
    Contacts,
    Nobody,
}

impl PrivacyRule {
    pub const ALL: [PrivacyRule; 3] = [Self::Everybody, Self::Contacts, Self::Nobody];

    pub fn label(self) -> &'static str {
        match self {
            Self::Everybody => "Everybody",
            Self::Contacts => "My contacts",
            Self::Nobody => "Nobody",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StickerSet {
    pub id: i64,
    pub access_hash: i64,
    pub title: String,
    pub short_name: String,
    pub count: i32,
    pub stickers: Vec<Document>,
    pub loaded: bool,
}

/// Something a bot offers for what is written after its name.
#[derive(Clone, Debug, PartialEq)]
pub struct InlineResult {
    pub id: String,
    pub title: String,
    pub description: String,
    pub photo: Option<Photo>,
    pub document: Option<Document>,
    /// What is sent when it is chosen.
    pub body: RichText,
    pub media: Option<Media>,
}

/// The offers of a bot.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InlineAnswer {
    pub bot: i64,
    pub query_id: i64,
    /// Where the next page starts. Empty at the end.
    pub next: String,
    /// Shown as pictures side by side.
    pub gallery: bool,
    /// A button that opens the chat with the bot: its text and the parameter of the start.
    pub switch: Option<(String, String)>,
    pub results: Vec<InlineResult>,
}

/// Something an administrator did in a group or a channel.
#[derive(Clone, Debug, PartialEq)]
pub struct LogEntry {
    pub id: i64,
    pub date: i64,
    pub user: i64,
    pub text: String,
    /// The message it was done to.
    pub message: Option<MessageRef>,
}

/// Who may see a story.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audience {
    Everyone,
    Contacts,
    CloseFriends,
}

impl Audience {
    pub const ALL: [Self; 3] = [Self::Everyone, Self::Contacts, Self::CloseFriends];

    pub fn label(self) -> &'static str {
        match self {
            Self::Everyone => "Everyone",
            Self::Contacts => "Contacts",
            Self::CloseFriends => "Close friends",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Story {
    pub id: i32,
    pub date: i64,
    pub expires: i64,
    pub caption: RichText,
    pub media: Option<Media>,
    pub seen: bool,
    /// The list names some stories only by their numbers. Their content comes when they are opened.
    pub loaded: bool,
    /// It stays on the profile after its time.
    pub kept: bool,
    pub views: i32,
    pub reactions: i32,
    pub shares: i32,
    /// The albums on the profile it is in.
    pub albums: Vec<i32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PeerStories {
    pub peer: PeerId,
    pub stories: Vec<Story>,
}

impl PeerStories {
    pub fn all_seen(&self) -> bool {
        self.stories.iter().all(|story| story.seen)
    }
}

/// The loaded part of the history of a chat.
#[derive(Clone, Debug, Default)]
pub struct Thread {
    pub messages: BTreeMap<MessageId, MessageRef>,
    /// The start of the history is not loaded.
    pub has_older: bool,
    /// The newest messages are not loaded (the history was opened at an old message).
    pub has_newer: bool,
    pub loaded: bool,
    pub loading: bool,
}

/// What is known about the comments of a post.
#[derive(Clone, Debug, Default)]
pub struct Comments {
    /// The post, or the parts of an album, as the discussion group holds it.
    pub posts: Vec<MessageRef>,
    /// The last comment the user has read.
    pub read: i32,
    /// The channel with the post.
    pub channel: Option<PeerId>,
}

impl Thread {
    pub fn newest(&self) -> Option<&MessageRef> {
        self.messages.values().next_back()
    }

    pub fn oldest(&self) -> Option<&MessageRef> {
        self.messages.values().next()
    }
}

/// The letters shown in place of a picture.
pub fn initials(name: &str) -> String {
    let mut letters = name
        .split_whitespace()
        .filter_map(|word| word.chars().find(|ch| ch.is_alphanumeric()))
        .flat_map(char::to_uppercase);
    match (letters.next(), letters.next_back()) {
        (Some(first), Some(last)) => format!("{first}{last}"),
        (Some(first), None) => first.to_string(),
        _ => name.chars().next().map(String::from).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_version_of_a_message_is_the_same_message() {
        let message = MessageRef::new(Message::new(MessageId::server(7), PeerId::user(1), 0));
        let edited = MessageRef::new(Message { edited: Some(5), ..(*message).clone() });
        let other = MessageRef::new(Message { id: MessageId::server(8), ..(*message).clone() });
        assert!(message != edited && message.is_same(&edited) && !message.is_same(&other));
    }

    #[test]
    fn peer_ids_keep_their_kind_and_number() {
        for id in [1, 777_000, 8_500_000_000] {
            assert_eq!((PeerKind::User, id), (PeerId::user(id).kind(), PeerId::user(id).bare()));
            assert_eq!((PeerKind::Group, id), (PeerId::group(id).kind(), PeerId::group(id).bare()));
            assert_eq!((PeerKind::Channel, id), (PeerId::channel(id).kind(), PeerId::channel(id).bare()));
        }
    }

    #[test]
    fn pending_messages_lie_between_those_of_the_server() {
        let last = MessageId::server(41);
        let pending = last.pending_after(1);
        assert!(last < pending && pending < MessageId::server(42));
        assert!(pending < last.pending_after(2));
        assert_eq!(Some(41), last.server_id());
        assert_eq!(None, pending.server_id());
        assert_eq!(last.pending_after(3), pending.pending_after(3));
    }

    #[test]
    fn a_summary_names_the_media_or_shows_the_text() {
        let mut message = Message::new(MessageId::server(1), PeerId::user(5), 0);
        // What is hidden in the message is hidden in the list of chats too.
        message.body = crate::text::parse_markup("It is ||the cat|| again");
        assert_eq!("It is \u{2022}\u{2022}\u{2022} \u{2022}\u{2022}\u{2022} again", message.summary());
        message.body = RichText::default();
        message.body.text = "first\nsecond".into();
        assert_eq!("first second", message.summary());
        message.media = Some(Media::Dice { emoji: "🎲".into(), value: 4 });
        message.body.text.clear();
        assert_eq!("🎲", message.summary());
        message.service = Some("Ada joined the group".into());
        assert_eq!("Ada joined the group", message.summary());
    }

    #[test]
    fn files_open_in_the_matching_preview() {
        let document = |name: &str, mime: &str| Document {
            id: 1,
            file: FileRef::memory("k", vec![0u8]),
            name: name.into(),
            mime: mime.into(),
            width: 0,
            height: 0,
            duration: 0.0,
            thumb: None,
            kind: DocumentKind::File,
            spoiler: false,
        };
        assert_eq!(PreviewKind::Code, document("main.rs", "").preview_kind());
        assert_eq!(PreviewKind::Pdf, document("Report.PDF", "").preview_kind());
        assert_eq!(PreviewKind::Markdown, document("README.md", "text/markdown").preview_kind());
        assert_eq!(PreviewKind::None, document("archive.zip", "application/zip").preview_kind());
        assert_eq!("zip", document("archive.zip", "").extension());
    }

    #[test]
    fn initials_take_the_first_and_last_word() {
        assert_eq!("AL", initials("Ada King Lovelace"));
        assert_eq!("F", initials("Ferro"));
        assert_eq!("", initials(""));
    }
}
