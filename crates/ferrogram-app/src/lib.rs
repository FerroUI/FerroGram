//! The interface of FerroGram, for the desktop and for the browser.
//!
//! A host gives the platform to [`ferrogram_client::host::set_host`], sets up the fonts with
//! [`configure_ferrogram_fonts`] and starts [`FerroGramApp`].

mod activity;
mod article;
mod backdrop;
mod bubble;
mod chat_list;
mod chat_view;
mod choose;
mod common;
mod composer;
mod dialogs;
mod effects;
mod export;
mod info;
mod kept_stories;
mod keyboard;
mod invites;
mod links;
mod lock;
mod login;
mod media;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod menu_bar;
mod menu_apps;
mod message_list;
mod mini_app;
mod notifications;
mod offers;
mod passing;
mod people;
mod photo_editor;
pub mod player;
pub mod round;
mod saved;
mod settings;
mod shared_folders;
mod shell;
mod sight;
mod similar;
mod sponsored;
mod statistics;
mod suggestions;
mod swipe;
mod system;
mod taking;
pub mod tour;
mod ui;
mod viewer;
mod web;
mod widgets;

pub use sight::configure_sight;
pub use ui::{ui, Ui};

use crate::common::color;
use crate::shell::Shell;
use ferrogram_client::client;
use ferrogram_client::host::{host, Decoded};
use ferrogram_controls::text_font::inter_without_emoji;
use ferrogram_controls::{device_fonts, Pixels};
use ferroui_base::media::fonts::EmbeddedFontCollection;
use ferroui_base::media::{FontFallback, FontFamily, FontManagerOptions, UnicodeRange};
use ferroui_base::utilities::UriRef;
use ferroui_base::{ferro_class, ferro_class_info, ferro_impl_classes, instantiate, FerroObjectImpl, Ref};
use ferroui_controls::{AppBuilder, Application, ApplicationImpl, ApplicationImplExt, Control, NewApplication, TopLevel, Window};
use ferroui_view::prelude::*;
use ferroui_view::reactive::Owner;
use std::cell::RefCell;
use std::rc::Rc;

/// Adds the fonts of the application: Inter for text and Noto Mono for code. The fonts of the
/// system have the rest, and in a browser [`device_fonts`]. Call it after `.with_inter_font()`.
pub fn configure_ferrogram_fonts(builder: AppBuilder) -> AppBuilder {
    builder
        .configure_fonts(|manager| {
            ferroui_base::platform::register_assets(
                "FerroGram.Fonts",
                &[(
                    "/Assets/NotoMono-Regular.ttf",
                    include_bytes!("../../../FerroUI/samples/EditorDemo.Browser/Assets/NotoMono-Regular.ttf"),
                )],
            );
            manager.add_font_collection(Rc::new(EmbeddedFontCollection::new(
                UriRef::parse_absolute("fonts:FerroGram").expect("valid font collection key"),
                UriRef::parse_absolute("ferres://FerroGram.Fonts/Assets").expect("valid font asset source"),
            )));
            if let Some(inter) = inter_without_emoji("FerroUI.Fonts.Inter") {
                manager.add_font_collection(inter);
            }
            if device_fonts::is_installed() {
                manager.add_font_collection(device_fonts::collection());
            }
        })
        .with(Rc::new(FontManagerOptions {
            default_family_name: Some("fonts:Inter#Inter".to_string()),
            font_fallbacks: Some(vec![FontFallback {
                font_family: FontFamily::parse("fonts:FerroGram#Noto Mono").expect("valid mono fallback family"),
                unicode_range: UnicodeRange::parse("U+2500-257F, U+2580-259F").expect("valid box-drawing unicode range"),
            }]),
            ..FontManagerOptions::default()
        }))
}

/// What a window holds.
#[component]
fn Root() -> Element {
    rsx! {
        Border {
            background: move || color(ui().theme.get().palette().window_bg),
            // The page of the browser keeps clear of a notch and of rounded corners already.
            with(|view| TopLevel::set_auto_safe_area_padding(view, false)),
            Shell {}
        }
    }
}

/// The application of both hosts.
#[repr(C)]
pub struct FerroGramApp {
    base: Application,
}

ferro_class!(FerroGramApp: Application);
ferro_class_info!(FerroGramApp { new: FerroGramApp::new });
ferro_impl_classes!(FerroGramApp: FerroObjectImpl);

impl NewApplication for FerroGramApp {
    fn new_application() -> Ref<Self> {
        Self::new()
    }
}

impl FerroGramApp {
    pub fn construct() -> Self {
        Self { base: Application::construct() }
    }

    pub fn new() -> Ref<Self> {
        let app = instantiate(Self::construct());
        // The menus of macOS have it: About, Hide and Quit.
        app.set_name(Some("FerroGram".to_string()));
        app
    }
}

/// The theme of the system goes to the interface, and the chosen theme to the application.
fn follow_theme(app: &Ref<FerroGramApp>) {
    let platform = app.platform_settings();
    if let Some(platform) = platform {
        let dark = |values: &ferroui_base::platform::PlatformColorValues| {
            values.theme_variant() == ferroui_base::platform::PlatformThemeVariant::Dark
        };
        ui().system_dark.set(dark(&platform.get_color_values()));
        let changes = platform.color_values_changed(Rc::new(move |values| ui().system_dark.set_if_changed(dark(values))));
        on_cleanup(move || changes.dispose());
    }
    let weak = app.downgrade();
    effect(move || {
        let theme = ui().theme.get();
        host().set_dark(theme.dark);
        if let Some(app) = weak.upgrade() {
            ferrogram_theme::apply(&app, theme);
        }
    });
}

/// The animations follow the settings, and the system where these leave it to that.
fn follow_motion(app: &Ref<FerroGramApp>) {
    use ferrogram_client::Motion;
    use ferrogram_controls::motion::{self, Amount};
    let less = signal(false);
    if let Some(platform) = app.platform_settings() {
        less.set(!platform.animations_enabled());
        let weak = app.downgrade();
        let changes = platform.accessibility_settings_changed(Rc::new(move || {
            if let Some(platform) = weak.upgrade().and_then(|app| app.platform_settings()) {
                less.set_if_changed(!platform.animations_enabled());
            }
        }));
        on_cleanup(move || changes.dispose());
    }
    motion::buttons_give_way();
    motion::set_flights();
    effect(move || {
        motion::set_amount(match client().settings.with(|settings| settings.motion) {
            Motion::System if less.get() => Amount::Calm,
            Motion::System | Motion::Full => Amount::Full,
            Motion::Calm => Amount::Calm,
            Motion::Off => Amount::Off,
        });
    });
}

impl ApplicationImpl for FerroGramApp {
    fn initialize(this: &Self) {
        ferrogram_theme::install(this, ui().theme.get_untracked());
    }

    fn on_framework_initialization_completed(this: &Self) {
        ferrogram_controls::set_decoder(Some(Rc::new(|bytes, side, done: Box<dyn FnOnce(Option<Pixels>)>| {
            let pixels = |picture: Decoded| Pixels { width: picture.width as i32, height: picture.height as i32, data: picture.rgba };
            host().decode_image(bytes, side, Box::new(move |picture| done(picture.map(pixels))));
        })));
        ferrogram_controls::set_picture_source(media::small_sticker);
        links::set_up();
        host().on_seen(Rc::new(|| ui().seen.update(|times| *times += 1)));

        let owner = Owner::new_root();
        let app: Ref<FerroGramApp> = this.to_ref();
        owner.with(|| {
            client().start();
            ui().follow_client();
            notifications::follow();
            follow_theme(&app);
            follow_motion(&app);
            sight::follow();
        });

        let lifetime = this.application_lifetime();
        if let Some(desktop) = lifetime.as_ref().and_then(|l| l.as_classic_desktop_style_application_lifetime()) {
            let window = owner.with(|| {
                window()
                    .title("FerroGram")
                    .width(1320.0)
                    .height(860.0)
                    .min_width(300.0)
                    .min_height(280.0)
                    .child(rsx! { Root {} })
                    .into_element()
                    .mount()
                    .cast::<Window>()
                    .expect("the root is a window")
            });
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            owner.with(|| menu_bar::install(&app.clone().upcast(), &window));
            let owner = RefCell::new(Some(owner));
            window
                .closed(move || {
                    if let Some(owner) = owner.borrow_mut().take() {
                        owner.dispose();
                    }
                })
                .detach();
            desktop.set_main_window(Some(window));
        } else if let Some(single) = lifetime.as_ref().and_then(|l| l.as_single_view_application_lifetime()) {
            let root: Ref<Control> = owner.with(|| rsx! { Root {} }.mount());
            single.set_main_view(Some(root));
        }
        Self::parent_on_framework_initialization_completed(this);
    }
}
