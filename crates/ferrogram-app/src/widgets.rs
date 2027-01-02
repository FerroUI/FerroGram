//! The small parts that pages are made of.

use crate::common::*;
use ferrogram_controls::reading::{room, scaled};
use ferroui_base::input::{HoldingRoutedEventArgs, HoldingState, IPointer, InputElement, KeyboardNavigation, KeyboardNavigationMode, PointerType};
use ferroui_base::threading::{DispatcherPriority, DispatcherTimer};
use ferroui_controls::automation::AutomationProperties;
use ferroui_base::WeakRef;
use ferroui_controls::{Border, ContextMenu, Decorator, PlacementMode, TopLevel};
use std::cell::{Cell, RefCell};

/// Something to do on a press.
pub type Act = Rc<dyn Fn()>;

pub fn act(run: impl Fn() + 'static) -> Act {
    Rc::new(run)
}

/// Runs again in a component when the theme changes, and gives its palette. What is in a chat has the
/// colour of the chat.
pub fn theme() -> Theme {
    let theme = ui().theme.get();
    match use_context::<crate::backdrop::ChatTint>() {
        Some(tint) => theme.with_own(tint.0.get()),
        None => theme,
    }
}

// ---- Text -----------------------------------------------------------------------------------

/// One line of text that ends with dots when it is too long.
pub fn line(text: impl Into<String>, size: f64, argb: u32) -> El<ferroui_controls::TextBlock> {
    text_block()
        .text(text.into())
        .font_size(size)
        .foreground(color(argb))
        .text_trimming(<dyn TextTrimming>::character_ellipsis())
        .max_lines(1)
        .vertical_alignment(VerticalAlignment::Center)
}

/// One line of strong text.
pub fn strong(text: impl Into<String>, size: f64, argb: u32) -> El<ferroui_controls::TextBlock> {
    line(text, size, argb).font_weight(FontWeight::SemiBold)
}

/// Text over as many lines as it needs.
pub fn words(text: impl Into<String>, size: f64, argb: u32) -> El<ferroui_controls::TextBlock> {
    text_block()
        .text(text.into())
        .font_size(size)
        .foreground(color(argb))
        .text_wrapping(TextWrapping::Wrap)
        .line_height(move || scaled(size) * 1.45)
}

// ---- Faces ----------------------------------------------------------------------------------

/// How a peer looks. It depends on the store and on the file of the photo.
pub fn face(peer: PeerId) -> Face {
    let client = client();
    let (mut face, photo) = client.read(Part::CHATS, |store| {
        if peer == store.self_peer() {
            return (Face::of_icon(icons::BOOKMARK, 5), None);
        }
        if peer.is_user() && store.users.get(&peer.bare()).is_some_and(|user| user.is_deleted) {
            return (Face::of_icon(icons::PERSON, 5), None);
        }
        let name = store.peer_name(peer);
        if name.is_empty() {
            return (Face::of_icon(icons::PERSON, 5), None);
        }
        let face = Face {
            initials: ferrogram_core::initials(&name),
            color: store.peer_color(peer),
            icon: None,
            photo: None,
        };
        (face, store.peer_photo(peer))
    });
    if let Some(photo) = photo {
        face.photo = ready(&photo.small, 128).or_else(|| photo.tiny.as_ref().map(|tiny| PictureKey::new(tiny, 0)));
    }
    face
}

/// A file for a picture, downloaded when it is not here yet.
pub fn ready(file: &FileRef, side: u32) -> Option<PictureKey> {
    let client = client();
    client.load_file(file, None);
    client.file(file).with(|state| state.blob().map(|blob| PictureKey::new(blob, side)))
}

/// The own face with the photo or the initials instead of the bookmark.
pub fn own_face() -> Face {
    let (name, color, photo) = client().read(Part::CHATS, |store| {
        let user = store.self_user();
        (
            user.map(User::name).unwrap_or_default(),
            user.map_or(5, |user| user.color),
            user.and_then(|user| user.photo.clone()),
        )
    });
    Face {
        initials: ferrogram_core::initials(&name),
        color,
        icon: None,
        photo: photo.and_then(|photo| ready(&photo.small, 128)),
    }
}

/// The picture of a peer, with the mark of somebody who is online and the ring of new stories.
#[component(rerender)]
pub fn PeerFace(
    peer: PeerId,
    #[prop(default = 48.0)] size: f64,
    #[prop(default = false)] marks: bool,
    #[prop(default = 0)] behind: u32,
    #[prop(default = false)] own: bool,
) -> Element {
    // The user is a person here, and not the saved messages.
    let look = use_memo(move || if own && client().read(Part::CHATS, |store| store.self_peer()) == peer { own_face() } else { face(peer) });
    let online = use_memo(move || {
        marks
            && peer.is_user()
            && client().read(Part::CHATS, |store| {
                peer.bare() != store.me && store.users.get(&peer.bare()).is_some_and(|user| !user.is_bot && user.is_online(time::now()))
            })
    });
    let ring = use_memo(move || {
        if !marks {
            return Ring::None;
        }
        client().read(Part::ACCOUNT, |store| {
            // The saved messages have no stories, the user has.
            if !own && peer == store.self_peer() {
                return Ring::None;
            }
            match store.stories.iter().find(|stories| stories.peer == peer && !stories.stories.is_empty()) {
                Some(stories) if stories.all_seen() => Ring::Seen,
                Some(_) => Ring::New,
                None => Ring::None,
            }
        })
    });
    rsx! {
        Avatar { face: look.get(), size, online: online.get(), ring: ring.get(), behind, theme: theme() }
    }
}

/// Gives each element without a key its place as its key: for parts whose order does not change.
pub fn in_order(elements: Vec<Element>) -> Vec<Element> {
    elements
        .into_iter()
        .enumerate()
        .map(|(at, element)| match element.key() {
            Some(_) => element,
            None => ferroui_view::element::with_key(element, Key::from(at as i64)),
        })
        .collect()
}

// ---- Buttons --------------------------------------------------------------------------------

/// A round button with an icon.
#[component(rerender)]
pub fn IconButton(
    icon: &'static str,
    tip: &'static str,
    press: Act,
    #[prop(default = 36.0)] size: f64,
    #[prop(default = 20.0)] glyph_size: f64,
    #[prop(default = 0)] tint: u32,
    #[prop(default = false)] active: bool,
    #[prop(default = true)] enabled: bool,
) -> Element {
    let p = theme().palette();
    let tint = match (active, tint) {
        (true, _) => p.accent,
        (false, 0) => p.text_secondary,
        (false, tint) => tint,
    };
    let mark: NodeRef<Decorator> = use_hook(NodeRef::new);
    let last = use_hook(|| Rc::new(Cell::new(icon)));
    if last.replace(icon) != icon {
        if let Some(mark) = mark.get() {
            motion::changes(&mark);
        }
    }
    let mut button = button()
        .class("plain")
        .width(size)
        .height(size)
        .min_width(0.0)
        .min_height(0.0)
        .corner_radius(size / 2.0)
        .is_enabled(enabled)
        .vertical_alignment(VerticalAlignment::Center)
        .on_click(move |_| press())
        .child(rsx! { Decorator { node_ref(mark), Icon { path: icon, size: glyph_size, color: tint } } });
    if !tip.is_empty() {
        button = button
            .tool_tip_tip(tip)
            .set(AutomationProperties::name_property(), tip.to_string());
    }
    button.into_element()
}

/// A button with a word, in one of the styles of the theme.
#[component(rerender)]
pub fn WordButton(
    text: String,
    press: Act,
    #[prop(default = "main")] look: &'static str,
    #[prop(default = "")] icon: &'static str,
    #[prop(default = true)] enabled: bool,
    #[prop(default = false)] wide: bool,
    #[prop(default = false)] busy: bool,
) -> Element {
    let p = theme().palette();
    let ink = match look {
        "main" => p.text_on_accent,
        "danger" => p.danger,
        _ => p.accent_light,
    };
    rsx! {
        Button {
            class: look,
            is_enabled: enabled && !busy,
            horizontal_alignment: if wide { HorizontalAlignment::Stretch } else { HorizontalAlignment::Left },
            on_click: move |_| press(),
            StackPanel {
                orientation: Orientation::Horizontal,
                spacing: 8.0,
                horizontal_alignment: HorizontalAlignment::Center,
                if busy {
                    Spinner { size: 16.0, tint: ink }
                } else if !icon.is_empty() {
                    Icon { path: icon, size: 18.0, color: ink }
                }
                { strong(text, Font::BODY, ink) }
            }
        }
    }
}

#[component(rerender)]
pub fn Spinner(#[prop(default = 28.0)] size: f64, #[prop(default = 0)] tint: u32) -> Element {
    let tint = if tint == 0 { theme().palette().accent } else { tint };
    rsx! {
        ProgressRing {
            width: size,
            height: size,
            min_width: 0.0,
            min_height: 0.0,
            is_active: true,
            is_indeterminate: true,
            foreground: color(tint),
            horizontal_alignment: HorizontalAlignment::Center,
            vertical_alignment: VerticalAlignment::Center,
        }
    }
}

/// Three points in a wave: somebody writes.
#[component(rerender)]
pub fn TypingDots(ink: u32) -> Element {
    let dots: Vec<Element> = (0..3_usize)
        .map(|index| {
            rsx! {
                Border {
                    key: index as i64,
                    width: 4.0,
                    height: 4.0,
                    corner_radius: 2.0,
                    background: color(ink),
                    with(move |dot| motion::waves(dot, index)),
                }
            }
        })
        .collect();
    rsx! {
        StackPanel { orientation: Orientation::Horizontal, spacing: 3.0, vertical_alignment: VerticalAlignment::Center, { in_order(dots) } }
    }
}

/// The number of unread messages. A `fresh` one is new, and a number that grows beats.
#[component(rerender)]
pub fn Badge(
    text: String,
    #[prop(default = false)] muted: bool,
    #[prop(default = false)] inverted: bool,
    #[prop(default = false)] fresh: bool,
) -> Element {
    let p = theme().palette();
    let place: NodeRef<Border> = use_hook(NodeRef::new);
    let last = use_hook(|| Rc::new(RefCell::new(text.clone())));
    let before = last.replace(text.clone());
    let grown = before.parse::<u32>().ok().zip(text.parse::<u32>().ok()).is_some_and(|(before, now)| now > before);
    if let Some(place) = place.get().filter(|_| grown) {
        motion::beats(&place);
    }
    let (surface, ink) = match (inverted, muted) {
        (true, _) => (p.text_on_accent, p.accent_fill),
        (false, true) => (p.badge_muted_bg, p.badge_text),
        (false, false) => (p.badge_unread_bg, p.badge_text),
    };
    rsx! {
        Border {
            node_ref(place),
            with(move |badge| {
                if fresh {
                    motion::arrives_once(badge, Way::Joy);
                }
            }),
            min_width: room(20.0, &[Font::SMALL]),
            height: room(20.0, &[Font::SMALL]),
            padding: (6.0, 0.0),
            corner_radius: room(20.0, &[Font::SMALL]) / 2.0,
            background: color(surface),
            vertical_alignment: VerticalAlignment::Center,
            horizontal_alignment: HorizontalAlignment::Right,
            { strong(text, Font::SMALL, ink).horizontal_alignment(HorizontalAlignment::Center) }
        }
    }
}

// ---- Pages ----------------------------------------------------------------------------------

/// How a page comes in: from the right when it lies deeper than the one before, from the left on
/// the way back.
pub fn turn(before: usize, now: usize) -> Way {
    match now.cmp(&before) {
        std::cmp::Ordering::Greater => Way::Right,
        std::cmp::Ordering::Less => Way::Left,
        std::cmp::Ordering::Equal => Way::Fade,
    }
}

/// The head of a page of a panel.
#[component(rerender)]
pub fn PageHead(title: String, #[prop(default = None)] back: Option<Act>, #[prop(default = None)] end: Option<Element>) -> Element {
    let p = theme().palette();
    rsx! {
        Grid {
            column_definitions: "Auto,*,Auto",
            height: room(56.0, &[Font::TITLE]),
            padding: (8.0, 0.0),
            if let Some(back) = back {
                Decorator { Grid.column: 0, IconButton { icon: icons::BACK, tip: "Back", press: back, size: 40.0 } }
            } else {
                Border { Grid.column: 0, width: 8.0 }
            }
            { strong(title, Font::TITLE + 1.0, p.text_primary).grid_column(1).margin((6.0, 0.0)) }
            Border { Grid.column: 2, vertical_alignment: VerticalAlignment::Center, { end } }
        }
    }
}

/// A page whose content scrolls under its head.
#[component(rerender, always)]
pub fn Page(
    title: String,
    #[prop(default = None)] back: Option<Act>,
    #[prop(default = None)] end: Option<Element>,
    children: Element,
) -> Element {
    rsx! {
        Grid {
            row_definitions: "Auto,*",
            PageHead { title, back, end }
            ScrollViewer {
                Grid.row: 1,
                horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                vertical_scroll_bar_visibility: ScrollBarVisibility::Auto,
                Border { padding: (12.0, 2.0, 12.0, 24.0), { children } }
            }
        }
    }
}

/// Rows that belong together on one surface, with a title above and a note below.
#[component(rerender, always)]
pub fn Card(
    #[prop(default = String::new())] title: String,
    #[prop(default = String::new())] note: String,
    children: Element,
) -> Element {
    let p = theme().palette();
    rsx! {
        StackPanel {
            margin: (0.0, 0.0, 0.0, 14.0),
            if !title.is_empty() {
                { strong(title, Font::CAPTION, p.accent_light).margin((12.0, 4.0, 12.0, 6.0)) }
            }
            Border {
                background: color(p.card_bg),
                corner_radius: Radius::SURFACE,
                border_thickness: p.field_line(),
                border_brush: color(p.field_edge),
                clip_to_bounds: true,
                { children }
            }
            if !note.is_empty() {
                { words(note, Font::CAPTION, p.text_secondary).margin((12.0, 7.0, 12.0, 0.0)) }
            }
        }
    }
}

/// A row with an icon, a title and perhaps a value, that leads somewhere.
#[component(rerender)]
pub fn LinkRow(
    icon: &'static str,
    title: String,
    press: Act,
    #[prop(default = String::new())] value: String,
    #[prop(default = String::new())] below: String,
    #[prop(default = false)] danger: bool,
    #[prop(default = false)] leads: bool,
) -> Element {
    let p = theme().palette();
    let ink = if danger { p.danger } else { p.text_primary };
    rsx! {
        Button {
            class: "row",
            corner_radius: 0.0,
            min_height: if below.is_empty() { 46.0 } else { 58.0 },
            on_click: move |_| press(),
            Grid {
                column_definitions: "Auto,*,Auto,Auto",
                margin: (14.0, 6.0),
                if !icon.is_empty() {
                    Decorator { Grid.column: 0, Icon { path: icon, size: 21.0, color: if danger { p.danger } else { p.accent } } }
                }
                StackPanel {
                    Grid.column: 1,
                    margin: (if icon.is_empty() { 0.0 } else { 14.0 }, 0.0, 8.0, 0.0),
                    vertical_alignment: VerticalAlignment::Center,
                    { line(title, Font::BODY, ink) }
                    if !below.is_empty() {
                        { line(below, Font::CAPTION, p.text_secondary).margin((0.0, 2.0, 0.0, 0.0)) }
                    }
                }
                { line(value, Font::CAPTION + 0.5, p.text_secondary).grid_column(2).max_width(170.0) }
                if leads {
                    Decorator { Grid.column: 3, Icon { path: icons::RIGHT, size: 16.0, color: p.text_tertiary } }
                }
            }
        }
    }
}

/// A row with a switch.
#[component(rerender)]
pub fn SwitchRow(
    title: String,
    on: bool,
    change: Rc<dyn Fn(bool)>,
    #[prop(default = String::new())] below: String,
    #[prop(default = "")] icon: &'static str,
    #[prop(default = true)] enabled: bool,
) -> Element {
    let p = theme().palette();
    rsx! {
        Button {
            class: "row",
            corner_radius: 0.0,
            min_height: if below.is_empty() { 46.0 } else { 58.0 },
            is_enabled: enabled,
            on_click: move |_| change(!on),
            Grid {
                column_definitions: "Auto,*,Auto",
                margin: (14.0, 6.0),
                if !icon.is_empty() {
                    Decorator { Grid.column: 0, Icon { path: icon, size: 21.0, color: p.accent } }
                }
                StackPanel {
                    Grid.column: 1,
                    margin: (if icon.is_empty() { 0.0 } else { 14.0 }, 0.0, 12.0, 0.0),
                    vertical_alignment: VerticalAlignment::Center,
                    { words(title, Font::BODY, p.text_primary) }
                    if !below.is_empty() {
                        { words(below, Font::CAPTION, p.text_secondary) }
                    }
                }
                Decorator { Grid.column: 2, Knob { on } }
            }
        }
    }
}

/// The picture of a switch. The row around it takes the press.
#[component(rerender)]
fn Knob(on: bool) -> Element {
    let p = theme().palette();
    rsx! {
        Border {
            width: 36.0,
            height: 20.0,
            corner_radius: 10.0,
            vertical_alignment: VerticalAlignment::Center,
            background: color(if on { p.accent_fill } else { p.border_strong }),
            Border {
                width: 14.0,
                height: 14.0,
                corner_radius: 7.0,
                margin: (3.0, 0.0),
                horizontal_alignment: if on { HorizontalAlignment::Right } else { HorizontalAlignment::Left },
                background: color(0xFFFFFFFF),
            }
        }
    }
}

/// A row that is one of several choices, or that is marked.
#[component(rerender)]
pub fn ChoiceRow(
    title: String,
    chosen: bool,
    press: Act,
    #[prop(default = String::new())] below: String,
) -> Element {
    let p = theme().palette();
    rsx! {
        Button {
            class: "row",
            corner_radius: 0.0,
            min_height: 44.0,
            on_click: move |_| press(),
            Grid {
                column_definitions: "Auto,*",
                margin: (14.0, 6.0),
                Decorator { Grid.column: 0, CheckMark { on: chosen } }
                StackPanel {
                    Grid.column: 1,
                    margin: (14.0, 0.0, 0.0, 0.0),
                    vertical_alignment: VerticalAlignment::Center,
                    { line(title, Font::BODY, p.text_primary) }
                    if !below.is_empty() {
                        { words(below, Font::CAPTION, p.text_secondary) }
                    }
                }
            }
        }
    }
}

/// A round mark of something that is chosen.
#[component(rerender)]
pub fn CheckMark(on: bool, #[prop(default = 20.0)] size: f64) -> Element {
    let p = theme().palette();
    rsx! {
        Border {
            width: size,
            height: size,
            corner_radius: size / 2.0,
            vertical_alignment: VerticalAlignment::Center,
            background: color(if on { p.accent_fill } else { 0 }),
            border_brush: color(if on { p.accent_fill } else { p.border_strong }),
            border_thickness: 1.5,
            if on {
                Icon { path: icons::CHECK, size: size * 0.66, color: 0xFFFFFFFF }
            }
        }
    }
}

/// What a page says when it has nothing to show.
#[component(rerender)]
pub fn Empty(icon: &'static str, title: String, #[prop(default = String::new())] text: String) -> Element {
    let p = theme().palette();
    rsx! {
        StackPanel {
            spacing: 8.0,
            margin: 28.0,
            max_width: 340.0,
            vertical_alignment: VerticalAlignment::Center,
            horizontal_alignment: HorizontalAlignment::Center,
            Border {
                width: 72.0,
                height: 72.0,
                corner_radius: 36.0,
                background: color(p.accent_subtle),
                margin: (0.0, 0.0, 0.0, 6.0),
                horizontal_alignment: HorizontalAlignment::Center,
                Icon { path: icon, size: 34.0, color: p.accent }
            }
            { strong(title, Font::TITLE, p.text_primary).horizontal_alignment(HorizontalAlignment::Center) }
            if !text.is_empty() {
                { words(text, Font::BODY - 0.5, p.text_secondary).text_alignment(TextAlignment::Center) }
            }
        }
    }
}

// ---- Inputs ---------------------------------------------------------------------------------

pub use ferroui_base::input::text_input::TextInputContentType as Asked;

/// An input with a label above it.
#[component(rerender, always)]
pub fn Field(
    value: Signal<String>,
    #[prop(default = "")] label: &'static str,
    #[prop(default = "")] hint: &'static str,
    #[prop(default = false)] tall: bool,
    #[prop(default = false)] focus: bool,
    #[prop(default = false)] secret: bool,
    #[prop(default = 0)] most: i32,
    #[prop(default = None)] enter: Option<Act>,
    #[prop(default = None)] kind: Option<Asked>,
) -> Element {
    let p = theme().palette();
    let goes_on = enter.is_some();
    // The input is made once, what the key does may change.
    let latest = use_hook(|| Rc::new(std::cell::RefCell::new(None::<Act>)));
    *latest.borrow_mut() = enter;
    let input = text_box()
        .text(value.two_way())
        .placeholder_text(hint.to_string())
        .accepts_return(tall)
        .text_wrapping(if tall { TextWrapping::Wrap } else { TextWrapping::NoWrap })
        .min_height(if tall { 84.0 } else { 38.0 })
        .max_height(180.0)
        .max_length(most)
        .font_size(Font::BODY)
        .vertical_content_alignment(if tall { VerticalAlignment::Top } else { VerticalAlignment::Center })
        .password_char(if secret { '\u{2022}' } else { '\0' })
        .with(move |input| {
            crate::system::asks_for(input, kind, goes_on && !tall);
            if goes_on {
                let latest = latest.clone();
                // Before the input takes the key for a new line.
                let pressed = move |_: &ferroui_base::interactivity::Interactive, e: &ferroui_base::input::KeyEventArgs| {
                    if e.key == KeyName::Enter && (!tall || sends(e.key_modifiers)) {
                        e.set_handled(true);
                        let enter = latest.borrow().clone();
                        if let Some(enter) = enter {
                            enter();
                        }
                    }
                };
                let key_down = ferroui_base::input::InputElement::key_down_event();
                let _ = input.add_handler_with(key_down, pressed, ferroui_base::interactivity::RoutingStrategies::TUNNEL, false);
            }
            if focus {
                focus_soon(input);
            }
        });
    rsx! {
        StackPanel {
            spacing: 6.0,
            if !label.is_empty() {
                { line(label, Font::CAPTION, p.text_secondary) }
            }
            { input }
        }
    }
}

/// Whether the return key sends what is written, and does not start a new line.
pub fn sends(held: ferroui_base::input::KeyModifiers) -> bool {
    use ferroui_base::input::KeyModifiers;
    let plain = client().settings.with_untracked(|settings| settings.enter_sends) && !ui().size.with_untracked(|size| size.0 < crate::ui::PHONE);
    (plain && !held.contains(KeyModifiers::SHIFT)) || held.contains(KeyModifiers::CONTROL) || held.contains(KeyModifiers::META)
}

/// Gives an input the focus once it is on the screen.
pub fn focus_soon(input: &Ref<TextBox>) {
    let weak = input.downgrade();
    ferrogram_client::host::after(std::time::Duration::from_millis(60), move || {
        if let Some(input) = weak.upgrade() {
            input.focus();
            let end = input.text().map_or(0, |text| text.encode_utf16().count()) as i32;
            input.set_caret_index(end);
        }
    });
}

/// The input of a search, with a button that empties it.
#[component(rerender, always)]
pub fn SearchField(
    value: Signal<String>,
    #[prop(default = "Search")] hint: &'static str,
    #[prop(default = false)] focus: bool,
    #[prop(default = None)] enter: Option<Act>,
    #[prop(default = None)] input_ref: Option<NodeRef<TextBox>>,
) -> Element {
    let p = theme().palette();
    let filled = value.with(|text| !text.is_empty());
    let focused = use_signal(|| false);
    let mut input = text_box()
        .class("bare")
        .text(value.two_way())
        .placeholder_text(hint.to_string())
        .font_size(Font::BODY)
        .padding((0.0, 0.0))
        .vertical_content_alignment(VerticalAlignment::Center)
        .vertical_alignment(VerticalAlignment::Stretch)
        .on_got_focus(move |_| focused.set(true))
        .on_lost_focus(move |_| {
            if focused.is_alive() {
                focused.set(false);
            }
        })
        .on_key_down(move |e| match e.key {
            KeyName::Enter => {
                if let Some(enter) = &enter {
                    e.set_handled(true);
                    enter();
                }
            }
            KeyName::Escape if value.with_untracked(|text| !text.is_empty()) => {
                e.set_handled(true);
                value.set(String::new());
            }
            _ => {}
        })
        .with(move |input| {
            if focus {
                focus_soon(input);
            }
        });
    if let Some(input_ref) = input_ref {
        input = input.node_ref(input_ref);
    }
    rsx! {
        Border {
            height: room(36.0, &[Font::BODY]),
            corner_radius: room(36.0, &[Font::BODY]) / 2.0,
            background: color(p.input_bg),
            border_thickness: 1.5,
            border_brush: color(if focused.get() { p.accent } else { p.field_edge }),
            padding: (11.0, 0.0, 4.0, 0.0),
            Grid {
                column_definitions: "Auto,*,Auto",
                Decorator { Grid.column: 0, Icon { path: icons::SEARCH, size: 17.0, color: if focused.get() { p.accent } else { p.text_secondary } } }
                { input.grid_column(1).margin((9.0, 0.0, 4.0, 0.0)) }
                if filled {
                    Decorator { Grid.column: 2, IconButton {
                        icon: icons::CLOSE,
                        tip: "Clear",
                        size: 26.0,
                        glyph_size: 14.0,
                        press: act(move || value.set(String::new())),
                    } }
                }
            }
        }
    }
}

// ---- Menus ----------------------------------------------------------------------------------

/// An entry of a menu.
pub enum Entry {
    Run { icon: &'static str, text: String, danger: bool, run: Act },
    Check { text: String, on: bool, run: Act },
    More { icon: &'static str, text: String, entries: Vec<Entry> },
    /// Something else than a word.
    Own(Rc<dyn Fn() -> Element>),
    Line,
}

pub fn entry(icon: &'static str, text: impl Into<String>, run: impl Fn() + 'static) -> Entry {
    Entry::Run { icon, text: text.into(), danger: false, run: act(run) }
}

pub fn danger(icon: &'static str, text: impl Into<String>, run: impl Fn() + 'static) -> Entry {
    Entry::Run { icon, text: text.into(), danger: true, run: act(run) }
}

pub fn check(text: impl Into<String>, on: bool, run: impl Fn() + 'static) -> Entry {
    Entry::Check { text: text.into(), on, run: act(run) }
}

fn menu_entry(entry: Entry, p: Palette) -> Element {
    match entry {
        Entry::Line => separator().into_element(),
        Entry::Own(view) => menu_item().class("own").header(view()).into_element(),
        Entry::Run { icon, text, danger, run } => {
            let item = menu_item()
                .header(text)
                .icon(glyph(icon, 17.0, if danger { p.danger } else { p.text_secondary }))
                .on_click(move |e| {
                    e.set_handled(true);
                    run();
                });
            if danger { item.foreground(color(p.danger)).into_element() } else { item.into_element() }
        }
        Entry::Check { text, on, run } => menu_item()
            .header(text)
            .toggle_type(ferroui_controls::MenuItemToggleType::CheckBox)
            .is_checked(on)
            .on_click(move |e| {
                e.set_handled(true);
                run();
            })
            .into_element(),
        Entry::More { icon, text, entries } => {
            let entries: Vec<Element> = entries.into_iter().map(|entry| menu_entry(entry, p)).collect();
            menu_item().header(text).icon(glyph(icon, 17.0, p.text_secondary)).children(in_order(entries)).into_element()
        }
    }
}

ferroui_base::ferro_thread_local! {
    static OPEN_MENU: RefCell<Option<(Ref<ContextMenu>, Owner)>> = const { RefCell::new(None) };
    static HELD: RefCell<Option<Rc<dyn IPointer>>> = const { RefCell::new(None) };
}

/// Notes the finger that is held on something, for the menu that opens because of it.
pub fn note_hold(e: &HoldingRoutedEventArgs) {
    if e.holding_state() == HoldingState::Started && e.pointer_type() != PointerType::Mouse {
        HELD.with(|held| *held.borrow_mut() = Some(e.pointer_event_args().pointer().clone()));
        crate::system::feel(ferroui_controls::HapticFeedbackType::LongPress);
    }
}

/// Lets go of what is under the finger that opened a menu: lifting it is not a press of that, nor of an
/// entry that came to lie below it.
fn let_go(target: &Ref<Control>) {
    let Some(pointer) = HELD.with(|held| held.borrow_mut().take()).filter(|pointer| pointer.captured().is_some()) else { return };
    if let Some(window) = TopLevel::get_top_level(Some(&target.clone().upcast())) {
        pointer.capture(Some(&window.upcast()));
    }
}

/// Opens a menu below a control, or at the pointer.
pub fn show_menu(target: &Ref<Control>, at_pointer: bool, entries: Vec<Entry>) {
    show_menu_at(target, if at_pointer { PlacementMode::Pointer } else { PlacementMode::BottomEdgeAlignedRight }, entries);
}

fn show_menu_at(target: &Ref<Control>, place: PlacementMode, entries: Vec<Entry>) {
    close_menu();
    let p = ui().theme.get_untracked().palette();
    let owner = Owner::new_root();
    let menu = owner.with(|| {
        let entries: Vec<Element> = entries.into_iter().map(|entry| menu_entry(entry, p)).collect();
        context_menu()
            .min_width(200.0)
            .background(color(p.surface_elevated))
            .placement(place)
            .with(|menu| ferroui_controls::PlatformMenu::set_use_system_menu(menu, client().settings.with_untracked(|settings| settings.system_menus)))
            .with(move |menu| motion::arrives(menu, if place == PlacementMode::TopEdgeAlignedLeft { Way::Surface } else { Way::Menu }))
            .on_closed(|_| {
                ui().covered.update(|count| *count = count.saturating_sub(1));
                // The menu is still closing: its parts go when that is done.
                ferrogram_client::host::after(std::time::Duration::from_millis(300), || {
                    let gone = OPEN_MENU.with(|slot| {
                        let closed = slot.borrow().as_ref().is_some_and(|(menu, _)| !menu.is_open());
                        if closed { slot.borrow_mut().take() } else { None }
                    });
                    if let Some((_, owner)) = gone {
                        owner.dispose();
                    }
                });
            })
            .children(in_order(entries))
            .into_element()
            .mount()
            .cast::<ContextMenu>()
    });
    if let Some(menu) = menu {
        ui().covered.update(|count| *count += 1);
        menu.set_placement_target(target);
        OPEN_MENU.with(|slot| *slot.borrow_mut() = Some((menu.clone(), owner)));
        menu.open_at(Some(target));
        let_go(target);
    }
}

pub fn menu_is_open() -> bool {
    OPEN_MENU.with(|slot| slot.borrow().as_ref().is_some_and(|(menu, _)| menu.is_open()))
}

pub fn close_menu() {
    let open = OPEN_MENU.with(|slot| slot.borrow_mut().take());
    if let Some((menu, owner)) = open {
        if menu.is_open() {
            menu.close();
        }
        owner.dispose();
    }
}

/// A round button that opens a menu: below it from its right edge, or `above` it from its left edge.
#[component(rerender)]
pub fn MenuButton(
    entries: Rc<dyn Fn() -> Vec<Entry>>,
    #[prop(default = icons::MORE)] icon: &'static str,
    #[prop(default = "More")] tip: &'static str,
    #[prop(default = 36.0)] size: f64,
    #[prop(default = false)] above: bool,
) -> Element {
    let p = theme().palette();
    let place = if above { PlacementMode::TopEdgeAlignedLeft } else { PlacementMode::BottomEdgeAlignedRight };
    let target: NodeRef<ferroui_controls::Button> = use_hook(NodeRef::new);
    rsx! {
        Button {
            node_ref(target),
            class: "plain",
            width: size,
            height: size,
            min_width: 0.0,
            min_height: 0.0,
            corner_radius: size / 2.0,
            vertical_alignment: VerticalAlignment::Center,
            ToolTip.tip: tip,
            AutomationProperties.name: tip,
            on_click: move |_| {
                if let Some(target) = target.get() {
                    show_menu_at(&target.upcast(), place, entries());
                }
            },
            Icon { path: icon, size: 20.0, color: p.text_secondary }
        }
    }
}

/// What opens over the window has the keys while it is open, and gives them back to what had them.
/// The element in `frame` takes them unless an input in it does.
pub fn use_keys_while_open(open: bool, frame: NodeRef<Border>) {
    let before = use_hook(|| Rc::new(RefCell::new(None::<WeakRef<InputElement>>)));
    use_effect_with(open, move |open| {
        let Some(focus) = crate::system::window().map(|window| window.focus_manager()) else { return };
        if *open {
            before.replace(focus.get_focused_element().map(|had| had.downgrade()));
            if let Some(frame) = frame.get() {
                KeyboardNavigation::set_tab_navigation(&frame, KeyboardNavigationMode::Cycle);
                frame.focus();
            }
        } else if let Some(had) = before.take().and_then(|had| had.upgrade()) {
            // A keyboard on the screen does not come back by itself.
            let writes = had.cast::<TextBox>().is_some();
            if focus.get_focused_element().is_none_or(|now| !now.is_effectively_visible()) && had.is_effectively_visible() && (!writes || crate::composer::types_at_once()) {
                had.focus();
            }
        }
    });
}

/// What is open over the window, or has just been closed and is on its way out.
pub struct Opened<T> {
    pub what: T,
    /// It is closed: it is hidden, takes no input, and its picture is leaving.
    pub leaving: bool,
    /// Counts what was opened, so that the next one has nothing of the one before it.
    pub turn: u32,
}

/// Keeps what was closed for the moment in which it leaves. An element that is taken out at once
/// leaves as a picture of it, without what the finger or an animation did to its parts.
pub fn use_opened<T: Clone + 'static>(now: Option<T>) -> Option<Opened<T>> {
    let kept = use_hook(|| Rc::new((RefCell::new(None::<T>), Cell::new(0_u32), Cell::new(true))));
    let gone = use_signal(|| 0_u32);
    gone.get();
    let (last, turn, leaving) = &*kept;
    match now {
        Some(now) => {
            if leaving.replace(false) {
                turn.set(turn.get() + 1);
            }
            last.replace(Some(now));
        }
        None if last.borrow().is_some() && !leaving.replace(true) => {
            let (kept, closed) = (kept.clone(), turn.get());
            let take_out = move || {
                if kept.2.get() && kept.1.get() == closed && kept.0.take().is_some() && gone.is_alive() {
                    gone.update(|gone| *gone += 1);
                }
            };
            DispatcherTimer::run_once(take_out, motion::STEADY, DispatcherPriority::DEFAULT).detach();
        }
        None => {}
    }
    let what = last.borrow().clone()?;
    Some(Opened { what, leaving: leaving.get(), turn: turn.get() })
}
