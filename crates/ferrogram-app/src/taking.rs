//! Files from other applications: pasted, or dropped on a chat.
//!
//! They come through the clipboard and the drag and drop of the system, the same way in every window
//! and in the browser. Where nothing can take them, the pointer says so.

use crate::common::*;
use crate::composer;
use ferrogram_client::host::{mime_of, PickedFile};
use ferroui_base::ferro_thread_local;
use ferroui_base::input::{
    AsyncDataTransferExtensions, DataFormat, DataTransferExtensions, DragDrop, DragDropEffects, DragEventArgs,
};
use ferroui_base::interactivity::{IRoutedEventArgs, Interactive, RoutedEvent, RoutingStrategies};
use ferroui_base::media::imaging::{Bitmap, IBitmap, PngBitmapEncoderOptions};
use ferroui_base::platform::storage::IStorageItem;
use ferroui_base::threading::Dispatcher;
use ferroui_controls::{PastingFromClipboardEventArgs, TopLevel};
use std::cell::Cell;
use std::io::Read;
use std::time::Duration;

/// How long files rest on a chat of the list until it opens.
const REST: Duration = Duration::from_millis(700);
/// Going from one part of a chat to the next is no way out of it.
const LEFT: Duration = Duration::from_millis(120);

/// Files are held over a chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    pub thread: ThreadKey,
    /// Over the place that sends them as they are.
    pub as_files: bool,
    /// Whether they can also go as photos and videos.
    pub visual: bool,
}

ferro_thread_local! {
    /// The chat of the list under the files, with a number for the time they rest there.
    static RESTS: Cell<Option<(PeerId, u32)>> = const { Cell::new(None) };
    /// Grows whenever files move over the window.
    static MOVES: Cell<u32> = const { Cell::new(0) };
}

// ---- The window ------------------------------------------------------------------------------

/// Listens in the window that shows the chats.
pub fn follow(window: &Ref<TopLevel>) {
    DragDrop::set_allow_drop(window, true);
    let routes = RoutingStrategies::DIRECT | RoutingStrategies::BUBBLE;
    let over = |_: &Interactive, e: &DragEventArgs| {
        MOVES.set(MOVES.get() + 1);
        if e.handled() || !carries_files(e) {
            return;
        }
        // No chat is below them: only the dialog that sends files takes more.
        rest_ends();
        ui().held.set_if_changed(None);
        e.set_drag_effects(if sending().is_some() { DragDropEffects::COPY } else { DragDropEffects::NONE });
        e.set_handled(true);
    };
    // Also of what a chat has taken.
    for event in comes() {
        let _ = window.add_handler_with(event, over, routes, true);
    }
    let _ = DragDrop::add_drag_leave_handler(window, |_, _| {
        let moves = MOVES.get();
        ferrogram_client::host::after(LEFT, move || {
            if MOVES.get() == moves {
                rest_ends();
                ui().held.set_if_changed(None);
            }
        });
    });
    let dropped = |_: &Interactive, e: &DragEventArgs| {
        rest_ends();
        ui().held.set_if_changed(None);
        if e.handled() || !carries_files(e) {
            return;
        }
        e.set_handled(true);
        if sending().is_some() {
            read(e.data_transfer().try_get_files().unwrap_or_default(), |files| ui().adding.update(|adding| adding.extend(files)));
        }
    };
    let _ = window.add_handler_with(DragDrop::drop_event(), dropped, routes, true);
    TextBox::pasting_from_clipboard_event().add_class_handler_untyped(TextBox::TYPE, |_, e| pasting(e), routes, false).detach();
}

/// Files come over an element, or move there. The system tells the first of them only as the one.
fn comes() -> [&'static RoutedEvent<DragEventArgs>; 2] {
    [DragDrop::drag_enter_event(), DragDrop::drag_over_event()]
}

fn carries_files(e: &DragEventArgs) -> bool {
    e.data_transfer().contains(&DataFormat::file())
}

/// The chat whose files are chosen in the dialog that sends them.
fn sending() -> Option<ThreadKey> {
    ui().dialog.with_untracked(|dialog| match dialog {
        Some(Dialog::Files { key, .. }) => Some(*key),
        _ => None,
    })
}

fn may_send(thread: ThreadKey) -> bool {
    client().store.borrow().chats.get(&thread.peer).is_some_and(|chat| chat.can_send_in(thread.topic))
}

// ---- Dropping --------------------------------------------------------------------------------

/// Takes the files that are dropped on a chat: below the middle as photos and videos, above it as they are.
pub fn takes_drops(view: &Interactive, thread: ThreadKey) {
    let over = move |view: &Interactive, e: &DragEventArgs| {
        if e.handled() || !carries_files(e) || !may_send(thread) {
            return;
        }
        rest_ends();
        let before = ui().held.get_untracked().filter(|held| held.thread == thread);
        // A browser tells what they are only when they are dropped.
        let visual = before.map_or_else(|| may_be_visual(e), |held| held.visual);
        let as_files = visual && e.get_position(view).y < view.bounds().height / 2.0;
        ui().held.set_if_changed(Some(Held { thread, as_files, visual }));
        e.set_drag_effects(DragDropEffects::COPY);
        e.set_handled(true);
    };
    for event in comes() {
        let _ = view.add_handler(event, over);
    }
    let _ = DragDrop::add_drop_handler(view, move |_, e| {
        if e.handled() || !carries_files(e) || !may_send(thread) {
            return;
        }
        let as_files = ui().held.get_untracked().is_some_and(|held| held.thread == thread && held.as_files);
        take(e, thread, as_files);
    });
}

fn take(e: &DragEventArgs, thread: ThreadKey, as_files: bool) {
    e.set_drag_effects(DragDropEffects::COPY);
    // The window hears of it as well, and lets go of what was held.
    let files = e.data_transfer().try_get_files().unwrap_or_default();
    e.set_handled(true);
    read(files, move |files| composer::take_files(thread, files, as_files));
}

fn may_be_visual(e: &DragEventArgs) -> bool {
    let files = e.data_transfer().try_get_files().unwrap_or_default();
    files.is_empty() || files.iter().any(|file| is_visual(mime_of(&file.name())))
}

fn is_visual(mime: &str) -> bool {
    mime.starts_with("image/") || mime.starts_with("video/")
}

fn rest_ends() {
    RESTS.set(None);
}

/// A chat of the list opens when files rest on it, and takes them when they are dropped there.
pub fn opens_for_files(row: &Interactive, peer: PeerId) {
    let over = move |_: &Interactive, e: &DragEventArgs| {
        if e.handled() || !carries_files(e) {
            return;
        }
        if RESTS.get().is_none_or(|(known, _)| known != peer) {
            let now = MOVES.get();
            RESTS.set(Some((peer, now)));
            ferrogram_client::host::after(REST, move || {
                if RESTS.get() == Some((peer, now)) {
                    ui().open_chat(ThreadKey::chat(peer));
                }
            });
        }
        ui().held.set_if_changed(None);
        e.set_drag_effects(if may_send(ThreadKey::chat(peer)) { DragDropEffects::COPY } else { DragDropEffects::NONE });
        e.set_handled(true);
    };
    for event in comes() {
        let _ = row.add_handler(event, over);
    }
    let _ = DragDrop::add_drop_handler(row, move |_, e| {
        let thread = ThreadKey::chat(peer);
        if e.handled() || !carries_files(e) || !may_send(thread) {
            return;
        }
        ui().open_chat(thread);
        take(e, thread, false);
    });
}

/// The places to drop files, over the messages of a chat.
#[component(rerender)]
pub fn DropPlaces(thread: ThreadKey) -> Element {
    let p = theme().palette();
    let held = use_memo(move || ui().held.get().filter(|held| held.thread == thread)).get();
    // What is shown stays while it fades.
    let shown = use_hook(|| Rc::new(Cell::new(None::<Held>)));
    if held.is_some() {
        shown.set(held);
    }
    let Some(now) = shown.get() else { return border().into_element() };
    let place = |title: &str, text: &str, icon: &'static str, chosen: bool, row: i32| {
        let ink = if chosen { p.accent } else { p.text_secondary };
        rsx! {
            Border {
                key: title,
                Grid.row: row,
                margin: 8.0,
                corner_radius: Radius::SURFACE,
                background: color(if chosen { mix(p.accent, p.surface_bg, 0.12) } else { p.surface_bg }),
                border_brush: color(if chosen { p.accent } else { p.divider }),
                border_thickness: 2.0,
                StackPanel {
                    spacing: 6.0,
                    margin: 16.0,
                    horizontal_alignment: HorizontalAlignment::Center,
                    vertical_alignment: VerticalAlignment::Center,
                    Icon { path: icon, size: 36.0, color: ink }
                    { strong(title, Font::TITLE, if chosen { p.accent } else { p.text_primary }).text_alignment(TextAlignment::Center) }
                    { line(text, Font::BODY, p.text_secondary).text_alignment(TextAlignment::Center) }
                }
            }
        }
    };
    let open = held.is_some();
    let two = now.visual;
    rsx! {
        Decorator {
            is_visible: open,
            is_hit_test_visible: false,
            with(|all| motion::comes_and_goes(all, Way::Surface)),
            Grid {
                row_definitions: if two { "*,*" } else { "*" },
                background: color(with_alpha(p.surface_bg, 0xB4)),
                if two {
                    { place("Send as files", "As they are, without compression", icons::FILE, now.as_files, 0) }
                }
                { match two {
                    true => place("Send as photos or videos", "The quick way", icons::PICTURE, !now.as_files, 1),
                    false => place("Send as files", "Drop them here", icons::FILE, true, 0),
                } }
            }
        }
    }
}

// ---- Pasting ---------------------------------------------------------------------------------

/// Before a text is pasted into the input of a chat, its clipboard is asked for files and pictures.
fn pasting(e: &dyn IRoutedEventArgs) {
    if e.handled() {
        return;
    }
    let Some(clipboard) = e.downcast_ref::<PastingFromClipboardEventArgs>().and_then(PastingFromClipboardEventArgs::clipboard) else { return };
    let Some(input) = e.source().and_then(|source| source.downcast::<TextBox>().ok()) else { return };
    let dialog = ui().dialog.with_untracked(Option::is_some);
    let chat = match (sending(), composer::thread_of(&input)) {
        (Some(_), _) => None,
        (None, Some(thread)) if !dialog && may_send(thread) => Some(thread),
        _ => return,
    };
    e.set_handled(true);
    // Asked for while the key is down: a browser gives it only then without a question.
    let data = clipboard.try_get_data_async();
    drop(Dispatcher::ui_thread().start_local(async move {
        // What the system does not give is not pasted.
        let Ok(Some(data)) = data.await else { return };
        let text = data.try_get_text_async().await.ok().flatten().unwrap_or_default();
        let files = data.try_get_files_async().await.ok().flatten().unwrap_or_default();
        let bitmap = if files.is_empty() && text.is_empty() { data.try_get_bitmap_async().await.ok().flatten() } else { None };
        let taken = move |files: Vec<PickedFile>| match chat {
            Some(thread) => composer::take_files(thread, files, false),
            None => ui().adding.update(|adding| adding.extend(files)),
        };
        if let Some(picture) = bitmap.and_then(|bitmap| png(&bitmap)) {
            host().measure(vec![picture], Box::new(taken));
        } else if files.is_empty() || is_only_a_copy(&files, &text) {
            input.set_selected_text(Some(&text).filter(|text| !text.is_empty()).map(String::as_str));
        } else {
            read(files, taken);
        }
        data.dispose();
    }));
}

/// A table or a text with colours comes with a picture of itself, which nobody meant.
fn is_only_a_copy(files: &[Rc<dyn IStorageItem>], text: &str) -> bool {
    let [file] = files else { return false };
    let name = file.name();
    !text.trim().is_empty() && text.trim() != name && name == "image.png" && file.try_get_local_path().is_none()
}

fn png(bitmap: &Bitmap) -> Option<PickedFile> {
    let mut bytes = Vec::new();
    IBitmap::save(bitmap, &mut bytes, &PngBitmapEncoderOptions::default().into()).ok()?;
    Some(file("image.png".into(), bytes))
}

// ---- Reading ---------------------------------------------------------------------------------

fn file(name: String, bytes: Vec<u8>) -> PickedFile {
    PickedFile { mime: mime_of(&name).into(), name, bytes: bytes.into(), width: 0, height: 0, duration: 0.0 }
}

/// Reads files that another application gave, and tells what cannot be sent.
fn read(items: Vec<Rc<dyn IStorageItem>>, done: impl FnOnce(Vec<PickedFile>) + 'static) {
    drop(Dispatcher::ui_thread().start_local(async move {
        let mut files = Vec::new();
        for item in items {
            let name = item.name();
            let Some(found) = item.clone().as_storage_file() else {
                client().complain(format!("{name} is a folder. Only files can be sent."));
                continue;
            };
            let size = item.get_basic_properties_async().await.size();
            if size.zip(host().largest_file()).is_some_and(|(size, most)| size > most) {
                client().complain(format!("{name} is too large to be sent from a browser."));
                continue;
            }
            let mut bytes = Vec::new();
            match found.open_read_async().await.and_then(|mut stream| stream.read_to_end(&mut bytes)) {
                Ok(_) => files.push(file(name, bytes)),
                Err(error) => client().complain(format!("{name} could not be read: {error}")),
            }
        }
        if !files.is_empty() {
            host().measure(files, Box::new(done));
        }
    }));
}
