//! The emoji of the picker with their names, and the shortcodes of the composer.
//!
//! The list is made from the Unicode CLDR (`data/emoji.txt`, see the notices of the repository).

use std::cell::OnceCell;
use std::rc::Rc;

const DATA: &str = include_str!("../data/emoji.txt");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Emoji {
    pub text: &'static str,
    pub name: &'static str,
    keywords: &'static str,
}

#[derive(Debug, PartialEq, Eq)]
pub struct EmojiGroup {
    pub title: &'static str,
    /// The emoji on the tab of the group.
    pub icon: &'static str,
    pub emoji: Vec<Emoji>,
}

fn title(key: &str) -> (&'static str, &'static str) {
    match key {
        "smileys_emotion" => ("Smileys and emotion", "😀"),
        "people_body" => ("People and body", "👋"),
        "animals_nature" => ("Animals and nature", "🐻"),
        "food_drink" => ("Food and drink", "🍎"),
        "travel_places" => ("Travel and places", "🚗"),
        "activities" => ("Activities", "⚽"),
        "objects" => ("Objects", "💡"),
        "symbols" => ("Symbols", "❤️"),
        _ => ("Flags", "🏁"),
    }
}

ferroui_base::ferro_thread_local! {
    static GROUPS: OnceCell<Rc<Vec<EmojiGroup>>> = const { OnceCell::new() };
}

/// Every emoji in the order and the groups of the picker.
pub fn groups() -> Rc<Vec<EmojiGroup>> {
    GROUPS.with(|cell| {
        cell.get_or_init(|| {
            let mut groups: Vec<EmojiGroup> = Vec::new();
            for line in DATA.lines() {
                if let Some(key) = line.strip_prefix('[') {
                    let (title, icon) = title(key.trim_end_matches(']'));
                    groups.push(EmojiGroup { title, icon, emoji: Vec::new() });
                    continue;
                }
                let mut parts = line.split('\t');
                let (Some(text), Some(name)) = (parts.next(), parts.next()) else { continue };
                if let Some(group) = groups.last_mut() {
                    group.emoji.push(Emoji { text, name, keywords: parts.next().unwrap_or("") });
                }
            }
            Rc::new(groups)
        })
        .clone()
    })
}

/// The emoji whose name or keywords have a word that starts with each word of the query, those
/// named exactly so first.
pub fn search(query: &str, most: usize) -> Vec<Emoji> {
    let query = query.trim().trim_matches(':').to_lowercase().replace('_', " ");
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(u8, usize, Emoji)> = Vec::new();
    for (index, emoji) in groups().iter().flat_map(|group| &group.emoji).enumerate() {
        let in_name = |word: &str| emoji.name.split([' ', '-']).any(|part| part.starts_with(word));
        let in_keywords = |word: &str| emoji.keywords.split(' ').any(|part| part.starts_with(word));
        let rank = if emoji.name == query {
            0
        } else if words.iter().all(|word| in_name(word)) {
            1
        } else if words.iter().all(|word| in_name(word) || in_keywords(word)) {
            2
        } else {
            continue;
        };
        found.push((rank, index, *emoji));
    }
    found.sort_by_key(|(rank, index, _)| (*rank, *index));
    found.into_iter().take(most).map(|(_, _, emoji)| emoji).collect()
}

/// The reactions offered first when the server has not named others.
pub const QUICK_REACTIONS: [&str; 8] = ["👍", "❤️", "🔥", "🎉", "😁", "😢", "👎", "🤔"];

/// The reactions every account can use.
pub const REACTIONS: [&str; 40] = [
    "👍", "👎", "❤️", "🔥", "🥰", "👏", "😁", "🤔", "🤯", "😱", "🤬", "😢", "🎉", "🤩", "🤮", "💩", "🙏", "👌",
    "🕊", "🤡", "🥱", "🥴", "😍", "🐳", "💯", "🤣", "⚡", "🍌", "🏆", "💔", "🤨", "😐", "🍓", "🍾", "💋", "😈",
    "😴", "😭", "🤓", "👀",
];

/// Turns the typed smileys at the end of a word into emoji.
pub fn from_smiley(word: &str) -> Option<&'static str> {
    Some(match word {
        ":)" | ":-)" => "🙂",
        ":D" | ":-D" => "😀",
        ";)" | ";-)" => "😉",
        ":(" | ":-(" => "🙁",
        ":P" | ":-P" | ":p" => "😛",
        ":'(" => "😢",
        ":O" | ":o" => "😮",
        "<3" => "❤️",
        "xD" | "XD" => "😆",
        "B)" => "😎",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalog_has_every_group() {
        let groups = groups();
        assert_eq!(9, groups.len());
        assert!(groups.iter().all(|group| group.emoji.len() > 50));
        assert_eq!("😀", groups[0].emoji[0].text);
    }

    #[test]
    fn the_search_prefers_names() {
        let fire = search("fire", 5);
        assert_eq!("🔥", fire[0].text);
        assert!(search(":thumbs_up:", 3).iter().any(|emoji| emoji.text == "👍"));
        assert!(search("lol", 10).iter().any(|emoji| emoji.text == "😂"));
        assert!(search("  ", 10).is_empty());
    }
}
