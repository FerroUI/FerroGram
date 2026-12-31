//! Modern, serene, familiar Telegram × WinUI 3 Fluent 2 Sign-In screen powered by
//! pure-Rust MTProto 2.0 (`crates/ferrogram-mtproto`) and ProGPU vector rendering.
//!
//! Design highlights:
//! - Ambient ProGPU aurora wallpaper backdrop (`WallpaperVariant::LoginAmbient`)
//! - Minimal floating top bar (encrypted MTProto status chip + Theme toggle + Settings)
//! - Clean single-focus Telegram sign-in flow:
//!   - **Phone Sign-In** (compact single-row country pills -> large rounded phone input -> full-width
//!     Telegram-blue `Next` pill button -> OTP -> automatic 2FA SRP-6a -> Sign-Up)
//!   - **QR Code Sign-In** (live ISO ProGPU `QrCodeView`, auto-selected when API keys are present)
//!   - **Bot Token Sign-In** (MTProto `auth.importBotAuthorization` + HTTPS Bot API)
//! - Discreet collapsible **Telegram API Setup** drawer tucked cleanly at the bottom (never a wall
//!   of inputs or DC grids cluttering the sign-in hero!).

use crate::icons::{
    vector_icon, ICON_LOCK, ICON_PALETTE, ICON_PHONE, ICON_QR, ICON_REFRESH, ICON_SETTINGS,
    ICON_SHIELD, ICON_TELEGRAM,
};
use crate::state::{AppState, ViewportMode};
use crate::telegram_service::{platform_copy_text, platform_open_url, TelegramAuthState};
use ferrogram_controls::{ChatWallpaper, QrCodeView, WallpaperVariant};
use ferrogram_theme::{Radius, ThemePalette};
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::media::{FontWeight, TextWrapping};
use ferroui_view::prelude::*;
use std::rc::Rc;

const QUICK_DIAL_CODES: [(&str, &str); 6] = [
    ("PL", "+48"),
    ("US", "+1"),
    ("UK", "+44"),
    ("DE", "+49"),
    ("FR", "+33"),
    ("UA", "+380"),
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
    let is_compact_height = state.viewport_height.get() < 520.0;

    let auth_state = state.telegram.auth_state.borrow().clone();
    let last_error = state.telegram.last_error.borrow().clone();
    let busy_label = state.telegram.busy_label.borrow().clone();
    let has_creds = state.telegram.has_api_credentials();
    let (saved_api_id, saved_api_hash, saved_dc) = state.telegram.api_credentials();

    // 0 = Phone, 1 = QR Code, 2 = Bot Token
    // Desktop with API keys opens straight to Telegram QR Login; otherwise clean Phone Sign-In!
    let active_mode = use_signal(|| if has_creds && !is_mobile { 1u8 } else { 0u8 });
    let phone_input = use_signal(|| "+48 ".to_string());
    let code_input = use_signal(String::new);
    let password_input = use_signal(String::new);
    let first_name_input = use_signal(String::new);
    let last_name_input = use_signal(String::new);
    let bot_token_input = use_signal(String::new);
    let bot_chat_input = use_signal(String::new);

    // Collapsible API Setup sheet — ALWAYS collapsed by default for a clean, familiar Telegram hero!
    let show_api_sheet = use_signal(|| false);
    let api_prompt_hint = use_signal(|| Option::<String>::None);
    let api_id_input = use_signal(|| {
        if saved_api_id > 0 {
            saved_api_id.to_string()
        } else {
            String::new()
        }
    });
    let api_hash_input = use_signal(|| saved_api_hash.clone());

    let status_badge = auth_state.status_badge();
    let is_encrypted_ready = state.telegram.is_transport_ready();
    let is_connecting = matches!(auth_state, TelegramAuthState::Connecting { .. });
    let status_dot_color = if is_encrypted_ready {
        p.online_green
    } else if is_connecting {
        p.accent_light
    } else {
        p.accent
    };

    let emblem_grad = linear_gradient(&[
        (0.0, ThemePalette::color(p.accent_light)),
        (1.0, ThemePalette::color(p.accent_dark)),
    ]);

    let card_max_width = if is_mobile { 400.0 } else { 420.0 };
    let outer_pad = if is_mobile {
        (16.0, 12.0)
    } else if is_compact_height {
        (20.0, 10.0)
    } else {
        (24.0, 24.0)
    };
    let card_pad = if is_mobile {
        (22.0, 24.0)
    } else if is_compact_height {
        (24.0, 16.0)
    } else {
        (32.0, 30.0)
    };
    let emblem_size = if is_compact_height { 56.0 } else { 72.0 };
    let qr_side = if is_mobile { 196.0 } else { 216.0 };

    let mode = active_mode.get();
    let headline = match &auth_state {
        TelegramAuthState::PasswordRequired { .. } => "Enter Cloud Password",
        TelegramAuthState::PhoneCodeSent { .. } => "Check Your Telegram",
        TelegramAuthState::SignUpRequired { .. } => "Create Your Profile",
        _ => match mode {
            1 => "Log in by QR Code",
            2 => "Sign in as Bot",
            _ => "Sign in to Telegram",
        },
    };
    let subtitle = match &auth_state {
        TelegramAuthState::PasswordRequired { hint, .. } => {
            if hint.is_empty() {
                "Your account is protected with Two-Step Verification.".to_string()
            } else {
                format!("Hint: {hint}")
            }
        }
        TelegramAuthState::PhoneCodeSent { phone, code_type, .. } => {
            format!("We sent a verification code to {phone} via {code_type}.")
        }
        TelegramAuthState::SignUpRequired { phone, .. } => {
            format!("Enter your name to finish signing up for {phone}.")
        }
        _ => match mode {
            1 => "Scan with Telegram on your phone to sign in instantly.".to_string(),
            2 => "Connect a @BotFather token over MTProto 2.0 or HTTPS.".to_string(),
            _ => "Confirm your country code and enter your phone number.".to_string(),
        },
    };

    rsx! {
        Grid {
            background: ThemePalette::color(p.window_bg),

            // ── Layer 0: Bespoke ProGPU Atmospheric Ambient Wallpaper ─────────────────────────
            ChatWallpaper {
                theme: theme,
                variant: WallpaperVariant::LoginAmbient,
            }

            // ── Layer 1: Floating Top Chrome + Centered Serene Sign-In Card ───────────────────
            Grid {
                row_definitions: [auto(), star(1.0)],

                // Whisper-clean floating top bar (transparent — lets ambient aurora shine through!)
                Border {
                    Grid.row: 0,
                    padding: if is_mobile { (14.0, 12.0) } else { (24.0, 16.0) },
                    Grid {
                        column_definitions: [star(1.0), auto()],

                        // Left: Minimal FerroGram Brand + Live MTProto 2.0 Encryption Chip
                        StackPanel {
                            Grid.column: 0,
                            orientation: Orientation::Horizontal,
                            spacing: 10.0,
                            vertical_alignment: VerticalAlignment::Center,
                            Border {
                                background: ThemePalette::color(p.surface_elevated),
                                border_brush: ThemePalette::color(p.border_subtle),
                                border_thickness: 1.0,
                                corner_radius: Radius::CONTROL,
                                min_height: 36.0,
                                padding: (11.0, 6.0),
                                StackPanel {
                                    orientation: Orientation::Horizontal,
                                    spacing: 7.0,
                                    vertical_alignment: VerticalAlignment::Center,
                                    if is_encrypted_ready || is_connecting {
                                        Border {
                                            width: 7.5,
                                            height: 7.5,
                                            corner_radius: 3.75,
                                            background: ThemePalette::color(status_dot_color),
                                            vertical_alignment: VerticalAlignment::Center,
                                        }
                                    } else {
                                        { vector_icon(ICON_SHIELD, 14.0, p.accent_light) }
                                    }
                                    TextBlock {
                                        text: status_badge,
                                        foreground: ThemePalette::color(p.text_secondary),
                                        font_size: 11.5,
                                        font_weight: FontWeight::Medium,
                                        vertical_alignment: VerticalAlignment::Center,
                                    }
                                }
                            }
                        }

                        // Right: Floating Theme Toggle + Settings Button (uniform 36px height)
                        StackPanel {
                            Grid.column: 1,
                            orientation: Orientation::Horizontal,
                            spacing: 8.0,
                            vertical_alignment: VerticalAlignment::Center,
                            Button {
                                class: "fg-pill",
                                min_width: 36.0,
                                min_height: 36.0,
                                padding: (9.0, 5.0),
                                on_click: {
                                    let st = state.clone();
                                    move |_| st.set_theme(theme.next())
                                },
                                { vector_icon(ICON_PALETTE, 16.0, p.accent_light) }
                            }
                            Button {
                                class: "fg-pill",
                                min_height: 36.0,
                                padding: (12.0, 5.0),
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
                                    { vector_icon(ICON_SETTINGS, 15.5, p.text_primary) }
                                    TextBlock {
                                        text: "Settings",
                                        foreground: ThemePalette::color(p.text_primary),
                                        font_size: 12.5,
                                        font_weight: FontWeight::Medium,
                                        vertical_alignment: VerticalAlignment::Center,
                                    }
                                }
                            }
                        }
                    }
                }

                // Centered Scrollable Telegram Sign-In Hero
                ScrollViewer {
                    Grid.row: 1,
                    Border {
                        padding: outer_pad,
                        StackPanel {
                            horizontal_alignment: HorizontalAlignment::Center,
                            vertical_alignment: VerticalAlignment::Center,
                            max_width: card_max_width,
                            spacing: 14.0,

                            // Sculpted Fluent 2 Elevated Dialog Card
                            Border {
                                background: ThemePalette::color(p.surface_elevated),
                                border_brush: ThemePalette::color(p.border_subtle),
                                border_thickness: 1.0,
                                corner_radius: Radius::DIALOG,
                                padding: card_pad,
                                StackPanel {
                                    spacing: if is_compact_height { 12.0 } else { 18.0 },

                                    // 1. Luminous Gradient Telegram Emblem + Clean Headline
                                    StackPanel {
                                        spacing: 8.0,
                                        horizontal_alignment: HorizontalAlignment::Center,
                                        Border {
                                            width: emblem_size,
                                            height: emblem_size,
                                            corner_radius: emblem_size / 2.0,
                                            background: emblem_grad,
                                            horizontal_alignment: HorizontalAlignment::Center,
                                            Grid {
                                                Border {
                                                    horizontal_alignment: HorizontalAlignment::Center,
                                                    vertical_alignment: VerticalAlignment::Center,
                                                    margin: (0.0, 0.0, 2.0, 0.0),
                                                    { vector_icon(ICON_TELEGRAM, emblem_size * 0.48, 0xFFFFFFFF) }
                                                }
                                            }
                                        }
                                        TextBlock {
                                            text: headline,
                                            foreground: ThemePalette::color(p.text_primary),
                                            font_size: if is_mobile { 22.0 } else { 24.0 },
                                            font_weight: FontWeight::Bold,
                                            horizontal_alignment: HorizontalAlignment::Center,
                                        }
                                        TextBlock {
                                            text: subtitle,
                                            foreground: ThemePalette::color(p.text_secondary),
                                            font_size: 13.0,
                                            text_wrapping: TextWrapping::Wrap,
                                            horizontal_alignment: HorizontalAlignment::Center,
                                        }
                                    }

                                    // Error / Busy Banners (only shown when active)
                                    if let Some(err) = last_error {
                                        Border {
                                            background: ThemePalette::color(0x22F43F5E),
                                            border_brush: ThemePalette::color(p.danger),
                                            border_thickness: 1.0,
                                            corner_radius: Radius::SURFACE,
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
                                            corner_radius: Radius::SURFACE,
                                            padding: (12.0, 9.0),
                                            TextBlock {
                                                text: busy,
                                                foreground: ThemePalette::color(p.accent_light),
                                                font_size: 12.0,
                                                font_weight: FontWeight::SemiBold,
                                                text_wrapping: TextWrapping::Wrap,
                                                horizontal_alignment: HorizontalAlignment::Center,
                                            }
                                        }
                                    }

                                    // ── Auth Step Branch: 2FA / OTP / SignUp ──────────────────
                                    if let TelegramAuthState::PasswordRequired { .. } = auth_state {
                                        StackPanel {
                                            spacing: 12.0,
                                            TextBox {
                                                class: "fg-input",
                                                placeholder_text: "Cloud password",
                                                password_char: '●',
                                                text: password_input.two_way(),
                                                min_height: 44.0,
                                                font_size: 14.5,
                                                padding: (14.0, 10.0),
                                            }
                                            Button {
                                                class: "fg-accent",
                                                min_height: 44.0,
                                                horizontal_alignment: HorizontalAlignment::Stretch,
                                                font_weight: FontWeight::SemiBold,
                                                font_size: 14.5,
                                                on_click: {
                                                    let st = state.clone();
                                                    move |_| st.telegram.submit_2fa_password(password_input.get())
                                                },
                                                "Unlock Account"
                                            }
                                            Button {
                                                class: "fg-ghost",
                                                min_height: 36.0,
                                                horizontal_alignment: HorizontalAlignment::Center,
                                                on_click: {
                                                    let st = state.clone();
                                                    move |_| st.telegram.reset_login_step()
                                                },
                                                TextBlock {
                                                    text: "Back",
                                                    foreground: ThemePalette::color(p.text_secondary),
                                                    font_size: 13.0,
                                                }
                                            }
                                        }
                                    } else if let TelegramAuthState::PhoneCodeSent { .. } = auth_state {
                                        StackPanel {
                                            spacing: 12.0,
                                            TextBox {
                                                class: "fg-input",
                                                placeholder_text: "5-digit verification code",
                                                text: code_input.two_way(),
                                                min_height: 46.0,
                                                font_size: 16.0,
                                                padding: (14.0, 10.0),
                                            }
                                            Button {
                                                class: "fg-accent",
                                                min_height: 44.0,
                                                horizontal_alignment: HorizontalAlignment::Stretch,
                                                font_weight: FontWeight::SemiBold,
                                                font_size: 14.5,
                                                on_click: {
                                                    let st = state.clone();
                                                    move |_| st.telegram.submit_phone_code(code_input.get())
                                                },
                                                "Verify & Sign In"
                                            }
                                            Button {
                                                class: "fg-ghost",
                                                min_height: 36.0,
                                                horizontal_alignment: HorizontalAlignment::Center,
                                                on_click: {
                                                    let st = state.clone();
                                                    move |_| st.telegram.reset_login_step()
                                                },
                                                TextBlock {
                                                    text: "Edit Phone Number",
                                                    foreground: ThemePalette::color(p.accent_light),
                                                    font_size: 13.0,
                                                    font_weight: FontWeight::Medium,
                                                }
                                            }
                                        }
                                    } else if let TelegramAuthState::SignUpRequired { .. } = auth_state {
                                        StackPanel {
                                            spacing: 10.0,
                                            TextBox {
                                                class: "fg-input",
                                                placeholder_text: "First name",
                                                text: first_name_input.two_way(),
                                                min_height: 42.0,
                                                padding: (14.0, 9.0),
                                            }
                                            TextBox {
                                                class: "fg-input",
                                                placeholder_text: "Last name (optional)",
                                                text: last_name_input.two_way(),
                                                min_height: 42.0,
                                                padding: (14.0, 9.0),
                                            }
                                            Button {
                                                class: "fg-accent",
                                                min_height: 44.0,
                                                horizontal_alignment: HorizontalAlignment::Stretch,
                                                font_weight: FontWeight::SemiBold,
                                                font_size: 14.5,
                                                on_click: {
                                                    let st = state.clone();
                                                    move |_| st.telegram.submit_sign_up(first_name_input.get(), last_name_input.get())
                                                },
                                                "Complete Sign Up"
                                            }
                                        }
                                    } else if mode == 0 {
                                        // ── Mode 0: Authentic Telegram Phone Sign-In ──────────
                                        StackPanel {
                                            spacing: 14.0,

                                            // Clean single-row country dial quick-picks
                                            Grid {
                                                column_definitions: [
                                                    star(1.0),
                                                    star(1.0),
                                                    star(1.0),
                                                    star(1.0),
                                                    star(1.0),
                                                    star(1.0),
                                                ],
                                                for entry in QUICK_DIAL_CODES.iter().enumerate() {
                                                    Button {
                                                        key: entry.1.0,
                                                        Grid.column: entry.0 as i32,
                                                        class: if phone_input.get().starts_with(entry.1.1) {
                                                            "fg-pill-active"
                                                        } else {
                                                            "fg-ghost"
                                                        },
                                                        min_height: 32.0,
                                                        padding: (4.0, 4.0),
                                                        margin: (2.0, 0.0, 2.0, 0.0),
                                                        horizontal_alignment: HorizontalAlignment::Stretch,
                                                        font_size: 11.5,
                                                        font_weight: if phone_input.get().starts_with(entry.1.1) {
                                                            FontWeight::SemiBold
                                                        } else {
                                                            FontWeight::Normal
                                                        },
                                                        on_click: {
                                                            let dial = entry.1.1;
                                                            move |_| phone_input.set(format!("{dial} "))
                                                        },
                                                        { entry.1.1 }
                                                    }
                                                }
                                            }

                                            // Crisp Fluent 2 phone input
                                            TextBox {
                                                class: "fg-input",
                                                placeholder_text: "+48 500 123 456",
                                                text: phone_input.two_way(),
                                                min_height: 44.0,
                                                font_size: 15.5,
                                                padding: (14.0, 10.0),
                                            }

                                            // Primary Telegram-blue full-width Fluent 2 CTA
                                            Button {
                                                class: "fg-accent",
                                                min_height: 44.0,
                                                horizontal_alignment: HorizontalAlignment::Stretch,
                                                font_weight: FontWeight::SemiBold,
                                                font_size: 14.5,
                                                on_click: {
                                                    let st = state.clone();
                                                    move |_| {
                                                        if !st.telegram.has_api_credentials() {
                                                            show_api_sheet.set(true);
                                                            api_prompt_hint.set(Some(
                                                                "Add your free api_id & api_hash below to connect directly to Telegram MTProto 2.0.".to_string(),
                                                            ));
                                                        } else {
                                                            api_prompt_hint.set(None);
                                                            st.telegram.send_phone_code(phone_input.get());
                                                        }
                                                    }
                                                },
                                                "Next"
                                            }

                                            // Authentic Telegram secondary links (QR Code + Bot Token)
                                            StackPanel {
                                                spacing: 4.0,
                                                horizontal_alignment: HorizontalAlignment::Center,
                                                Button {
                                                    class: "fg-ghost",
                                                    min_height: 38.0,
                                                    padding: (14.0, 6.0),
                                                    horizontal_alignment: HorizontalAlignment::Center,
                                                    on_click: {
                                                        let st = state.clone();
                                                        move |_| {
                                                            active_mode.set(1);
                                                            if st.telegram.has_api_credentials()
                                                                && !matches!(
                                                                    *st.telegram.auth_state.borrow(),
                                                                    TelegramAuthState::QrCodePending { .. }
                                                                )
                                                            {
                                                                st.telegram.start_qr_login();
                                                            }
                                                        }
                                                    },
                                                    StackPanel {
                                                        orientation: Orientation::Horizontal,
                                                        spacing: 7.0,
                                                        vertical_alignment: VerticalAlignment::Center,
                                                        { vector_icon(ICON_QR, 15.0, p.accent_light) }
                                                        TextBlock {
                                                            text: "Log in by QR Code",
                                                            foreground: ThemePalette::color(p.accent_light),
                                                            font_size: 13.5,
                                                            font_weight: FontWeight::SemiBold,
                                                        }
                                                    }
                                                }
                                                Button {
                                                    class: "fg-ghost",
                                                    min_height: 32.0,
                                                    padding: (10.0, 4.0),
                                                    horizontal_alignment: HorizontalAlignment::Center,
                                                    on_click: move |_| active_mode.set(2),
                                                    TextBlock {
                                                        text: "Sign in with Bot Token",
                                                        foreground: ThemePalette::color(p.text_tertiary),
                                                        font_size: 12.0,
                                                    }
                                                }
                                            }
                                        }
                                    } else if mode == 1 {
                                        // ── Mode 1: Authentic Telegram QR Code Login ──────────
                                        StackPanel {
                                            spacing: 14.0,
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
                                                        text: "3. Point your phone at this screen to confirm",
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
                                                        min_height: 36.0,
                                                        padding: (12.0, 6.0),
                                                        on_click: {
                                                            let st = state.clone();
                                                            let link = url.clone();
                                                            move |_| {
                                                                platform_copy_text(&link);
                                                                st.notify("Copied tg://login link");
                                                            }
                                                        },
                                                        "Copy Link"
                                                    }
                                                    Button {
                                                        class: "fg-pill",
                                                        min_height: 36.0,
                                                        padding: (12.0, 6.0),
                                                        on_click: {
                                                            let st = state.clone();
                                                            move |_| st.telegram.start_qr_login()
                                                        },
                                                        StackPanel {
                                                            orientation: Orientation::Horizontal,
                                                            spacing: 5.0,
                                                            vertical_alignment: VerticalAlignment::Center,
                                                            { vector_icon(ICON_REFRESH, 14.0, p.text_primary) }
                                                            TextBlock {
                                                                text: "Refresh",
                                                                font_size: 12.0,
                                                                foreground: ThemePalette::color(p.text_primary),
                                                            }
                                                        }
                                                    }
                                                }
                                            } else {
                                                Border {
                                                    width: 152.0,
                                                    height: 152.0,
                                                    corner_radius: Radius::SURFACE,
                                                    background: ThemePalette::color(p.surface_bg),
                                                    border_brush: ThemePalette::color(p.border_subtle),
                                                    border_thickness: 1.0,
                                                    horizontal_alignment: HorizontalAlignment::Center,
                                                    Grid {
                                                        Border {
                                                            horizontal_alignment: HorizontalAlignment::Center,
                                                            vertical_alignment: VerticalAlignment::Center,
                                                            { vector_icon(ICON_QR, 72.0, p.accent_light) }
                                                        }
                                                    }
                                                }
                                                Button {
                                                    class: "fg-accent",
                                                    min_height: 44.0,
                                                    horizontal_alignment: HorizontalAlignment::Stretch,
                                                    font_weight: FontWeight::SemiBold,
                                                    font_size: 14.5,
                                                    on_click: {
                                                        let st = state.clone();
                                                        move |_| {
                                                            if !st.telegram.has_api_credentials() {
                                                                show_api_sheet.set(true);
                                                                api_prompt_hint.set(Some(
                                                                    "Enter your free api_id & api_hash below to generate a live Telegram QR token.".to_string(),
                                                                ));
                                                            } else {
                                                                api_prompt_hint.set(None);
                                                                st.telegram.start_qr_login();
                                                            }
                                                        }
                                                    },
                                                    "Generate Live QR Code"
                                                }
                                            }

                                            Button {
                                                class: "fg-ghost",
                                                min_height: 38.0,
                                                padding: (14.0, 6.0),
                                                on_click: move |_| active_mode.set(0),
                                                StackPanel {
                                                    orientation: Orientation::Horizontal,
                                                    spacing: 7.0,
                                                    vertical_alignment: VerticalAlignment::Center,
                                                    { vector_icon(ICON_PHONE, 15.0, p.accent_light) }
                                                    TextBlock {
                                                        text: "Log in by Phone Number",
                                                        foreground: ThemePalette::color(p.accent_light),
                                                        font_size: 13.5,
                                                        font_weight: FontWeight::SemiBold,
                                                    }
                                                }
                                            }
                                        }
                                    } else {
                                        // ── Mode 2: Bot Token Login ───────────────────────────
                                        StackPanel {
                                            spacing: 12.0,
                                            TextBox {
                                                class: "fg-input",
                                                placeholder_text: "123456789:AAH... (@BotFather token)",
                                                text: bot_token_input.two_way(),
                                                min_height: 42.0,
                                                padding: (14.0, 9.0),
                                            }
                                            TextBox {
                                                class: "fg-input",
                                                placeholder_text: "Optional chat ID (for HTTPS Bot API)",
                                                text: bot_chat_input.two_way(),
                                                min_height: 42.0,
                                                padding: (14.0, 9.0),
                                            }
                                            Grid {
                                                column_definitions: [star(1.0), star(1.0)],
                                                Button {
                                                    Grid.column: 0,
                                                    class: "fg-accent",
                                                    min_height: 40.0,
                                                    margin: (0.0, 0.0, 4.0, 0.0),
                                                    horizontal_alignment: HorizontalAlignment::Stretch,
                                                    font_weight: FontWeight::SemiBold,
                                                    on_click: {
                                                        let st = state.clone();
                                                        move |_| {
                                                            if !st.telegram.has_api_credentials() {
                                                                show_api_sheet.set(true);
                                                                api_prompt_hint.set(Some(
                                                                    "MTProto Bot login needs api_id & api_hash (or use Bot API HTTPS with just a bot token).".to_string(),
                                                                ));
                                                            } else {
                                                                st.telegram.login_bot_token(bot_token_input.get());
                                                            }
                                                        }
                                                    },
                                                    "MTProto Bot"
                                                }
                                                Button {
                                                    Grid.column: 1,
                                                    class: "fg-pill",
                                                    min_height: 40.0,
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
                                                    "Bot API HTTPS"
                                                }
                                            }
                                            Button {
                                                class: "fg-ghost",
                                                min_height: 36.0,
                                                horizontal_alignment: HorizontalAlignment::Center,
                                                on_click: move |_| active_mode.set(0),
                                                TextBlock {
                                                    text: "Back to Phone Sign-In",
                                                    foreground: ThemePalette::color(p.accent_light),
                                                    font_size: 13.0,
                                                    font_weight: FontWeight::Medium,
                                                }
                                            }
                                        }
                                    }

                                    // ── Discreet Collapsible API Setup Drawer ─────────────────
                                    if show_api_sheet.get() {
                                        Border {
                                            background: ThemePalette::color(p.surface_bg),
                                            border_brush: ThemePalette::color(p.border_subtle),
                                            border_thickness: 1.0,
                                            corner_radius: Radius::SURFACE,
                                            padding: (14.0, 12.0),
                                            StackPanel {
                                                spacing: 9.0,
                                                TextBlock {
                                                    text: api_prompt_hint.get().unwrap_or_else(|| {
                                                        "Enter your personal Telegram api_id & api_hash from my.telegram.org/apps (stored locally on this device).".to_string()
                                                    }),
                                                    foreground: ThemePalette::color(p.text_secondary),
                                                    font_size: 11.5,
                                                    text_wrapping: TextWrapping::Wrap,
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
                                                Grid {
                                                    column_definitions: [star(1.0), auto()],
                                                    Button {
                                                        Grid.column: 0,
                                                        class: "fg-accent",
                                                        min_height: 38.0,
                                                        margin: (0.0, 0.0, 6.0, 0.0),
                                                        horizontal_alignment: HorizontalAlignment::Stretch,
                                                        font_size: 12.5,
                                                        font_weight: FontWeight::SemiBold,
                                                        on_click: {
                                                            let st = state.clone();
                                                            move |_| {
                                                                let id = api_id_input.get().trim().parse::<i32>().unwrap_or(0);
                                                                let hash = api_hash_input.get().trim().to_string();
                                                                st.telegram.save_api_credentials(id, hash, saved_dc);
                                                                if id > 0 {
                                                                    show_api_sheet.set(false);
                                                                    api_prompt_hint.set(None);
                                                                }
                                                            }
                                                        },
                                                        "Save API Keys"
                                                    }
                                                    Button {
                                                        Grid.column: 1,
                                                        class: "fg-pill",
                                                        min_height: 38.0,
                                                        padding: (12.0, 6.0),
                                                        font_size: 12.0,
                                                        on_click: move |_| platform_open_url("https://my.telegram.org/apps"),
                                                        "Get Keys ↗"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            // Subtle Footer Disclosure Chip (outside the hero card — ultra clean!)
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 8.0,
                                horizontal_alignment: HorizontalAlignment::Center,
                                Button {
                                    class: "fg-ghost",
                                    min_height: 32.0,
                                    padding: (12.0, 5.0),
                                    on_click: move |_| show_api_sheet.update(|v| *v = !*v),
                                    StackPanel {
                                        orientation: Orientation::Horizontal,
                                        spacing: 6.0,
                                        vertical_alignment: VerticalAlignment::Center,
                                        if has_creds {
                                            Border {
                                                width: 7.0,
                                                height: 7.0,
                                                corner_radius: 3.5,
                                                background: ThemePalette::color(p.online_green),
                                                vertical_alignment: VerticalAlignment::Center,
                                            }
                                        } else {
                                            { vector_icon(ICON_LOCK, 13.0, p.text_tertiary) }
                                        }
                                        TextBlock {
                                            text: if has_creds {
                                                format!("Telegram API Ready (DC{saved_dc})")
                                            } else if show_api_sheet.get() {
                                                "Hide API Setup".to_string()
                                            } else {
                                                "Configure Telegram API ID".to_string()
                                            },
                                            foreground: ThemePalette::color(p.text_secondary),
                                            font_size: 12.0,
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
