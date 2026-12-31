//! Authentic, mobile-first & desktop-centered Real Telegram Sign-In screen powered by
//! pure-Rust MTProto 2.0 (`crates/ferrogram-mtproto`) and ProGPU vector rendering.
//!
//! Features:
//! - Live Telegram MTProto 2.0 DC status pill (DC1–DC5 encrypted DH-2048 handshake indicator)
//! - 3 touch-friendly sign-in tabs: **QR Code** (ProGPU `QrCodeView` + copy deep link),
//!   **Phone** (country dial-code picker -> OTP verification -> automatic 2FA SRP-6a password -> Sign-Up),
//!   and **Bot Token** (MTProto `auth.importBotAuthorization` + Bot API HTTPS fallback)
//! - Collapsible Telegram API Credentials drawer (`api_id`, `api_hash`, DC selector, `my.telegram.org/apps`)
//! - Top-right Settings button so users can configure preferences or toggle Demo Mode strictly from Settings

use crate::icons::{
    vector_icon, ICON_LOCK, ICON_PHONE, ICON_QR, ICON_REFRESH, ICON_SETTINGS, ICON_TELEGRAM,
};
use crate::state::{AppState, ViewportMode};
use crate::telegram_service::{platform_copy_text, platform_open_url, TelegramAuthState};
use ferrogram_controls::QrCodeView;
use ferrogram_mtproto::TELEGRAM_DCS;
use ferrogram_theme::ThemePalette;
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::media::{FontWeight, TextWrapping};
use ferroui_controls::Dock;
use ferroui_view::prelude::*;
use std::rc::Rc;

const COUNTRY_CODES: [(&str, &str); 8] = [
    ("PL", "+48"),
    ("US", "+1"),
    ("UK", "+44"),
    ("DE", "+49"),
    ("FR", "+33"),
    ("UA", "+380"),
    ("NL", "+31"),
    ("JP", "+81"),
];

/// Full-screen responsive Real Telegram Sign-In experience shown whenever the user is not
/// signed into real Telegram and Demo Mode is OFF.
#[component(rerender)]
pub fn LoginView(state: Rc<AppState>) -> Element {
    let _rev = state.revision.get();
    let theme = state.theme_preset.get();
    let p = theme.palette();
    let vp_mode = state.viewport_mode();
    let is_mobile = vp_mode == ViewportMode::Mobile;

    let auth_state = state.telegram.auth_state.borrow().clone();
    let last_error = state.telegram.last_error.borrow().clone();
    let busy_label = state.telegram.busy_label.borrow().clone();
    let has_creds = state.telegram.has_api_credentials();
    let (saved_api_id, saved_api_hash, saved_dc) = state.telegram.api_credentials();

    // 0 = Phone, 1 = QR Code, 2 = Bot Token
    let active_tab = use_signal(|| if has_creds { 1u8 } else { 0u8 });
    let phone_input = use_signal(|| "+48 ".to_string());
    let code_input = use_signal(String::new);
    let password_input = use_signal(String::new);
    let first_name_input = use_signal(String::new);
    let last_name_input = use_signal(String::new);
    let bot_token_input = use_signal(String::new);
    let bot_chat_input = use_signal(String::new);

    let show_api_panel = use_signal(|| !has_creds);
    let api_id_input = use_signal(|| {
        if saved_api_id > 0 {
            saved_api_id.to_string()
        } else {
            String::new()
        }
    });
    let api_hash_input = use_signal(|| saved_api_hash.clone());
    let dc_selected = use_signal(|| saved_dc);

    let status_badge = auth_state.status_badge();
    let is_encrypted_ready = state.telegram.is_transport_ready();
    let status_dot_color = if is_encrypted_ready {
        p.online_green
    } else if matches!(auth_state, TelegramAuthState::Connecting { .. }) {
        p.accent_light
    } else {
        p.warning
    };

    let card_max_width = if is_mobile { 520.0 } else { 460.0 };
    let outer_pad = if is_mobile { (12.0, 10.0) } else { (24.0, 20.0) };
    let card_pad = if is_mobile { (16.0, 16.0) } else { (26.0, 24.0) };
    let qr_side = if is_mobile { 200.0 } else { 220.0 };

    rsx! {
        Grid {
            background: ThemePalette::color(p.window_bg),
            row_definitions: [auto(), star(1.0)],

            // ── Top Bar: Brand + Live MTProto DC Pill + Settings Gear ────────────────────────
            Border {
                Grid.row: 0,
                background: ThemePalette::color(p.header_bg),
                border_brush: ThemePalette::color(p.border_subtle),
                border_thickness: (0.0, 0.0, 0.0, 1.0),
                padding: if is_mobile { (12.0, 8.0) } else { (18.0, 10.0) },
                Grid {
                    column_definitions: [star(1.0), auto()],
                    StackPanel {
                        Grid.column: 0,
                        orientation: Orientation::Horizontal,
                        spacing: 10.0,
                        vertical_alignment: VerticalAlignment::Center,
                        Border {
                            width: 32.0,
                            height: 32.0,
                            corner_radius: 10.0,
                            background: ThemePalette::color(p.accent),
                            Grid {
                                Border {
                                    horizontal_alignment: HorizontalAlignment::Center,
                                    vertical_alignment: VerticalAlignment::Center,
                                    { vector_icon(ICON_TELEGRAM, 18.0, p.text_on_accent) }
                                }
                            }
                        }
                        StackPanel {
                            spacing: 1.0,
                            vertical_alignment: VerticalAlignment::Center,
                            TextBlock {
                                text: "FerroGram",
                                foreground: ThemePalette::color(p.text_primary),
                                font_weight: FontWeight::Bold,
                                font_size: 15.5,
                            }
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 5.0,
                                vertical_alignment: VerticalAlignment::Center,
                                Border {
                                    width: 7.0,
                                    height: 7.0,
                                    corner_radius: 3.5,
                                    background: ThemePalette::color(status_dot_color),
                                    vertical_alignment: VerticalAlignment::Center,
                                }
                                TextBlock {
                                    text: status_badge,
                                    foreground: ThemePalette::color(p.text_secondary),
                                    font_size: 11.0,
                                }
                            }
                        }
                    }

                    Button {
                        Grid.column: 1,
                        class: "fg-pill",
                        min_height: 38.0,
                        padding: (12.0, 6.0),
                        vertical_alignment: VerticalAlignment::Center,
                        on_click: {
                            let st = state.clone();
                            move |_| {
                                st.show_settings_on_login.set(true);
                                st.bump();
                            }
                        },
                        StackPanel {
                            orientation: Orientation::Horizontal,
                            spacing: 7.0,
                            vertical_alignment: VerticalAlignment::Center,
                            { vector_icon(ICON_SETTINGS, 16.0, p.text_primary) }
                            TextBlock {
                                text: "Settings",
                                foreground: ThemePalette::color(p.text_primary),
                                font_size: 12.5,
                                font_weight: FontWeight::SemiBold,
                                vertical_alignment: VerticalAlignment::Center,
                            }
                        }
                    }
                }
            }

            // ── Scrollable Centered Telegram Sign-In Card ────────────────────────────────────
            ScrollViewer {
                Grid.row: 1,
                Border {
                    padding: outer_pad,
                    StackPanel {
                        horizontal_alignment: HorizontalAlignment::Center,
                        vertical_alignment: VerticalAlignment::Center,
                        max_width: card_max_width,
                        spacing: 14.0,

                        Border {
                            background: ThemePalette::color(p.surface_elevated),
                            border_brush: ThemePalette::color(p.border_strong),
                            border_thickness: 1.0,
                            corner_radius: 16.0,
                            padding: card_pad,
                            StackPanel {
                                spacing: 14.0,

                                // Telegram Emblem + Headline
                                StackPanel {
                                    spacing: 6.0,
                                    horizontal_alignment: HorizontalAlignment::Center,
                                    Border {
                                        width: 60.0,
                                        height: 60.0,
                                        corner_radius: 30.0,
                                        background: ThemePalette::color(p.accent),
                                        horizontal_alignment: HorizontalAlignment::Center,
                                        Grid {
                                            Border {
                                                horizontal_alignment: HorizontalAlignment::Center,
                                                vertical_alignment: VerticalAlignment::Center,
                                                { vector_icon(ICON_TELEGRAM, 30.0, p.text_on_accent) }
                                            }
                                        }
                                    }
                                    TextBlock {
                                        text: "Sign in to Telegram",
                                        foreground: ThemePalette::color(p.text_primary),
                                        font_size: if is_mobile { 20.0 } else { 22.0 },
                                        font_weight: FontWeight::Bold,
                                        horizontal_alignment: HorizontalAlignment::Center,
                                    }
                                    TextBlock {
                                        text: "Direct MTProto 2.0 encrypted connection · Layer 222",
                                        foreground: ThemePalette::color(p.text_secondary),
                                        font_size: 12.0,
                                        text_wrapping: TextWrapping::Wrap,
                                        horizontal_alignment: HorizontalAlignment::Center,
                                    }
                                }

                                // Error / Busy Banners
                                if let Some(err) = last_error {
                                    Border {
                                        background: ThemePalette::color(0x28F43F5E),
                                        border_brush: ThemePalette::color(p.danger),
                                        border_thickness: 1.0,
                                        corner_radius: 10.0,
                                        padding: (12.0, 9.0),
                                        TextBlock {
                                            text: err,
                                            foreground: ThemePalette::color(p.text_primary),
                                            font_size: 12.0,
                                            text_wrapping: TextWrapping::Wrap,
                                        }
                                    }
                                }
                                if let Some(busy) = busy_label {
                                    Border {
                                        background: ThemePalette::color(p.accent_subtle),
                                        border_brush: ThemePalette::color(p.accent),
                                        border_thickness: 1.0,
                                        corner_radius: 10.0,
                                        padding: (12.0, 8.0),
                                        TextBlock {
                                            text: busy,
                                            foreground: ThemePalette::color(p.accent_light),
                                            font_size: 12.0,
                                            font_weight: FontWeight::SemiBold,
                                            text_wrapping: TextWrapping::Wrap,
                                        }
                                    }
                                }

                                // ── Auth Step Branch: 2FA / OTP / SignUp override tabs cleanly ──
                                if let TelegramAuthState::PasswordRequired { ref hint, .. } = auth_state {
                                    StackPanel {
                                        spacing: 12.0,
                                        StackPanel {
                                            orientation: Orientation::Horizontal,
                                            spacing: 8.0,
                                            vertical_alignment: VerticalAlignment::Center,
                                            { vector_icon(ICON_LOCK, 18.0, p.accent_light) }
                                            TextBlock {
                                                text: "Two-Step Verification (SRP-6a)",
                                                foreground: ThemePalette::color(p.text_primary),
                                                font_size: 15.0,
                                                font_weight: FontWeight::SemiBold,
                                            }
                                        }
                                        TextBlock {
                                            text: if hint.is_empty() {
                                                "Your Telegram account is protected with a cloud password.".to_string()
                                            } else {
                                                format!("Password hint: {hint}")
                                            },
                                            foreground: ThemePalette::color(p.text_secondary),
                                            font_size: 12.5,
                                            text_wrapping: TextWrapping::Wrap,
                                        }
                                        TextBox {
                                            class: "fg-input",
                                            placeholder_text: "Enter your cloud password",
                                            password_char: '●',
                                            text: password_input.two_way(),
                                            min_height: 44.0,
                                            padding: (12.0, 10.0),
                                        }
                                        Grid {
                                            column_definitions: [auto(), star(1.0)],
                                            Button {
                                                Grid.column: 0,
                                                class: "fg-pill",
                                                min_height: 44.0,
                                                padding: (14.0, 8.0),
                                                margin: (0.0, 0.0, 8.0, 0.0),
                                                on_click: {
                                                    let st = state.clone();
                                                    move |_| st.telegram.reset_login_step()
                                                },
                                                "Back"
                                            }
                                            Button {
                                                Grid.column: 1,
                                                class: "fg-accent",
                                                min_height: 44.0,
                                                horizontal_alignment: HorizontalAlignment::Stretch,
                                                on_click: {
                                                    let st = state.clone();
                                                    move |_| st.telegram.submit_2fa_password(password_input.get())
                                                },
                                                "Unlock Account"
                                            }
                                        }
                                    }
                                } else if let TelegramAuthState::PhoneCodeSent { ref phone, ref code_type, .. } = auth_state {
                                    StackPanel {
                                        spacing: 12.0,
                                        TextBlock {
                                            text: format!("Enter code for {phone}"),
                                            foreground: ThemePalette::color(p.text_primary),
                                            font_size: 15.5,
                                            font_weight: FontWeight::SemiBold,
                                        }
                                        TextBlock {
                                            text: format!("We sent a 5-digit login code via {code_type}."),
                                            foreground: ThemePalette::color(p.text_secondary),
                                            font_size: 12.5,
                                            text_wrapping: TextWrapping::Wrap,
                                        }
                                        TextBox {
                                            class: "fg-input",
                                            placeholder_text: "5-digit code (e.g. 12345)",
                                            text: code_input.two_way(),
                                            min_height: 46.0,
                                            font_size: 16.0,
                                            padding: (14.0, 10.0),
                                        }
                                        Grid {
                                            column_definitions: [auto(), star(1.0)],
                                            Button {
                                                Grid.column: 0,
                                                class: "fg-pill",
                                                min_height: 44.0,
                                                padding: (14.0, 8.0),
                                                margin: (0.0, 0.0, 8.0, 0.0),
                                                on_click: {
                                                    let st = state.clone();
                                                    move |_| st.telegram.reset_login_step()
                                                },
                                                "Edit Number"
                                            }
                                            Button {
                                                Grid.column: 1,
                                                class: "fg-accent",
                                                min_height: 44.0,
                                                horizontal_alignment: HorizontalAlignment::Stretch,
                                                on_click: {
                                                    let st = state.clone();
                                                    move |_| st.telegram.submit_phone_code(code_input.get())
                                                },
                                                "Verify & Sign In"
                                            }
                                        }
                                    }
                                } else if let TelegramAuthState::SignUpRequired { ref phone, .. } = auth_state {
                                    StackPanel {
                                        spacing: 10.0,
                                        TextBlock {
                                            text: format!("Create Telegram Profile ({phone})"),
                                            foreground: ThemePalette::color(p.text_primary),
                                            font_size: 15.0,
                                            font_weight: FontWeight::SemiBold,
                                        }
                                        TextBox {
                                            class: "fg-input",
                                            placeholder_text: "First name",
                                            text: first_name_input.two_way(),
                                            min_height: 44.0,
                                            padding: (12.0, 10.0),
                                        }
                                        TextBox {
                                            class: "fg-input",
                                            placeholder_text: "Last name (optional)",
                                            text: last_name_input.two_way(),
                                            min_height: 44.0,
                                            padding: (12.0, 10.0),
                                        }
                                        Button {
                                            class: "fg-accent",
                                            min_height: 44.0,
                                            horizontal_alignment: HorizontalAlignment::Stretch,
                                            on_click: {
                                                let st = state.clone();
                                                move |_| st.telegram.submit_sign_up(first_name_input.get(), last_name_input.get())
                                            },
                                            "Complete Registration"
                                        }
                                    }
                                } else {
                                    // ── Primary 3-Tab Switcher: Phone / QR Code / Bot Token ──
                                    StackPanel {
                                        spacing: 14.0,
                                        Grid {
                                            column_definitions: [star(1.0), star(1.0), star(1.0)],
                                            Button {
                                                Grid.column: 0,
                                                class: if active_tab.get() == 0 { "fg-pill-active" } else { "fg-pill" },
                                                min_height: 42.0,
                                                margin: (0.0, 0.0, 4.0, 0.0),
                                                horizontal_alignment: HorizontalAlignment::Stretch,
                                                on_click: move |_| active_tab.set(0),
                                                StackPanel {
                                                    orientation: Orientation::Horizontal,
                                                    spacing: 6.0,
                                                    horizontal_alignment: HorizontalAlignment::Center,
                                                    vertical_alignment: VerticalAlignment::Center,
                                                    { vector_icon(ICON_PHONE, 15.0, if active_tab.get() == 0 { p.accent_light } else { p.text_secondary }) }
                                                    TextBlock {
                                                        text: "Phone",
                                                        font_size: 12.5,
                                                        font_weight: FontWeight::SemiBold,
                                                        foreground: ThemePalette::color(if active_tab.get() == 0 { p.accent_light } else { p.text_primary }),
                                                    }
                                                }
                                            }
                                            Button {
                                                Grid.column: 1,
                                                class: if active_tab.get() == 1 { "fg-pill-active" } else { "fg-pill" },
                                                min_height: 42.0,
                                                margin: (2.0, 0.0, 2.0, 0.0),
                                                horizontal_alignment: HorizontalAlignment::Stretch,
                                                on_click: {
                                                    let st = state.clone();
                                                    move |_| {
                                                        active_tab.set(1);
                                                        if st.telegram.has_api_credentials()
                                                            && !matches!(*st.telegram.auth_state.borrow(), TelegramAuthState::QrCodePending { .. })
                                                        {
                                                            st.telegram.start_qr_login();
                                                        }
                                                    }
                                                },
                                                StackPanel {
                                                    orientation: Orientation::Horizontal,
                                                    spacing: 6.0,
                                                    horizontal_alignment: HorizontalAlignment::Center,
                                                    vertical_alignment: VerticalAlignment::Center,
                                                    { vector_icon(ICON_QR, 15.0, if active_tab.get() == 1 { p.accent_light } else { p.text_secondary }) }
                                                    TextBlock {
                                                        text: "QR Code",
                                                        font_size: 12.5,
                                                        font_weight: FontWeight::SemiBold,
                                                        foreground: ThemePalette::color(if active_tab.get() == 1 { p.accent_light } else { p.text_primary }),
                                                    }
                                                }
                                            }
                                            Button {
                                                Grid.column: 2,
                                                class: if active_tab.get() == 2 { "fg-pill-active" } else { "fg-pill" },
                                                min_height: 42.0,
                                                margin: (4.0, 0.0, 0.0, 0.0),
                                                horizontal_alignment: HorizontalAlignment::Stretch,
                                                on_click: move |_| active_tab.set(2),
                                                TextBlock {
                                                    text: "Bot Token",
                                                    font_size: 12.5,
                                                    font_weight: FontWeight::SemiBold,
                                                    horizontal_alignment: HorizontalAlignment::Center,
                                                    foreground: ThemePalette::color(if active_tab.get() == 2 { p.accent_light } else { p.text_primary }),
                                                }
                                            }
                                        }

                                        // ── Tab 0: Phone Number Login ────────────────────────
                                        if active_tab.get() == 0 {
                                            StackPanel {
                                                spacing: 10.0,
                                                TextBlock {
                                                    text: "Country code",
                                                    foreground: ThemePalette::color(p.text_secondary),
                                                    font_size: 11.5,
                                                    font_weight: FontWeight::SemiBold,
                                                }
                                                WrapPanel {
                                                    for entry in COUNTRY_CODES {
                                                        Button {
                                                            key: entry.0,
                                                            class: if phone_input.get().starts_with(entry.1) { "fg-pill-active" } else { "fg-pill" },
                                                            min_height: 34.0,
                                                            padding: (9.0, 4.0),
                                                            margin: (0.0, 0.0, 5.0, 5.0),
                                                            font_size: 11.5,
                                                            on_click: move |_| phone_input.set(format!("{} ", entry.1)),
                                                            { format!("{} {}", entry.0, entry.1) }
                                                        }
                                                    }
                                                }
                                                TextBlock {
                                                    text: "Phone number",
                                                    foreground: ThemePalette::color(p.text_secondary),
                                                    font_size: 11.5,
                                                    font_weight: FontWeight::SemiBold,
                                                }
                                                TextBox {
                                                    class: "fg-input",
                                                    placeholder_text: "+48 500 123 456",
                                                    text: phone_input.two_way(),
                                                    min_height: 46.0,
                                                    font_size: 15.0,
                                                    padding: (12.0, 10.0),
                                                }
                                                Button {
                                                    class: "fg-accent",
                                                    min_height: 46.0,
                                                    horizontal_alignment: HorizontalAlignment::Stretch,
                                                    font_weight: FontWeight::SemiBold,
                                                    font_size: 14.0,
                                                    on_click: {
                                                        let st = state.clone();
                                                        move |_| st.telegram.send_phone_code(phone_input.get())
                                                    },
                                                    "Send Verification Code"
                                                }
                                            }
                                        } else if active_tab.get() == 1 {
                                            // ── Tab 1: ProGPU QR Code Login ──────────────────
                                            StackPanel {
                                                spacing: 12.0,
                                                horizontal_alignment: HorizontalAlignment::Center,
                                                if let TelegramAuthState::QrCodePending { ref url, ref matrix, .. } = auth_state {
                                                    QrCodeView {
                                                        matrix: Some(matrix.clone()),
                                                        size: qr_side,
                                                        theme: theme,
                                                    }
                                                    StackPanel {
                                                        spacing: 4.0,
                                                        TextBlock {
                                                            text: "1. Open Telegram on your phone",
                                                            foreground: ThemePalette::color(p.text_secondary),
                                                            font_size: 12.5,
                                                            horizontal_alignment: HorizontalAlignment::Center,
                                                        }
                                                        TextBlock {
                                                            text: "2. Go to Settings → Devices → Link Desktop Device",
                                                            foreground: ThemePalette::color(p.text_secondary),
                                                            font_size: 12.5,
                                                            text_wrapping: TextWrapping::Wrap,
                                                            horizontal_alignment: HorizontalAlignment::Center,
                                                        }
                                                        TextBlock {
                                                            text: "3. Point your camera at this QR code",
                                                            foreground: ThemePalette::color(p.text_secondary),
                                                            font_size: 12.5,
                                                            horizontal_alignment: HorizontalAlignment::Center,
                                                        }
                                                    }
                                                    StackPanel {
                                                        orientation: Orientation::Horizontal,
                                                        spacing: 8.0,
                                                        horizontal_alignment: HorizontalAlignment::Center,
                                                        Button {
                                                            class: "fg-pill",
                                                            min_height: 40.0,
                                                            padding: (12.0, 6.0),
                                                            on_click: {
                                                                let st = state.clone();
                                                                let link = url.clone();
                                                                move |_| {
                                                                    platform_copy_text(&link);
                                                                    st.notify("Copied tg://login link to clipboard");
                                                                }
                                                            },
                                                            "Copy tg:// Link"
                                                        }
                                                        Button {
                                                            class: "fg-pill",
                                                            min_height: 40.0,
                                                            padding: (12.0, 6.0),
                                                            on_click: {
                                                                let st = state.clone();
                                                                move |_| st.telegram.start_qr_login()
                                                            },
                                                            StackPanel {
                                                                orientation: Orientation::Horizontal,
                                                                spacing: 6.0,
                                                                vertical_alignment: VerticalAlignment::Center,
                                                                { vector_icon(ICON_REFRESH, 15.0, p.text_primary) }
                                                                TextBlock {
                                                                    text: "Refresh QR",
                                                                    font_size: 12.5,
                                                                    foreground: ThemePalette::color(p.text_primary),
                                                                }
                                                            }
                                                        }
                                                    }
                                                } else {
                                                    QrCodeView {
                                                        matrix: None,
                                                        size: qr_side - 30.0,
                                                        theme: theme,
                                                    }
                                                    TextBlock {
                                                        text: if has_creds {
                                                            "Generate a live MTProto 2.0 QR token to sign in instantly with your phone."
                                                        } else {
                                                            "Add your free api_id & api_hash below (from my.telegram.org/apps) to generate a live Telegram QR code."
                                                        },
                                                        foreground: ThemePalette::color(p.text_secondary),
                                                        font_size: 12.5,
                                                        text_wrapping: TextWrapping::Wrap,
                                                        horizontal_alignment: HorizontalAlignment::Center,
                                                    }
                                                    Button {
                                                        class: "fg-accent",
                                                        min_height: 44.0,
                                                        padding: (20.0, 8.0),
                                                        on_click: {
                                                            let st = state.clone();
                                                            move |_| st.telegram.start_qr_login()
                                                        },
                                                        "Generate Live QR Code"
                                                    }
                                                }
                                            }
                                        } else {
                                            // ── Tab 2: Bot Token Login (MTProto + Bot API) ───
                                            StackPanel {
                                                spacing: 10.0,
                                                TextBlock {
                                                    text: "Sign in with a @BotFather token over MTProto 2.0 or live HTTPS Bot API.",
                                                    foreground: ThemePalette::color(p.text_secondary),
                                                    font_size: 12.0,
                                                    text_wrapping: TextWrapping::Wrap,
                                                }
                                                TextBox {
                                                    class: "fg-input",
                                                    placeholder_text: "123456789:AAH... (@BotFather token)",
                                                    text: bot_token_input.two_way(),
                                                    min_height: 44.0,
                                                    padding: (12.0, 10.0),
                                                }
                                                TextBox {
                                                    class: "fg-input",
                                                    placeholder_text: "Optional default chat ID (for Bot API sendMessage)",
                                                    text: bot_chat_input.two_way(),
                                                    min_height: 42.0,
                                                    padding: (12.0, 8.0),
                                                }
                                                Grid {
                                                    column_definitions: [star(1.0), star(1.0)],
                                                    Button {
                                                        Grid.column: 0,
                                                        class: "fg-accent",
                                                        min_height: 44.0,
                                                        margin: (0.0, 0.0, 4.0, 0.0),
                                                        horizontal_alignment: HorizontalAlignment::Stretch,
                                                        on_click: {
                                                            let st = state.clone();
                                                            move |_| st.telegram.login_bot_token(bot_token_input.get())
                                                        },
                                                        "MTProto Bot Sign-In"
                                                    }
                                                    Button {
                                                        Grid.column: 1,
                                                        class: "fg-pill",
                                                        min_height: 44.0,
                                                        margin: (4.0, 0.0, 0.0, 0.0),
                                                        horizontal_alignment: HorizontalAlignment::Stretch,
                                                        on_click: {
                                                            let st = state.clone();
                                                            move |_| {
                                                                st.connect_bot_api(
                                                                    "https://api.telegram.org".to_string(),
                                                                    bot_token_input.get(),
                                                                    bot_chat_input.get(),
                                                                );
                                                            }
                                                        },
                                                        "Bot API (HTTPS)"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }

                                // ── Collapsible Telegram API Credentials Panel ───────────────
                                Border {
                                    background: ThemePalette::color(p.surface_bg),
                                    border_brush: ThemePalette::color(p.border_subtle),
                                    border_thickness: 1.0,
                                    corner_radius: 12.0,
                                    padding: (12.0, 10.0),
                                    StackPanel {
                                        spacing: 8.0,
                                        DockPanel {
                                            Button {
                                                DockPanel.dock: Dock::Right,
                                                class: "fg-ghost",
                                                min_height: 32.0,
                                                padding: (8.0, 4.0),
                                                font_size: 11.5,
                                                on_click: move |_| show_api_panel.update(|v| *v = !*v),
                                                if show_api_panel.get() { "Hide" } else { "Configure" }
                                            }
                                            StackPanel {
                                                spacing: 1.0,
                                                vertical_alignment: VerticalAlignment::Center,
                                                TextBlock {
                                                    text: if has_creds {
                                                        format!("Telegram API · ID {saved_api_id} · DC{saved_dc}")
                                                    } else {
                                                        "Telegram API Credentials Required".to_string()
                                                    },
                                                    foreground: ThemePalette::color(if has_creds { p.text_primary } else { p.accent_light }),
                                                    font_weight: FontWeight::SemiBold,
                                                    font_size: 12.0,
                                                }
                                                TextBlock {
                                                    text: "Stored locally on this device only",
                                                    foreground: ThemePalette::color(p.text_tertiary),
                                                    font_size: 10.5,
                                                }
                                            }
                                        }

                                        if show_api_panel.get() {
                                            StackPanel {
                                                spacing: 8.0,
                                                TextBlock {
                                                    text: "Get your free api_id & api_hash at my.telegram.org/apps to connect directly to Telegram DC1–DC5.",
                                                    foreground: ThemePalette::color(p.text_secondary),
                                                    font_size: 11.5,
                                                    text_wrapping: TextWrapping::Wrap,
                                                }
                                                TextBox {
                                                    class: "fg-input",
                                                    placeholder_text: "api_id (numeric, e.g. 12345678)",
                                                    text: api_id_input.two_way(),
                                                    min_height: 40.0,
                                                    padding: (10.0, 8.0),
                                                }
                                                TextBox {
                                                    class: "fg-input",
                                                    placeholder_text: "api_hash (32-char hex string)",
                                                    text: api_hash_input.two_way(),
                                                    min_height: 40.0,
                                                    padding: (10.0, 8.0),
                                                }
                                                WrapPanel {
                                                    for dc in TELEGRAM_DCS {
                                                        Button {
                                                            key: dc.dc_id.to_string(),
                                                            class: if dc_selected.get() == dc.dc_id { "fg-pill-active" } else { "fg-pill" },
                                                            min_height: 32.0,
                                                            padding: (8.0, 4.0),
                                                            margin: (0.0, 0.0, 4.0, 4.0),
                                                            font_size: 11.0,
                                                            on_click: move |_| dc_selected.set(dc.dc_id),
                                                            { format!("DC{}", dc.dc_id) }
                                                        }
                                                    }
                                                }
                                                Grid {
                                                    column_definitions: [star(1.0), star(1.0)],
                                                    Button {
                                                        Grid.column: 0,
                                                        class: "fg-pill",
                                                        min_height: 38.0,
                                                        margin: (0.0, 0.0, 4.0, 0.0),
                                                        horizontal_alignment: HorizontalAlignment::Stretch,
                                                        on_click: move |_| platform_open_url("https://my.telegram.org/apps"),
                                                        "my.telegram.org"
                                                    }
                                                    Button {
                                                        Grid.column: 1,
                                                        class: "fg-accent",
                                                        min_height: 38.0,
                                                        margin: (4.0, 0.0, 0.0, 0.0),
                                                        horizontal_alignment: HorizontalAlignment::Stretch,
                                                        on_click: {
                                                            let st = state.clone();
                                                            move |_| {
                                                                let id = api_id_input.get().trim().parse::<i32>().unwrap_or(0);
                                                                let hash = api_hash_input.get().trim().to_string();
                                                                if id <= 0 || hash.len() < 16 {
                                                                    st.notify("Enter a valid numeric api_id and 32-character api_hash.");
                                                                    return;
                                                                }
                                                                st.telegram.save_api_credentials(id, hash, dc_selected.get());
                                                                show_api_panel.set(false);
                                                            }
                                                        },
                                                        "Save & Connect"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        // Subtle Settings pointer (Demo Mode is strictly inside Settings)
                        Border {
                            horizontal_alignment: HorizontalAlignment::Center,
                            padding: (8.0, 4.0),
                            Button {
                                class: "fg-ghost",
                                min_height: 38.0,
                                padding: (12.0, 6.0),
                                on_click: {
                                    let st = state.clone();
                                    move |_| {
                                        st.show_settings_on_login.set(true);
                                        st.bump();
                                    }
                                },
                                TextBlock {
                                    text: "Want to explore offline? Enable Demo Mode in Settings →",
                                    foreground: ThemePalette::color(p.text_secondary),
                                    font_size: 12.0,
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
