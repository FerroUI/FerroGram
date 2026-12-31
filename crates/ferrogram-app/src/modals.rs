//! Declarative WinUI 3 modal overlays (mobile & desktop responsive `NewChatDialog`).

use crate::icons::{vector_icon, ICON_CLOSE};
use crate::state::{AppState, ModalKind, ViewportMode};
use ferrogram_core::ChatKind;
use ferrogram_theme::{Radius, ThemePalette, ThemePreset};
use ferroui_base::input::{Key, KeyEventArgs, PointerPressedEventArgs};
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::media::{FontWeight, TextWrapping};
use ferroui_controls::Dock;
use ferroui_view::prelude::*;
use std::rc::Rc;

/// Renders the currently active modal dialog (if any) over a dismissible WinUI 3 smoke backdrop.
#[component(rerender)]
pub fn ModalLayer(state: Rc<AppState>) -> Element {
    let modal = state.active_modal.get();
    if modal == ModalKind::None {
        return Element::Empty;
    }
    let theme = state.theme_preset.get();
    let p = theme.palette();
    let is_mobile = state.viewport_mode() == ViewportMode::Mobile;

    let content: Element = match modal {
        ModalKind::NewChat => rsx! { NewChatDialog { state: state.clone(), theme: theme } },
        ModalKind::None => Element::Empty,
    };

    rsx! {
        Grid {
            // Clickable backdrop scrim to dismiss modal cleanly
            Border {
                background: ThemePalette::color(0x90000000),
                on_pointer_pressed: {
                    let st = state.clone();
                    move |e: &PointerPressedEventArgs| {
                        e.set_handled(true);
                        st.active_modal.set(ModalKind::None);
                    }
                },
            }
            Border {
                padding: if is_mobile { (14.0, 16.0) } else { (24.0, 24.0) },
                horizontal_alignment: if is_mobile { HorizontalAlignment::Stretch } else { HorizontalAlignment::Center },
                vertical_alignment: VerticalAlignment::Center,
                Border {
                    max_width: 460.0,
                    min_width: if is_mobile { 280.0 } else { 420.0 },
                    background: ThemePalette::color(p.surface_elevated),
                    border_brush: ThemePalette::color(p.border_subtle),
                    border_thickness: 1.0,
                    corner_radius: Radius::DIALOG,
                    padding: if is_mobile { (18.0, 18.0) } else { (24.0, 22.0) },
                    { content }
                }
            }
        }
    }
}

#[component(rerender)]
fn NewChatDialog(state: Rc<AppState>, theme: ThemePreset) -> Element {
    let p = theme.palette();
    let title = use_signal(String::new);
    let desc = use_signal(String::new);
    let kind_idx = use_signal(|| 0u8); // 0=Group, 1=Forum, 2=Channel, 3=Secret
    let validation_err = use_signal(|| Option::<String>::None);

    let kind_labels = ["Group", "Forum", "Channel", "Secret E2E"];

    let submit_create: Rc<dyn Fn()> = {
        let st = state.clone();
        Rc::new(move || {
            let trimmed = title.get().trim().to_string();
            if trimmed.is_empty() {
                validation_err.set(Some("Enter a conversation name to create a chat.".to_string()));
                return;
            }
            validation_err.set(None);
            let kind = match kind_idx.get() {
                1 => ChatKind::Supergroup { is_forum: true },
                2 => ChatKind::Channel,
                3 => ChatKind::SecretChat {
                    fingerprint: "e4a9:71bc:02ff:9981".to_string(),
                },
                _ => ChatKind::Group,
            };
            st.create_new_chat(trimmed, kind, desc.get());
        })
    };

    rsx! {
        StackPanel {
            spacing: 14.0,
            DockPanel {
                Button {
                    DockPanel.dock: Dock::Right,
                    class: "fg-ghost",
                    min_width: 32.0,
                    min_height: 32.0,
                    corner_radius: Radius::CONTROL,
                    padding: (7.0, 5.0),
                    on_click: {
                        let st = state.clone();
                        move |_| st.active_modal.set(ModalKind::None)
                    },
                    { vector_icon(ICON_CLOSE, 16.0, p.text_secondary) }
                }
                TextBlock {
                    text: "New Conversation",
                    foreground: ThemePalette::color(p.text_primary),
                    font_weight: FontWeight::Bold,
                    font_size: 17.0,
                    vertical_alignment: VerticalAlignment::Center,
                }
            }

            WrapPanel {
                for entry in kind_labels.iter().enumerate() {
                    Button {
                        key: entry.0.to_string(),
                        class: if kind_idx.get() as usize == entry.0 { "fg-pill-active" } else { "fg-pill" },
                        min_height: 34.0,
                        padding: (12.0, 5.0),
                        margin: (0.0, 0.0, 6.0, 6.0),
                        font_size: 12.0,
                        on_click: move |_| kind_idx.set(entry.0 as u8),
                        { *entry.1 }
                    }
                }
            }

            if let Some(err) = validation_err.get() {
                Border {
                    background: ThemePalette::color(0x22F43F5E),
                    border_brush: ThemePalette::color(p.danger),
                    border_thickness: 1.0,
                    corner_radius: Radius::CONTROL,
                    padding: (10.0, 7.0),
                    TextBlock {
                        text: err,
                        foreground: ThemePalette::color(p.text_primary),
                        font_size: 11.5,
                        text_wrapping: TextWrapping::Wrap,
                    }
                }
            }

            TextBox {
                class: "fg-input",
                placeholder_text: "Chat, group, or channel name",
                text: title.two_way(),
                min_height: 40.0,
                padding: (12.0, 8.0),
                on_key_down: {
                    let go = submit_create.clone();
                    move |e: &KeyEventArgs| {
                        if e.key == Key::Return {
                            e.set_handled(true);
                            go();
                        }
                    }
                },
            }
            TextBox {
                class: "fg-input",
                placeholder_text: "Description (optional)",
                text: desc.two_way(),
                min_height: 40.0,
                padding: (12.0, 8.0),
                on_key_down: {
                    let go = submit_create.clone();
                    move |e: &KeyEventArgs| {
                        if e.key == Key::Return {
                            e.set_handled(true);
                            go();
                        }
                    }
                },
            }

            StackPanel {
                orientation: Orientation::Horizontal,
                spacing: 8.0,
                horizontal_alignment: HorizontalAlignment::Right,
                Button {
                    class: "fg-pill",
                    min_height: 38.0,
                    padding: (16.0, 7.0),
                    on_click: {
                        let st = state.clone();
                        move |_| st.active_modal.set(ModalKind::None)
                    },
                    "Cancel"
                }
                Button {
                    class: "fg-accent",
                    min_height: 38.0,
                    padding: (18.0, 7.0),
                    font_weight: FontWeight::SemiBold,
                    on_click: {
                        let go = submit_create.clone();
                        move |_| go()
                    },
                    "Create Chat"
                }
            }
        }
    }
}
