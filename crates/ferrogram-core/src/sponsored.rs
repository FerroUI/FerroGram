//! The messages of advertisers that Telegram shows in channels, in the chats of bots, over videos
//! and in the search. Every application that shows channels has to show them as they are.

use crate::{Media, MessageRef, PeerId, Photo, RichText, Row};
use std::rc::Rc;

/// What the server knows such a message by.
pub type SponsoredId = Rc<[u8]>;

#[derive(Clone, Debug, PartialEq)]
pub struct Sponsored {
    pub id: SponsoredId,
    /// Where it leads.
    pub url: String,
    pub title: String,
    pub body: RichText,
    /// The words on its button.
    pub button: String,
    /// Telegram recommends it, and nobody pays for it.
    pub recommended: bool,
    pub can_report: bool,
    pub sponsor: SponsorInfo,
    pub photo: Option<Photo>,
    pub media: Option<Media>,
    pub color: Option<i32>,
    /// For how many seconds one over a video is there at least, and at most.
    pub seconds: (i32, i32),
}

/// Who is behind it, in the words of the advertiser and of Telegram.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SponsorInfo {
    pub who: String,
    pub more: String,
}

impl SponsorInfo {
    pub fn is_empty(&self) -> bool {
        self.who.is_empty() && self.more.is_empty()
    }
}

/// A chat that somebody pays for to be found.
#[derive(Clone, Debug, PartialEq)]
pub struct SponsoredPeer {
    pub id: SponsoredId,
    pub peer: PeerId,
    pub sponsor: SponsorInfo,
}

/// What the server gave for one place.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SponsoredList {
    pub loaded: i64,
    /// The least number of posts between two of them, or 0 when only one is shown, at the end.
    pub between: usize,
    /// Over a video: the seconds until the first one, and from one to the next.
    pub delays: (i32, i32),
    pub messages: Vec<Rc<Sponsored>>,
}

impl Sponsored {
    /// What stands before or beside the title.
    pub fn mark(&self) -> &'static str {
        if self.recommended { "Recommended" } else { "Sponsored" }
    }
}

/// Puts the sponsored messages where they belong in a channel: one below all posts, and the others
/// between older ones, as far apart as the server wants.
pub fn with_sponsored(mut rows: Vec<Row>, list: &SponsoredList) -> Vec<Row> {
    let Some(first) = list.messages.first().filter(|_| !rows.is_empty()) else { return rows };
    if list.between > 0 {
        let mut others = list.messages[1..].iter();
        let posts = |row: &Row| match row {
            Row::Bubble { messages, .. } => messages.len(),
            _ => 0,
        };
        let (mut at, mut since) = (rows.len(), 0);
        while at > 1 {
            at -= 1;
            since += posts(&rows[at]);
            // Not between a day and its first post.
            if since >= list.between && posts(&rows[at]) > 0 && posts(&rows[at - 1]) > 0 {
                let Some(next) = others.next() else { break };
                rows.insert(at, Row::Sponsored(next.clone()));
                since = 0;
            }
        }
    }
    rows.push(Row::Sponsored(first.clone()));
    rows
}

/// Whether an address belongs to Telegram, so that it is opened without a question.
pub fn is_of_telegram(url: &str) -> bool {
    const HOSTS: [&str; 9] = [
        "telegram.org", "telegram.me", "telegram.dog", "t.me", "telegra.ph", "te.legra.ph", "graph.org", "fragment.com", "telesco.pe",
    ];
    let rest = match url.split_once("://") {
        Some((scheme, _)) if scheme.eq_ignore_ascii_case("tg") => return true,
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http") => rest,
        Some(_) => return false,
        None => url,
    };
    let host = rest.split(['/', '?', '#', '\\']).next().unwrap_or_default();
    let host = host.rsplit('@').next().unwrap_or_default().split(':').next().unwrap_or_default().to_ascii_lowercase();
    HOSTS.iter().any(|known| host == *known || host.strip_suffix(known).is_some_and(|before| before.ends_with('.')))
}

/// A number for the id of one, for what is drawn.
pub fn number_of(id: &SponsoredId) -> u32 {
    id.iter().fold(17, |sum: u32, byte| sum.wrapping_mul(31).wrapping_add(*byte as u32))
}

/// The message as the viewer takes it, for the video of a sponsored message.
pub fn as_message(sponsored: &Sponsored, peer: PeerId, now: i64) -> MessageRef {
    let mut message = crate::Message::new(crate::MessageId(-1 - number_of(&sponsored.id) as i64), peer, now);
    message.sender_name.clone_from(&sponsored.title);
    message.media.clone_from(&sponsored.media);
    message.protected = true;
    MessageRef::new(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Message, MessageId};

    fn sponsored(id: u8) -> Rc<Sponsored> {
        Rc::new(Sponsored {
            id: Rc::from([id]),
            url: "https://t.me/ferroui".into(),
            title: "FerroUI".into(),
            body: RichText::plain("An interface library"),
            button: "View channel".into(),
            recommended: false,
            can_report: true,
            sponsor: SponsorInfo::default(),
            photo: None,
            media: None,
            color: None,
            seconds: (0, 0),
        })
    }

    fn posts(count: i32) -> Vec<Row> {
        let mut rows = vec![Row::Day { key: 1, title: "Today".into() }];
        rows.extend((1..=count).map(|id| {
            let message = MessageRef::new(Message::new(MessageId::server(id), PeerId::channel(1), 0));
            Row::Bubble { messages: vec![message], first: true, last: true }
        }));
        rows
    }

    fn places(rows: &[Row]) -> Vec<(usize, u8)> {
        rows.iter().enumerate().filter_map(|(at, row)| match row {
            Row::Sponsored(one) => Some((at, one.id[0])),
            _ => None,
        }).collect()
    }

    #[test]
    fn the_first_one_is_below_all_posts_and_the_others_are_apart() {
        let list = |between, count: u8| SponsoredList { between, messages: (1..=count).map(sponsored).collect(), ..SponsoredList::default() };
        assert_eq!(places(&with_sponsored(posts(5), &list(0, 3))), [(6, 1)]);
        assert!(with_sponsored(Vec::new(), &list(0, 1)).is_empty());
        assert!(places(&with_sponsored(posts(5), &list(2, 0))).is_empty());
        // Five posts and two between: after the third and after the first.
        let rows = with_sponsored(posts(5), &list(2, 4));
        assert_eq!(places(&rows), [(2, 3), (5, 2), (8, 1)]);
        assert!(!matches!(rows[1], Row::Sponsored(_)));
    }

    #[test]
    fn only_the_sites_of_telegram_open_without_a_question() {
        for known in ["https://t.me/durov", "http://telegram.org", "https://core.telegram.org/api", "t.me/x", "https://FRAGMENT.com", "tg://resolve?domain=x", "https://te.legra.ph/a"] {
            assert!(is_of_telegram(known), "{known}");
        }
        for other in ["https://t.me.example.com", "https://example.com/t.me", "https://nott.me", "https://t.me@example.com", "javascript://t.me", "https://example.com?t.me"] {
            assert!(!is_of_telegram(other), "{other}");
        }
    }
}
