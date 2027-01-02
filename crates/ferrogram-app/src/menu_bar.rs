//! The menu bar of macOS, and the global menu of the desktops of Linux that have one.

use crate::common::*;
use ferroui_base::input::{Key, KeyGesture, KeyModifiers};
use ferroui_base::{Ref, WeakRef};
use ferroui_controls::{
    Application, MenuItemToggleType, NativeMenu, NativeMenuItem, NativeMenuItemSeparator, SelectableTextBlock, TextBox, TopLevel, Window,
};
use ferrogram_client::host::host;
use ferrogram_client::ThemeChoice;

const COMMAND: KeyModifiers = if cfg!(target_os = "macos") { KeyModifiers::META } else { KeyModifiers::CONTROL };

fn item(text: &str, keys: Option<(Key, KeyModifiers)>, run: impl Fn() + 'static) -> Ref<NativeMenuItem> {
    let item = NativeMenuItem::with_header(text);
    item.set_gesture(keys.map(|(key, modifiers)| KeyGesture::new(key, modifiers)));
    item.click(move |_| run()).detach();
    item
}

fn menu(items: Vec<Option<Ref<NativeMenuItem>>>) -> Ref<NativeMenu> {
    let menu = NativeMenu::new();
    for item in items {
        match item {
            Some(item) => menu.add(item),
            None => menu.add(NativeMenuItemSeparator::new()),
        }
    }
    menu
}

fn with_menu(text: &str, items: Vec<Option<Ref<NativeMenuItem>>>) -> Ref<NativeMenuItem> {
    let item = NativeMenuItem::with_header(text);
    item.set_menu(Some(menu(items)));
    item
}

/// Does something with the text that has the focus.
fn with_text(window: &WeakRef<Window>, input: fn(&TextBox), block: Option<fn(&SelectableTextBlock)>) {
    let Some(window) = window.upgrade() else { return };
    let Some(focused) = window.upcast_ref::<TopLevel>().focus_manager().get_focused_element() else { return };
    if let Some(focused) = focused.downcast_ref::<TextBox>() {
        input(focused);
    } else if let (Some(focused), Some(block)) = (focused.downcast_ref::<SelectableTextBlock>(), block) {
        block(focused);
    }
}

fn settings(section: Section) {
    ui().push_left(LeftPage::Settings(section));
}

fn bigger(by: i32) {
    client().set(|settings| settings.text_size = (settings.text_size + by).clamp(12, 20));
}

/// Gives the application and its window their menus. Called once, inside the owner of the window.
pub fn install(app: &Ref<Application>, window: &Ref<Window>) {
    let about = item("About FerroGram", None, || settings(Section::About));
    let preferences = item("Settings...", Some((Key::OemComma, COMMAND)), || settings(Section::Main));
    let text = |input: fn(&TextBox), block: Option<fn(&SelectableTextBlock)>| {
        let window = window.downgrade();
        move || with_text(&window, input, block)
    };
    let shift = COMMAND | KeyModifiers::SHIFT;
    let chats = item("Chats Panel", Some((Key::D1, COMMAND)), || ui().toggle_chats());
    let details = item("Information Panel", Some((Key::D2, COMMAND)), || {
        if let Some(key) = untrack(|| ui().current()) {
            ui().toggle_info(key.peer);
        }
    });
    let dark = item("Dark Theme", None, || {
        let dark = ui().theme.get_untracked().dark;
        client().set(|settings| settings.theme = if dark { ThemeChoice::Light } else { ThemeChoice::Dark });
    });
    dark.set_toggle_type(MenuItemToggleType::CheckBox);
    let file = with_menu("File", vec![
        Some(item("New Message", Some((Key::N, COMMAND)), || ui().push_left(LeftPage::Contacts))),
        Some(item("New Group", Some((Key::N, shift)), || ui().push_left(LeftPage::NewGroup))),
        Some(item("New Channel", None, || ui().push_left(LeftPage::NewChannel { broadcast: true }))),
        None,
        Some(item("Saved Messages", Some((Key::D0, COMMAND)), || ui().open_peer(PeerId::user(client().me())))),
    ]);
    let edit = with_menu("Edit", vec![
        Some(item("Undo", Some((Key::Z, COMMAND)), text(TextBox::undo, None))),
        Some(item("Redo", Some((Key::Z, shift)), text(TextBox::redo, None))),
        None,
        Some(item("Cut", Some((Key::X, COMMAND)), text(TextBox::cut, None))),
        Some(item("Copy", Some((Key::C, COMMAND)), text(TextBox::copy, Some(SelectableTextBlock::copy)))),
        Some(item("Paste", Some((Key::V, COMMAND)), text(TextBox::paste, None))),
        Some(item("Select All", Some((Key::A, COMMAND)), text(TextBox::select_all, Some(SelectableTextBlock::select_all)))),
        None,
        Some(item("Find in Chat", Some((Key::F, COMMAND)), crate::shell::find_in_chat)),
        Some(item("Search Everywhere", Some((Key::K, COMMAND)), crate::shell::search_everywhere)),
    ]);
    let view = with_menu("View", vec![
        Some(chats.clone()),
        Some(details.clone()),
        None,
        Some(item("Larger Text", Some((Key::OemPlus, COMMAND)), || bigger(1))),
        Some(item("Smaller Text", Some((Key::OemMinus, COMMAND)), || bigger(-1))),
        None,
        Some(dark.clone()),
    ]);
    let chat = with_menu("Chat", vec![
        Some(item("Next Chat", Some((Key::Down, KeyModifiers::ALT)), || crate::shell::next_chat(1))),
        Some(item("Previous Chat", Some((Key::Up, KeyModifiers::ALT)), || crate::shell::next_chat(-1))),
    ]);
    let help = with_menu("Help", vec![
        Some(item("Questions and Answers", None, || host().open_url("https://telegram.org/faq"))),
        Some(item("FerroGram on GitHub", None, || host().open_url("https://github.com/FerroUI/FerroGram"))),
    ]);
    // What needs an account waits for one.
    let (parts, looks) = (vec![file.clone(), view.clone(), chat.clone(), preferences.clone(), about.clone()], dark);
    effect(move || {
        let signed_in = client().mode.get() != Mode::Login && !client().is_locked();
        parts.iter().for_each(|part| part.set_is_enabled(signed_in));
        looks.set_is_checked(ui().theme.get().dark);
    });
    if cfg!(target_os = "macos") {
        NativeMenu::set_menu(app, Some(menu(vec![Some(about), None, Some(preferences)])));
        NativeMenu::set_menu(window, Some(menu(vec![Some(file), Some(edit), Some(view), Some(chat), Some(help)])));
    } else {
        let more = with_menu("FerroGram", vec![Some(about), None, Some(preferences)]);
        NativeMenu::set_menu(window, Some(menu(vec![Some(more), Some(file), Some(edit), Some(view), Some(chat), Some(help)])));
    }
}
