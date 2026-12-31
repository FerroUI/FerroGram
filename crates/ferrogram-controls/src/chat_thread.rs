//! Reusable declarative `ChatThreadView` combining WinUI 3 chat header, Supergroup Forum Topic
//! switcher, pinned message banner, scrollable message stream, and `MessageComposer`.

use crate::avatar::AvatarBadge;
use crate::callbacks::{
    ChatSelectCallback, ChatToggleCallback, ComposerSubmitCallback, MessageAction,
    MessageActionCallback, OpenArtifactCallback,
};
use crate::composer::{CancelContextCallback, MessageComposer};
use crate::message_bubble::MessageBubble;
use ferrogram_core::{Chat, ChatKind, MessageId, ReplyPreview};
use ferrogram_theme::{ThemePalette, ThemePreset};
use ferroui_base::layout::{Orientation, VerticalAlignment};
use ferroui_base::media::FontWeight;
use ferroui_controls::primitives::ScrollBarVisibility;
use ferroui_view::prelude::*;
use std::rc::Rc;

/// Full interactive Telegram conversation view, hosted inside any FerroDock `Document` tab.
#[component(rerender)]
pub fn ChatThreadView(
    chat: Chat,
    theme: ThemePreset,
    show_back_button: bool,
    compact_mode: bool,
    on_select_topic: ChatSelectCallback,
    on_message_action: MessageActionCallback,
    on_composer_submit: ComposerSubmitCallback,
    on_open_artifact: OpenArtifactCallback,
    on_chat_toggle: ChatToggleCallback,
) -> Element {
    let p = theme.palette();
    let chat_id = chat.id;

    let reply_state = use_signal(|| Option::<ReplyPreview>::None);
    let edit_state = use_signal(|| Option::<(MessageId, String)>::None);

    let wrapped_action = MessageActionCallback::new({
        let parent_cb = on_message_action.clone();
        move |cid, action| match action {
            MessageAction::Reply(preview) => {
                edit_state.set(None);
                reply_state.set(Some(preview));
            }
            MessageAction::StartEdit(mid, text) => {
                reply_state.set(None);
                edit_state.set(Some((mid, text)));
            }
            other => (parent_cb.0)(cid, other),
        }
    });

    let cancel_ctx = CancelContextCallback(Rc::new(move || {
        reply_state.set(None);
        edit_state.set(None);
    }));

    let subtitle = match &chat.kind {
        ChatKind::Private => {
            if chat.username.is_empty() {
                "online".to_string()
            } else {
                format!("{} · online", chat.username)
            }
        }
        ChatKind::Bot => format!("{} · bot", chat.username),
        ChatKind::SavedMessages => "Cloud messages & saved notes".to_string(),
        ChatKind::SecretChat { fingerprint } => format!("E2E · {fingerprint}"),
        ChatKind::Channel => {
            if chat.member_count > 0 {
                format!("{} subscribers", chat.member_count)
            } else {
                "Channel".to_string()
            }
        }
        ChatKind::Group | ChatKind::Supergroup { .. } => {
            if chat.member_count > 0 {
                format!("{} members, {} online", chat.member_count, chat.online_count)
            } else {
                "Group".to_string()
            }
        }
    };

    let pinned_msg = chat
        .pinned_message_id
        .and_then(|pid| chat.messages.iter().find(|m| m.id == pid));

    let visible_messages = chat.visible_messages();
    let show_sender = matches!(
        chat.kind,
        ChatKind::Group | ChatKind::Supergroup { .. } | ChatKind::Channel
    );

    rsx! {
        Grid {
            row_definitions: [auto(), auto(), auto(), star(1.0), auto()],
            background: ThemePalette::color(p.window_bg),

            // ── 1. WinUI 3 Responsive Chat Header ────────────────────────────────────────────
            Border {
                Grid.row: 0,
                background: ThemePalette::color(p.header_bg),
                border_brush: ThemePalette::color(p.border_subtle),
                border_thickness: (0.0, 0.0, 0.0, 1.0),
                padding: if compact_mode { (8.0, 6.0) } else { (12.0, 8.0) },
                Grid {
                    column_definitions: [auto(), star(1.0), auto()],
                    if show_back_button {
                        Button {
                            Grid.column: 0,
                            class: "fg-ghost",
                            min_width: 40.0,
                            min_height: 40.0,
                            padding: (8.0, 6.0),
                            margin: (0.0, 0.0, 6.0, 0.0),
                            font_size: 16.0,
                            font_weight: FontWeight::Bold,
                            on_click: {
                                let cb = on_chat_toggle.clone();
                                move |_| (cb.0)(chat_id, "back")
                            },
                            "←"
                        }
                    }

                    Border {
                        Grid.column: 1,
                        clip_to_bounds: true,
                        vertical_alignment: VerticalAlignment::Center,
                        StackPanel {
                            orientation: Orientation::Horizontal,
                            spacing: if compact_mode { 8.0 } else { 10.0 },
                            vertical_alignment: VerticalAlignment::Center,
                            AvatarBadge {
                                initials: chat.initials.clone(),
                                color_hex: chat.avatar_color,
                                size: if compact_mode { 34.0 } else { 36.0 },
                                is_online: chat.online_count > 0,
                                has_story: chat.is_verified,
                                theme: theme,
                            }
                            StackPanel {
                                spacing: 1.0,
                                vertical_alignment: VerticalAlignment::Center,
                                StackPanel {
                                    orientation: Orientation::Horizontal,
                                    spacing: 5.0,
                                    vertical_alignment: VerticalAlignment::Center,
                                    TextBlock {
                                        text: chat.title.clone(),
                                        foreground: ThemePalette::color(p.text_primary),
                                        font_weight: FontWeight::SemiBold,
                                        font_size: if compact_mode { 13.5 } else { 14.0 },
                                    }
                                    if chat.is_verified {
                                        Border {
                                            background: ThemePalette::color(p.accent),
                                            corner_radius: 8.0,
                                            padding: (4.5, 1.0),
                                            TextBlock {
                                                text: "✓",
                                                foreground: ThemePalette::color(p.text_on_accent),
                                                font_weight: FontWeight::Bold,
                                                font_size: 9.5,
                                            }
                                        }
                                    }
                                    if !compact_mode {
                                        Border {
                                            background: ThemePalette::color(p.card_bg),
                                            border_brush: ThemePalette::color(p.border_subtle),
                                            border_thickness: 1.0,
                                            corner_radius: 5.0,
                                            padding: (5.0, 1.0),
                                            TextBlock {
                                                text: chat.kind.label(),
                                                foreground: ThemePalette::color(p.text_secondary),
                                                font_size: 9.5,
                                            }
                                        }
                                    }
                                }
                                TextBlock {
                                    text: subtitle,
                                    foreground: ThemePalette::color(p.text_secondary),
                                    font_size: 11.0,
                                }
                            }
                        }
                    }

                    StackPanel {
                        Grid.column: 2,
                        orientation: Orientation::Horizontal,
                        spacing: 4.0,
                        margin: (6.0, 0.0, 0.0, 0.0),
                        vertical_alignment: VerticalAlignment::Center,
                        if !compact_mode {
                            Button {
                                class: if chat.is_pinned { "fg-pill-active" } else { "fg-ghost" },
                                padding: (7.0, 4.0),
                                font_size: 11.0,
                                on_click: {
                                    let cb = on_chat_toggle.clone();
                                    move |_| (cb.0)(chat_id, "pin")
                                },
                                if chat.is_pinned { "★" } else { "Pin" }
                            }
                            Button {
                                class: if chat.is_muted { "fg-pill-active" } else { "fg-ghost" },
                                padding: (7.0, 4.0),
                                font_size: 11.0,
                                on_click: {
                                    let cb = on_chat_toggle.clone();
                                    move |_| (cb.0)(chat_id, "mute")
                                },
                                if chat.is_muted { "Muted" } else { "Mute" }
                            }
                        }
                        if compact_mode {
                            Button {
                                class: "fg-ghost",
                                min_height: 36.0,
                                padding: (9.0, 5.0),
                                font_size: 11.5,
                                on_click: {
                                    let cb = on_chat_toggle.clone();
                                    move |_| (cb.0)(chat_id, "info")
                                },
                                "Files"
                            }
                        }
                        Button {
                            class: "fg-ghost",
                            min_height: if compact_mode { 36.0 } else { 28.0 },
                            padding: if compact_mode { (9.0, 5.0) } else { (7.0, 4.0) },
                            font_size: 11.5,
                            on_click: {
                                let cb = on_chat_toggle.clone();
                                move |_| (cb.0)(chat_id, "call")
                            },
                            "Call"
                        }
                    }
                }
            }

            // ── 2. Forum Topics Bar (WrapPanel so mobile/landscape never clip!) ──────────────
            if !chat.topics.is_empty() {
                Border {
                    Grid.row: 1,
                    background: ThemePalette::color(p.sidebar_bg),
                    border_brush: ThemePalette::color(p.border_subtle),
                    border_thickness: (0.0, 0.0, 0.0, 1.0),
                    padding: if compact_mode { (8.0, 4.0) } else { (12.0, 5.0) },
                    WrapPanel {
                        orientation: Orientation::Horizontal,
                        Button {
                            class: if chat.active_topic_id.is_none() { "fg-pill-active" } else { "fg-pill" },
                            padding: (8.0, 3.0),
                            margin: (0.0, 0.0, 5.0, 3.0),
                            font_size: 11.5,
                            on_click: {
                                let cb = on_select_topic.clone();
                                move |_| (cb.0)(chat_id, None)
                            },
                            "All Topics"
                        }
                        for topic in &chat.topics {
                            Button {
                                key: topic.id.0 as i64,
                                class: if chat.active_topic_id == Some(topic.id) { "fg-pill-active" } else { "fg-pill" },
                                padding: (8.0, 3.0),
                                margin: (0.0, 0.0, 5.0, 3.0),
                                font_size: 11.5,
                                on_click: {
                                    let tid = topic.id;
                                    let cb = on_select_topic.clone();
                                    move |_| (cb.0)(chat_id, Some(tid))
                                },
                                {
                                    if topic.unread_count > 0 {
                                        format!("# {} ({})", topic.title, topic.unread_count)
                                    } else {
                                        format!("# {}", topic.title)
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // ── 3. Pinned Message Banner ─────────────────────────────────────────────────────
            if let Some(pinned) = pinned_msg {
                Border {
                    Grid.row: 2,
                    background: ThemePalette::color(p.surface_bg),
                    border_brush: ThemePalette::color(p.border_subtle),
                    border_thickness: (0.0, 0.0, 0.0, 1.0),
                    padding: if compact_mode { (10.0, 5.0) } else { (12.0, 6.0) },
                    Grid {
                        column_definitions: [auto(), star(1.0)],
                        Border {
                            Grid.column: 0,
                            width: 3.0,
                            height: 24.0,
                            margin: (0.0, 0.0, 8.0, 0.0),
                            corner_radius: 1.5,
                            background: ThemePalette::color(p.accent),
                        }
                        Border {
                            Grid.column: 1,
                            clip_to_bounds: true,
                            StackPanel {
                                spacing: 1.0,
                                TextBlock {
                                    text: format!("Pinned · {}", pinned.sender_name),
                                    foreground: ThemePalette::color(p.accent_light),
                                    font_weight: FontWeight::SemiBold,
                                    font_size: 11.0,
                                }
                                TextBlock {
                                    text: pinned
                                        .text
                                        .lines()
                                        .next()
                                        .unwrap_or("Pinned attachment")
                                        .replace("**", "")
                                        .replace('`', "")
                                        .chars()
                                        .take(if compact_mode { 44 } else { 86 })
                                        .collect::<String>(),
                                    foreground: ThemePalette::color(p.text_secondary),
                                    font_size: 11.5,
                                }
                            }
                        }
                    }
                }
            }

            // ── 4. Message History Stream ────────────────────────────────────────────────────
            ScrollViewer {
                Grid.row: 3,
                vertical_scroll_bar_visibility: ScrollBarVisibility::Auto,
                horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                StackPanel {
                    margin: if compact_mode { (10.0, 10.0) } else { (18.0, 14.0) },
                    spacing: 6.0,
                    if visible_messages.is_empty() {
                        Border {
                            class: "fg-card",
                            padding: (16.0, 14.0),
                            margin: (0.0, 20.0),
                            StackPanel {
                                spacing: 4.0,
                                TextBlock {
                                    text: format!("Start the conversation in {}", chat.title),
                                    foreground: ThemePalette::color(p.text_primary),
                                    font_weight: FontWeight::SemiBold,
                                    font_size: 14.0,
                                }
                                TextBlock {
                                    text: "Send Markdown text, code snippets, PDF documents, interactive polls, or voice notes below.",
                                    foreground: ThemePalette::color(p.text_secondary),
                                    font_size: 12.0,
                                }
                            }
                        }
                    }
                    for msg in visible_messages {
                        MessageBubble {
                            key: msg.id.0 as i64,
                            message: msg.clone(),
                            show_sender: show_sender,
                            theme: theme,
                            on_action: wrapped_action.clone(),
                            on_open_artifact: on_open_artifact.clone(),
                        }
                    }
                }
            }

            // ── 5. WinUI 3 Message Composer ──────────────────────────────────────────────────
            Border {
                Grid.row: 4,
                MessageComposer {
                    chat_id: chat_id,
                    chat_title: chat.title,
                    reply_to: reply_state.get(),
                    editing: edit_state.get(),
                    theme: theme,
                    compact_mode: compact_mode,
                    on_submit: on_composer_submit,
                    on_cancel_context: cancel_ctx,
                }
            }
        }
    }
}
