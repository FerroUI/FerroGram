//! Formatted text: the markup typed in the composer, the links found in plain text, and the
//! offsets of the protocol.

use crate::model::{EntityKind, RichText, TextEntity};

/// The byte offset of an offset in UTF-16 code units, which the protocol counts in.
pub fn byte_offset(text: &str, utf16: usize) -> usize {
    let mut units = 0;
    for (index, ch) in text.char_indices() {
        if units >= utf16 {
            return index;
        }
        units += ch.len_utf16();
    }
    text.len()
}

pub fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// Reads the markup of a message that is being sent:
/// `**bold**`, `__italic__`, `~~strike~~`, `||spoiler||`, `` `code` ``, fenced code,
/// `[text](link)`, `[name](tg://user?id=1)`, `![emoji](tg://emoji?id=1)` and lines that start with `> `.
///
/// What is not closed stays as it was typed, and links, mentions and hashtags are found too.
pub fn parse_markup(input: &str) -> RichText {
    let mut out = RichText::default();
    parse_into(input, &mut out, 0);
    let lead = out.text.len() - out.text.trim_start().len();
    let keep = out.text.trim_end().len().max(lead);
    out.text.truncate(keep);
    out.text.drain(..lead);
    let len = out.text.len();
    out.entities.retain_mut(|entity| {
        let start = entity.start.saturating_sub(lead).min(len);
        let end = entity.end().saturating_sub(lead).min(len);
        entity.start = start;
        entity.len = end - start;
        end > start
    });
    detect_links(&mut out);
    out.entities.sort_by_key(|entity| (entity.start, std::cmp::Reverse(entity.len)));
    out
}

const PAIRS: [(&str, EntityKind); 4] = [
    ("**", EntityKind::Bold),
    ("__", EntityKind::Italic),
    ("~~", EntityKind::Strike),
    ("||", EntityKind::Spoiler),
];

fn parse_into(input: &str, out: &mut RichText, depth: usize) {
    let mut rest = input;
    while !rest.is_empty() {
        // Code comes first: nothing inside of it is markup.
        if let Some(after) = rest.strip_prefix("```") {
            if let Some(end) = after.find("```") {
                let body = &after[..end];
                let (language, code) = match body.split_once('\n') {
                    Some((first, code)) if !first.trim().contains(' ') => (first.trim(), code),
                    _ => ("", body),
                };
                let code = code.trim_end_matches('\n');
                if !code.is_empty() {
                    let start = out.text.len();
                    out.text.push_str(code);
                    out.entities.push(TextEntity {
                        start,
                        len: code.len(),
                        kind: EntityKind::Pre(language.to_string()),
                    });
                }
                rest = &after[end + 3..];
                continue;
            }
        }
        if let Some(after) = rest.strip_prefix('`') {
            if let Some(end) = after.find('`').filter(|&end| end > 0 && !after[..end].contains('\n')) {
                let start = out.text.len();
                out.text.push_str(&after[..end]);
                out.entities.push(TextEntity { start, len: end, kind: EntityKind::Code });
                rest = &after[end + 1..];
                continue;
            }
        }
        if let Some((kind, body, after)) = PAIRS.iter().find_map(|(mark, kind)| {
            let after = rest.strip_prefix(mark)?;
            let end = after.find(mark).filter(|&end| !after[..end].trim().is_empty())?;
            Some((kind, &after[..end], &after[end + mark.len()..]))
        }) {
            let start = out.text.len();
            if depth < 8 {
                parse_into(body, out, depth + 1);
            } else {
                out.text.push_str(body);
            }
            let len = out.text.len() - start;
            out.entities.push(TextEntity { start, len, kind: kind.clone() });
            rest = after;
            continue;
        }
        if let Some((emoji, id, after)) = parse_picture(rest) {
            let start = out.text.len();
            out.text.push_str(emoji);
            out.entities.push(TextEntity { start, len: emoji.len(), kind: EntityKind::CustomEmoji(id) });
            rest = after;
            continue;
        }
        if let Some((label, link, after)) = parse_link(rest) {
            let start = out.text.len();
            out.text.push_str(label);
            out.entities.push(TextEntity {
                start,
                len: label.len(),
                kind: match link.strip_prefix(PERSON).and_then(|id| id.parse().ok()) {
                    Some(id) => EntityKind::MentionUser(id),
                    None => EntityKind::TextUrl(link.to_string()),
                },
            });
            rest = after;
            continue;
        }
        if depth == 0 && (out.text.is_empty() || out.text.ends_with('\n')) {
            if let Some(after) = rest.strip_prefix("> ") {
                let start = out.text.len();
                let mut next = after;
                loop {
                    let end = next.find('\n').unwrap_or(next.len());
                    parse_into(&next[..end], out, depth + 1);
                    next = &next[end..];
                    match next.strip_prefix("\n> ") {
                        Some(more) => {
                            out.text.push('\n');
                            next = more;
                        }
                        None => break,
                    }
                }
                let len = out.text.len() - start;
                out.entities.push(TextEntity { start, len, kind: EntityKind::Quote });
                rest = next;
                continue;
            }
        }
        let ch = rest.chars().next().expect("the rest is not empty");
        out.text.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
}

/// The address of a person who has no username.
const PERSON: &str = "tg://user?id=";
const PICTURE: &str = "](tg://emoji?id=";

/// Reads `![emoji](tg://emoji?id=1)`, the way Telegram writes a picture in a text.
fn parse_picture(rest: &str) -> Option<(&str, i64, &str)> {
    let after = rest.strip_prefix("![")?;
    let close = after.find(PICTURE).filter(|&close| only_emoji(&after[..close], 1).is_some())?;
    let target = &after[close + PICTURE.len()..];
    let end = target.find(')')?;
    Some((&after[..close], target[..end].parse().ok()?, &target[end + 1..]))
}

fn parse_link(rest: &str) -> Option<(&str, &str, &str)> {
    let after = rest.strip_prefix('[')?;
    let close = after.find("](").filter(|&close| close > 0 && !after[..close].contains('\n'))?;
    let target = &after[close + 2..];
    let end = target.find(')')?;
    let link = target[..end].trim();
    if link.is_empty() || link.contains(char::is_whitespace) || !link.contains('.') && !link.contains("://") {
        return None;
    }
    Some((&after[..close], link, &target[end + 1..]))
}

/// Writes a formatted text back as markup, for editing.
pub fn to_markup(body: &RichText) -> String {
    let mut marks: Vec<(usize, bool, usize, String)> = Vec::new();
    for entity in &body.entities {
        let (open, close) = match &entity.kind {
            EntityKind::Bold => ("**".into(), "**".into()),
            EntityKind::Italic => ("__".into(), "__".into()),
            EntityKind::Strike => ("~~".into(), "~~".into()),
            EntityKind::Spoiler => ("||".into(), "||".into()),
            EntityKind::Code => ("`".into(), "`".into()),
            EntityKind::Pre(language) => (format!("```{language}\n"), "\n```".into()),
            EntityKind::TextUrl(link) => ("[".into(), format!("]({link})")),
            EntityKind::MentionUser(id) => ("[".into(), format!("]({PERSON}{id})")),
            EntityKind::CustomEmoji(id) => ("![".into(), format!("{PICTURE}{id})")),
            _ => continue,
        };
        marks.push((entity.start, false, usize::MAX - entity.len, open));
        marks.push((entity.end(), true, entity.len, close));
    }
    // Ends before starts, the inner ones first; starts with the outer ones first.
    marks.sort_by(|a, b| (a.0, !a.1, a.2).cmp(&(b.0, !b.1, b.2)));
    let mut out = String::with_capacity(body.text.len() + 16);
    let mut position = 0;
    for (at, _, _, mark) in marks {
        let at = at.min(body.text.len());
        if at > position {
            out.push_str(&body.text[position..at]);
            position = at;
        }
        out.push_str(&mark);
    }
    out.push_str(&body.text[position..]);
    out
}

/// Adds the links, mentions, hashtags, commands and mail addresses of a text that no entity
/// covers yet.
pub fn detect_links(body: &mut RichText) {
    let text = body.text.clone();
    let covered = |start: usize, end: usize, entities: &[TextEntity]| {
        entities.iter().any(|entity| {
            entity.start < end
                && start < entity.end()
                && matches!(
                    entity.kind,
                    EntityKind::Code
                        | EntityKind::Pre(_)
                        | EntityKind::TextUrl(_)
                        | EntityKind::Url
                        | EntityKind::Mention
                        | EntityKind::MentionUser(_)
                        | EntityKind::Hashtag
                        | EntityKind::Command
                        | EntityKind::Email
                )
        })
    };
    let mut position = 0;
    for word in text.split_inclusive(char::is_whitespace) {
        let start = position;
        position += word.len();
        let lead = word.len() - word.trim_start_matches(['(', '[', '{', '"', '\'', '«', '“']).len();
        let token = word[lead..].trim_end();
        let token = token.trim_end_matches(['.', ',', '!', '?', ':', ';', ')', ']', '}', '"', '\'', '»', '”', '…']);
        if token.len() < 2 {
            continue;
        }
        let Some(kind) = token_kind(token) else { continue };
        let (start, end) = (start + lead, start + lead + token.len());
        if !covered(start, end, &body.entities) {
            body.entities.push(TextEntity { start, len: end - start, kind });
        }
    }
    body.entities.sort_by_key(|entity| (entity.start, std::cmp::Reverse(entity.len)));
}

fn token_kind(token: &str) -> Option<EntityKind> {
    let name_like = |name: &str, least: usize| {
        name.chars().count() >= least
            && name.chars().all(|ch| ch.is_alphanumeric() || ch == '_')
            && name.chars().any(|ch| !ch.is_ascii_digit())
    };
    if let Some(name) = token.strip_prefix('@') {
        return (name_like(name, 3) && name.is_ascii()).then_some(EntityKind::Mention);
    }
    if let Some(name) = token.strip_prefix('#') {
        return name_like(name, 1).then_some(EntityKind::Hashtag);
    }
    if let Some(name) = token.strip_prefix('/') {
        let name = name.split('@').next().unwrap_or(name);
        return (name_like(name, 1) && name.is_ascii() && name.len() <= 32).then_some(EntityKind::Command);
    }
    let lower = token.to_ascii_lowercase();
    if ["https://", "http://", "tg://", "ftp://"]
        .iter()
        .any(|scheme| lower.strip_prefix(scheme).is_some_and(|rest| !rest.is_empty()))
    {
        return Some(EntityKind::Url);
    }
    let host = lower.split(['/', '?', '#']).next().unwrap_or(&lower);
    if let Some((name, domain)) = host.split_once('@') {
        return (!name.is_empty() && is_domain(domain)).then_some(EntityKind::Email);
    }
    let host = host.split(':').next().unwrap_or(host);
    is_domain(host).then_some(EntityKind::Url)
}

/// The endings of a bare address that is taken for a link.
const DOMAINS: &[&str] = &[
    "com", "org", "net", "io", "dev", "app", "me", "ai", "co", "rs", "de", "uk", "fr", "it", "es", "pl", "ru", "ua",
    "eu", "us", "info", "gov", "edu", "tv", "xyz", "tech", "cloud", "page", "site", "online", "blog", "news", "nl",
    "ch", "at", "be", "se", "no", "fi", "dk", "cz", "br", "jp", "kr", "cn", "in", "ca", "au", "gg", "to", "so",
];

fn is_domain(host: &str) -> bool {
    let Some((rest, ending)) = host.rsplit_once('.') else { return false };
    DOMAINS.contains(&ending)
        && !rest.is_empty()
        && rest.split('.').all(|part| {
            !part.is_empty()
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
        })
}

/// The first address of a web page in a text, with a scheme.
pub fn first_link(text: &str) -> Option<String> {
    let mut body = RichText { text: text.to_string(), ..RichText::default() };
    detect_links(&mut body);
    let link = body.entities.iter().find(|entity| entity.kind == EntityKind::Url)?;
    let link = with_scheme(&body.text[link.start..link.end()]);
    (link.starts_with("http://") || link.starts_with("https://")).then_some(link)
}

/// The address a link opens, with a scheme.
pub fn with_scheme(link: &str) -> String {
    if link.contains("://") || link.starts_with("mailto:") {
        link.to_string()
    } else {
        format!("https://{link}")
    }
}

fn is_emoji_char(ch: char) -> bool {
    matches!(ch as u32,
        0x1F000..=0x1FAFF
        | 0x2600..=0x27BF
        | 0x2B00..=0x2BFF
        | 0x2190..=0x21FF
        | 0x2300..=0x23FF
        | 0x25A0..=0x25FF
        | 0x2934 | 0x2935 | 0x3030 | 0x303D | 0x3297 | 0x3299 | 0x00A9 | 0x00AE | 0x203C | 0x2049 | 0x2122 | 0x2139
    )
}

fn is_emoji_part(ch: char) -> bool {
    matches!(ch as u32, 0x200D | 0xFE0F | 0x20E3 | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F)
}

/// The number of emoji of a text that has nothing else, up to `most`: such a message is shown
/// large and without a bubble.
pub fn only_emoji(text: &str, most: usize) -> Option<usize> {
    let mut count = 0;
    let mut joined = false;
    let mut flag_half = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            continue;
        }
        if is_emoji_part(ch) {
            joined = ch == '\u{200D}' || joined && ch == '\u{FE0F}';
            continue;
        }
        if !is_emoji_char(ch) {
            return None;
        }
        let regional = matches!(ch as u32, 0x1F1E6..=0x1F1FF);
        if regional && flag_half {
            flag_half = false;
            continue;
        }
        flag_half = regional;
        if !joined {
            count += 1;
        }
        joined = false;
        if count > most {
            return None;
        }
    }
    (count > 0).then_some(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(body: &RichText) -> Vec<(&str, EntityKind)> {
        body.entities
            .iter()
            .map(|entity| (&body.text[entity.start..entity.end()], entity.kind.clone()))
            .collect()
    }

    #[test]
    fn markup_becomes_entities() {
        let body = parse_markup("Hello **big __nested__ world**, `let x = 1;` ~~no~~ ||secret||");
        assert_eq!("Hello big nested world, let x = 1; no secret", body.text);
        assert_eq!(
            vec![
                ("big nested world", EntityKind::Bold),
                ("nested", EntityKind::Italic),
                ("let x = 1;", EntityKind::Code),
                ("no", EntityKind::Strike),
                ("secret", EntityKind::Spoiler),
            ],
            kinds(&body)
        );
    }

    #[test]
    fn open_marks_stay_as_typed() {
        let body = parse_markup("2 ** 3 and a__b and `open");
        assert_eq!("2 ** 3 and a__b and `open", body.text);
        assert!(body.entities.is_empty());
    }

    #[test]
    fn code_blocks_keep_their_language_and_no_markup() {
        let body = parse_markup("See:\n```rust\nfn main() { **x** }\n```\nDone");
        assert_eq!("See:\nfn main() { **x** }\nDone", body.text);
        assert_eq!(vec![("fn main() { **x** }", EntityKind::Pre("rust".into()))], kinds(&body));
    }

    #[test]
    fn links_and_quotes_are_read() {
        let body = parse_markup("> quoted line\n> second\n[site](ferroui.com) done");
        assert_eq!("quoted line\nsecond\nsite done", body.text);
        assert_eq!(
            vec![
                ("quoted line\nsecond", EntityKind::Quote),
                ("site", EntityKind::TextUrl("ferroui.com".into())),
            ],
            kinds(&body)
        );
    }

    #[test]
    fn plain_links_are_found_without_their_punctuation() {
        let mut body = RichText::plain(
            "Visit https://ferroui.com/docs?q=1, example.org/path. Ask @ferro_bot or #rust (mail a@b.com) /help file.rs 1.5",
        );
        detect_links(&mut body);
        assert_eq!(
            vec![
                ("https://ferroui.com/docs?q=1", EntityKind::Url),
                ("example.org/path", EntityKind::Url),
                ("@ferro_bot", EntityKind::Mention),
                ("#rust", EntityKind::Hashtag),
                ("a@b.com", EntityKind::Email),
                ("/help", EntityKind::Command),
                ("file.rs", EntityKind::Url),
            ],
            kinds(&body)
        );
    }

    #[test]
    fn markup_goes_both_ways() {
        for source in [
            "a **bold** and __slanted__ word",
            "**all __of__ it**",
            "`code` then [link](https://ferroui.com)",
            "```rust\nlet a = 1;\n```",
            "ask [Ada](tg://user?id=1001) about it",
        ] {
            let body = parse_markup(source);
            assert_eq!(source, to_markup(&body));
        }
    }

    #[test]
    fn offsets_count_utf16_units_on_the_wire() {
        let text = "a😀b";
        assert_eq!(0, byte_offset(text, 0));
        assert_eq!(1, byte_offset(text, 1));
        assert_eq!(5, byte_offset(text, 3));
        assert_eq!(text.len(), byte_offset(text, 9));
        assert_eq!(4, utf16_len(text));
    }

    #[test]
    fn messages_of_emoji_alone_are_recognised() {
        let picture = parse_markup("![👍](tg://emoji?id=5) ![🇵🇱](tg://emoji?id=6)");
        assert_eq!((Some(vec![5, 6]), None), (picture.only_pictures(3), picture.only_pictures(1)));
        assert_eq!("![👍](tg://emoji?id=5) ![🇵🇱](tg://emoji?id=6)", to_markup(&picture));
        assert!(parse_markup("![👍](tg://emoji?id=5) yes").only_pictures(3).is_none());
        // Anything else in that form stays as it was typed.
        assert!(parse_markup("![word](tg://emoji?id=5)").entities.iter().all(|entity| !matches!(entity.kind, EntityKind::CustomEmoji(_))));
        assert_eq!(Some(1), only_emoji("👍", 3));
        assert_eq!(Some(1), only_emoji("👨‍👩‍👧", 3));
        assert_eq!(Some(2), only_emoji("🇵🇱 ❤️", 3));
        assert_eq!(None, only_emoji("👍 ok", 3));
        assert_eq!(None, only_emoji("😀😀😀😀", 3));
        assert_eq!(None, only_emoji("", 3));
        assert_eq!(None, only_emoji("12", 3));
    }
}
