//! `FerroGramApp`: shared FerroUI `Application` subclass for desktop and WebAssembly browser hosts.

pub mod icons;
pub mod login;
pub mod modals;
pub mod settings;
pub mod shell;
pub mod state;
pub mod telegram_service;

pub use ferrogram_dock::WorkspacePreset;
pub use ferrogram_theme::ThemePreset;
pub use state::{
    active_state, set_http_fetcher, set_initial_demo_mode, set_initial_preset, set_initial_theme,
    set_initial_viewport, set_renderer_label, AppState, MobileDetail, ModalKind, NavDestination,
    ViewportMode,
};
pub use telegram_service::{
    set_auto_connect_mtproto, set_initial_api_credentials, set_platform_actions,
    set_socket_bridge, set_storage_bridge, PlatformActions, SocketBridge, SocketCallbacks,
    StorageBridge, TelegramAuthState, TelegramService,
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

        // Apply configured initial theme (in case URL query or persisted settings overrode default)
        FerroGramTheme::apply(
            this,
            app_state.theme_preset.get(),
            app_state.compact_density.get(),
        );

        // Start a 1-second timer for Voice Stage clock + MTProto keepalive pings & QR token auto-refresh
        let timer_state = app_state.clone();
        let timer = DispatcherTimer::run(
            move || {
                let active = timer_state.workspace.borrow().voice_call.active;
                if active {
                    timer_state.workspace.borrow_mut().tick_voice_call();
                    timer_state.bump();
                }
                timer_state.tick_toast_1s();
                timer_state.telegram.tick_1s();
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
                    .min_width(360.0)
                    .min_height(360.0)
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
    fn app_state_starts_in_real_telegram_mode_and_toggles_demo_mode_cleanly() {
        let owner = Owner::new_root();
        owner.with(|| {
            let st = AppState::new();
            // Demo Mode MUST default to OFF until enabled in Settings
            assert!(!st.demo_mode.get());
            assert!(!st.is_workspace_unlocked());
            assert_eq!(st.workspace.borrow().chats.len(), 0);

            // Turning Demo Mode ON loads the rich showcase workspace
            st.set_demo_mode(true);
            assert!(st.demo_mode.get());
            assert!(st.is_workspace_unlocked());
            assert!(st.workspace.borrow().chats.len() >= 8);

            // Theme, chat selection, and responsive viewport breakpoints work cleanly
            assert_eq!(st.theme_preset.get(), ThemePreset::TelegramCobalt);
            st.set_theme(ThemePreset::DaylightMica);
            assert_eq!(st.theme_preset.get(), ThemePreset::DaylightMica);

            st.update_viewport(390.0, 844.0);
            assert_eq!(st.viewport_mode(), ViewportMode::Mobile);
            st.open_chat(ChatId(1004), None);
            assert_eq!(st.mobile_detail.get(), MobileDetail::Chat(ChatId(1004)));
            st.navigate_back();
            assert_eq!(st.mobile_detail.get(), MobileDetail::None);

            st.update_viewport(844.0, 390.0);
            assert_eq!(st.viewport_mode(), ViewportMode::Tablet);

            st.update_viewport(1440.0, 900.0);
            assert_eq!(st.viewport_mode(), ViewportMode::Desktop);

            let diag = st.diagnostic_json();
            assert!(diag.contains("FerroGram"));
            assert!(diag.contains("\"demoMode\":true"));
            assert!(diag.contains("Daylight Mica"));

            // Turning Demo Mode OFF returns cleanly to real Telegram / Sign-In
            st.set_demo_mode(false);
            assert!(!st.demo_mode.get());
            assert!(!st.is_workspace_unlocked());
            assert_eq!(st.workspace.borrow().chats.len(), 0);
        });
        owner.dispose();
    }
}
