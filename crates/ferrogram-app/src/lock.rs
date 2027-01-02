//! The passcode: the page that hides the chats until it is entered, and its settings.

use crate::common::*;
use ferrogram_client::{LOCK_AFTER, SHORTEST_PASSCODE};
use ferroui_base::input::InputElement;
use ferroui_base::interactivity::RoutingStrategies;
use ferroui_controls::TopLevel;
use std::time::Duration;

/// Notes that somebody is there, so that the application does not lock itself.
pub fn follow_hands(window: &Ref<TopLevel>) {
    let routes = RoutingStrategies::TUNNEL;
    let _ = window.add_handler_with(InputElement::pointer_pressed_event(), |_, _| client().touched(), routes, true);
    let _ = window.add_handler_with(InputElement::pointer_moved_event(), |_, _| client().touched(), routes, true);
    let _ = window.add_handler_with(InputElement::pointer_wheel_changed_event(), |_, _| client().touched(), routes, true);
    let _ = window.add_handler_with(InputElement::key_down_event(), |_, _| client().touched(), routes, true);
}

/// Closes what would go on over the chats or play behind the lock.
pub fn clear_up() {
    let ui = ui();
    crate::widgets::close_menu();
    ui.menu.set_if_changed(false);
    if ui.story.with_untracked(Option::is_some) {
        ui.close_story();
    }
    if ui.viewing.with_untracked(Option::is_some) {
        ui.close_viewer();
    }
}

/// How the time until the application locks itself is called.
fn named(minutes: u32) -> String {
    match minutes {
        0 => "Never".into(),
        1 => "1 minute".into(),
        60 => "1 hour".into(),
        minutes if minutes % 60 == 0 => format!("{} hours", minutes / 60),
        minutes => format!("{minutes} minutes"),
    }
}

/// Counts a wait down, second after second. After it the mistake is forgiven.
fn count_down(left: Signal<i64>, wrong: Signal<bool>) {
    left.set_if_changed(client().try_later());
    if left.get_untracked() > 0 {
        ferrogram_client::host::after(Duration::from_millis(500), move || {
            if left.is_alive() {
                count_down(left, wrong);
                if left.get_untracked() == 0 {
                    wrong.set(false);
                }
            }
        });
    }
}

const FORGOTTEN: &str = "Your accounts will be removed from this device, and you can sign in again. Your messages stay on Telegram. End the old sessions afterwards in Settings > Devices.";

/// What covers the window while the application is locked.
#[component(rerender)]
pub fn LockPage() -> Element {
    let theme = theme();
    let p = theme.palette();
    let phone = ui().is_phone();
    let passcode = use_signal(String::new);
    let wrong = use_signal(|| false);
    let busy = use_signal(|| false);
    let left = use_signal(|| 0_i64);
    use_hook(move || count_down(left, wrong));
    let mistake: NodeRef<Border> = use_hook(NodeRef::new);
    let go = act(move || {
        if busy.get_untracked() || passcode.with_untracked(String::is_empty) {
            return;
        }
        busy.set(true);
        // The check takes a moment on purpose. The button shows that before it begins.
        ferrogram_client::host::after(Duration::from_millis(30), move || {
            if !busy.is_alive() {
                return;
            }
            let given = passcode.get_untracked();
            busy.set(false);
            passcode.set(String::new());
            // What is right takes this page away: nothing of it is used afterwards.
            if client().unlock(&given) {
                return;
            }
            wrong.set(true);
            count_down(left, wrong);
            if let Some(mistake) = mistake.get() {
                motion::shakes(&mistake);
            }
            crate::system::feel(ferroui_controls::HapticFeedbackType::Reject);
        });
    });
    let wait = left.get();
    let text = match (wait, wrong.get()) {
        (1.., _) => format!("Too many wrong passcodes. Try again in {}.", time::duration(wait as f64)),
        (_, true) => "That is not the passcode.".to_string(),
        _ => String::new(),
    };
    // The question is asked here: the dialogs are behind the lock.
    let forgotten = use_signal(|| false);
    let asks = forgotten.get();
    // The input is made again when the question is taken back, and has the keys from the start.
    let round = use_signal(|| 0_i64);
    let has_text = !text.is_empty();
    let complete = wait == 0 && passcode.with(|passcode| !passcode.is_empty());
    rsx! {
        Grid {
            with(|page| motion::comes_and_goes(page, Way::Fade)),
            if phone {
                Border { background: color(p.surface_elevated) }
            } else {
                ferrogram_controls::Wallpaper { theme, sparse: true }
            }
            ScrollViewer {
                horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                Border {
                    width: if phone { f64::NAN } else { 380.0 },
                    margin: if phone { 0.0 } else { 24.0 },
                    padding: (if phone { 22.0 } else { 34.0 }, 32.0),
                    vertical_alignment: VerticalAlignment::Center,
                    background: color(p.surface_elevated),
                    border_brush: color(p.border_subtle),
                    border_thickness: if phone { 0.0 } else { 1.0 },
                    corner_radius: if phone { 0.0 } else { 18.0 },
                    box_shadow: shadow(0.0, 18.0, 50.0, color(if phone { 0 } else { 0x30000000 })),
                    StackPanel {
                        spacing: 14.0,
                        Border {
                            width: 64.0,
                            height: 64.0,
                            corner_radius: 32.0,
                            background: color(p.accent_subtle),
                            horizontal_alignment: HorizontalAlignment::Center,
                            Icon { path: icons::LOCK, size: 30.0, color: p.accent_light }
                        }
                        StackPanel {
                            spacing: 6.0,
                            { strong(if asks { "Forgot the passcode?" } else { "FerroGram is locked" }, Font::HEADING, p.text_primary).horizontal_alignment(HorizontalAlignment::Center) }
                            { words(if asks { FORGOTTEN } else { "Enter your passcode to see your chats." }, Font::BODY, p.text_secondary).text_alignment(TextAlignment::Center) }
                        }
                        StackPanel {
                            is_visible: asks,
                            spacing: 8.0,
                            WordButton { text: "Remove accounts", look: "danger", wide: true, press: act(|| client().forget_all()) }
                            WordButton { text: "Back", look: "soft", wide: true, press: act(move || { forgotten.set(false); round.update(|round| *round += 1); }) }
                        }
                        StackPanel {
                            is_visible: !asks,
                            spacing: 14.0,
                            Field { key: round.get(), value: passcode, hint: "Passcode", secret: true, focus: true, enter: Some(go.clone()) }
                            Border {
                                node_ref(mistake),
                                is_visible: has_text,
                                padding: (12.0, 9.0),
                                corner_radius: Radius::CONTROL,
                                background: color(with_alpha(p.danger, 0x22)),
                                { words(text, Font::BODY - 0.5, p.danger).text_alignment(TextAlignment::Center) }
                            }
                            WordButton { text: "Unlock", wide: true, enabled: complete, busy: busy.get(), press: go }
                            Decorator {
                                horizontal_alignment: HorizontalAlignment::Center,
                                WordButton { text: "Forgot the passcode?", look: "link", press: act(move || forgotten.set(true)) }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// What a floating window shows in place of its document while the application is locked.
pub fn veiled(view: Element) -> Element {
    let locked = || client().is_locked();
    rsx! {
        Grid {
            Decorator { is_visible: move || !locked(), { view } }
            Border {
                is_visible: locked,
                background: move || color(ui().theme.get().palette().window_bg),
                Decorator {
                    horizontal_alignment: HorizontalAlignment::Center,
                    vertical_alignment: VerticalAlignment::Center,
                    Icon { path: icons::LOCK, size: 34.0, color: 0xFF8A97A6 }
                }
            }
        }
    }
}

fn back() -> Option<Act> {
    Some(act(|| ui().pop_left()))
}

/// The settings of the passcode. What is there is changed only by who knows it.
#[component(rerender)]
pub fn PasscodePage() -> Element {
    let known = use_signal(|| false);
    let has = client().has_passcode();
    let again = use_signal(|| false);
    rsx! {
        Page {
            title: "Passcode",
            back: back(),
            if !has {
                NewPasscode { key: "new", done: act(move || known.set(true)) }
            } else if !known.get() {
                AskPasscode { key: "ask", known }
            } else if again.get() {
                NewPasscode { key: "another", done: act(move || again.set(false)) }
            } else {
                Passcode { key: "set", again }
            }
        }
    }
}

#[component(rerender, always)]
fn NewPasscode(done: Act) -> Element {
    let p = theme().palette();
    let (first, second) = (use_signal(String::new), use_signal(String::new));
    let error = use_signal(String::new);
    let save = act(move || {
        let new = first.get_untracked();
        if new.chars().count() < SHORTEST_PASSCODE {
            return error.set(format!("Use at least {SHORTEST_PASSCODE} characters."));
        }
        if new != second.get_untracked() {
            return error.set("The two entries are not the same.".into());
        }
        client().set_passcode(&new);
        client().say("The passcode is set.");
        done();
    });
    let problem = error.get();
    rsx! {
        StackPanel {
            spacing: 14.0,
            { words("A passcode hides your chats on this device. It is asked for when FerroGram starts, when you lock it and when nobody used it for a while.", Font::BODY, p.text_secondary) }
            Field { value: first, label: "New passcode", kind: Some(Asked::NewPassword), secret: true, focus: true }
            Field { value: second, label: "New passcode again", kind: Some(Asked::NewPassword), secret: true, enter: Some(save.clone()) }
            if !problem.is_empty() {
                { words(problem, Font::BODY - 0.5, p.danger) }
            }
            WordButton { text: "Set the passcode", wide: true, enabled: first.with(|first| !first.is_empty()) && second.with(|second| !second.is_empty()), press: save }
            { words("Longer is safer, and letters count too. The passcode is not your Telegram password and is known only here. If you forget it, you have to sign in again.", Font::CAPTION, p.text_secondary) }
        }
    }
}

#[component(rerender)]
fn AskPasscode(known: Signal<bool>) -> Element {
    let p = theme().palette();
    let passcode = use_signal(String::new);
    let wrong = use_signal(|| false);
    let go = act(move || {
        let right = client().is_passcode(&passcode.get_untracked());
        wrong.set(!right);
        passcode.set(String::new());
        if right {
            known.set(true);
        }
    });
    rsx! {
        StackPanel {
            spacing: 14.0,
            { words("Enter your passcode to change it.", Font::BODY, p.text_secondary) }
            Field { value: passcode, label: "Passcode", secret: true, focus: true, enter: Some(go.clone()) }
            if wrong.get() {
                { words("That is not the passcode.", Font::BODY - 0.5, p.danger) }
            }
            WordButton { text: "Continue", wide: true, enabled: passcode.with(|passcode| !passcode.is_empty()), press: go }
        }
    }
}

#[component(rerender)]
fn Passcode(again: Signal<bool>) -> Element {
    let now = client().lock_after();
    let rows: Vec<Element> = LOCK_AFTER
        .into_iter()
        .map(|minutes| {
            rsx! { ChoiceRow { key: minutes as i64, title: named(minutes), chosen: now == minutes, press: act(move || client().set_lock_after(minutes)) } }
        })
        .collect();
    let off = act(|| {
        ui().ask("Turn the passcode off?", "Everybody who uses this device can read your chats then.", "Turn off", true, || {
            client().remove_passcode();
            client().say("The passcode is off.");
        });
    });
    rsx! {
        StackPanel {
            Card {
                StackPanel {
                    LinkRow { icon: icons::LOCK, title: "Lock now", press: act(|| client().lock()) }
                    LinkRow { icon: icons::EDIT, title: "Change the passcode", leads: true, press: act(move || again.set(true)) }
                }
            }
            Card {
                title: "Lock by itself when nobody uses it for",
                note: "While it is locked, notifications tell neither who wrote nor what. Photos and files that were already opened stay in the cache of this device.",
                StackPanel { { in_order(rows) } }
            }
            Card { LinkRow { icon: icons::TRASH, title: "Turn the passcode off", danger: true, press: off } }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_times_have_names() {
        let names: Vec<String> = LOCK_AFTER.into_iter().map(named).collect();
        assert_eq!(names, ["1 minute", "5 minutes", "1 hour", "5 hours", "Never"]);
    }
}
