//! What a press on a link, a name, a command or a piece of code in a text does.

use crate::common::*;
use ferrogram_controls::{link_under_pointer, shows};
use ferrogram_core::sponsored::is_of_telegram;
use ferrogram_core::text::with_scheme;
use ferrogram_core::{EntityKind, FileRef};

/// Sets what the texts of the whole application do.
pub fn set_up() {
    ferrogram_controls::on_text_action(press);
}

fn address_of_name(name: &str) -> String {
    format!("https://t.me/{}", name.trim_start_matches('@'))
}

fn press(kind: &EntityKind, text: &str) {
    match kind {
        EntityKind::Url => ui().follow(text),
        EntityKind::TextUrl(url) => follow_hidden(url, text),
        EntityKind::Email => host().open_url(&format!("mailto:{text}")),
        EntityKind::Phone => client().copy(text, "The phone number"),
        EntityKind::Mention => ui().follow(&address_of_name(text)),
        EntityKind::MentionUser(id) => ui().open_peer(PeerId::user(*id)),
        EntityKind::Hashtag => find(text),
        EntityKind::Command => command(text),
        EntityKind::Code => client().copy(text, "The code"),
        EntityKind::Pre(language) => open_code(language, text),
        _ => {}
    }
}

/// Where a link leads that says something else is asked first, unless it stays inside Telegram.
pub fn follow_hidden(url: &str, text: &str) {
    let address = with_scheme(url);
    if address.starts_with("mailto:") || shows(text, &address) || is_of_telegram(&address) {
        return ui().follow(&address);
    }
    let asked = address.clone();
    ui().ask("Open this link?", &address, "Open", false, move || ui().follow(&asked));
}

/// Looks for a tag in the chat it was written in.
fn find(tag: &str) {
    let ui = ui();
    if let Some(key) = ui.current() {
        ui.found.set(tag.to_string());
        ui.searching.set(Some(key));
    }
}

/// Sends a command to the bot of the chat.
fn command(text: &str) {
    let Some(key) = ui().current() else { return };
    let can_send = client().store.borrow().chats.get(&key.peer).is_some_and(|chat| chat.can_send_in(key.topic));
    if can_send {
        client().send_text(key, text, SendOptions::default());
    }
}

/// The ending of a file in a language, by which the preview knows it again.
fn ending(language: &str) -> String {
    let known = match language.to_lowercase().as_str() {
        "rust" => "rs",
        "python" => "py",
        "javascript" => "js",
        "typescript" => "ts",
        "csharp" | "c#" => "cs",
        "c++" => "cpp",
        "markdown" => "md",
        "bash" | "shell" => "sh",
        "kotlin" => "kt",
        "ruby" => "rb",
        "yaml" => "yml",
        "" | "text" | "plaintext" => "txt",
        other => return other.chars().filter(char::is_ascii_alphanumeric).collect(),
    };
    known.to_string()
}

/// Shows a piece of code as a file of its own, with its lines numbered.
fn open_code(language: &str, text: &str) {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    (language, text).hash(&mut hasher);
    let document = Document {
        id: 0,
        file: FileRef::memory(format!("code/{:x}", hasher.finish()), text.as_bytes()),
        name: format!("code.{}", ending(language)),
        mime: "text/plain".into(),
        width: 0,
        height: 0,
        duration: 0.0,
        thumb: None,
        kind: DocumentKind::File,
        spoiler: false,
    };
    if document.preview_kind() == ferrogram_core::PreviewKind::None {
        return client().copy(text, "The code");
    }
    ui().open_document(&document, None);
}

/// What a menu offers for the link that the pointer is on.
pub fn entries() -> Vec<Entry> {
    let Some((kind, text)) = link_under_pointer() else { return Vec::new() };
    let copy = |icon: &'static str, label: &str, what: String, named: &'static str| entry(icon, label, move || client().copy(&what, named));
    match kind {
        EntityKind::Url => vec![copy(icons::LINK, "Copy link address", with_scheme(&text), "The link")],
        EntityKind::TextUrl(url) => vec![copy(icons::LINK, "Copy link address", with_scheme(&url), "The link")],
        EntityKind::Email => vec![copy(icons::COPY, "Copy e-mail address", text, "The address")],
        EntityKind::Phone => vec![copy(icons::COPY, "Copy phone number", text, "The phone number")],
        EntityKind::Mention => vec![copy(icons::COPY, "Copy username", text, "The username")],
        EntityKind::Hashtag => vec![copy(icons::HASH, "Copy hashtag", text, "The hashtag")],
        EntityKind::Command => vec![copy(icons::COPY, "Copy command", text, "The command")],
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_opens_as_a_file_of_its_language() {
        assert_eq!(ending("Rust"), "rs");
        assert_eq!(ending("c++"), "cpp");
        assert_eq!(ending("go"), "go");
        assert_eq!(ending("../x"), "x");
        assert_eq!(ending(""), "txt");
    }
}
