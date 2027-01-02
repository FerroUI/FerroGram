//! What a press on a link, a name, a command or a piece of code in a text does.

use crate::common::*;
use ferrogram_client::AppPage;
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

/// Opens the part of the application that a link names.
pub fn open_page(page: AppPage) {
    let ui = ui();
    match page {
        AppPage::Settings(path) if path == "saved-messages" => ui.open_peer(PeerId::user(client().me())),
        AppPage::Settings(path) => {
            ui.push_left(LeftPage::Settings(Section::Main));
            let section = section_of(&path);
            if section != Section::Main {
                ui.push_left(LeftPage::Settings(section));
            }
        }
        AppPage::Contacts => ui.push_left(LeftPage::Contacts),
        AppPage::NewGroup => ui.push_left(LeftPage::NewGroup),
        AppPage::NewChannel => ui.push_left(LeftPage::NewChannel { broadcast: true }),
        AppPage::Search => crate::shell::search_everywhere(),
    }
}

/// The page of the settings that a link names, or the one it is nearest to.
fn section_of(path: &str) -> Section {
    let (first, second) = path.split_once('/').unwrap_or((path, ""));
    let second = second.split('/').next().unwrap_or_default();
    match (first, second) {
        ("edit", "log-out" | "add-account") => Section::Main,
        ("edit" | "edit_profile" | "change_number" | "profile-photo" | "profile-color", _) => Section::Profile,
        ("notifications", _) => Section::Notifications,
        ("password", _) | ("privacy", "2sv") => Section::Password,
        ("privacy", "passcode") => Section::Passcode,
        ("privacy", "blocked") => Section::Blocked,
        ("privacy", "active-websites") => Section::Sites,
        ("privacy" | "auto_delete" | "phone_privacy" | "login_email", _) => Section::Privacy,
        ("devices", _) => Section::Sessions,
        ("data" | "chat", _) => Section::Data,
        ("appearance", "stickers-and-emoji") => Section::Stickers,
        ("appearance" | "theme" | "themes" | "power-saving", _) => Section::Appearance,
        ("folders", _) => Section::Folders,
        ("language", _) => Section::Language,
        ("faq" | "features" | "ask-question" | "privacy-policy", _) => Section::About,
        _ => Section::Main,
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
    let can_send = client().store.borrow().chats.get(&key.peer).is_some_and(|chat| chat.can_send_in(key));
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

    #[test]
    fn a_link_to_the_settings_opens_the_nearest_page() {
        assert_eq!(Section::Main, section_of(""));
        assert_eq!(Section::Password, section_of("privacy/2sv/change"));
        assert_eq!(Section::Privacy, section_of("privacy/last-seen"));
        assert_eq!(Section::Stickers, section_of("appearance/stickers-and-emoji/archived"));
        assert_eq!(Section::Main, section_of("stars/top-up"));
    }
}
