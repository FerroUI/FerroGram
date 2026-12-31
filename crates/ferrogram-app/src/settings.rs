//! Responsive WinUI 3 Settings page (`SettingsView`) featuring:
//! - Real WinUI 3 `ToggleSwitch` for **Demo Mode** (strictly OFF by default!)
//! - Live Telegram Account & Session controls (profile, DC status, sync, Sign Out)
//! - Telegram API Credentials (`api_id`, `api_hash`, DC1–DC5 selector)
//! - All 5 WinUI 3 Custom Theme Palettes + Compact Density `ToggleSwitch` + FerroDock Preset selector
//! - ProGPU Engine & MTProto 2.0 Layer 222 diagnostics

use crate::icons::{vector_icon, ICON_BACK, ICON_LOCK, ICON_PALETTE, ICON_REFRESH, ICON_SETTINGS, ICON_TELEGRAM};
use crate::state::{AppState, ViewportMode};
use crate::telegram_service::{platform_open_url, validate_api_credentials, TelegramAuthState};
use ferrogram_dock::WorkspacePreset;
use ferrogram_mtproto::{dc_endpoint, TELEGRAM_DCS, TELEGRAM_LAYER};
use ferrogram_theme::{Radius, ThemePalette, ThemePreset};
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::media::{FontWeight, TextWrapping};
use ferroui_controls::{Dock, ToggleSwitch};
use ferroui_view::prelude::*;
use std::rc::Rc;

/// Full-page responsive WinUI 3 Settings view reachable from `NavigationView` footer AND
/// directly from the Real Telegram Sign-In screen.
#[component(rerender)]
pub fn SettingsView(
    state: Rc<AppState>,
    show_back_to_login: bool,
    #[prop(default = true)] show_header: bool,
) -> Element {
    let _rev = state.revision.get();
    let theme = state.theme_preset.get();
    let p = theme.palette();
    let demo_on = state.demo_mode.get();
    let compact = state.compact_density.get();
    let active_layout = state.layout_preset.get();
    let vp_mode = state.viewport_mode();
    let is_mobile = vp_mode == ViewportMode::Mobile;

    let auth_state = state.telegram.auth_state.borrow().clone();
    let (saved_api_id, saved_api_hash, saved_dc) = state.telegram.api_credentials();

    let last_synced = use_signal(|| (saved_api_id, saved_api_hash.clone(), saved_dc));
    let api_id_input = use_signal(|| {
        if saved_api_id > 0 {
            saved_api_id.to_string()
        } else {
            String::new()
        }
    });
    let api_hash_input = use_signal(|| saved_api_hash.clone());
    let dc_selected = use_signal(|| saved_dc);
    let api_validation_err = use_signal(|| Option::<String>::None);

    let current_saved = (saved_api_id, saved_api_hash.clone(), saved_dc);
    if last_synced.get() != current_saved {
        last_synced.set(current_saved);
        api_id_input.set(if saved_api_id > 0 {
            saved_api_id.to_string()
        } else {
            String::new()
        });
        api_hash_input.set(saved_api_hash.clone());
        dc_selected.set(saved_dc);
    }

    let pad_outer = if is_mobile { (12.0, 12.0) } else { (24.0, 20.0) };
    let renderer_name = state.renderer_label.borrow().clone();
    let (vp_w, vp_h) = (state.viewport_width.get() as u32, state.viewport_height.get() as u32);

    rsx! {
        Grid {
            background: ThemePalette::color(p.window_bg),
            row_definitions: [auto(), star(1.0)],

            // ── Settings Header Bar (hidden when Mobile shell already renders the top bar) ────
            if show_header {
                Border {
                    Grid.row: 0,
                    background: ThemePalette::color(p.header_bg),
                    border_brush: ThemePalette::color(p.divider),
                    border_thickness: (0.0, 0.0, 0.0, 1.0),
                    padding: if is_mobile { (12.0, 10.0) } else { (22.0, 13.0) },
                    DockPanel {
                        if show_back_to_login {
                            Button {
                                DockPanel.dock: Dock::Left,
                                class: "fg-pill",
                                min_height: 36.0,
                                padding: (13.0, 6.0),
                                margin: (0.0, 0.0, 14.0, 0.0),
                                on_click: {
                                    let st = state.clone();
                                    move |_| {
                                        st.show_settings_on_login.set(false);
                                        st.bump();
                                    }
                                },
                                StackPanel {
                                    orientation: Orientation::Horizontal,
                                    spacing: 6.0,
                                    vertical_alignment: VerticalAlignment::Center,
                                    { vector_icon(ICON_BACK, 16.0, p.text_primary) }
                                    TextBlock {
                                        text: "Sign In",
                                        foreground: ThemePalette::color(p.text_primary),
                                        font_size: 12.5,
                                        font_weight: FontWeight::SemiBold,
                                    }
                                }
                            }
                        }
                        Border {
                            clip_to_bounds: true,
                            vertical_alignment: VerticalAlignment::Center,
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 9.0,
                                vertical_alignment: VerticalAlignment::Center,
                                { vector_icon(ICON_SETTINGS, 19.0, p.accent_light) }
                                StackPanel {
                                    spacing: 1.0,
                                    TextBlock {
                                        text: "Settings",
                                        foreground: ThemePalette::color(p.text_primary),
                                        font_size: 16.5,
                                        font_weight: FontWeight::Bold,
                                    }
                                    TextBlock {
                                        text: if is_mobile {
                                            "MTProto 2.0 · Demo Mode"
                                        } else {
                                            "Telegram MTProto 2.0 · Demo Mode · WinUI 3 Theme"
                                        },
                                        foreground: ThemePalette::color(p.text_secondary),
                                        font_size: 11.0,
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // ── Scrollable Full-Width Mobile / Centered Desktop Settings Cards ───────────────
            ScrollViewer {
                Grid.row: 1,
                Border {
                    padding: pad_outer,
                    StackPanel {
                        max_width: 720.0,
                        min_width: if is_mobile { 0.0 } else { 620.0 },
                        horizontal_alignment: if is_mobile {
                            HorizontalAlignment::Stretch
                        } else {
                            HorizontalAlignment::Center
                        },
                        spacing: 14.0,

                        // 1. DEMO MODE CARD (Strictly controlled by this WinUI 3 ToggleSwitch!)
                        Border {
                            background: ThemePalette::color(p.surface_elevated),
                            border_brush: ThemePalette::color(if demo_on { p.accent } else { p.border_subtle }),
                            border_thickness: 1.0,
                            corner_radius: Radius::SURFACE,
                            padding: (16.0, 14.0),
                            Grid {
                                column_definitions: [star(1.0), auto()],
                                StackPanel {
                                    Grid.column: 0,
                                    spacing: 4.0,
                                    margin: (0.0, 0.0, 12.0, 0.0),
                                    StackPanel {
                                        orientation: Orientation::Horizontal,
                                        spacing: 8.0,
                                        vertical_alignment: VerticalAlignment::Center,
                                        TextBlock {
                                            text: "Demo Mode",
                                            foreground: ThemePalette::color(p.text_primary),
                                            font_size: 15.0,
                                            font_weight: FontWeight::SemiBold,
                                        }
                                        Border {
                                            background: ThemePalette::color(if demo_on { p.accent_subtle } else { p.surface_bg }),
                                            corner_radius: Radius::MICRO,
                                            padding: (6.0, 2.0),
                                            TextBlock {
                                                text: if demo_on { "ACTIVE" } else { "OFF" },
                                                foreground: ThemePalette::color(if demo_on { p.accent_light } else { p.text_tertiary }),
                                                font_size: 10.0,
                                                font_weight: FontWeight::Bold,
                                            }
                                        }
                                    }
                                    TextBlock {
                                        text: "Load the offline showcase workspace (chats, forum topics, FerroText IDE, PDF Viewer, Markdown Studio, Voice Stage & @FerroBot). Turn OFF to use your real Telegram account.",
                                        foreground: ThemePalette::color(p.text_secondary),
                                        font_size: 12.0,
                                        text_wrapping: TextWrapping::Wrap,
                                    }
                                }
                                ToggleSwitch {
                                    Grid.column: 1,
                                    vertical_alignment: VerticalAlignment::Center,
                                    is_checked: Some(demo_on),
                                    on_content: "On",
                                    off_content: "Off",
                                    on_is_checked_changed: {
                                        let st = state.clone();
                                        move |args| {
                                            if let Some(ts) = args.source().and_then(|s| s.cast::<ToggleSwitch>()) {
                                                let checked = ts.is_checked().unwrap_or(false);
                                                if checked != st.demo_mode.get() {
                                                    st.set_demo_mode(checked);
                                                }
                                            }
                                        }
                                    },
                                }
                            }
                        }

                        // 2. TELEGRAM ACCOUNT & LIVE MTPROTO SESSION CARD
                        Border {
                            background: ThemePalette::color(p.surface_elevated),
                            border_brush: ThemePalette::color(p.border_subtle),
                            border_thickness: 1.0,
                            corner_radius: Radius::SURFACE,
                            padding: (16.0, 14.0),
                            StackPanel {
                                spacing: 10.0,
                                StackPanel {
                                    orientation: Orientation::Horizontal,
                                    spacing: 8.0,
                                    vertical_alignment: VerticalAlignment::Center,
                                    { vector_icon(ICON_TELEGRAM, 18.0, p.accent_light) }
                                    TextBlock {
                                        text: "Telegram Account (MTProto 2.0)",
                                        foreground: ThemePalette::color(p.text_primary),
                                        font_size: 14.5,
                                        font_weight: FontWeight::SemiBold,
                                    }
                                }

                                if let TelegramAuthState::Authorized { ref name, ref handle, ref phone, dc_id, .. } = auth_state {
                                    StackPanel {
                                        spacing: 8.0,
                                        TextBlock {
                                            text: format!("{name} (@{handle}) · {phone}"),
                                            foreground: ThemePalette::color(p.text_primary),
                                            font_size: 13.5,
                                            font_weight: FontWeight::SemiBold,
                                            text_wrapping: TextWrapping::Wrap,
                                        }
                                        TextBlock {
                                            text: format!(
                                                "Connected to {} ({}) · Layer {TELEGRAM_LAYER}",
                                                dc_endpoint(dc_id).label,
                                                dc_endpoint(dc_id).region
                                            ),
                                            foreground: ThemePalette::color(p.online_green),
                                            font_size: 12.0,
                                        }
                                        WrapPanel {
                                            Button {
                                                class: "fg-pill",
                                                min_height: 36.0,
                                                padding: (14.0, 6.0),
                                                margin: (0.0, 0.0, 8.0, 6.0),
                                                on_click: {
                                                    let st = state.clone();
                                                    move |_| {
                                                        st.telegram.sync_full_workspace();
                                                        st.notify("Syncing Telegram dialogs & contacts...");
                                                    }
                                                },
                                                StackPanel {
                                                    orientation: Orientation::Horizontal,
                                                    spacing: 6.0,
                                                    vertical_alignment: VerticalAlignment::Center,
                                                    { vector_icon(ICON_REFRESH, 15.0, p.text_primary) }
                                                    TextBlock {
                                                        text: "Sync Now",
                                                        font_size: 12.5,
                                                        foreground: ThemePalette::color(p.text_primary),
                                                    }
                                                }
                                            }
                                            Button {
                                                class: "fg-pill",
                                                min_height: 36.0,
                                                padding: (14.0, 6.0),
                                                margin: (0.0, 0.0, 8.0, 6.0),
                                                on_click: {
                                                    let st = state.clone();
                                                    move |_| st.telegram.logout()
                                                },
                                                TextBlock {
                                                    text: "Sign Out",
                                                    font_size: 12.5,
                                                    font_weight: FontWeight::SemiBold,
                                                    foreground: ThemePalette::color(p.danger),
                                                }
                                            }
                                        }
                                    }
                                } else {
                                    StackPanel {
                                        spacing: 8.0,
                                        TextBlock {
                                            text: format!("Not signed in · Transport: {}", auth_state.status_badge()),
                                            foreground: ThemePalette::color(p.text_secondary),
                                            font_size: 12.5,
                                            text_wrapping: TextWrapping::Wrap,
                                        }
                                        Button {
                                            class: "fg-accent",
                                            min_height: 38.0,
                                            padding: (16.0, 7.0),
                                            horizontal_alignment: HorizontalAlignment::Left,
                                            on_click: {
                                                let st = state.clone();
                                                move |_| {
                                                    if st.demo_mode.get() {
                                                        st.set_demo_mode(false);
                                                    }
                                                    st.show_settings_on_login.set(false);
                                                    st.bump();
                                                }
                                            },
                                            "Sign In to Real Telegram"
                                        }
                                    }
                                }
                            }
                        }

                        // 3. TELEGRAM API CREDENTIALS & DATACENTER CARD
                        Border {
                            background: ThemePalette::color(p.surface_elevated),
                            border_brush: ThemePalette::color(p.border_subtle),
                            border_thickness: 1.0,
                            corner_radius: Radius::SURFACE,
                            padding: (16.0, 14.0),
                            StackPanel {
                                spacing: 10.0,
                                StackPanel {
                                    orientation: Orientation::Horizontal,
                                    spacing: 8.0,
                                    vertical_alignment: VerticalAlignment::Center,
                                    { vector_icon(ICON_LOCK, 17.0, p.accent_light) }
                                    TextBlock {
                                        text: "Telegram API Credentials & Datacenter",
                                        foreground: ThemePalette::color(p.text_primary),
                                        font_size: 14.5,
                                        font_weight: FontWeight::SemiBold,
                                    }
                                }
                                TextBlock {
                                    text: "Register your own free api_id & api_hash at my.telegram.org/apps. Credentials stay strictly in your device's local storage.",
                                    foreground: ThemePalette::color(p.text_secondary),
                                    font_size: 12.0,
                                    text_wrapping: TextWrapping::Wrap,
                                }
                                if let Some(val_err) = api_validation_err.get() {
                                    Border {
                                        background: ThemePalette::color(0x22F43F5E),
                                        border_brush: ThemePalette::color(p.danger),
                                        border_thickness: 1.0,
                                        corner_radius: Radius::CONTROL,
                                        padding: (10.0, 7.0),
                                        TextBlock {
                                            text: val_err,
                                            foreground: ThemePalette::color(p.text_primary),
                                            font_size: 11.5,
                                            text_wrapping: TextWrapping::Wrap,
                                        }
                                    }
                                }
                                TextBox {
                                    class: "fg-input",
                                    placeholder_text: "api_id (numeric)",
                                    text: api_id_input.two_way(),
                                    min_height: 40.0,
                                    padding: (12.0, 8.0),
                                }
                                TextBox {
                                    class: "fg-input",
                                    placeholder_text: "api_hash (32-char hex)",
                                    text: api_hash_input.two_way(),
                                    min_height: 40.0,
                                    padding: (12.0, 8.0),
                                }
                                WrapPanel {
                                    for dc in TELEGRAM_DCS {
                                        Button {
                                            key: dc.dc_id.to_string(),
                                            class: if dc_selected.get() == dc.dc_id { "fg-pill-active" } else { "fg-pill" },
                                            min_height: 34.0,
                                            padding: (10.0, 5.0),
                                            margin: (0.0, 0.0, 6.0, 6.0),
                                            font_size: 11.5,
                                            on_click: move |_| dc_selected.set(dc.dc_id),
                                            { format!("{} ({})", dc.label, dc.region) }
                                        }
                                    }
                                }
                                WrapPanel {
                                    Button {
                                        class: "fg-accent",
                                        min_height: 38.0,
                                        padding: (16.0, 7.0),
                                        margin: (0.0, 0.0, 8.0, 6.0),
                                        on_click: {
                                            let st = state.clone();
                                            move |_| {
                                                match validate_api_credentials(&api_id_input.get(), &api_hash_input.get()) {
                                                    Ok((id, hash)) => {
                                                        api_validation_err.set(None);
                                                        st.telegram.save_api_credentials(id, hash, dc_selected.get());
                                                    }
                                                    Err(msg) => {
                                                        api_validation_err.set(Some(msg));
                                                    }
                                                }
                                            }
                                        },
                                        "Save & Reconnect DC"
                                    }
                                    Button {
                                        class: "fg-pill",
                                        min_height: 38.0,
                                        padding: (14.0, 7.0),
                                        margin: (0.0, 0.0, 8.0, 6.0),
                                        on_click: move |_| platform_open_url("https://my.telegram.org/apps"),
                                        "Open my.telegram.org/apps"
                                    }
                                }
                            }
                        }

                        // 4. APPEARANCE & WINUI 3 THEME CARD
                        Border {
                            background: ThemePalette::color(p.surface_elevated),
                            border_brush: ThemePalette::color(p.border_subtle),
                            border_thickness: 1.0,
                            corner_radius: Radius::SURFACE,
                            padding: (16.0, 14.0),
                            StackPanel {
                                spacing: 12.0,
                                StackPanel {
                                    orientation: Orientation::Horizontal,
                                    spacing: 8.0,
                                    vertical_alignment: VerticalAlignment::Center,
                                    { vector_icon(ICON_PALETTE, 18.0, p.accent_light) }
                                    TextBlock {
                                        text: "WinUI 3 Theme & Workspace",
                                        foreground: ThemePalette::color(p.text_primary),
                                        font_size: 14.5,
                                        font_weight: FontWeight::SemiBold,
                                    }
                                }

                                WrapPanel {
                                    for preset in ThemePreset::ALL {
                                        Border {
                                            key: preset.short_name(),
                                            margin: (0.0, 0.0, 8.0, 8.0),
                                            Button {
                                                class: if preset == theme { "fg-pill-active" } else { "fg-pill" },
                                                min_height: 36.0,
                                                padding: (12.0, 5.0),
                                                on_click: {
                                                    let st = state.clone();
                                                    move |_| st.set_theme(preset)
                                                },
                                                StackPanel {
                                                    orientation: Orientation::Horizontal,
                                                    spacing: 8.0,
                                                    vertical_alignment: VerticalAlignment::Center,
                                                    Border {
                                                        width: 14.0,
                                                        height: 14.0,
                                                        corner_radius: 7.0,
                                                        background: ThemePalette::color(preset.palette().accent),
                                                        border_brush: ThemePalette::color(p.border_strong),
                                                        border_thickness: 1.0,
                                                    }
                                                    TextBlock {
                                                        text: preset.label(),
                                                        font_size: 12.5,
                                                        font_weight: if preset == theme { FontWeight::SemiBold } else { FontWeight::Normal },
                                                        foreground: ThemePalette::color(if preset == theme { p.accent_light } else { p.text_primary }),
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }

                                // Compact Density WinUI 3 ToggleSwitch
                                Grid {
                                    column_definitions: [star(1.0), auto()],
                                    StackPanel {
                                        Grid.column: 0,
                                        spacing: 2.0,
                                        TextBlock {
                                            text: "WinUI 3 Compact Density",
                                            foreground: ThemePalette::color(p.text_primary),
                                            font_size: 13.0,
                                            font_weight: FontWeight::SemiBold,
                                        }
                                        TextBlock {
                                            text: "Tighter desktop paddings for high-density multi-pane layouts",
                                            foreground: ThemePalette::color(p.text_secondary),
                                            font_size: 11.5,
                                            text_wrapping: TextWrapping::Wrap,
                                        }
                                    }
                                    ToggleSwitch {
                                        Grid.column: 1,
                                        vertical_alignment: VerticalAlignment::Center,
                                        is_checked: Some(compact),
                                        on_content: "Compact",
                                        off_content: "Normal",
                                        on_is_checked_changed: {
                                            let st = state.clone();
                                            move |args| {
                                                if let Some(ts) = args.source().and_then(|s| s.cast::<ToggleSwitch>()) {
                                                    let checked = ts.is_checked().unwrap_or(false);
                                                    if checked != st.compact_density.get() {
                                                        st.set_compact_density(checked);
                                                    }
                                                }
                                            }
                                        },
                                    }
                                }

                                // Desktop FerroDock Layout Presets
                                StackPanel {
                                    spacing: 6.0,
                                    TextBlock {
                                        text: "Desktop FerroDock Preset (width ≥ 1140px)",
                                        foreground: ThemePalette::color(p.text_secondary),
                                        font_size: 12.0,
                                        font_weight: FontWeight::SemiBold,
                                    }
                                    WrapPanel {
                                        for layout in WorkspacePreset::ALL {
                                            Button {
                                                key: layout.short_label(),
                                                class: if layout == active_layout { "fg-pill-active" } else { "fg-pill" },
                                                min_height: 36.0,
                                                padding: (12.0, 5.0),
                                                margin: (0.0, 0.0, 6.0, 6.0),
                                                font_size: 12.0,
                                                on_click: {
                                                    let st = state.clone();
                                                    move |_| st.set_layout_preset(layout)
                                                },
                                                { layout.label() }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        // 5. DIAGNOSTICS & ENGINE INFO
                        Border {
                            background: ThemePalette::color(p.surface_bg),
                            border_brush: ThemePalette::color(p.border_subtle),
                            border_thickness: 1.0,
                            corner_radius: Radius::SURFACE,
                            padding: (14.0, 10.0),
                            StackPanel {
                                spacing: 4.0,
                                TextBlock {
                                    text: format!(
                                        "Engine: {renderer_name} · Viewport: {vp_w}×{vp_h} ({})",
                                        vp_mode.label()
                                    ),
                                    foreground: ThemePalette::color(p.text_secondary),
                                    font_size: 11.5,
                                    text_wrapping: TextWrapping::Wrap,
                                }
                                TextBlock {
                                    text: format!(
                                        "Protocol: Pure-Rust MTProto 2.0 (Layer {TELEGRAM_LAYER}, Obfuscated2, SRP-6a, ISO QR)"
                                    ),
                                    foreground: ThemePalette::color(p.text_tertiary),
                                    font_size: 11.0,
                                    text_wrapping: TextWrapping::Wrap,
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
