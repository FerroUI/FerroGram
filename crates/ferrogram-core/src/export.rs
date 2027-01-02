//! A chat as files to keep: pages to read or data for programs, with what was sent in it, in one
//! archive.

use crate::model::*;
use crate::time;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fmt::Write;

/// The most messages on one page.
const ON_A_PAGE: usize = 1000;
/// Messages of one sender stand together when they are closer than this, in seconds.
const TOGETHER: i64 = 600;
const STYLE: &str = include_str!("export.css");

/// What is taken along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExportWishes {
    /// Pages to read, or data for programs.
    pub pages: bool,
    pub photos: bool,
    pub videos: bool,
    /// Voice and video messages.
    pub voice: bool,
    /// Stickers and GIFs.
    pub stickers: bool,
    pub files: bool,
    /// The largest file, in bytes.
    pub largest: i64,
    /// Nothing that is older.
    pub since: Option<i64>,
}

impl Default for ExportWishes {
    fn default() -> Self {
        Self { pages: true, photos: true, videos: false, voice: true, stickers: false, files: false, largest: 10 << 20, since: None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PieceKind {
    Photo,
    Video,
    Gif,
    Round,
    Voice,
    Audio,
    Sticker,
    File,
}

/// A file of a message, and where it lies in the archive.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub file: FileRef,
    pub path: String,
    kind: PieceKind,
}

/// A name that every system takes.
fn safe_name(name: &str) -> String {
    let fits = |letter: char| if letter.is_control() || "/\\:*?\"<>|".contains(letter) { '_' } else { letter };
    let name: String = name.trim().trim_start_matches('.').chars().map(fits).collect();
    let (stem, ending) = name.rsplit_once('.').filter(|(_, ending)| ending.len() <= 8).unwrap_or((&name, ""));
    let stem: String = stem.chars().take(80).collect();
    if ending.is_empty() { stem } else { format!("{stem}.{ending}") }
}

/// What the archive of a chat is called.
pub fn archive_name(title: &str, now: i64) -> String {
    let day = time::local(now);
    format!("{} {:04}-{:02}-{:02}.zip", safe_name(title), day.year, day.month, day.day)
}

fn ending(mime: &str) -> &'static str {
    match mime {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "audio/ogg" => "ogg",
        "audio/mpeg" => "mp3",
        "audio/mp4" | "audio/x-m4a" => "m4a",
        "application/pdf" => "pdf",
        "application/x-tgsticker" => "tgs",
        _ => "bin",
    }
}

/// The file of a message. What passes after it was seen has none.
pub fn piece(message: &Message) -> Option<Piece> {
    let id = message.id.server_id()?;
    match message.media.as_ref()? {
        Media::Photo(photo) => {
            let drawn = photo.full.file.bytes().is_some_and(|blob| blob.0.starts_with(b"\x89PNG"));
            let path = format!("photos/photo_{id}.{}", if drawn { "png" } else { "jpg" });
            Some(Piece { file: photo.full.file.clone(), path, kind: PieceKind::Photo })
        }
        Media::Document(document) => {
            let (kind, folder, name) = match &document.kind {
                DocumentKind::Video { round: true } => (PieceKind::Round, "video_messages", "video"),
                DocumentKind::Video { .. } => (PieceKind::Video, "videos", "video"),
                DocumentKind::Gif => (PieceKind::Gif, "gifs", "gif"),
                DocumentKind::Sticker { .. } => (PieceKind::Sticker, "stickers", "sticker"),
                DocumentKind::Voice { .. } => (PieceKind::Voice, "voice_messages", "voice"),
                DocumentKind::Audio { .. } => (PieceKind::Audio, "files", "audio"),
                DocumentKind::File => (PieceKind::File, "files", "file"),
            };
            let own = Some(safe_name(&document.name)).filter(|name| !name.is_empty() && matches!(kind, PieceKind::File | PieceKind::Audio | PieceKind::Video));
            let name = own.unwrap_or_else(|| format!("{name}.{}", ending(&document.mime)));
            Some(Piece { file: document.file.clone(), path: format!("{folder}/{id}_{name}"), kind })
        }
        _ => None,
    }
}

impl ExportWishes {
    pub fn wants(&self, piece: &Piece) -> bool {
        let kind = match piece.kind {
            PieceKind::Photo => self.photos,
            PieceKind::Video => self.videos,
            PieceKind::Round | PieceKind::Voice => self.voice,
            PieceKind::Sticker | PieceKind::Gif => self.stickers,
            PieceKind::Audio | PieceKind::File => self.files,
        };
        kind && piece.file.size <= self.largest
    }
}

/// A chat to write down. The messages are in order, the oldest first.
pub struct Exported<'a> {
    pub title: &'a str,
    pub peer: PeerId,
    pub kind: ChatKind,
    pub messages: &'a [Message],
    /// Who has written each of them.
    pub names: Vec<String>,
    /// The files that are in the archive, with their paths.
    pub there: &'a HashMap<MessageId, String>,
}

/// `<`, `&` and quotes as text.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            letter => out.push(letter),
        }
    }
    out
}

/// An address a page may lead to. Anything that is not one of these is taken for a name on the web.
fn address(url: &str) -> String {
    let lower = url.trim().to_ascii_lowercase();
    let known = ["http://", "https://", "tg://", "mailto:", "tel:"].iter().any(|scheme| lower.starts_with(scheme));
    if known { url.trim().to_string() } else { format!("https://{}", url.trim()) }
}

fn link(url: &str) -> (String, &'static str) {
    (format!("<a href=\"{}\" rel=\"noopener noreferrer\">", escaped(&address(url))), "</a>")
}

fn marks(kind: &EntityKind, text: &str) -> (String, &'static str) {
    let plain = |open: &str, close: &'static str| (open.to_string(), close);
    match kind {
        EntityKind::Bold => plain("<b>", "</b>"),
        EntityKind::Italic => plain("<i>", "</i>"),
        EntityKind::Underline => plain("<u>", "</u>"),
        EntityKind::Strike => plain("<s>", "</s>"),
        EntityKind::Spoiler => plain("<span class=\"spoiler\" tabindex=\"0\">", "</span>"),
        EntityKind::Code => plain("<code>", "</code>"),
        EntityKind::Pre(_) => plain("<pre>", "</pre>"),
        EntityKind::Quote => plain("<blockquote>", "</blockquote>"),
        EntityKind::Url => link(text),
        EntityKind::TextUrl(url) => link(url),
        EntityKind::Email => link(&format!("mailto:{text}")),
        EntityKind::Phone => link(&format!("tel:{text}")),
        EntityKind::Mention => link(&format!("https://t.me/{}", text.trim_start_matches('@'))),
        EntityKind::MentionUser(user) => link(&format!("tg://user?id={user}")),
        EntityKind::Marked => plain("<mark>", "</mark>"),
        EntityKind::Lowered => plain("<sub>", "</sub>"),
        EntityKind::Raised => plain("<sup>", "</sup>"),
        EntityKind::Hashtag | EntityKind::Command | EntityKind::CustomEmoji(_) => plain("", ""),
    }
}

/// The part of a text from `from` to `to`. `entities` are in order, the longer ones first.
fn marked(text: &str, entities: &[&TextEntity], from: usize, to: usize) -> String {
    let (mut out, mut at, mut rest) = (String::new(), from, entities);
    while let Some((first, others)) = rest.split_first() {
        rest = others;
        let (start, end) = (first.start.max(at), first.end().min(to));
        if start >= end {
            continue;
        }
        let Some(inner) = text.get(start..end) else { continue };
        out += &escaped(text.get(at..start).unwrap_or_default());
        let (open, close) = marks(&first.kind, inner);
        let within = others.iter().take_while(|other| other.start < end).count();
        out += &open;
        out += &marked(text, &others[..within], start, end);
        out += close;
        at = end;
    }
    out + &escaped(text.get(at..to).unwrap_or_default())
}

pub fn rich_html(body: &RichText) -> String {
    let mut entities: Vec<&TextEntity> = body.entities.iter().collect();
    entities.sort_by_key(|entity| (entity.start, std::cmp::Reverse(entity.len)));
    marked(&body.text, &entities, 0, body.text.len())
}

fn page_name(at: usize) -> String {
    if at == 0 { "messages.html".into() } else { format!("messages{}.html", at + 1) }
}

fn initials(name: &str) -> String {
    let letters: String = name.split_whitespace().filter_map(|word| word.chars().find(|letter| letter.is_alphanumeric())).take(2).collect();
    if letters.is_empty() { "?".into() } else { letters.to_uppercase() }
}

fn day(unix: i64) -> String {
    time::full(unix).split(" at ").next().unwrap_or_default().to_string()
}

impl Exported<'_> {
    /// The files of the archive that hold the messages.
    pub fn write(&self, pages: bool) -> Vec<(String, String)> {
        if !pages {
            return vec![("result.json".into(), self.data())];
        }
        let count = self.messages.len().div_ceil(ON_A_PAGE).max(1);
        let places: HashMap<MessageId, usize> = self.messages.iter().enumerate().map(|(at, message)| (message.id, at / ON_A_PAGE)).collect();
        let mut files: Vec<(String, String)> = (0..count).map(|at| (page_name(at), self.page(at, count, &places))).collect();
        files.push(("style.css".into(), STYLE.into()));
        files
    }

    fn page(&self, at: usize, count: usize, places: &HashMap<MessageId, usize>) -> String {
        let title = escaped(self.title);
        let mut out = format!(
            "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{title}</title>\n<link rel=\"stylesheet\" href=\"style.css\">\n</head>\n<body>\n<header><h1>{title}</h1><p>{} message{}</p></header>\n<main>\n",
            time::grouped(self.messages.len() as i32),
            if self.messages.len() == 1 { "" } else { "s" },
        );
        let turn = |out: &mut String| {
            if count == 1 {
                return;
            }
            out.push_str("<nav>");
            if at > 0 {
                let _ = write!(out, "<a href=\"{}\">Earlier messages</a>", page_name(at - 1));
            }
            let _ = write!(out, "<span>Page {} of {count}</span>", at + 1);
            if at + 1 < count {
                let _ = write!(out, "<a href=\"{}\">Later messages</a>", page_name(at + 1));
            }
            out.push_str("</nav>\n");
        };
        turn(&mut out);
        let start = at * ON_A_PAGE;
        let mut before: Option<usize> = None;
        for index in start..(start + ON_A_PAGE).min(self.messages.len()) {
            let message = &self.messages[index];
            if before.is_none_or(|before| !time::same_day(self.messages[before].date, message.date)) {
                let _ = writeln!(out, "<div class=\"day\">{}</div>", day(message.date));
                before = None;
            }
            let id = message.id.server_id().unwrap_or(0);
            if let Some(words) = &message.service {
                let _ = writeln!(out, "<div class=\"service\" id=\"m{id}\">{}</div>", escaped(words));
                before = Some(index);
                continue;
            }
            let together = before.is_some_and(|before| {
                let other = &self.messages[before];
                other.service.is_none() && self.names[before] == self.names[index] && message.date - other.date < TOGETHER && message.forward.is_none()
            });
            self.message(&mut out, index, together, places);
            before = Some(index);
        }
        turn(&mut out);
        out.push_str("</main>\n</body>\n</html>\n");
        out
    }

    fn message(&self, out: &mut String, index: usize, together: bool, places: &HashMap<MessageId, usize>) {
        let (message, name) = (&self.messages[index], &self.names[index]);
        let id = message.id.server_id().unwrap_or(0);
        let _ = write!(out, "<article class=\"message{}\" id=\"m{id}\">", if together { " joined" } else { "" });
        let when = format!("<time title=\"{}\">{}</time>", escaped(&time::full(message.date)), time::clock(message.date));
        if together {
            out.push_str("<div class=\"side\"></div><div class=\"body\">");
        } else {
            let color = name.bytes().fold(0u32, |sum, byte| sum.wrapping_mul(31).wrapping_add(byte as u32)) % 7;
            let _ = write!(out, "<div class=\"side\"><div class=\"face c{color}\">{}</div></div><div class=\"body\">", escaped(&initials(name)));
            let _ = write!(out, "<div class=\"name\">{}</div>", escaped(name));
        }
        out.push_str(&when);
        if let Some(forward) = &message.forward {
            let _ = write!(out, "<div class=\"forward\">Forwarded from {}, {}</div>", escaped(&forward.name), escaped(&time::full(forward.date)));
        }
        if let Some(reply) = &message.reply {
            let words = if reply.quote.is_empty() { &reply.excerpt } else { &reply.quote };
            let shown = format!("<b>{}</b><span>{}</span>", escaped(&reply.sender), escaped(words));
            match places.get(&reply.message).filter(|_| reply.peer.is_none()) {
                Some(&page) => {
                    let _ = write!(out, "<a class=\"reply\" href=\"{}#m{}\">{shown}</a>", page_name(page), reply.message.server_id().unwrap_or(0));
                }
                None => {
                    let _ = write!(out, "<div class=\"reply\">{shown}</div>");
                }
            }
        }
        self.media(out, message);
        if !message.body.text.is_empty() {
            let _ = write!(out, "<div class=\"text\">{}</div>", rich_html(&message.body));
        }
        if !message.reactions.is_empty() {
            out.push_str("<div class=\"reactions\">");
            for reaction in &message.reactions {
                let _ = write!(out, "<span>{} {}</span>", escaped(reaction_mark(&reaction.kind)), reaction.count);
            }
            out.push_str("</div>");
        }
        out.push_str("</div></article>\n");
    }

    fn media(&self, out: &mut String, message: &Message) {
        let Some(media) = &message.media else { return };
        if let Some(piece) = piece(message) {
            let size = time::file_size(piece.file.size);
            let Some(path) = self.there.get(&message.id) else {
                let size = if piece.file.size > 0 { format!(", {size}") } else { String::new() };
                let _ = write!(out, "<div class=\"missing\">{}{size} (not exported)</div>", escaped(&media.label()));
                return;
            };
            let path = escaped(&encoded(path));
            let _ = match piece.kind {
                PieceKind::Photo => write!(out, "<a href=\"{path}\"><img class=\"photo\" src=\"{path}\" alt=\"Photo\" loading=\"lazy\"></a>"),
                PieceKind::Sticker if path.ends_with(".webp") || path.ends_with(".png") => write!(out, "<img class=\"sticker\" src=\"{path}\" alt=\"Sticker\" loading=\"lazy\">"),
                PieceKind::Sticker | PieceKind::Gif if path.ends_with(".webm") || path.ends_with(".mp4") => {
                    write!(out, "<video class=\"{}\" src=\"{path}\" autoplay loop muted playsinline></video>", if piece.kind == PieceKind::Gif { "photo" } else { "sticker" })
                }
                PieceKind::Video => write!(out, "<video class=\"photo\" src=\"{path}\" controls preload=\"metadata\"></video>"),
                PieceKind::Round => write!(out, "<video class=\"round\" src=\"{path}\" controls preload=\"metadata\"></video>"),
                PieceKind::Voice | PieceKind::Audio => write!(out, "<div class=\"sound\">{}<audio src=\"{path}\" controls preload=\"none\"></audio></div>", escaped(&media.label())),
                _ => write!(out, "<a class=\"file\" href=\"{path}\"><b>{}</b><span>{size}</span></a>", escaped(&media.label())),
            };
            return;
        }
        let _ = match media {
            Media::WebPage(page) if !page.title.is_empty() => {
                let (open, close) = link(&page.url);
                write!(out, "<div class=\"page\">{open}{}{close}<span>{}</span></div>", escaped(&page.title), escaped(&page.description))
            }
            Media::WebPage(_) => Ok(()),
            Media::Poll(poll) => {
                let _ = write!(out, "<div class=\"poll\"><b>{}</b><ul>", escaped(&poll.question));
                for option in &poll.options {
                    let _ = write!(out, "<li>{} <span>{}</span></li>", escaped(&option.text), option.voters);
                }
                write!(out, "</ul><span>{} voted</span></div>", time::grouped(poll.total_voters))
            }
            Media::Checklist(list) => {
                let _ = write!(out, "<div class=\"poll\"><b>{}</b><ul>", escaped(&list.title));
                for task in &list.tasks {
                    let _ = write!(out, "<li>{} {}</li>", if task.done > 0 { "\u{2611}" } else { "\u{2610}" }, escaped(&task.text));
                }
                write!(out, "</ul></div>")
            }
            Media::Contact { first_name, last_name, phone, .. } => {
                write!(out, "<div class=\"file\"><b>{}</b><span>{}</span></div>", escaped(format!("{first_name} {last_name}").trim()), escaped(phone))
            }
            Media::Location { latitude, longitude, title, address, .. } => {
                let (open, close) = link(&format!("https://www.openstreetmap.org/?mlat={latitude}&mlon={longitude}#map=16/{latitude}/{longitude}"));
                let name = if title.is_empty() { "Location" } else { title };
                write!(out, "<div class=\"file\"><b>{open}{}{close}</b><span>{}</span></div>", escaped(name), escaped(address))
            }
            Media::Dice { emoji, value } => write!(out, "<div class=\"missing\">{} {value}</div>", escaped(emoji)),
            Media::Game { title, description, .. } | Media::Invoice { title, description, .. } => {
                write!(out, "<div class=\"file\"><b>{}</b><span>{}</span></div>", escaped(title), escaped(description))
            }
            other => write!(out, "<div class=\"missing\">{}</div>", escaped(&other.label())),
        };
    }

    // ---- Data for programs ------------------------------------------------------------------

    fn data(&self) -> String {
        let kind = match self.kind {
            ChatKind::Private => "personal_chat",
            ChatKind::Bot => "bot_chat",
            ChatKind::Saved => "saved_messages",
            ChatKind::Group => "private_group",
            ChatKind::Supergroup => "private_supergroup",
            ChatKind::Channel => "private_channel",
        };
        let messages: Vec<Value> = (0..self.messages.len()).map(|at| self.entry(at)).collect();
        let whole = json!({ "name": self.title, "type": kind, "id": self.peer.bare(), "messages": messages });
        serde_json::to_string_pretty(&whole).unwrap_or_default()
    }

    fn entry(&self, at: usize) -> Value {
        let (message, name) = (&self.messages[at], &self.names[at]);
        let stamp = |unix: i64| {
            let time = time::local(unix);
            format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", time.year, time.month, time.day, time.hour, time.minute, unix.rem_euclid(60))
        };
        let whose = |peer: PeerId| format!("{}{}", if peer.is_user() { "user" } else if peer.is_channel() { "channel" } else { "chat" }, peer.bare());
        let sender = message.sender.unwrap_or(message.peer);
        let mut entry = json!({
            "id": message.id.server_id().unwrap_or(0),
            "type": if message.service.is_some() { "service" } else { "message" },
            "date": stamp(message.date),
            "date_unixtime": message.date.to_string(),
        });
        let mut put = |key: &str, value: Value| {
            if let Some(object) = entry.as_object_mut() {
                object.insert(key.into(), value);
            }
        };
        if let Some(words) = &message.service {
            put("actor", json!(name));
            put("actor_id", json!(whose(sender)));
            put("text", json!(words));
            return entry;
        }
        put("from", json!(name));
        put("from_id", json!(whose(sender)));
        if let Some(edited) = message.edited {
            put("edited", json!(stamp(edited)));
            put("edited_unixtime", json!(edited.to_string()));
        }
        if let Some(forward) = &message.forward {
            put("forwarded_from", json!(forward.name));
        }
        if let Some(id) = message.reply.as_ref().and_then(|reply| reply.message.server_id()) {
            put("reply_to_message_id", json!(id));
        }
        if !message.via_bot.is_empty() {
            put("via_bot", json!(format!("@{}", message.via_bot)));
        }
        if let Some(piece) = piece(message) {
            let path = self.there.get(&message.id).cloned().unwrap_or_else(|| "(File not included)".into());
            let kind = match piece.kind {
                PieceKind::Video => "video_file",
                PieceKind::Gif => "animation",
                PieceKind::Round => "video_message",
                PieceKind::Voice => "voice_message",
                PieceKind::Audio => "audio_file",
                PieceKind::Sticker => "sticker",
                PieceKind::Photo | PieceKind::File => "",
            };
            put(if piece.kind == PieceKind::Photo { "photo" } else { "file" }, json!(path));
            if !kind.is_empty() {
                put("media_type", json!(kind));
            }
            if let Some(Media::Document(document)) = &message.media {
                put("file_name", json!(document.name));
                put("file_size", json!(document.file.size));
                put("mime_type", json!(document.mime));
                if document.duration > 0.0 {
                    put("duration_seconds", json!(document.duration.round() as i64));
                }
            }
        }
        match &message.media {
            Some(Media::Poll(poll)) => {
                let answers: Vec<Value> = poll.options.iter().map(|option| json!({ "text": option.text, "voters": option.voters, "chosen": option.chosen })).collect();
                put("poll", json!({ "question": poll.question, "closed": poll.closed, "total_voters": poll.total_voters, "answers": answers }));
            }
            Some(Media::Checklist(list)) => {
                let tasks: Vec<Value> = list.tasks.iter().map(|task| json!({ "text": task.text, "done": task.done > 0 })).collect();
                put("todo_list", json!({ "title": list.title, "answers": tasks }));
            }
            Some(Media::Contact { first_name, last_name, phone, .. }) => {
                put("contact_information", json!({ "first_name": first_name, "last_name": last_name, "phone_number": phone }));
            }
            Some(Media::Location { latitude, longitude, title, address, .. }) => {
                put("location_information", json!({ "latitude": latitude, "longitude": longitude }));
                if !title.is_empty() {
                    put("place_name", json!(title));
                    put("address", json!(address));
                }
            }
            _ => {}
        }
        let parts = text_parts(&message.body);
        put("text", match parts.as_slice() {
            [] => json!(""),
            [one] if one["type"] == "plain" => one["text"].clone(),
            parts => parts.iter().map(|part| if part["type"] == "plain" { part["text"].clone() } else { part.clone() }).collect(),
        });
        put("text_entities", json!(parts));
        if !message.reactions.is_empty() {
            let reactions: Vec<Value> = message.reactions.iter().map(|reaction| json!({ "type": "emoji", "count": reaction.count, "emoji": reaction_mark(&reaction.kind) })).collect();
            put("reactions", json!(reactions));
        }
        entry
    }
}

fn reaction_mark(kind: &ReactionKind) -> &str {
    match kind {
        ReactionKind::Emoji(emoji) => emoji,
        ReactionKind::Custom(_) => "\u{1F642}",
        ReactionKind::Paid => "\u{2B50}",
    }
}

/// A path as an address: letters that mean something there are written as numbers.
fn encoded(path: &str) -> String {
    path.replace('%', "%25").replace('#', "%23").replace('?', "%3F").replace(' ', "%20")
}

/// The text in parts of one look each. Of what lies within each other, the outer one counts.
fn text_parts(body: &RichText) -> Vec<Value> {
    let mut entities: Vec<&TextEntity> = body.entities.iter().collect();
    entities.sort_by_key(|entity| (entity.start, std::cmp::Reverse(entity.len)));
    let (mut parts, mut at) = (Vec::new(), 0);
    let plain = |parts: &mut Vec<Value>, text: Option<&str>| {
        if let Some(text) = text.filter(|text| !text.is_empty()) {
            parts.push(json!({ "type": "plain", "text": text }));
        }
    };
    for entity in entities {
        let Some(text) = body.text.get(entity.start..entity.end()).filter(|text| !text.is_empty() && entity.start >= at) else { continue };
        plain(&mut parts, body.text.get(at..entity.start));
        at = entity.end();
        parts.push(match &entity.kind {
            EntityKind::Bold => json!({ "type": "bold", "text": text }),
            EntityKind::Italic => json!({ "type": "italic", "text": text }),
            EntityKind::Underline => json!({ "type": "underline", "text": text }),
            EntityKind::Strike => json!({ "type": "strikethrough", "text": text }),
            EntityKind::Spoiler => json!({ "type": "spoiler", "text": text }),
            EntityKind::Code => json!({ "type": "code", "text": text }),
            EntityKind::Pre(language) => json!({ "type": "pre", "text": text, "language": language }),
            EntityKind::Quote => json!({ "type": "blockquote", "text": text }),
            EntityKind::Url => json!({ "type": "link", "text": text }),
            EntityKind::TextUrl(url) => json!({ "type": "text_link", "text": text, "href": url }),
            EntityKind::Email => json!({ "type": "email", "text": text }),
            EntityKind::Phone => json!({ "type": "phone", "text": text }),
            EntityKind::Mention => json!({ "type": "mention", "text": text }),
            EntityKind::MentionUser(user) => json!({ "type": "mention_name", "text": text, "user_id": user }),
            EntityKind::Hashtag => json!({ "type": "hashtag", "text": text }),
            EntityKind::Command => json!({ "type": "bot_command", "text": text }),
            EntityKind::CustomEmoji(id) => json!({ "type": "custom_emoji", "text": text, "document_id": id.to_string() }),
            EntityKind::Marked | EntityKind::Lowered | EntityKind::Raised => json!({ "type": "plain", "text": text }),
        });
    }
    plain(&mut parts, body.text.get(at..));
    parts
}

// ---- The archive ----------------------------------------------------------------------------

/// The most bytes and files in one archive. Beyond them it would need a newer form.
const LARGEST_ARCHIVE: usize = 1 << 30;
const MOST_FILES: usize = 60_000;

const fn crc_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut at = 0;
    while at < 256 {
        let (mut value, mut bit) = (at as u32, 0);
        while bit < 8 {
            value = if value & 1 == 1 { 0xEDB8_8320 ^ (value >> 1) } else { value >> 1 };
            bit += 1;
        }
        table[at] = value;
        at += 1;
    }
    table
}

static CRC: [u32; 256] = crc_table();

fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |sum, &byte| CRC[((sum ^ byte as u32) & 0xFF) as usize] ^ (sum >> 8))
}

/// A ZIP file. What is in it stays as it is: photos and videos are small already.
pub struct Archive {
    bytes: Vec<u8>,
    list: Vec<u8>,
    count: usize,
    /// The time of the files, as the format has it.
    stamp: [u8; 4],
}

impl Archive {
    pub fn new(now: i64) -> Self {
        let time = time::local(now);
        let clock = (time.hour << 11 | time.minute << 5 | now.rem_euclid(60) as u32 / 2) as u16;
        let day = ((time.year.clamp(1980, 2107) as u32 - 1980) << 9 | time.month << 5 | time.day) as u16;
        let ([a, b], [c, d]) = (clock.to_le_bytes(), day.to_le_bytes());
        Self { bytes: Vec::new(), list: Vec::new(), count: 0, stamp: [a, b, c, d] }
    }

    pub fn has_room(&self, size: usize) -> bool {
        self.count < MOST_FILES && self.bytes.len() + size < LARGEST_ARCHIVE
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn add(&mut self, name: &str, content: &[u8]) {
        let offset = self.bytes.len() as u32;
        // The version it needs, names in UTF-8, and no compression.
        let mut head = vec![20, 0, 0, 8, 0, 0];
        head.extend(self.stamp);
        head.extend(crc(content).to_le_bytes());
        head.extend((content.len() as u32).to_le_bytes());
        head.extend((content.len() as u32).to_le_bytes());
        head.extend((name.len() as u16).to_le_bytes());
        head.extend([0, 0]);
        self.bytes.extend(b"PK\x03\x04");
        self.bytes.extend(&head);
        self.bytes.extend(name.as_bytes());
        self.bytes.extend(content);
        self.list.extend(b"PK\x01\x02\x14\x00");
        self.list.extend(&head);
        self.list.extend([0; 10]);
        self.list.extend(offset.to_le_bytes());
        self.list.extend(name.as_bytes());
        self.count += 1;
    }

    pub fn finish(mut self) -> Vec<u8> {
        let (start, size, count) = (self.bytes.len() as u32, self.list.len() as u32, (self.count as u16).to_le_bytes());
        self.bytes.append(&mut self.list);
        self.bytes.extend(b"PK\x05\x06\0\0\0\0");
        self.bytes.extend(count);
        self.bytes.extend(count);
        self.bytes.extend(size.to_le_bytes());
        self.bytes.extend(start.to_le_bytes());
        self.bytes.extend([0, 0]);
        self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{demo, text, Store};

    fn whole(pages: bool) -> Vec<(String, String)> {
        let mut store = Store::default();
        demo::fill(&mut store, 1_800_000_000);
        let messages: Vec<Message> = store.thread(ThreadKey::chat(demo::DEMO_TEAM)).unwrap().messages.values().map(|message| (**message).clone()).collect();
        let there = messages.iter().filter_map(|message| Some((message.id, piece(message)?.path))).collect();
        let names = messages.iter().map(|message| store.sender_name(message)).collect();
        Exported { title: "Team <&> friends", peer: demo::DEMO_TEAM, kind: ChatKind::Supergroup, messages: &messages, names, there: &there }.write(pages)
    }

    #[test]
    fn looks_lie_within_each_other_and_text_stays_text() {
        let body = text::parse_markup("**a < b** and [x](https://ferroui.com/?a=1&b=2)");
        assert_eq!("<b>a &lt; b</b> and <a href=\"https://ferroui.com/?a=1&amp;b=2\" rel=\"noopener noreferrer\">x</a>", rich_html(&body));
        let entity = |start, len, kind| TextEntity { start, len, kind };
        let body = RichText { text: "abcdef".into(), entities: vec![entity(0, 4, EntityKind::Bold), entity(2, 4, EntityKind::Italic)] };
        assert_eq!("<b>ab<i>cd</i></b><i>ef</i>", rich_html(&body), "one that reaches out of another is cut");
        let body = RichText { text: "x".into(), entities: vec![entity(0, 1, EntityKind::TextUrl("javascript:alert(1)".into()))] };
        assert!(rich_html(&body).contains("href=\"https://javascript:alert(1)\""));
    }

    #[test]
    fn a_chat_becomes_pages_or_data() {
        let pages = whole(true);
        let names: Vec<&str> = pages.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(["messages.html", "style.css"], names.as_slice());
        let page = &pages[0].1;
        assert!(page.contains("<h1>Team &lt;&amp;&gt; friends</h1>") && page.contains("src=\"photos/photo_"));
        assert_eq!(page.matches("<article").count(), page.matches("</article>").count());
        let data: Value = serde_json::from_str(&whole(false)[0].1).unwrap();
        let messages = data["messages"].as_array().unwrap();
        assert!(messages.len() > 10 && messages.iter().all(|message| message["date"].as_str().unwrap().len() == 19));
    }

    #[test]
    fn names_of_files_are_safe() {
        assert_eq!("a_b.pdf", safe_name("a/b.pdf"));
        assert_eq!("_evil.txt", safe_name("../evil.txt"));
        assert_eq!("files/a%23b%20c.txt", encoded("files/a#b c.txt"));
        assert_eq!(0xCBF4_3926, crc(b"123456789"));
    }
}
