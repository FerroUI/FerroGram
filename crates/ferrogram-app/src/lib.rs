//! The interface of FerroGram, for the desktop and for the browser.
//!
//! A host gives the platform to [`ferrogram_client::host::set_host`], sets up the fonts with
//! [`configure_ferrogram_fonts`] and starts [`FerroGramApp`].

mod bubble;
mod chat_list;
mod chat_view;
mod common;
mod composer;
mod dialogs;
mod info;
mod login;
mod media;
mod message_list;
mod people;
mod settings;
mod shell;
pub mod tour;
mod ui;
mod viewer;
mod widgets;

pub use ui::{ui, Ui};

use crate::shell::Shell;
use ferrogram_client::client;
use ferrogram_client::host::{host, Decoded};
use ferrogram_controls::Pixels;
use ferroui_base::media::fonts::EmbeddedFontCollection;
use ferroui_base::media::{FontFallback, FontFamily, FontManagerOptions, UnicodeRange};
use ferroui_base::utilities::UriRef;
use ferroui_base::{ferro_class, ferro_class_info, ferro_impl_classes, instantiate, FerroObjectImpl, Ref};
use ferroui_controls::{AppBuilder, Application, ApplicationImpl, ApplicationImplExt, Control, NewApplication, Window};
use ferroui_view::prelude::*;
use ferroui_view::reactive::Owner;
use std::cell::RefCell;
use std::rc::Rc;

/// Adds the fonts of the application: Inter for text, Noto Mono for code and Noto Color Emoji.
/// Call it after `.with_inter_font()`.
pub fn configure_ferrogram_fonts(builder: AppBuilder) -> AppBuilder {
    builder
        .configure_fonts(|manager| {
            ferroui_base::platform::register_assets(
                "FerroGram.Fonts",
                &[
                    (
                        "/Assets/NotoMono-Regular.ttf",
                        include_bytes!(
                            "../../../FerroUI/samples/EditorDemo.Browser/Assets/NotoMono-Regular.ttf"
                        ),
                    ),
                    (
                        "/Assets/NotoColorEmoji-Catalog.ttf",
                        include_bytes!(
                            "../../../FerroUI/samples/ControlCatalog/Assets/FallbackFonts/NotoColorEmoji-Catalog.ttf"
                        ),
                    ),
                ],
            );
            manager.add_font_collection(Rc::new(EmbeddedFontCollection::new(
                UriRef::parse_absolute("fonts:FerroGram").expect("valid font collection key"),
                UriRef::parse_absolute("ferres://FerroGram.Fonts/Assets")
                    .expect("valid font asset source"),
            )));
        })
        .with(Rc::new(FontManagerOptions {
            default_family_name: Some("fonts:Inter#Inter".to_string()),
            font_fallbacks: Some(vec![
                FontFallback {
                    font_family: FontFamily::parse("fonts:FerroGram#Noto Color Emoji")
                        .expect("valid emoji font family"),
                    unicode_range: UnicodeRange::parse(
                        "U+200D, U+2795-2796, U+2B50, U+1F3FB-1F3FF, U+1F44C, U+1F466-1F46A, U+1F600, U+1F980",
                    )
                    .expect("valid emoji unicode range"),
                },
                FontFallback {
                    font_family: FontFamily::parse("fonts:FerroGram#Noto Mono")
                        .expect("valid mono fallback family"),
                    unicode_range: UnicodeRange::parse("U+2500-257F, U+2580-259F")
                        .expect("valid box-drawing unicode range"),
                },
            ]),
            ..FontManagerOptions::default()
        }))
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
        instantiate(Self::construct())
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
        if let Some(app) = weak.upgrade() {
            ferrogram_theme::apply(&app, theme);
        }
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
        host().on_files(Rc::new(composer::files_dropped));

        let owner = Owner::new_root();
        let app: Ref<FerroGramApp> = this.to_ref();
        owner.with(|| {
            client().start();
            ui().follow_client();
            follow_theme(&app);
        });

        let lifetime = this.application_lifetime();
        if let Some(desktop) = lifetime.as_ref().and_then(|l| l.as_classic_desktop_style_application_lifetime()) {
            let window = owner.with(|| {
                window()
                    .title("FerroGram")
                    .width(1320.0)
                    .height(860.0)
                    .min_width(340.0)
                    .min_height(420.0)
                    .child(rsx! { Shell {} })
                    .into_element()
                    .mount()
                    .cast::<Window>()
                    .expect("the root is a window")
            });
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
            let root: Ref<Control> = owner.with(|| rsx! { Shell {} }.mount());
            single.set_main_view(Some(root));
        }
        Self::parent_on_framework_initialization_completed(this);
    }
}
