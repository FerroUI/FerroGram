//! Modern Telegram × WinUI 3 `ChatThreadView` uniting:
//! - Crisp icon-driven chat header (pure-ProGPU `PathIcon` Back, Call, Files, Pin, Mute)
//! - Sleek single-row collapsible Forum Topics filter bar (zero 3-row vertical bloat!)
//! - Subtle pinned message strip
//! - Bespoke ProGPU atmospheric Telegram wallpaper behind the scrollable message stream
//! - Floating rounded pill `MessageComposer`

use crate::avatar::AvatarBadge;
use crate::callbacks::{
    ChatSelectCallback, ChatToggleCallback, ComposerSubmitCallback, DraftChangedCallback,
    MessageAction, MessageActionCallback, OpenArtifactCallback,
};
use crate::composer::{CancelContextCallback, MessageComposer};
use crate::icons::{
    vector_icon, ICON_BACK, ICON_BELL, ICON_BELL_OFF, ICON_CALL, ICON_CLOSE, ICON_FOLDER, ICON_PIN,
};
use crate::message_bubble::MessageBubble;
use crate::wallpaper::{ChatWallpaper, WallpaperVariant};
use ferrogram_core::{Chat, ChatId, ChatKind, MessageId, ReplyPreview};
use ferrogram_theme::{Radius, ThemePalette, ThemePreset};
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::media::FontWeight;
use ferroui_base::threading::{DispatcherPriority, DispatcherTimer};
use ferroui_controls::primitives::ScrollBarVisibility;
use ferroui_view::prelude::*;
use std::rc::Rc;
use std::time::Duration;

/// Full interactive Telegram conversation view with ProGPU atmospheric wallpaper.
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
    #[prop(default = None)] on_draft_changed: Option<DraftChangedCallback>,
) -> Element {
    let p = theme.palette();
    let chat_id = chat.id;

    let reply_state = use_signal(|| Option::<ReplyPreview>::None);
    let edit_state = use_signal(|| Option::<(MessageId, String)>::None);
    let topics_expanded = use_signal(|| false);
    let last_chat_id = use_hook(|| Rc::new(std::cell::Cell::new(chat_id)));
    let scroll_ref = use_hook(|| NodeRef::<ferroui_controls::ScrollViewer>::new());
    let last_scroll_key = use_hook(|| Rc::new(std::cell::Cell::new((ChatId(0), 0usize))));

    if last_chat_id.get() != chat_id {
        last_chat_id.set(chat_id);
        reply_state.set(None);
        edit_state.set(None);
        topics_expanded.set(false);
    }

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
        ChatKind::SecretChat { fingerprint } => format!("End-to-end encrypted · {fingerprint}"),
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

    let active_topic_title = chat
        .active_topic_id
        .and_then(|tid| chat.topics.iter().find(|t| t.id == tid))
        .map(|t| format!("# {}", t.title))
        .unwrap_or_else(|| format!("All Topics ({})", chat.topics.len()));

    let visible_messages = chat.visible_messages();
    let msg_count = visible_messages.len();
    let show_sender = matches!(
        chat.kind,
        ChatKind::Group | ChatKind::Supergroup { .. } | ChatKind::Channel
    );

    // Smoothly scroll to the latest message whenever entering a chat or receiving/sending a new message
    let cur_scroll_key = (chat_id, msg_count);
    if last_scroll_key.get() != cur_scroll_key {
        last_scroll_key.set(cur_scroll_key);
        let sr = scroll_ref;
        DispatcherTimer::run_once(
            move || {
                if let Some(sv) = sr.get_untracked() {
                    sv.scroll_to_end();
                }
            },
            Duration::from_millis(24),
            DispatcherPriority::RENDER,
        )
        .detach();
    }

    rsx! {
        Grid {
            row_definitions: [auto(), auto(), auto(), star(1.0)],
            background: ThemePalette::color(p.window_bg),

            // ── 1. Clean Telegram Chat Header (Pure ProGPU Vector Icons) ──────────────────────
            Border {
                Grid.row: 0,
                background: ThemePalette::color(p.header_bg),
                border_brush: ThemePalette::color(p.divider),
                border_thickness: (0.0, 0.0, 0.0, 1.0),
                padding: if compact_mode { (8.0, 7.0) } else { (16.0, 9.0) },
                Grid {
                    column_definitions: [auto(), star(1.0), auto()],
                    if show_back_button {
                        Button {
                            Grid.column: 0,
                            class: "fg-ghost",
                            min_width: 36.0,
                            min_height: 36.0,
                            corner_radius: Radius::CONTROL,
                            padding: (8.0, 6.0),
                            margin: (0.0, 0.0, 4.0, 0.0),
                            on_click: {
                                let cb = on_chat_toggle.clone();
                                move |_| (cb.0)(chat_id, "back")
                            },
                            { vector_icon(ICON_BACK, 19.0, p.text_primary) }
                        }
                    }

                    Border {
                        Grid.column: 1,
                        clip_to_bounds: true,
                        vertical_alignment: VerticalAlignment::Center,
                        StackPanel {
                            orientation: Orientation::Horizontal,
                            spacing: if compact_mode { 9.0 } else { 11.0 },
                            vertical_alignment: VerticalAlignment::Center,
                            AvatarBadge {
                                initials: chat.initials.clone(),
                                color_hex: chat.avatar_color,
                                size: if compact_mode { 36.0 } else { 38.0 },
                                is_online: chat.online_count > 0,
                                has_story: chat.is_verified,
                                theme: theme,
                            }
                            StackPanel {
                                spacing: 1.5,
                                vertical_alignment: VerticalAlignment::Center,
                                StackPanel {
                                    orientation: Orientation::Horizontal,
                                    spacing: 5.0,
                                    vertical_alignment: VerticalAlignment::Center,
                                    TextBlock {
                                        text: chat.title.clone(),
                                        foreground: ThemePalette::color(p.text_primary),
                                        font_weight: FontWeight::SemiBold,
                                        font_size: if compact_mode { 14.5 } else { 15.0 },
                                    }
                                    if chat.is_verified {
                                        Border {
                                            width: 15.0,
                                            height: 15.0,
                                            corner_radius: 7.5,
                                            background: ThemePalette::color(p.accent),
                                            vertical_alignment: VerticalAlignment::Center,
                                            TextBlock {
                                                text: "✓",
                                                foreground: ThemePalette::color(p.text_on_accent),
                                                font_weight: FontWeight::Bold,
                                                font_size: 9.0,
                                                horizontal_alignment: HorizontalAlignment::Center,
                                                vertical_alignment: VerticalAlignment::Center,
                                            }
                                        }
                                    }
                                }
                                TextBlock {
                                    text: subtitle,
                                    foreground: if chat.online_count > 0 {
                                        ThemePalette::color(p.accent_light)
                                    } else {
                                        ThemePalette::color(p.text_secondary)
                                    },
                                    font_size: 11.5,
                                }
                            }
                        }
                    }

                    // Right Header Icon Actions
                    StackPanel {
                        Grid.column: 2,
                        orientation: Orientation::Horizontal,
                        spacing: 4.0,
                        margin: (8.0, 0.0, 0.0, 0.0),
                        vertical_alignment: VerticalAlignment::Center,
                        Button {
                            class: "fg-ghost",
                            min_width: 34.0,
                            min_height: 34.0,
                            corner_radius: Radius::CONTROL,
                            padding: (8.0, 6.0),
                            on_click: {
                                let cb = on_chat_toggle.clone();
                                move |_| (cb.0)(chat_id, "call")
                            },
                            { vector_icon(ICON_CALL, 17.0, p.text_secondary) }
                        }
                        if compact_mode {
                            Button {
                                class: "fg-ghost",
                                min_width: 34.0,
                                min_height: 34.0,
                                corner_radius: Radius::CONTROL,
                                padding: (8.0, 6.0),
                                on_click: {
                                    let cb = on_chat_toggle.clone();
                                    move |_| (cb.0)(chat_id, "info")
                                },
                                { vector_icon(ICON_FOLDER, 17.0, p.text_secondary) }
                            }
                        } else {
                            Button {
                                class: if chat.is_pinned { "fg-pill-active" } else { "fg-ghost" },
                                min_width: 34.0,
                                min_height: 34.0,
                                corner_radius: Radius::CONTROL,
                                padding: (8.0, 6.0),
                                on_click: {
                                    let cb = on_chat_toggle.clone();
                                    move |_| (cb.0)(chat_id, "pin")
                                },
                                { vector_icon(ICON_PIN, 16.0, if chat.is_pinned { p.accent_light } else { p.text_secondary }) }
                            }
                            Button {
                                class: if chat.is_muted { "fg-pill-active" } else { "fg-ghost" },
                                min_width: 34.0,
                                min_height: 34.0,
                                corner_radius: Radius::CONTROL,
                                padding: (8.0, 6.0),
                                on_click: {
                                    let cb = on_chat_toggle.clone();
                                    move |_| (cb.0)(chat_id, "mute")
                                },
                                {
                                    vector_icon(
                                        if chat.is_muted { ICON_BELL_OFF } else { ICON_BELL },
                                        16.5,
                                        if chat.is_muted { p.accent_light } else { p.text_secondary },
                                    )
                                }
                            }
                        }
                    }
                }
            }

            // ── 2. Compact Single-Row Collapsible Forum Topics Strip ──────────────────────────
            if !chat.topics.is_empty() {
                Border {
                    Grid.row: 1,
                    background: ThemePalette::color(p.sidebar_bg),
                    border_brush: ThemePalette::color(p.divider),
                    border_thickness: (0.0, 0.0, 0.0, 1.0),
                    padding: if compact_mode { (10.0, 5.0) } else { (16.0, 6.0) },
                    if compact_mode && !topics_expanded.get() {
                        // On mobile/landscape: razor-slim 1-line bar instead of 3 wrapped rows!
                        Grid {
                            column_definitions: [star(1.0), auto()],
                            vertical_alignment: VerticalAlignment::Center,
                            StackPanel {
                                Grid.column: 0,
                                orientation: Orientation::Horizontal,
                                spacing: 7.0,
                                vertical_alignment: VerticalAlignment::Center,
                                TextBlock {
                                    text: "Topic:",
                                    foreground: ThemePalette::color(p.text_tertiary),
                                    font_size: 11.5,
                                }
                                TextBlock {
                                    text: active_topic_title,
                                    foreground: ThemePalette::color(p.accent_light),
                                    font_size: 12.0,
                                    font_weight: FontWeight::SemiBold,
                                }
                            }
                            Button {
                                Grid.column: 1,
                                class: "fg-pill",
                                padding: (10.0, 3.0),
                                font_size: 11.0,
                                on_click: move |_| topics_expanded.set(true),
                                "Filter Topics"
                            }
                        }
                    } else {
                        WrapPanel {
                            orientation: Orientation::Horizontal,
                            Button {
                                class: if chat.active_topic_id.is_none() { "fg-pill-active" } else { "fg-ghost" },
                                padding: (10.0, 3.5),
                                margin: (0.0, 1.0, 4.0, 1.0),
                                font_size: 11.5,
                                on_click: {
                                    let cb = on_select_topic.clone();
                                    move |_| {
                                        (cb.0)(chat_id, None);
                                        if compact_mode {
                                            topics_expanded.set(false);
                                        }
                                    }
                                },
                                "All Topics"
                            }
                            for topic in &chat.topics {
                                Button {
                                    key: topic.id.0 as i64,
                                    class: if chat.active_topic_id == Some(topic.id) { "fg-pill-active" } else { "fg-ghost" },
                                    padding: (10.0, 3.5),
                                    margin: (0.0, 1.0, 4.0, 1.0),
                                    font_size: 11.5,
                                    on_click: {
                                        let tid = topic.id;
                                        let cb = on_select_topic.clone();
                                        move |_| {
                                            (cb.0)(chat_id, Some(tid));
                                            if compact_mode {
                                                topics_expanded.set(false);
                                            }
                                        }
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
                            if compact_mode {
                                Button {
                                    class: "fg-ghost",
                                    padding: (8.0, 3.5),
                                    font_size: 11.0,
                                    on_click: move |_| topics_expanded.set(false),
                                    "Hide"
                                }
                            }
                        }
                    }
                }
            }

            // ── 3. Interactive Pinned Message Banner (with Unpin button) ──────────────────────
            if let Some(pinned) = pinned_msg {
                Border {
                    Grid.row: 2,
                    background: ThemePalette::color(p.surface_bg),
                    border_brush: ThemePalette::color(p.divider),
                    border_thickness: (0.0, 0.0, 0.0, 1.0),
                    padding: if compact_mode { (12.0, 6.0) } else { (16.0, 6.0) },
                    Grid {
                        column_definitions: [auto(), star(1.0), auto()],
                        Border {
                            Grid.column: 0,
                            width: 3.0,
                            height: 26.0,
                            margin: (0.0, 0.0, 10.0, 0.0),
                            corner_radius: 1.5,
                            background: ThemePalette::color(p.accent),
                        }
                        Border {
                            Grid.column: 1,
                            clip_to_bounds: true,
                            vertical_alignment: VerticalAlignment::Center,
                            StackPanel {
                                spacing: 1.0,
                                TextBlock {
                                    text: format!("Pinned Message · {}", pinned.sender_name),
                                    foreground: ThemePalette::color(p.accent_light),
                                    font_weight: FontWeight::SemiBold,
                                    font_size: 11.0,
                                }
                                TextBlock {
                                    text: {
                                        let raw = pinned
                                            .text
                                            .lines()
                                            .next()
                                            .unwrap_or("Pinned attachment")
                                            .replace("**", "")
                                            .replace('`', "");
                                        let limit = if compact_mode { 44 } else { 72 };
                                        if raw.chars().count() > limit {
                                            format!(
                                                "{}…",
                                                raw.chars()
                                                    .take(limit.saturating_sub(1))
                                                    .collect::<String>()
                                                    .trim_end()
                                            )
                                        } else {
                                            raw
                                        }
                                    },
                                    foreground: ThemePalette::color(p.text_secondary),
                                    font_size: 11.5,
                                }
                            }
                        }
                        Button {
                            Grid.column: 2,
                            class: "fg-ghost",
                            min_width: 28.0,
                            min_height: 28.0,
                            padding: (5.0, 4.0),
                            margin: (6.0, 0.0, 0.0, 0.0),
                            vertical_alignment: VerticalAlignment::Center,
                            on_click: {
                                let cb = on_message_action.clone();
                                let pid = pinned.id;
                                move |_| (cb.0)(chat_id, MessageAction::TogglePin(pid))
                            },
                            { vector_icon(ICON_CLOSE, 13.0, p.text_tertiary) }
                        }
                    }
                }
            }

            // ── 4. Atmospheric ProGPU Wallpaper + Message Stream + Floating Pill Composer ─────
            Grid {
                Grid.row: 3,

                // Layer 0: Bespoke ProGPU Telegram Wallpaper (aurora tint + subtle geometric motifs)
                ChatWallpaper {
                    theme: theme,
                    variant: WallpaperVariant::ChatPattern,
                }

                // Layer 1: Scrollable Messages + Floating Pill Composer hovering above wallpaper
                Grid {
                    row_definitions: [star(1.0), auto()],

                    ScrollViewer {
                        Grid.row: 0,
                        node_ref: scroll_ref,
                        vertical_scroll_bar_visibility: ScrollBarVisibility::Auto,
                        horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                        StackPanel {
                            margin: if compact_mode { (10.0, 12.0, 10.0, 6.0) } else { (24.0, 16.0, 24.0, 8.0) },
                            max_width: 780.0,
                            horizontal_alignment: HorizontalAlignment::Stretch,
                            spacing: 6.0,
                            if visible_messages.is_empty() {
                                Border {
                                    background: ThemePalette::color(p.surface_elevated),
                                    border_brush: ThemePalette::color(p.border_subtle),
                                    border_thickness: 1.0,
                                    corner_radius: Radius::SURFACE,
                                    padding: (20.0, 16.0),
                                    margin: (0.0, 28.0),
                                    horizontal_alignment: HorizontalAlignment::Center,
                                    StackPanel {
                                        spacing: 5.0,
                                        horizontal_alignment: HorizontalAlignment::Center,
                                        TextBlock {
                                            text: format!("No messages in {} yet", chat.title),
                                            foreground: ThemePalette::color(p.text_primary),
                                            font_weight: FontWeight::SemiBold,
                                            font_size: 14.5,
                                            horizontal_alignment: HorizontalAlignment::Center,
                                        }
                                        TextBlock {
                                            text: "Send a message, code snippet, PDF, poll, or voice note below.",
                                            foreground: ThemePalette::color(p.text_secondary),
                                            font_size: 12.0,
                                            horizontal_alignment: HorizontalAlignment::Center,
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

                    Border {
                        Grid.row: 1,
                        MessageComposer {
                            chat_id: chat_id,
                            chat_title: chat.title,
                            initial_draft: chat.draft,
                            reply_to: reply_state.get(),
                            editing: edit_state.get(),
                            theme: theme,
                            compact_mode: compact_mode,
                            on_submit: on_composer_submit,
                            on_cancel_context: cancel_ctx,
                            on_draft_changed: on_draft_changed,
                        }
                    }
                }
            }
        }
    }
}
