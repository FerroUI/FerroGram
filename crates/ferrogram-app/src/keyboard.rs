//! The on-screen keyboard: for a window without keys, and for who likes to write this way.
//!
//! It types into the text box that has the focus and never takes the focus itself. It is made
//! when it opens for the first time, so who does not use it has nothing of it in memory. What it
//! could learn or remember, such as words and the clipboard, it does not keep.

use crate::common::*;
use crate::ui::PHONE;
use ferroboard_controls::input::ScreenKeyboardInput;
use ferroboard_controls::themes::KeyboardTheme;
use ferroboard_controls::OnScreenKeyboard;
use ferroboard_core::editor::EnterAction;
use ferroboard_core::engine::KeyboardEngine;
use ferroboard_core::settings::KeyboardSettings;
use ferroui_base::ferro_thread_local;
use ferroui_base::input::text_input::{TextInputOptions, TextInputReturnKeyType};
use ferroui_base::data::model::INotifyPropertyChanged;
use ferroui_base::input::{InputElement, Key, KeyEventArgs};
use ferroui_base::interactivity::{RoutedEventArgs, RoutingStrategies};
use ferroui_base::threading::{Dispatcher, DispatcherPriority};
use ferroui_base::{Ref, Visual};
use ferroui_controls::{Grid, TopLevel};
use ferrogram_client::host::host;
use ferrogram_theme::{Palette, Theme};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

/// The keyboard and how it is set.
struct Keyboard {
    keys: Ref<OnScreenKeyboard>,
    settings: Rc<KeyboardSettings>,
}

ferro_thread_local! {
    static KEYBOARD: RefCell<Option<Rc<Keyboard>>> = const { RefCell::new(None) };
    /// The text box it writes into.
    static TARGET: RefCell<Option<ferroui_base::WeakRef<Visual>>> = const { RefCell::new(None) };
}

fn is_on() -> bool {
    client().settings.with_untracked(|settings| settings.keyboard)
}

/// The keyboard, which is made now when it was not there.
fn keyboard() -> Option<Rc<Keyboard>> {
    if let Some(known) = KEYBOARD.with(|keyboard| keyboard.borrow().clone()) {
        return Some(known);
    }
    let made = Rc::new(make()?);
    KEYBOARD.with(|keyboard| *keyboard.borrow_mut() = Some(made.clone()));
    Some(made)
}

fn make() -> Option<Keyboard> {
    ferroboard_controls::register_types();
    let kept = client().settings.with_untracked(|settings| settings.keyboard_look.clone());
    let settings = Rc::new(KeyboardSettings::from_json(&kept).unwrap_or_default());
    settings.set_learn_words(false);
    settings.set_clipboard_history_enabled(false);
    settings.set_clipboard_suggestion(false);
    let engine = KeyboardEngine::new(Some(settings.clone()), None, None).ok()?;
    let keys = OnScreenKeyboard::new(Some(engine)).ok()?;
    keys.set_auto_attach(false);
    let look = Rc::downgrade(&settings);
    settings.property_changed().add(Rc::new(move |_| {
        let Some(json) = look.upgrade().and_then(|settings| settings.to_json().ok()) else { return };
        client().set(|settings| settings.keyboard_look = json);
        ui().keys_look.update(|count| *count += 1);
    }));
    keys.hide_requested().add(Rc::new(|_| close()));
    keys.settings_requested().add(Rc::new(|_| {
        if ui().is_phone() {
            close();
        }
        ui().push_left(LeftPage::Settings(Section::Keyboard));
    }));
    keys.voice_input_requested().add(Rc::new(|_| {
        if let Some(thread) = untrack(|| ui().current()) {
            crate::composer::record_in(thread, "start");
        }
    }));
    keys.enter_action_requested().add(Rc::new(|e| {
        // What Enter does is decided where the keys of a real keyboard are looked at.
        if let Some(input) = e.element().and_then(|element| element.downcast::<InputElement>().ok()) {
            press_enter(&input);
            e.set_handled(true);
        }
    }));
    Some(Keyboard { keys, settings })
}

fn press_enter(input: &InputElement) {
    for event in [InputElement::key_down_event(), InputElement::key_up_event()] {
        let mut press = KeyEventArgs::new();
        press.key = Key::Enter;
        press.set_routed_event(Some(event));
        input.raise_event(&press);
    }
}

/// Whether the Enter of the keyboard sends what is in `input`, or starts a line.
pub fn enter_sends(input: &Ref<ferroui_controls::TextBox>, sends: bool) {
    TextInputOptions::set_return_key_type(input, if sends { TextInputReturnKeyType::Send } else { TextInputReturnKeyType::Return });
    if is_on() {
        let action = if sends { EnterAction::Send } else { EnterAction::NewLine };
        ScreenKeyboardInput::set_enter_action(input, Some(Rc::new(action)));
    }
}

// ---- Opening and closing --------------------------------------------------------------------

/// The keyboard opens for every text box in `root` that gets the focus, or is pressed again after
/// the keyboard was closed. It closes when something else has the focus.
pub fn follow_focus(root: &Ref<Grid>) {
    root.got_focus(|_, e| {
        if let Some(input) = written_in(e).filter(|_| is_on()) {
            open_for(&input);
        }
    });
    root.lost_focus(|_, _| {
        if ui().keys_open.get_untracked() {
            Dispatcher::current_dispatcher().post_local(close_when_left, DispatcherPriority::NORMAL);
        }
    });
    let _ = root.add_handler_with(
        InputElement::pointer_pressed_event(),
        |_, e| {
            if !is_on() || ui().keys_open.get_untracked() {
                return;
            }
            let pressed = e.source().and_then(|source| source.downcast::<Visual>().ok());
            let input = pressed.and_then(|pressed| {
                std::iter::successors(Some(pressed), |visual| visual.visual_parent()).find(|visual| OnScreenKeyboard::is_text_input(Some(visual)))
            });
            if let Some(input) = input.filter(|input| input.downcast_ref::<InputElement>().is_some_and(InputElement::is_focused)) {
                open_for(&input);
            }
        },
        RoutingStrategies::BUBBLE,
        true,
    );
}

/// The input an event comes from.
pub fn written_in(e: &RoutedEventArgs) -> Option<Ref<Visual>> {
    let source = e.source().and_then(|source| source.downcast::<Visual>().ok())?;
    OnScreenKeyboard::is_text_input(Some(&source)).then_some(source)
}

fn open_for(input: &Ref<Visual>) {
    let Some(keyboard) = keyboard() else { return };
    host().keep_system_keyboard(true);
    TARGET.with(|target| *target.borrow_mut() = Some(input.downgrade()));
    if keyboard.keys.attach_to(Some(input.clone())).is_ok() {
        ui().keys_open.set_if_changed(true);
    }
}

fn close() {
    ui().keys_open.set_if_changed(false);
}

/// The focus went on: to another text box, or away from writing.
fn close_when_left() {
    let Some(target) = TARGET.with(|target| target.borrow().as_ref().and_then(|target| target.upgrade())) else { return close() };
    let focused = TopLevel::get_top_level(Some(&target)).and_then(|window| window.focus_manager().get_focused_element());
    let writes = focused.is_some_and(|focused| OnScreenKeyboard::is_text_input(Some(&focused.upcast::<Visual>())));
    if !writes {
        if let Some(keyboard) = KEYBOARD.with(|keyboard| keyboard.borrow().clone()) {
            let _ = keyboard.keys.detach();
        }
        close();
    }
}

// ---- How it is set --------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Switch {
    Numbers,
    Floats,
    Split,
    Preview,
    Suggestions,
    Corrections,
    Capitals,
    Glide,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Language {
    pub id: String,
    pub name: String,
    /// The order of the letters, such as QWERTZ, where that says more than the name.
    pub layout: String,
    pub chosen: bool,
}

/// What the settings show.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    on: Vec<Switch>,
    pub size: f64,
    pub languages: Vec<Language>,
}

impl Look {
    pub fn has(&self, switch: Switch) -> bool {
        self.on.contains(&switch)
    }
}

pub fn look() -> Option<Look> {
    ui().keys_look.get();
    let keyboard = keyboard()?;
    let s = &keyboard.settings;
    let all = [
        (Switch::Numbers, s.number_row()),
        (Switch::Floats, s.floating()),
        (Switch::Split, s.split_keyboard()),
        (Switch::Preview, s.show_key_preview()),
        (Switch::Suggestions, s.show_suggestions()),
        (Switch::Corrections, s.auto_correct()),
        (Switch::Capitals, s.auto_capitalization()),
        (Switch::Glide, s.glide_typing()),
    ];
    let chosen: Vec<String> = s.subtypes().borrow().iter().flatten().cloned().collect();
    let mut languages: Vec<Language> = keyboard
        .keys
        .engine()
        .resources()
        .subtype_presets()
        .iter()
        .filter_map(|preset| {
            let id = preset.id().to_utf8().ok()?;
            let name = KeyboardEngine::get_subtype_display_name(preset).ok()?.to_utf8().ok()?;
            let layout = id.split_once('/').map(|(_, layout)| layout.replace('_', " ").to_uppercase()).unwrap_or_default();
            Some(Language { chosen: chosen.contains(&id), id, name, layout })
        })
        .collect();
    languages.sort_by(|a, b| (!a.chosen, &a.name).cmp(&(!b.chosen, &b.name)));
    languages.dedup_by(|a, b| a.id == b.id);
    Some(Look { on: all.into_iter().filter(|(_, on)| *on).map(|(switch, _)| switch).collect(), size: s.height_scale(), languages })
}

pub fn turn(switch: Switch, on: bool) {
    let Some(keyboard) = keyboard() else { return };
    let s = &keyboard.settings;
    match switch {
        Switch::Numbers => s.set_number_row(on),
        Switch::Floats => s.set_floating(on),
        Switch::Split => s.set_split_keyboard(on),
        Switch::Preview => s.set_show_key_preview(on),
        Switch::Suggestions => s.set_show_suggestions(on),
        Switch::Corrections => s.set_auto_correct(on),
        Switch::Capitals => s.set_auto_capitalization(on),
        Switch::Glide => s.set_glide_typing(on),
    }
}

pub fn set_size(size: f64) {
    if let Some(keyboard) = keyboard().filter(|keyboard| (keyboard.settings.height_scale() - size).abs() > 0.001) {
        keyboard.settings.set_height_scale(size);
    }
}

/// Adds a language or takes it away. One stays.
pub fn turn_language(id: &str) {
    let Some(keyboard) = keyboard() else { return };
    let next = with_or_without(&keyboard.settings.subtypes().borrow(), id);
    keyboard.settings.set_subtypes(Some(Rc::new(RefCell::new(next))));
}

fn with_or_without(chosen: &[Option<String>], id: &str) -> Vec<Option<String>> {
    let mut next: Vec<Option<String>> = chosen.iter().filter(|known| known.is_some()).cloned().collect();
    match next.iter().position(|known| known.as_deref() == Some(id)) {
        Some(at) if next.len() > 1 => {
            next.remove(at);
        }
        Some(_) => {}
        None => next.push(Some(id.to_string())),
    }
    next
}

/// The colours of the app on the keys.
fn colors(theme: Theme) -> Arc<KeyboardTheme> {
    let (p, c) = (theme.palette(), Palette::color);
    let t = KeyboardTheme::new();
    t.set_id(Some("ferrogram".into()));
    t.set_name(Some("FerroGram".into()));
    t.set_is_dark(theme.dark);
    for set in [KeyboardTheme::set_background, KeyboardTheme::set_smartbar_background, KeyboardTheme::set_panel_background, KeyboardTheme::set_one_handed_background] {
        set(&t, c(p.rail_bg));
    }
    for set in [
        KeyboardTheme::set_key_foreground,
        KeyboardTheme::set_function_key_foreground,
        KeyboardTheme::set_popup_foreground,
        KeyboardTheme::set_smartbar_foreground,
        KeyboardTheme::set_panel_foreground,
        KeyboardTheme::set_one_handed_foreground,
    ] {
        set(&t, c(p.text_primary));
    }
    t.set_key_background(c(p.surface_elevated));
    t.set_key_pressed_background(c(p.card_hover));
    t.set_key_hint_foreground(c(p.text_tertiary));
    t.set_function_key_background(c(p.card_hover));
    t.set_function_key_pressed_background(c(p.border_strong));
    t.set_accent_key_background(c(p.accent_fill));
    t.set_accent_key_pressed_background(c(p.accent_dark));
    t.set_accent_key_foreground(c(p.text_on_accent));
    t.set_space_key_foreground(c(p.text_secondary));
    t.set_caps_lock_foreground(c(p.accent));
    t.set_key_shadow_color(c(if theme.dark { 0x66000000 } else { 0x26000000 }));
    t.set_key_shadow_depth(1.0);
    t.set_key_corner_radius(Radius::CONTROL);
    t.set_popup_background(c(p.surface_elevated));
    t.set_popup_selected_background(c(p.accent_fill));
    t.set_popup_selected_foreground(c(p.text_on_accent));
    t.set_popup_border_color(c(p.border_strong));
    t.set_popup_corner_radius(Radius::SURFACE);
    t.set_suggestion_highlight_foreground(c(p.accent_light));
    t.set_divider_color(c(p.divider));
    t.set_action_button_pressed_background(c(p.card_hover));
    t.set_panel_item_background(c(p.surface_elevated));
    t.set_panel_selected_foreground(c(p.accent_light));
    t.set_glide_trail_color(c(p.accent));
    t
}

// ---- Where it is ----------------------------------------------------------------------------

/// The keyboard at the lower edge of the window, which makes room for it, or floating over it.
#[component(rerender)]
pub fn ScreenKeys() -> Element {
    let on = client().settings.with(|settings| settings.keyboard);
    let open = ui().keys_open.get() && on;
    use_effect_with(on, |on: &bool| {
        if !on {
            close();
            host().keep_system_keyboard(false);
        }
    });
    let made = use_hook(|| Rc::new(Cell::new(false)));
    made.set(made.get() || open);
    match made.get() {
        true => rsx! { Board { key: "board", open } },
        false => border().key("none").is_visible(false).into_element(),
    }
}

/// Where a floating keyboard starts is above the message that is written.
const ABOVE_THE_FIELD: f64 = 72.0;

/// How wide it is when it floats in a window of this width.
fn floating_width(window: f64) -> f64 {
    (window * 0.5).clamp(360.0, 640.0).min(window - 24.0)
}

/// The corner it floats at, within the window.
fn kept_inside(at: (f64, f64), size: (f64, f64), window: (f64, f64)) -> (f64, f64) {
    let within = |at: f64, size: f64, window: f64| at.clamp(8.0, (window - size - 8.0).max(8.0));
    (within(at.0, size.0, window.0), within(at.1, size.1, window.1))
}

#[component(rerender)]
fn Board(open: bool) -> Element {
    let theme = theme();
    let p = theme.palette();
    let window = ui().size.get();
    // Known after it was laid out for the first time.
    let tall = use_signal(|| 300.0_f64);
    let at = use_signal(|| None::<(f64, f64)>);
    let held = use_hook(|| Rc::new(Cell::new(None::<((f64, f64), (f64, f64))>)));
    ui().keys_look.get();
    let Some(keyboard) = keyboard() else { return border().is_visible(false).into_element() };
    let keys = keyboard.keys.clone();
    use_effect_with(theme, move |theme: &Theme| keys.set_theme(Some(colors(*theme))));
    let floats = keyboard.settings.floating() && window.0 >= PHONE;
    let width = floating_width(window.0);
    let size = move || (width, tall.get_untracked());
    let corner = move || {
        let size = size();
        kept_inside(at.get_untracked().unwrap_or(((window.0 - size.0) / 2.0, window.1 - size.1 - ABOVE_THE_FIELD)), size, window)
    };
    (at.get(), tall.get());
    let (x, y) = corner();
    let (pressed, moved, released) = (held.clone(), held.clone(), held);
    let keys = keyboard.keys.clone();
    rsx! {
        Border {
            on_size_changed: move |e| {
                let height = e.new_size().height;
                if height > 0.0 {
                    tall.set_if_changed(height);
                }
            },
            Grid.row: if floats { 0 } else { 1 },
            Grid.row_span: if floats { 2 } else { 1 },
            with(|board| motion::comes_and_goes(board, Way::FromBelow)),
            is_visible: open,
            width: if floats { width } else { f64::NAN },
            margin: if floats { (x, y, 0.0, 0.0) } else { (0.0, 0.0, 0.0, 0.0) },
            horizontal_alignment: if floats { HorizontalAlignment::Left } else { HorizontalAlignment::Stretch },
            vertical_alignment: if floats { VerticalAlignment::Top } else { VerticalAlignment::Stretch },
            background: color(p.rail_bg),
            border_brush: color(if floats { p.border_strong } else { p.divider }),
            border_thickness: if floats { (1.0, 1.0, 1.0, 1.0) } else { (0.0, 1.0, 0.0, 0.0) },
            corner_radius: if floats { Radius::DIALOG } else { 0.0 },
            padding: if floats { (4.0, 0.0, 4.0, 6.0) } else { (0.0, 0.0, 0.0, 0.0) },
            box_shadow: shadow(0.0, 10.0, 30.0, color(if floats { 0x40000000 } else { 0 })),
            Grid {
                row_definitions: "Auto,Auto",
                // Always there: the keyboard below must stay where it is when this comes and goes.
                Border {
                    is_visible: floats,
                    height: 20.0,
                    background: color(0),
                    cursor: ferroui_base::input::Cursor::new(ferroui_base::input::StandardCursorType::SizeAll),
                    on_pointer_pressed: move |e| {
                        let start = e.get_position(None);
                        pressed.set(Some(((start.x, start.y), corner())));
                        if let Some(handle) = e.source().and_then(|source| source.downcast::<InputElement>().ok()) {
                            e.pointer().capture(Some(&handle));
                        }
                        e.set_handled(true);
                    },
                    on_pointer_moved: move |e| {
                        if let Some((start, from)) = moved.get() {
                            let now = e.get_position(None);
                            at.set(Some(kept_inside((from.0 + now.x - start.0, from.1 + now.y - start.1), size(), window)));
                        }
                    },
                    on_pointer_released: move |e| {
                        released.set(None);
                        e.pointer().capture(None);
                    },
                    Border { width: 40.0, height: 4.0, corner_radius: 2.0, is_hit_test_visible: false, background: color(p.border_strong) }
                }
                Decorator { Grid.row: 1, with(move |holder| holder.set_child(Some(keys.clone().upcast::<ferroui_controls::Control>()))) }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_language_stays() {
        let of = |names: &[&str]| names.iter().map(|name| Some(name.to_string())).collect::<Vec<_>>();
        assert_eq!(of(&["en-US/qwerty", "pl/qwerty"]), with_or_without(&of(&["en-US/qwerty"]), "pl/qwerty"));
        assert_eq!(of(&["pl/qwerty"]), with_or_without(&of(&["en-US/qwerty", "pl/qwerty"]), "en-US/qwerty"));
        assert_eq!(of(&["pl/qwerty"]), with_or_without(&of(&["pl/qwerty"]), "pl/qwerty"));
    }

    #[test]
    fn a_floating_keyboard_stays_in_the_window() {
        let window = (1000.0, 700.0);
        assert_eq!((8.0, 8.0), kept_inside((-50.0, -50.0), (500.0, 300.0), window));
        assert_eq!((492.0, 392.0), kept_inside((900.0, 900.0), (500.0, 300.0), window));
        assert_eq!((8.0, 8.0), kept_inside((40.0, 40.0), (1200.0, 800.0), window));
        assert!(floating_width(740.0) <= 740.0 - 24.0);
    }
}
