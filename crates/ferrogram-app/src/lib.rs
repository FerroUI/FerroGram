//! `FerroGramApp`: shared FerroUI `Application` subclass for desktop and WebAssembly browser hosts.

pub mod modals;
pub mod shell;
pub mod state;

pub use ferrogram_dock::WorkspacePreset;
pub use ferrogram_theme::ThemePreset;
pub use state::{
    active_state, set_http_fetcher, set_initial_preset, set_initial_theme, set_renderer_label,
    AppState, ModalKind,
};

use crate::shell::MainShell;
use ferrogram_theme::FerroGramTheme;
use ferroui_base::media::fonts::EmbeddedFontCollection;
use ferroui_base::media::{FontFallback, FontFamily, FontManagerOptions, UnicodeRange};
use ferroui_base::threading::{DispatcherPriority, DispatcherTimer};
use ferroui_base::utilities::UriRef;
use ferroui_base::{
    ferro_class, ferro_class_info, ferro_impl_classes, instantiate, FerroObjectImpl, Ref,
};
use ferroui_controls::{
    AppBuilder, Application, ApplicationImpl, ApplicationImplExt, Control, NewApplication, Window,
};
use ferroui_view::prelude::*;
use ferroui_view::reactive::Owner;
use std::rc::Rc;
use std::time::Duration;

/// Registers FerroGram's bundled monospace (`fonts:FerroGram#Noto Mono`) and emoji
/// (`fonts:FerroGram#Noto Color Emoji`) fallback fonts and sets `"fonts:Inter#Inter"` as the
/// default UI font family on both desktop and WebAssembly browser hosts.
///
/// Call this after `.with_inter_font()` on the host `AppBuilder`.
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
                        "U+200D, U+2600-27BF, U+2B00-2BFF, U+FE0F, U+1F000-1FAFF",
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

/// Main FerroUI `Application` class for FerroGram.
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
        Self {
            base: Application::construct(),
        }
    }

    pub fn new() -> Ref<Self> {
        instantiate(Self::construct())
    }
}

impl ApplicationImpl for FerroGramApp {
    fn initialize(this: &Self) {
        let initial_theme = state::active_state()
            .map(|s| s.theme_preset.get())
            .unwrap_or(ThemePreset::TelegramCobalt);
        FerroGramTheme::install(this, initial_theme, false);
    }

    fn on_framework_initialization_completed(this: &Self) {
        let lifetime = this.application_lifetime();
        let owner = Owner::new_root();
        let app_state = owner.with(AppState::new);

        // Apply configured initial theme (in case URL query overrode default before setup)
        FerroGramTheme::apply(this, app_state.theme_preset.get(), app_state.compact_density.get());

        // Start a 1-second timer for the live Voice Stage call clock & speaking visualizer
        let timer_state = app_state.clone();
        let timer = DispatcherTimer::run(
            move || {
                let active = timer_state.workspace.borrow().voice_call.active;
                if active {
                    timer_state.workspace.borrow_mut().tick_voice_call();
                    timer_state.bump();
                }
                true
            },
            Duration::from_secs(1),
            DispatcherPriority::BACKGROUND,
        );

        let shell_state = app_state.clone();
        if let Some(desktop) = lifetime
            .as_ref()
            .and_then(|l| l.as_classic_desktop_style_application_lifetime())
        {
            let window = owner.with(move || {
                window()
                    .title("FerroGram · Telegram for FerroUI ProGPU")
                    .width(1460.0)
                    .height(920.0)
                    .min_width(900.0)
                    .min_height(600.0)
                    .child(rsx! { MainShell { state: shell_state } })
                    .into_element()
                    .mount()
                    .cast::<Window>()
                    .expect("FerroGram desktop root is a Window")
            });
            let timer_cell = std::cell::RefCell::new(Some(timer));
            let owner_cell = std::cell::RefCell::new(Some(owner));
            window
                .closed(move || {
                    if let Some(t) = timer_cell.borrow_mut().take() {
                        t.dispose();
                    }
                    if let Some(o) = owner_cell.borrow_mut().take() {
                        o.dispose();
                    }
                })
                .detach();
            desktop.set_main_window(Some(window));
        } else if let Some(single) = lifetime
            .as_ref()
            .and_then(|l| l.as_single_view_application_lifetime())
        {
            let root: Ref<Control> = owner.with(move || {
                rsx! { MainShell { state: shell_state } }.mount()
            });
            // Keep voice timer alive for the single-view lifetime (Owner is Copy and persists until disposed).
            std::mem::forget(timer);
            single.set_main_view(Some(root));
        }

        Self::parent_on_framework_initialization_completed(this);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferrogram_core::ChatId;

    #[test]
    fn app_state_mounts_and_switches_themes_and_presets() {
        let owner = Owner::new_root();
        owner.with(|| {
            let st = AppState::new();
            assert_eq!(st.theme_preset.get(), ThemePreset::TelegramCobalt);
            st.set_theme(ThemePreset::DaylightMica);
            assert_eq!(st.theme_preset.get(), ThemePreset::DaylightMica);
            st.open_chat(ChatId(1004), None);
            assert_eq!(st.workspace.borrow().active_chat_id, ChatId(1004));
            let diag = st.diagnostic_json();
            assert!(diag.contains("FerroGram"));
            assert!(diag.contains("Daylight Mica"));
        });
        owner.dispose();
    }
}
