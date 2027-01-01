//! What a notification says: who wrote, where, and what.
//!
//! A chat has one notification. What arrives while it is there becomes another line of it, and what
//! is read or deleted leaves it again.

use crate::model::*;
use crate::store::Store;

/// The lines a notification shows. The title tells how many more there are.
pub const LINES: usize = 4;

/// One message in a notification.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub id: MessageId,
    pub date: i64,
    /// Whose picture belongs to it.
    pub face: PeerId,
    /// Who wrote it, in a chat where that is not clear.
    pub name: String,
    pub text: String,
    /// The pictures that were sent together are one line.
    pub album: Option<i64>,
    pub photos: i32,
    /// The file of the picture that is shown with it.
    pub picture: Option<FileRef>,
    /// What was written may be shown.
    pub preview: bool,
}

/// The lines of one chat or topic that were not seen yet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lines {
    pub all: Vec<Line>,
}

/// A notification in words.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Words {
    pub title: String,
    pub text: String,
}

/// What a message is, with a sign for what it carries.
pub fn says(message: &Message) -> String {
    let sign = match &message.media {
        _ if message.service.is_some() => "",
        Some(Media::Photo(_)) => "🖼",
        Some(Media::Document(document)) => match &document.kind {
            DocumentKind::File => "📎",
            DocumentKind::Video { .. } => "📹",
            DocumentKind::Gif => "🎞",
            DocumentKind::Voice { .. } => "🎤",
            DocumentKind::Audio { .. } => "🎵",
            // It has one of its own.
            DocumentKind::Sticker { .. } => "",
        },
        Some(Media::Poll(_)) => "📊",
        Some(Media::Checklist(_)) => "☑️",
        Some(Media::Contact { .. }) => "👤",
        Some(Media::Location { .. }) => "📍",
        Some(Media::Invoice { .. }) => "🧾",
        Some(Media::Game { .. }) => "🎮",
        _ => "",
    };
    format!("{sign} {}", message.summary()).trim().to_string()
}

/// The name of a place: a chat, or a topic with its forum.
pub fn place_name(store: &Store, key: ThreadKey) -> String {
    let chat = store.title(key.peer);
    let topics = store.chats.get(&key.peer).filter(|chat| chat.forum).map(|chat| &chat.topics);
    match topics.and_then(|topics| topics.iter().find(|topic| Some(topic.id) == key.topic)) {
        Some(topic) if !topic.title.is_empty() => format!("{} ({chat})", topic.title),
        _ => chat,
    }
}

fn picture_of(message: &Message) -> Option<FileRef> {
    match &message.media {
        Some(Media::Photo(photo)) if !photo.spoiler => Some(photo.preview.file.clone()),
        Some(Media::Document(document)) if !document.spoiler && matches!(document.kind, DocumentKind::Video { .. } | DocumentKind::Gif) => {
            document.thumb.as_ref().map(|thumb| thumb.file.clone())
        }
        _ => None,
    }
}

/// Writes a message as a line.
pub fn line(store: &Store, message: &Message, preview: bool) -> Line {
    let group = store.chats.get(&message.peer).is_some_and(Chat::is_group);
    let name = if group && message.service.is_none() && message.news != Some(News::Scheduled) { store.sender_name(message) } else { String::new() };
    let answered = message.reply.as_ref().filter(|reply| reply.peer.is_none()).and_then(|reply| store.message(message.peer, reply.message));
    let text = match &message.reply {
        Some(reply) if message.news == Some(News::Pinned) && !reply.excerpt.is_empty() => {
            format!("{} pinned “{}”", store.sender_name(message), reply.excerpt)
        }
        _ if message.news == Some(News::Scheduled) => format!("📅 {}", says(message)),
        _ => says(message),
    };
    let name = match answered {
        _ if name.is_empty() || !message.mentioned => name,
        Some(known) if known.outgoing => format!("{name} replied"),
        _ => format!("{name} mentioned you"),
    };
    Line {
        id: message.id,
        date: message.date,
        // Who wrote is more than where. A channel writes itself.
        face: if message.peer.is_user() { message.peer } else { message.sender.unwrap_or(message.peer) },
        name,
        text,
        album: message.album,
        photos: 1,
        picture: preview.then(|| picture_of(message)).flatten(),
        preview,
    }
}

impl Line {
    fn words(&self) -> String {
        let text = match (self.preview, self.photos) {
            (false, _) => "New message".to_string(),
            (true, 1) => self.text.clone(),
            (true, count) => match self.text.strip_prefix("🖼 ") {
                Some(text) if text != "Photo" => self.text.clone(),
                _ => format!("🖼 {count} photos and videos"),
            },
        };
        match self.name.is_empty() {
            true => text,
            false => format!("{}: {text}", self.name),
        }
    }
}

impl Lines {
    /// Adds what has arrived. It tells whether it is a line of its own.
    pub fn push(&mut self, line: Line) -> bool {
        if let Some(last) = self.all.last_mut().filter(|last| last.album.is_some() && last.album == line.album) {
            last.photos += 1;
            last.id = last.id.max(line.id);
            // The caption of an album belongs to one of its pictures.
            if matches!(last.text.as_str(), "🖼 Photo" | "📹 Video") {
                last.text = line.text;
            }
            return false;
        }
        self.all.retain(|known| known.id != line.id);
        self.all.push(line);
        true
    }

    /// Writes a line again. It tells whether there was one.
    pub fn edit(&mut self, line: &Line) -> bool {
        match self.all.iter_mut().find(|known| known.id == line.id && known.photos == 1) {
            Some(known) if known.text != line.text => {
                *known = line.clone();
                true
            }
            _ => false,
        }
    }

    /// Takes out the lines something holds for. It tells whether there were any.
    pub fn drop_if(&mut self, gone: impl Fn(&Line) -> bool) -> bool {
        let before = self.all.len();
        self.all.retain(|line| !gone(line));
        before != self.all.len()
    }

    pub fn count(&self) -> i32 {
        self.all.iter().map(|line| line.photos).sum()
    }

    /// The title and the text below the name of a place.
    pub fn words(&self, place: &str) -> Words {
        let count = self.count();
        let title = if self.all.len() > 1 { format!("{place} ({count} messages)") } else { place.to_string() };
        let hidden = self.all.iter().all(|line| !line.preview && line.name.is_empty());
        let text = if hidden && count > 1 {
            format!("{count} new messages")
        } else {
            let first = self.all.len().saturating_sub(LINES);
            self.all[first..].iter().map(Line::words).collect::<Vec<_>>().join("\n")
        };
        Words { title, text }
    }
}

/// What a reaction looks like in a text, where it can be shown.
fn mark(kind: &ReactionKind) -> Option<&str> {
    match kind {
        ReactionKind::Emoji(emoji) => Some(emoji),
        ReactionKind::Paid => Some("⭐"),
        ReactionKind::Custom(_) => None,
    }
}

/// What is said about a reaction to a message of the user.
pub fn reacted(store: &Store, key: ThreadKey, from: PeerId, kind: &ReactionKind, to: Option<&Message>, preview: bool) -> Words {
    let group = !key.peer.is_user();
    let verb = match mark(kind).filter(|_| preview) {
        Some(mark) => format!("eacted {mark} to"),
        None => "eacted to".to_string(),
    };
    let what = match to.map(says).filter(|text| preview && !text.is_empty()) {
        Some(text) => format!("“{text}”"),
        None => "your message".to_string(),
    };
    let text = if group { format!("{} r{verb} {what}", store.peer_name(from)) } else { format!("R{verb} {what}") };
    Words { title: place_name(store, key), text }
}

/// What is said about a reaction to a story of the user.
pub fn story_reacted(store: &Store, from: PeerId, kind: &ReactionKind, preview: bool) -> Words {
    let text = match mark(kind).filter(|_| preview) {
        Some(mark) => format!("Reacted {mark} to your story"),
        None => "Reacted to your story".to_string(),
    };
    Words { title: store.peer_name(from), text }
}

/// What is said about a new story.
pub fn posted(store: &Store, peer: PeerId, hidden: bool) -> Words {
    match hidden {
        true => Words { title: "New story".into(), text: "Somebody you know posted a story".into() },
        false => Words { title: store.peer_name(peer), text: "Posted a story".into() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        let mut store = Store::default();
        crate::demo::fill(&mut store, 1_798_750_000);
        store
    }

    const TEAM: PeerId = crate::demo::DEMO_TEAM;

    fn wrote(peer: PeerId, id: i32, text: &str) -> Message {
        let mut message = Message::new(MessageId::server(id), peer, 100 + id as i64);
        message.sender = Some(PeerId::user(1001));
        message.body = RichText::plain(text);
        message
    }

    fn line_of(id: i32, text: &str) -> Line {
        line(&store(), &wrote(PeerId::user(1001), id, text), true)
    }

    #[test]
    fn a_message_has_a_sign_for_what_it_carries() {
        let mut message = wrote(TEAM, 1, "");
        let mut document = crate::demo::sticker(crate::art::Mood::Happy);
        message.media = Some(Media::Document(document.clone()));
        assert!(says(&message).ends_with("Sticker"), "{}", says(&message));
        document.kind = DocumentKind::Voice { waveform: Vec::new().into() };
        message.media = Some(Media::Document(document.clone()));
        assert_eq!(says(&message), "🎤 Voice message");
        document.kind = DocumentKind::File;
        document.name = "plan.pdf".into();
        message.media = Some(Media::Document(document));
        assert_eq!(says(&message), "📎 plan.pdf");
        message.media = Some(Media::Location { latitude: 1.0, longitude: 2.0, title: String::new(), address: String::new(), live_until: 0 });
        assert_eq!(says(&message), "📍 Location");
        message.service = Some("Ada joined the group".into());
        assert_eq!(says(&message), "Ada joined the group");
    }

    #[test]
    fn hidden_parts_of_a_text_stay_hidden() {
        let mut message = wrote(TEAM, 1, "");
        message.body = crate::text::parse_markup("It is ||a dog||");
        assert_eq!(says(&message), "It is • •••");
    }

    #[test]
    fn a_group_says_who_wrote() {
        let store = store();
        let mut message = wrote(TEAM, 500, "Hello");
        let words = |message: &Message, preview| {
            let mut lines = Lines::default();
            lines.push(line(&store, message, preview));
            lines.words(&place_name(&store, ThreadKey::chat(message.peer)))
        };
        let said = |title: &str, text: &str| Words { title: title.into(), text: text.into() };
        assert_eq!(words(&message, true), said("FerroUI Team", "Ada Lovett: Hello"));
        assert_eq!(words(&message, false), said("FerroUI Team", "Ada Lovett: New message"));
        message.mentioned = true;
        assert_eq!(words(&message, true).text, "Ada Lovett mentioned you: Hello");
        let mine = crate::demo::own_message(&store).expect("a message of the user");
        message.reply = Some(ReplyInfo { message: mine.id, peer: None, quote: String::new(), sender: "Alex".into(), excerpt: "On it.".into() });
        assert_eq!(words(&message, true).text, "Ada Lovett replied: Hello");
        message.news = Some(News::Pinned);
        message.service = Some("Ada Lovett pinned a message".into());
        assert_eq!(words(&message, true).text, "Ada Lovett pinned “On it.”");
        assert_eq!(words(&wrote(PeerId::user(1001), 9, "Hi"), true), said("Ada Lovett", "Hi"));
    }

    #[test]
    fn a_topic_is_named_with_its_forum() {
        let store = store();
        let forum = store.chats.values().find(|chat| chat.forum).expect("a forum");
        let topic = &forum.topics[1];
        assert_eq!(place_name(&store, ThreadKey { peer: forum.id, topic: Some(topic.id) }), format!("{} ({})", topic.title, forum.title));
        assert_eq!(place_name(&store, ThreadKey { peer: forum.id, topic: Some(-4) }), forum.title);
    }

    #[test]
    fn many_messages_are_one_notification() {
        let mut lines = Lines::default();
        for (id, text) in ["one", "two", "three", "four", "five", "six"].into_iter().enumerate() {
            assert!(lines.push(line_of(id as i32 + 1, text)));
        }
        assert_eq!(lines.words("Ada"), Words { title: "Ada (6 messages)".into(), text: "three\nfour\nfive\nsix".into() });
        assert!(lines.drop_if(|line| line.id <= MessageId::server(5)));
        assert_eq!(lines.words("Ada"), Words { title: "Ada".into(), text: "six".into() });
        assert!(!lines.drop_if(|line| line.id <= MessageId::server(5)));
        assert!(lines.edit(&line_of(6, "seven")) && !lines.edit(&line_of(6, "seven")) && !lines.edit(&line_of(9, "x")));
        assert_eq!(lines.words("Ada").text, "seven");
    }

    #[test]
    fn what_was_written_can_stay_out() {
        let mut lines = Lines::default();
        let store = store();
        for id in 1..=3 {
            lines.push(line(&store, &wrote(PeerId::user(1001), id, "secret"), false));
        }
        assert_eq!(lines.words("Ada"), Words { title: "Ada (3 messages)".into(), text: "3 new messages".into() });
    }

    #[test]
    fn an_album_is_one_line() {
        let mut lines = Lines::default();
        for id in 1..=3 {
            let mut line = line_of(id, "");
            line.album = Some(7);
            line.text = if id == 2 { "🖼 The hut".into() } else { "🖼 Photo".into() };
            assert_eq!(lines.push(line), id == 1);
        }
        assert_eq!(lines.words("Ada").text, "🖼 The hut");
        lines.all[0].text = "🖼 Photo".into();
        assert_eq!(lines.words("Ada"), Words { title: "Ada".into(), text: "🖼 3 photos and videos".into() });
    }

    #[test]
    fn a_reaction_names_the_message() {
        let store = store();
        let ada = PeerId::user(1001);
        let heart = ReactionKind::emoji("❤");
        let message = wrote(ada, 3, "On it");
        let text = |key, kind: &ReactionKind, preview| reacted(&store, key, ada, kind, Some(&message), preview).text;
        assert_eq!(text(ThreadKey::chat(ada), &heart, true), "Reacted ❤ to “On it”");
        assert_eq!(text(ThreadKey::chat(TEAM), &heart, true), "Ada Lovett reacted ❤ to “On it”");
        assert_eq!(text(ThreadKey::chat(TEAM), &heart, false), "Ada Lovett reacted to your message");
        assert_eq!(text(ThreadKey::chat(ada), &ReactionKind::Custom(1), true), "Reacted to “On it”");
        assert_eq!(story_reacted(&store, ada, &heart, true), Words { title: "Ada Lovett".into(), text: "Reacted ❤ to your story".into() });
        assert_eq!(posted(&store, ada, false).title, "Ada Lovett");
        assert!(!posted(&store, ada, true).text.contains("Ada"));
    }
}
