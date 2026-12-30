//! Declarative WinUI 3 modal overlays: Connect Live Telegram (Bot API / MTProto / Offline),
//! Create New Chat / Group / Channel, and Theme & Appearance Settings.

use crate::state::{AppState, ModalKind};
use ferrogram_core::{ChatKind, ConnectionMode};
use ferrogram_dock::WorkspacePreset;
use ferrogram_theme::{ThemePalette, ThemePreset};
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::media::{FontWeight, TextWrapping};
use ferroui_controls::Dock;
use ferroui_view::prelude::*;
use std::rc::Rc;

/// Renders the currently active modal dialog (if any) over a WinUI 3 smoke backdrop.
#[component(rerender)]
pub fn ModalLayer(state: Rc<AppState>) -> Element {
    let modal = state.active_modal.get();
    if modal == ModalKind::None {
        return Element::Empty;
    }
    let theme = state.theme_preset.get();
    let p = theme.palette();

    let content: Element = match modal {
        ModalKind::ConnectTelegram => rsx! { ConnectDialog { state: state.clone(), theme: theme } },
        ModalKind::NewChat => rsx! { NewChatDialog { state: state.clone(), theme: theme } },
        ModalKind::Settings => rsx! { SettingsDialog { state: state.clone(), theme: theme } },
        ModalKind::None => Element::Empty,
    };

    rsx! {
        Border {
            background: ThemePalette::color(0x88000000),
            Grid {
                Border {
                    horizontal_alignment: HorizontalAlignment::Center,
                    vertical_alignment: VerticalAlignment::Center,
                    width: 520.0,
                    background: ThemePalette::color(p.surface_elevated),
                    border_brush: ThemePalette::color(p.border_strong),
                    border_thickness: 1.0,
                    corner_radius: 12.0,
                    padding: (20.0, 18.0),
                    { content }
                }
            }
        }
    }
}

#[component(rerender)]
fn ConnectDialog(state: Rc<AppState>, theme: ThemePreset) -> Element {
    let p = theme.palette();
    let mode_tab = use_signal(|| 0u8); // 0 = Bot API, 1 = MTProto Gateway, 2 = Offline Instant
    let bot_token = use_signal(String::new);
    let api_base = use_signal(|| "https://api.telegram.org".to_string());
    let target_chat = use_signal(String::new);
    let mtproto_url = use_signal(|| "wss://pluto.web.telegram.org/apiws".to_string());
    let phone = use_signal(|| "+48 ".to_string());

    let current_status = state.workspace.borrow().connection_mode.short_label();

    rsx! {
        StackPanel {
            spacing: 12.0,

            DockPanel {
                Button {
                    DockPanel.dock: Dock::Right,
                    class: "fg-ghost",
                    padding: (8.0, 3.0),
                    on_click: {
                        let st = state.clone();
                        move |_| st.active_modal.set(ModalKind::None)
                    },
                    "✗"
                }
                StackPanel {
                    spacing: 2.0,
                    TextBlock {
                        text: "Connect Telegram Transport",
                        foreground: ThemePalette::color(p.text_primary),
                        font_weight: FontWeight::SemiBold,
                        font_size: 16.0,
                    }
                    TextBlock {
                        text: format!("Current: {current_status}"),
                        foreground: ThemePalette::color(p.accent_light),
                        font_size: 11.5,
                    }
                }
            }

            StackPanel {
                orientation: Orientation::Horizontal,
                spacing: 6.0,
                Button {
                    class: if mode_tab.get() == 0 { "fg-pill-active" } else { "fg-pill" },
                    padding: (10.0, 4.0),
                    on_click: move |_| mode_tab.set(0),
                    "Live Bot API (HTTPS)"
                }
                Button {
                    class: if mode_tab.get() == 1 { "fg-pill-active" } else { "fg-pill" },
                    padding: (10.0, 4.0),
                    on_click: move |_| mode_tab.set(1),
                    "MTProto Gateway"
                }
                Button {
                    class: if mode_tab.get() == 2 { "fg-pill-active" } else { "fg-pill" },
                    padding: (10.0, 4.0),
                    on_click: move |_| mode_tab.set(2),
                    "Offline Workspace"
                }
            }

            if mode_tab.get() == 0 {
                StackPanel {
                    spacing: 8.0,
                    TextBlock {
                        text: "Connect directly to Telegram's official Bot API using a token from @BotFather. Works live on both desktop and browser!",
                        foreground: ThemePalette::color(p.text_secondary),
                        font_size: 12.0,
                        text_wrapping: TextWrapping::Wrap,
                    }
                    TextBlock {
                        text: "Bot Token",
                        foreground: ThemePalette::color(p.text_secondary),
                        font_size: 11.5,
                        font_weight: FontWeight::SemiBold,
                    }
                    TextBox {
                        class: "fg-input",
                        placeholder_text: "123456789:AAH...",
                        text: bot_token.two_way(),
                        padding: (10.0, 6.0),
                    }
                    TextBlock {
                        text: "Default Target Chat ID (optional, for outgoing sendMessage)",
                        foreground: ThemePalette::color(p.text_secondary),
                        font_size: 11.5,
                        font_weight: FontWeight::SemiBold,
                    }
                    TextBox {
                        class: "fg-input",
                        placeholder_text: "@channelusername or numeric chat_id",
                        text: target_chat.two_way(),
                        padding: (10.0, 6.0),
                    }
                    TextBlock {
                        text: "API Base URL",
                        foreground: ThemePalette::color(p.text_secondary),
                        font_size: 11.5,
                    }
                    TextBox {
                        class: "fg-input",
                        text: api_base.two_way(),
                        padding: (10.0, 6.0),
                    }
                    StackPanel {
                        orientation: Orientation::Horizontal,
                        spacing: 8.0,
                        margin: (0.0, 6.0, 0.0, 0.0),
                        Button {
                            class: "fg-accent",
                            padding: (14.0, 7.0),
                            on_click: {
                                let st = state.clone();
                                move |_| {
                                    st.connect_bot_api(api_base.get(), bot_token.get(), target_chat.get());
                                }
                            },
                            "Verify & Connect (getMe)"
                        }
                        Button {
                            class: "fg-pill",
                            padding: (12.0, 7.0),
                            on_click: {
                                let st = state.clone();
                                move |_| st.poll_bot_api_updates()
                            },
                            "Sync getUpdates"
                        }
                    }
                }
            } else if mode_tab.get() == 1 {
                StackPanel {
                    spacing: 8.0,
                    TextBlock {
                        text: "Configure an MTProto 2.0 WebSocket bridge endpoint & phone session for user-account syncing:",
                        foreground: ThemePalette::color(p.text_secondary),
                        font_size: 12.0,
                        text_wrapping: TextWrapping::Wrap,
                    }
                    TextBlock {
                        text: "MTProto WebSocket Endpoint",
                        foreground: ThemePalette::color(p.text_secondary),
                        font_size: 11.5,
                    }
                    TextBox {
                        class: "fg-input",
                        text: mtproto_url.two_way(),
                        padding: (10.0, 6.0),
                    }
                    TextBlock {
                        text: "Phone Number",
                        foreground: ThemePalette::color(p.text_secondary),
                        font_size: 11.5,
                    }
                    TextBox {
                        class: "fg-input",
                        text: phone.two_way(),
                        padding: (10.0, 6.0),
                    }
                    Button {
                        class: "fg-accent",
                        horizontal_alignment: HorizontalAlignment::Left,
                        padding: (14.0, 7.0),
                        on_click: {
                            let st = state.clone();
                            move |_| {
                                {
                                    let mut ws = st.workspace.borrow_mut();
                                    ws.connection_mode = ConnectionMode::MtProtoGateway {
                                        endpoint: mtproto_url.get(),
                                        phone_number: phone.get(),
                                        dc_id: 2,
                                        connected: true,
                                    };
                                    ws.push_event(
                                        "MTProto",
                                        "Gateway",
                                        format!("Configured DC2 bridge {}", mtproto_url.get()),
                                        18,
                                        "READY",
                                    );
                                }
                                st.active_modal.set(ModalKind::None);
                                st.notify("MTProto DC2 Gateway configured");
                                st.bump();
                            }
                        },
                        "Save MTProto Gateway"
                    }
                }
            } else {
                StackPanel {
                    spacing: 10.0,
                    TextBlock {
                        text: "Instant Offline Workspace runs 100% locally in Rust/WASM with zero external network calls, full interactive @FerroBot slash commands, embedded PDF 1.4 documents, and ProGPU rendering.",
                        foreground: ThemePalette::color(p.text_secondary),
                        font_size: 12.5,
                        text_wrapping: TextWrapping::Wrap,
                    }
                    Button {
                        class: "fg-accent",
                        horizontal_alignment: HorizontalAlignment::Left,
                        padding: (14.0, 7.0),
                        on_click: {
                            let st = state.clone();
                            move |_| {
                                st.workspace.borrow_mut().connection_mode = ConnectionMode::LocalWorkspace;
                                st.active_modal.set(ModalKind::None);
                                st.notify("Switched to Instant Offline Workspace");
                                st.bump();
                            }
                        },
                        "Use Offline Instant Workspace"
                    }
                }
            }
        }
    }
}

#[component(rerender)]
fn NewChatDialog(state: Rc<AppState>, theme: ThemePreset) -> Element {
    let p = theme.palette();
    let title = use_signal(String::new);
    let description = use_signal(String::new);
    let kind_idx = use_signal(|| 0u8);

    rsx! {
        StackPanel {
            spacing: 12.0,
            DockPanel {
                Button {
                    DockPanel.dock: Dock::Right,
                    class: "fg-ghost",
                    padding: (8.0, 3.0),
                    on_click: {
                        let st = state.clone();
                        move |_| st.active_modal.set(ModalKind::None)
                    },
                    "✗"
                }
                TextBlock {
                    text: "Create New Conversation",
                    foreground: ThemePalette::color(p.text_primary),
                    font_weight: FontWeight::SemiBold,
                    font_size: 16.0,
                }
            }

            StackPanel {
                orientation: Orientation::Horizontal,
                spacing: 6.0,
                for kind_opt in [(0u8, "Direct"), (1, "Group"), (2, "Forum Supergroup"), (3, "Channel"), (4, "Secret E2E")] {
                    Button {
                        key: kind_opt.0 as u32,
                        class: if kind_idx.get() == kind_opt.0 { "fg-pill-active" } else { "fg-pill" },
                        padding: (9.0, 4.0),
                        font_size: 11.5,
                        on_click: move |_| kind_idx.set(kind_opt.0),
                        { kind_opt.1 }
                    }
                }
            }

            TextBlock {
                text: "Title",
                foreground: ThemePalette::color(p.text_secondary),
                font_size: 11.5,
            }
            TextBox {
                class: "fg-input",
                placeholder_text: "e.g. WebGPU Shaders Squad",
                text: title.two_way(),
                padding: (10.0, 6.0),
            }

            TextBlock {
                text: "Description",
                foreground: ThemePalette::color(p.text_secondary),
                font_size: 11.5,
            }
            TextBox {
                class: "fg-input",
                placeholder_text: "Optional topic or channel bio...",
                text: description.two_way(),
                padding: (10.0, 6.0),
            }

            StackPanel {
                orientation: Orientation::Horizontal,
                spacing: 8.0,
                horizontal_alignment: HorizontalAlignment::Right,
                Button {
                    class: "fg-ghost",
                    padding: (12.0, 6.0),
                    on_click: {
                        let st = state.clone();
                        move |_| st.active_modal.set(ModalKind::None)
                    },
                    "Cancel"
                }
                Button {
                    class: "fg-accent",
                    padding: (14.0, 6.0),
                    on_click: {
                        let st = state.clone();
                        move |_| {
                            let kind = match kind_idx.get() {
                                1 => ChatKind::Group,
                                2 => ChatKind::Supergroup { is_forum: true },
                                3 => ChatKind::Channel,
                                4 => ChatKind::SecretChat {
                                    fingerprint: "A1C4 · 990E · 55F2 · 11B8".to_string(),
                                },
                                _ => ChatKind::Private,
                            };
                            st.create_new_chat(title.get(), kind, description.get());
                        }
                    },
                    "Create & Open Tab"
                }
            }
        }
    }
}

#[component(rerender)]
fn SettingsDialog(state: Rc<AppState>, theme: ThemePreset) -> Element {
    let p = theme.palette();
    let compact = state.compact_density.get();
    let active_layout = state.layout_preset.get();

    rsx! {
        StackPanel {
            spacing: 14.0,
            DockPanel {
                Button {
                    DockPanel.dock: Dock::Right,
                    class: "fg-ghost",
                    padding: (8.0, 3.0),
                    on_click: {
                        let st = state.clone();
                        move |_| st.active_modal.set(ModalKind::None)
                    },
                    "✗"
                }
                StackPanel {
                    spacing: 2.0,
                    TextBlock {
                        text: "WinUI 3 Theme & Workspace Settings",
                        foreground: ThemePalette::color(p.text_primary),
                        font_weight: FontWeight::SemiBold,
                        font_size: 16.0,
                    }
                    TextBlock {
                        text: "Custom FerroGram design system built on FerroUI WinUITheme + ProGPU",
                        foreground: ThemePalette::color(p.text_secondary),
                        font_size: 11.5,
                    }
                }
            }

            TextBlock {
                text: "WINUI 3 COLOR PALETTES",
                foreground: ThemePalette::color(p.text_tertiary),
                font_weight: FontWeight::Bold,
                font_size: 10.5,
            }
            WrapPanel {
                orientation: Orientation::Horizontal,
                for preset in ThemePreset::ALL {
                    Button {
                        key: preset.short_name(),
                        class: if preset == theme { "fg-pill-active" } else { "fg-pill" },
                        margin: (0.0, 0.0, 8.0, 8.0),
                        padding: (10.0, 6.0),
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
                                border_brush: ThemePalette::color(preset.palette().border_strong),
                                border_thickness: 1.0,
                            }
                            TextBlock {
                                text: preset.label(),
                                foreground: ThemePalette::color(p.text_primary),
                                font_size: 12.0,
                            }
                        }
                    }
                }
            }

            TextBlock {
                text: "FERRODOCK WORKSPACE PRESETS",
                foreground: ThemePalette::color(p.text_tertiary),
                font_weight: FontWeight::Bold,
                font_size: 10.5,
            }
            WrapPanel {
                orientation: Orientation::Horizontal,
                for lp in WorkspacePreset::ALL {
                    Button {
                        key: lp.short_label(),
                        class: if lp == active_layout { "fg-pill-active" } else { "fg-pill" },
                        margin: (0.0, 0.0, 8.0, 8.0),
                        padding: (10.0, 5.0),
                        on_click: {
                            let st = state.clone();
                            move |_| st.set_layout_preset(lp)
                        },
                        { lp.label() }
                    }
                }
            }

            DockPanel {
                Button {
                    DockPanel.dock: Dock::Right,
                    class: if compact { "fg-pill-active" } else { "fg-pill" },
                    padding: (12.0, 5.0),
                    on_click: {
                        let st = state.clone();
                        move |_| st.toggle_density()
                    },
                    if compact { "Compact ON" } else { "Normal Density" }
                }
                StackPanel {
                    spacing: 1.0,
                    vertical_alignment: VerticalAlignment::Center,
                    TextBlock {
                        text: "WinUI 3 Control Density",
                        foreground: ThemePalette::color(p.text_primary),
                        font_weight: FontWeight::SemiBold,
                        font_size: 12.5,
                    }
                    TextBlock {
                        text: "Switches WinUITheme & FerroDock between Normal and Compact spacing",
                        foreground: ThemePalette::color(p.text_secondary),
                        font_size: 11.0,
                    }
                }
            }
        }
    }
}
