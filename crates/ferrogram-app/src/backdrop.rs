//! The background and the colour of a single chat: what lies behind its messages, and the dialog that
//! chooses it.

use crate::common::*;
use crate::dialogs::{close, Sheet};
use crate::media::ReactionFace;
use ferrogram_client::host::{after, PickedFile};
use crate::photo_editor::{named, width_to_read, MOST};
use ferrogram_controls::photo::{finished, Edits};
use ferrogram_controls::{decoded, unreadable, Wallpaper};
use ferrogram_core::{Backdrop, ChatStyle, ReactionKind, FILLS};
use std::cell::RefCell;
use std::time::Duration;

/// The colour of a chat with a theme of its own, for everything in it, or 0.
#[derive(Clone, Copy)]
pub struct ChatTint(pub Memo<u32>);

/// Gives what is in a chat the colour of the chat.
pub fn provide_tint(peer: PeerId) {
    let tint = use_memo(move || {
        let dark = ui().theme.with(|theme| theme.dark);
        let own = client().read(Part::CHATS.and(Part::ACCOUNT), |store| store.style_of(peer).map_or(0, |style| style.side(dark).own));
        if own == 0 { 0 } else { Theme::fitting(own, dark) }
    });
    provide_context(ChatTint(tint));
}

/// How wide a blurred picture is read. Made large again, it is soft.
const BLURRED: u32 = 40;

/// What lies behind the messages of a chat.
#[component(rerender)]
pub fn ChatGround(peer: PeerId) -> Element {
    use_hook(move || client().load_profile(peer));
    let theme = theme();
    let backdrop = client().read(Part::CHATS.and(Part::ACCOUNT), |store| {
        let own = store.chats.get(&peer).and_then(|chat| chat.backdrop.clone());
        own.or_else(|| store.style_of(peer).and_then(|style| style.side(theme.dark).backdrop.clone()))
    });
    rsx! { Ground { backdrop } }
}

/// What is seen of two backgrounds while one goes over into the other.
struct Change {
    now: Option<Rc<Backdrop>>,
    before: Option<Rc<Backdrop>>,
    turn: i64,
}

/// Longer than it takes to fade in.
const CHANGED: Duration = Duration::from_millis(700);

/// A background, or the one of the settings. More contrast leaves only the plain one. Another one fades in
/// over it.
#[component(rerender)]
pub fn Ground(backdrop: Option<Rc<Backdrop>>) -> Element {
    let backdrop = backdrop.filter(|_| !theme().strong);
    let change = {
        let now = backdrop.clone();
        use_hook(move || Rc::new(RefCell::new(Change { now, before: None, turn: 0 })))
    };
    let settled = use_signal(|| 0_i64);
    let mut change = change.borrow_mut();
    if change.now != backdrop {
        change.before = std::mem::replace(&mut change.now, backdrop.clone());
        change.turn += 1;
        let turn = change.turn;
        after(CHANGED, move || {
            if settled.is_alive() {
                settled.set(turn);
            }
        });
    }
    let turn = change.turn;
    let mut layers = Vec::new();
    if settled.get() != turn {
        layers.push(rsx! { GroundLayer { key: turn - 1, backdrop: change.before.clone(), comes: false } });
    }
    layers.push(rsx! { GroundLayer { key: turn, backdrop, comes: turn > 0 } });
    rsx! { Grid { is_hit_test_visible: false, { in_order(layers) } } }
}

#[component(rerender)]
fn GroundLayer(backdrop: Option<Rc<Backdrop>>, comes: bool) -> Element {
    let theme = theme();
    let picture = backdrop.as_ref().and_then(|backdrop| backdrop.picture.clone().map(|picture| (picture, backdrop.blur)));
    let comes = use_hook(move || comes);
    rsx! {
        Grid {
            with(move |layer| {
                if comes {
                    motion::arrives(layer, Way::Fade);
                }
            }),
            Wallpaper { theme, backdrop: backdrop.clone() }
            if let Some((picture, blur)) = picture {
                GroundPicture { key: format!("{}{blur}", picture.file.key), picture, blur }
            }
        }
    }
}

#[component(rerender)]
fn GroundPicture(picture: ferrogram_core::Picture, blur: bool) -> Element {
    let client = client();
    client.load_file(&picture.file, None);
    let file = client.file(&picture.file).get();
    let source = file.blob().map(|blob| PictureKey::new(blob, if blur { BLURRED } else { width_to_read(picture.width, picture.height) }));
    let tiny = picture.tiny.as_ref().map(|tiny| PictureKey::new(tiny, 0));
    rsx! {
        Grid {
            with(|ground| motion::arrives(ground, Way::Fade)),
            Picture { source, small: tiny, fit: Fit::Cover }
            // A picture does not glare in a dark interface.
            Border { background: color(if theme().dark { 0x66000000 } else { 0 }) }
        }
    }
}

// ---- The dialog -----------------------------------------------------------------------------

#[derive(Clone, PartialEq)]
enum Choice {
    Usual,
    Style(String),
    Ground(Rc<Backdrop>),
    File(PickedFile),
}

impl Choice {
    /// What the chat would have with it: the background and the colour.
    fn look(&self, styles: &[Rc<ChatStyle>], dark: bool, blur: bool) -> (Option<Rc<Backdrop>>, u32) {
        match self {
            Self::Usual => (None, 0),
            Self::Style(emoji) => styles
                .iter()
                .find(|style| style.emoji == *emoji)
                .map_or((None, 0), |style| (style.side(dark).backdrop.clone(), style.side(dark).own)),
            Self::Ground(backdrop) => {
                let blur = blur && backdrop.picture.is_some();
                (Some(if backdrop.blur == blur { backdrop.clone() } else { Rc::new(Backdrop { blur, ..(**backdrop).clone() }) }), 0)
            }
            Self::File(file) => {
                let (width, height) = (file.width, file.height);
                let file = FileRef::memory(format!("picked/{}", file.name), file.bytes.clone());
                let picture = ferrogram_core::Picture { file, width, height, tiny: None };
                (Some(Rc::new(Backdrop { picture: Some(picture), blur, ..Backdrop::default() })), 0)
            }
        }
    }

    fn is_picture(&self) -> bool {
        match self {
            Self::File(_) => true,
            Self::Ground(backdrop) => backdrop.picture.is_some(),
            _ => false,
        }
    }
}

/// Two messages as they would look.
#[component(rerender)]
fn Preview(backdrop: Option<Rc<Backdrop>>, own: u32) -> Element {
    let theme = theme();
    let q = if own == 0 { theme } else { theme.with_own(Theme::fitting(own, theme.dark)) }.palette();
    let bubble = |text: &str, fill: u32, side: HorizontalAlignment| {
        rsx! {
            Border {
                background: color(fill),
                corner_radius: 14.0,
                padding: (12.0, 7.0),
                margin: (14.0, 3.0),
                max_width: 250.0,
                horizontal_alignment: side,
                { words(text, Font::BODY, q.text_primary) }
            }
        }
    };
    rsx! {
        Border {
            corner_radius: Radius::SURFACE,
            clip_to_bounds: true,
            min_height: 150.0,
            Grid {
                Ground { backdrop }
                StackPanel {
                    vertical_alignment: VerticalAlignment::Center,
                    margin: (0.0, 14.0),
                    { bubble("Do you like this one?", q.bubble_in_bg, HorizontalAlignment::Left) }
                    { bubble("Yes, it suits this chat.", q.bubble_out_bg, HorizontalAlignment::Right) }
                }
            }
        }
    }
}

/// A small picture of a look that can be chosen.
#[component(rerender)]
fn Sample(name: String, backdrop: Option<Rc<Backdrop>>, chosen: bool, press: Act, #[prop(default = String::new())] emoji: String, #[prop(default = "")] icon: &'static str) -> Element {
    let p = theme().palette();
    rsx! {
        Button {
            class: "veil",
            corner_radius: Radius::SURFACE,
            AutomationProperties.name: name.clone(),
            ToolTip.tip: name,
            on_click: move |_| press(),
            Border {
                width: 72.0,
                height: 84.0,
                corner_radius: Radius::SURFACE,
                clip_to_bounds: true,
                border_thickness: 2.0,
                border_brush: color(if chosen { p.accent } else { p.border_subtle }),
                Grid {
                    Ground { backdrop }
                    if !emoji.is_empty() {
                        Decorator {
                            vertical_alignment: VerticalAlignment::Bottom,
                            horizontal_alignment: HorizontalAlignment::Center,
                            margin: 6.0,
                            ReactionFace { kind: ReactionKind::Emoji(emoji), size: 22.0, ink: p.text_primary }
                        }
                    }
                    if !icon.is_empty() {
                        Icon { path: icon, size: 24.0, color: p.text_secondary }
                    }
                }
            }
        }
    }
}

/// Chooses the look of a chat with somebody.
#[component(rerender)]
pub fn BackgroundDialog(peer: PeerId) -> Element {
    let p = theme().palette();
    let dark = theme().dark;
    use_hook(|| {
        client().load_styles();
        client().load_backdrops();
    });
    let (now, name, premium) = use_hook(move || {
        let client = client();
        let store = client.store.borrow();
        let chat = store.chats.get(&peer);
        let now = match chat {
            Some(chat) if chat.backdrop.is_some() => Choice::Ground(chat.backdrop.clone().unwrap_or_default()),
            Some(chat) if !chat.style.is_empty() => Choice::Style(chat.style.clone()),
            _ => Choice::Usual,
        };
        let name = store.users.get(&peer.bare()).map(|user| user.first_name.clone()).unwrap_or_default();
        (now, name, store.self_user().is_some_and(|user| user.is_premium))
    });
    let (started, blurred) = (now.clone(), matches!(&now, Choice::Ground(backdrop) if backdrop.blur));
    let chosen = use_signal(move || started);
    let blur = use_signal(move || blurred);
    let both = use_signal(|| false);
    let (styles, backdrops) = client().read(Part::ACCOUNT, |store| (store.styles.clone(), store.backdrops.clone()));
    let choice = chosen.get();
    let (shown, own) = choice.look(&styles, dark, blur.get());

    let mut themes = vec![rsx! {
        Sample { key: "usual", name: "The usual look", backdrop: None, chosen: choice == Choice::Usual, icon: icons::CLOSE, press: act(move || chosen.set(Choice::Usual)) }
    }];
    themes.extend(styles.iter().map(|style| {
        let emoji = style.emoji.clone();
        let this = Choice::Style(emoji.clone());
        rsx! {
            Sample {
                key: emoji.clone(),
                name: format!("Theme {emoji}"),
                backdrop: style.side(dark).backdrop.clone(),
                chosen: choice == this,
                press: act(move || chosen.set(this.clone())),
                emoji,
            }
        }
    }));
    let fills = FILLS.iter().map(|colors| Rc::new(Backdrop::fill(colors)));
    let grounds: Vec<Element> = fills
        .chain(backdrops)
        .enumerate()
        .map(|(at, backdrop)| {
            let this = Choice::Ground(backdrop.clone());
            rsx! { Sample { key: at as i64, name: format!("Background {}", at + 1), backdrop: Some(backdrop), chosen: choice == this, press: act(move || chosen.set(this.clone())) } }
        })
        .collect();
    let pick = act(move || {
        host().pick_files(PickKind::Image, false, Box::new(move |files| {
            if let (Some(file), true) = (files.into_iter().next(), chosen.is_alive()) {
                chosen.set(Choice::File(file));
            }
        }));
    });
    // What the server takes is a JPEG that is not too large.
    let key = match &choice {
        Choice::File(file) => Some(PictureKey::new(&Blob(file.bytes.clone()), width_to_read(file.width, file.height))),
        _ => None,
    };
    let photo = key.as_ref().and_then(decoded);
    let waits = key.is_some() && photo.is_none();
    let note = match &choice {
        Choice::File(_) if key.as_ref().is_some_and(unreadable) => "This file is no picture that can be read.".to_string(),
        Choice::Usual => String::new(),
        Choice::Style(_) => format!("You and {name} both see the theme."),
        _ if both.get() => format!("{name} gets the background too."),
        _ => format!("{name} is asked whether to use the background too."),
    };
    let same = choice == now && blur.get() == blurred;
    let before = now.clone();
    let save = act(move || {
        let (mut choice, blur, both) = (chosen.get_untracked(), blur.get_untracked(), both.get_untracked());
        let client = client();
        if let (Choice::File(file), Some(photo)) = (&mut choice, &photo) {
            let Some((bytes, width, height)) = finished(photo, &Edits::default(), MOST, false) else {
                return client.complain("The picture could not be made ready.");
            };
            *file = PickedFile { name: named(&file.name, false), mime: "image/jpeg".into(), bytes: bytes.into(), width, height, duration: 0.0 };
        }
        close();
        // A background lies over the theme, so that what was there goes.
        if matches!(before, Choice::Ground(_)) && !matches!(choice, Choice::Ground(_) | Choice::File(_)) {
            client.remove_backdrop(peer);
        }
        match choice {
            Choice::Usual => client.set_style(peer, ""),
            Choice::Style(emoji) => client.set_style(peer, &emoji),
            Choice::Ground(backdrop) => {
                let blur = blur && backdrop.picture.is_some();
                client.set_backdrop(peer, &Backdrop { blur, ..(*backdrop).clone() }, both);
            }
            Choice::File(file) => client.set_backdrop_picture(peer, file, blur, both),
        }
    });
    let blurs: Rc<dyn Fn(bool)> = Rc::new(move |on| blur.set(on));
    let shares: Rc<dyn Fn(bool)> = Rc::new(move |on| both.set(on));
    let picture = choice.is_picture();
    let ground = matches!(choice, Choice::Ground(_) | Choice::File(_));
    rsx! {
        Sheet {
            title: "Background",
            yes: Some(("Use it".to_string(), save)),
            enabled: !same && !waits,
            StackPanel {
                spacing: 12.0,
                Preview { backdrop: shown, own }
                { words(note.clone(), Font::CAPTION, p.text_secondary).is_visible(!note.is_empty()) }
                { strong("Themes", Font::CAPTION, p.accent_light) }
                WrapPanel { item_spacing: 8.0, line_spacing: 8.0, { in_order(themes) } }
                { strong("Backgrounds", Font::CAPTION, p.accent_light) }
                WrapPanel { item_spacing: 8.0, line_spacing: 8.0, { in_order(grounds) } }
                Card {
                    StackPanel {
                        LinkRow { icon: icons::PICTURE, title: "Choose a picture", press: pick }
                        if picture {
                            SwitchRow { title: "Blurred", on: blur.get(), change: blurs }
                        }
                        if ground {
                            SwitchRow {
                                title: format!("Also for {name}"),
                                below: if premium { String::new() } else { "Needs Telegram Premium".to_string() },
                                enabled: premium,
                                on: both.get(),
                                change: shares,
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Below the words that somebody chose a background: how it looks, and the way to use it too.
#[component(rerender)]
pub fn BackdropNews(message: MessageRef, backdrop: Rc<Backdrop>) -> Element {
    let p = theme().palette();
    let (peer, id) = (message.peer, message.id);
    let used = client().read(Part::CHATS, |store| store.chats.get(&peer).and_then(|chat| chat.backdrop.clone()) == Some(backdrop.clone()));
    rsx! {
        Border {
            horizontal_alignment: HorizontalAlignment::Center,
            margin: (16.0, 2.0, 16.0, 8.0),
            padding: 10.0,
            corner_radius: Radius::DIALOG,
            background: color(p.service_bg),
            StackPanel {
                spacing: 8.0,
                Border {
                    width: 150.0,
                    height: 150.0,
                    corner_radius: Radius::SURFACE,
                    clip_to_bounds: true,
                    Ground { backdrop }
                }
                if !message.outgoing && !used {
                    WordButton { text: "Use it too", wide: true, press: act(move || client().take_backdrop(peer, id)) }
                }
            }
        }
    }
}
