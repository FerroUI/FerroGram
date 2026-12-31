//! Modern Telegram × WinUI 3 `MessageBubble` declarative control supporting asymmetrical tail
//! geometry, diagonal gradient outgoing bubbles, Markdown rich text, FerroText code cards,
//! PDF viewer cards, Markdown Instant View cards, voice notes, polls, reactions, read receipts,
//! and an on-demand clean `"⋯"` action popover (zero permanent button clutter!).

use crate::avatar::AvatarBadge;
use crate::callbacks::{
    MessageAction, MessageActionCallback, OpenArtifactCallback, OpenArtifactRequest,
};
use crate::icons::{vector_icon, ICON_CODE, ICON_FORWARD, ICON_MORE, ICON_PDF, ICON_PIN};
use crate::poll_card::PollCard;
use crate::waveform::VoiceNotePlayer;
use ferrogram_core::{Attachment, DeliveryStatus, Message, ReplyPreview};
use ferrogram_markdown::RichMarkdownView;
use ferrogram_theme::{Radius, ThemePalette, ThemePreset};
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::media::{FontFamily, FontWeight, TextWrapping};
use ferroui_controls::Dock;
use ferroui_view::prelude::*;
use std::rc::Rc;

const QUICK_REACTIONS: &[&str] = &["⭐", "♥", "👌", "🦀", "😀", "★"];

/// Renders a single Telegram message bubble with clean typography, rich attachments, and
/// an unobtrusive on-demand action menu.
#[component(rerender)]
pub fn MessageBubble(
    message: Message,
    show_sender: bool,
    theme: ThemePreset,
    on_action: MessageActionCallback,
    on_open_artifact: OpenArtifactCallback,
) -> Element {
    let p = theme.palette();
    let show_menu = use_signal(|| false);

    let outgoing = message.is_outgoing;
    let chat_id = message.chat_id;
    let msg_id = message.id;

    let bubble_border = if outgoing {
        p.bubble_out_border
    } else {
        p.bubble_in_border
    };
    let bubble_radius = if outgoing {
        (Radius::DIALOG, Radius::DIALOG, Radius::MICRO, Radius::DIALOG)
    } else {
        (Radius::DIALOG, Radius::DIALOG, Radius::DIALOG, Radius::MICRO)
    };

    let initials: String = message
        .sender_name
        .split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect::<String>()
        .to_uppercase();

    let status_glyph = match &message.status {
        DeliveryStatus::Sending => "·",
        DeliveryStatus::Sent => "✓",
        DeliveryStatus::Read => "✓✓",
        DeliveryStatus::Scheduled(_) => "○",
        DeliveryStatus::Failed(_) => "!",
    };

    let meta_fg = if outgoing && theme.is_dark() {
        0xB8E2F6FF
    } else {
        p.text_tertiary
    };

    // Build optional rich attachment card
    let attachment_el: Option<Element> = message.attachment.as_ref().map(|att| match att {
        Attachment::CodeSnippet {
            id,
            filename,
            language,
            code,
            description,
        } => {
            let preview_lines: String = code.lines().take(6).collect::<Vec<_>>().join("\n");
            let total_lines = code.lines().count();
            let open_cb = on_open_artifact.clone();
            let req = OpenArtifactRequest::Code {
                id: id.clone(),
                filename: filename.clone(),
                language: language.clone(),
                code: code.clone(),
            };
            rsx! {
                Border {
                    background: ThemePalette::color(p.code_bg),
                    border_brush: ThemePalette::color(p.border_subtle),
                    border_thickness: 1.0,
                    corner_radius: Radius::SURFACE,
                    padding: (11.0, 9.0),
                    StackPanel {
                        spacing: 7.0,
                        DockPanel {
                            Button {
                                DockPanel.dock: Dock::Right,
                                class: "fg-accent",
                                padding: (10.0, 4.0),
                                font_size: 11.0,
                                font_weight: FontWeight::SemiBold,
                                on_click: move |_| (open_cb.0)(req.clone()),
                                "Open IDE ↗"
                            }
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 7.0,
                                vertical_alignment: VerticalAlignment::Center,
                                Border {
                                    width: 24.0,
                                    height: 24.0,
                                    corner_radius: Radius::CONTROL,
                                    background: ThemePalette::color(p.accent_subtle),
                                    Grid {
                                        Border {
                                            horizontal_alignment: HorizontalAlignment::Center,
                                            vertical_alignment: VerticalAlignment::Center,
                                            { vector_icon(ICON_CODE, 13.0, p.accent_light) }
                                        }
                                    }
                                }
                                StackPanel {
                                    spacing: 1.0,
                                    TextBlock {
                                        text: filename.clone(),
                                        foreground: ThemePalette::color(p.text_primary),
                                        font_weight: FontWeight::SemiBold,
                                        font_size: 12.5,
                                    }
                                    TextBlock {
                                        text: format!("{} · {total_lines} lines", language.to_uppercase()),
                                        foreground: ThemePalette::color(p.text_tertiary),
                                        font_size: 10.5,
                                    }
                                }
                            }
                        }
                        if !description.is_empty() {
                            TextBlock {
                                text: description.clone(),
                                foreground: ThemePalette::color(p.text_secondary),
                                font_size: 11.5,
                                text_wrapping: TextWrapping::Wrap,
                            }
                        }
                        Border {
                            background: ThemePalette::color(p.window_bg),
                            corner_radius: Radius::CONTROL,
                            padding: (9.0, 7.0),
                            TextBlock {
                                text: preview_lines,
                                foreground: ThemePalette::color(p.text_primary),
                                font_family: FontFamily::parse("fonts:FerroGram#Noto Mono")
                                    .unwrap_or_else(|_| FontFamily::new("monospace")),
                                font_size: 11.0,
                            }
                        }
                    }
                }
            }
        }
        Attachment::PdfDocument {
            id,
            title,
            filename,
            page_count,
            size_kb,
            author,
            bytes,
        } => {
            let open_cb = on_open_artifact.clone();
            let req = OpenArtifactRequest::Pdf {
                id: id.clone(),
                title: title.clone(),
                filename: filename.clone(),
                bytes: Rc::new(bytes.clone()),
            };
            let pdf_badge_grad = linear_gradient(&[
                (0.0, ThemePalette::color(0xFFEF4444)),
                (1.0, ThemePalette::color(0xFFB91C1C)),
            ]);
            rsx! {
                Border {
                    background: ThemePalette::color(p.surface_bg),
                    border_brush: ThemePalette::color(p.border_subtle),
                    border_thickness: 1.0,
                    corner_radius: Radius::SURFACE,
                    padding: (11.0, 10.0),
                    Grid {
                        column_definitions: [auto(), star(1.0), auto()],
                        vertical_alignment: VerticalAlignment::Center,
                        Border {
                            Grid.column: 0,
                            width: 40.0,
                            height: 44.0,
                            margin: (0.0, 0.0, 11.0, 0.0),
                            corner_radius: Radius::CONTROL,
                            background: pdf_badge_grad,
                            vertical_alignment: VerticalAlignment::Center,
                            StackPanel {
                                spacing: 1.0,
                                horizontal_alignment: HorizontalAlignment::Center,
                                vertical_alignment: VerticalAlignment::Center,
                                { vector_icon(ICON_PDF, 16.0, 0xFFFFFFFF) }
                                TextBlock {
                                    text: "PDF",
                                    foreground: "White",
                                    font_weight: FontWeight::Bold,
                                    font_size: 8.5,
                                    horizontal_alignment: HorizontalAlignment::Center,
                                }
                            }
                        }
                        StackPanel {
                            Grid.column: 1,
                            spacing: 2.0,
                            margin: (0.0, 0.0, 10.0, 0.0),
                            vertical_alignment: VerticalAlignment::Center,
                            TextBlock {
                                text: title.clone(),
                                foreground: ThemePalette::color(p.text_primary),
                                font_weight: FontWeight::SemiBold,
                                font_size: 13.0,
                                text_wrapping: TextWrapping::Wrap,
                            }
                            TextBlock {
                                text: format!("{filename} · {page_count}p · {size_kb} KB"),
                                foreground: ThemePalette::color(p.text_secondary),
                                font_size: 11.0,
                                text_wrapping: TextWrapping::Wrap,
                            }
                            TextBlock {
                                text: author.clone(),
                                foreground: ThemePalette::color(p.text_tertiary),
                                font_size: 10.5,
                            }
                        }
                        Button {
                            Grid.column: 2,
                            class: "fg-accent",
                            vertical_alignment: VerticalAlignment::Center,
                            padding: (11.0, 6.0),
                            font_size: 11.5,
                            font_weight: FontWeight::SemiBold,
                            on_click: move |_| (open_cb.0)(req.clone()),
                            "View"
                        }
                    }
                }
            }
        }
        Attachment::MarkdownArticle {
            id,
            title,
            subtitle,
            author,
            read_minutes,
            markdown,
        } => {
            let open_cb = on_open_artifact.clone();
            let req = OpenArtifactRequest::Markdown {
                id: id.clone(),
                title: title.clone(),
                markdown: markdown.clone(),
            };
            rsx! {
                Border {
                    background: ThemePalette::color(p.surface_bg),
                    border_brush: ThemePalette::color(p.accent),
                    border_thickness: (3.0, 0.0, 0.0, 0.0),
                    corner_radius: Radius::SURFACE,
                    padding: (12.0, 10.0),
                    StackPanel {
                        spacing: 5.0,
                        TextBlock {
                            text: format!("INSTANT VIEW · {read_minutes} MIN · {author}"),
                            foreground: ThemePalette::color(p.accent_light),
                            font_weight: FontWeight::Bold,
                            font_size: 9.5,
                        }
                        TextBlock {
                            text: title.clone(),
                            foreground: ThemePalette::color(p.text_primary),
                            font_weight: FontWeight::SemiBold,
                            font_size: 14.0,
                            text_wrapping: TextWrapping::Wrap,
                        }
                        TextBlock {
                            text: subtitle.clone(),
                            foreground: ThemePalette::color(p.text_secondary),
                            font_size: 12.0,
                            text_wrapping: TextWrapping::Wrap,
                        }
                        Button {
                            class: "fg-pill-active",
                            horizontal_alignment: HorizontalAlignment::Left,
                            margin: (0.0, 3.0, 0.0, 0.0),
                            padding: (11.0, 5.0),
                            font_size: 11.5,
                            font_weight: FontWeight::SemiBold,
                            on_click: move |_| (open_cb.0)(req.clone()),
                            "Instant View ↗"
                        }
                    }
                }
            }
        }
        Attachment::VoiceNote {
            duration_secs,
            waveform,
            transcript,
            ..
        } => rsx! {
            VoiceNotePlayer {
                duration_secs: *duration_secs,
                waveform: waveform.clone(),
                transcript: transcript.clone(),
                theme: theme,
            }
        },
        Attachment::Poll {
            question,
            options,
            is_anonymous,
            allows_multiple,
            ..
        } => rsx! {
            PollCard {
                chat_id: chat_id,
                message_id: msg_id,
                question: question.clone(),
                options: options.clone(),
                is_anonymous: *is_anonymous,
                allows_multiple: *allows_multiple,
                theme: theme,
                on_action: on_action.clone(),
            }
        },
        Attachment::PhotoCard {
            title,
            caption,
            width,
            height,
            accent_hex,
            secondary_hex,
            badge,
            ..
        } => {
            let grad = linear_gradient(&[
                (0.0, ThemePalette::color(*accent_hex)),
                (1.0, ThemePalette::color(*secondary_hex)),
            ]);
            rsx! {
                Border {
                    corner_radius: Radius::SURFACE,
                    background: grad,
                    padding: (14.0, 14.0),
                    StackPanel {
                        spacing: 6.0,
                        StackPanel {
                            orientation: Orientation::Horizontal,
                            spacing: 8.0,
                            Border {
                                background: ThemePalette::color(0x55000000),
                                corner_radius: Radius::MICRO,
                                padding: (7.0, 2.0),
                                TextBlock {
                                    text: badge.clone(),
                                    foreground: "White",
                                    font_weight: FontWeight::Bold,
                                    font_size: 10.0,
                                }
                            }
                            TextBlock {
                                text: format!("{width} × {height}"),
                                foreground: ThemePalette::color(0xDDFFFFFF),
                                font_size: 10.5,
                                vertical_alignment: VerticalAlignment::Center,
                            }
                        }
                        TextBlock {
                            text: title.clone(),
                            foreground: "White",
                            font_weight: FontWeight::Bold,
                            font_size: 15.0,
                            text_wrapping: TextWrapping::Wrap,
                        }
                        TextBlock {
                            text: caption.clone(),
                            foreground: ThemePalette::color(0xEEFFFFFF),
                            font_size: 12.0,
                            text_wrapping: TextWrapping::Wrap,
                        }
                    }
                }
            }
        }
        Attachment::LinkPreview {
            url,
            site_name,
            title,
            description,
        } => rsx! {
            Border {
                background: ThemePalette::color(p.surface_bg),
                border_brush: ThemePalette::color(p.quote_bar),
                border_thickness: (3.0, 0.0, 0.0, 0.0),
                corner_radius: Radius::SURFACE,
                padding: (10.0, 7.0),
                StackPanel {
                    spacing: 2.0,
                    TextBlock {
                        text: site_name.clone(),
                        foreground: ThemePalette::color(p.accent_light),
                        font_weight: FontWeight::SemiBold,
                        font_size: 11.0,
                    }
                    TextBlock {
                        text: title.clone(),
                        foreground: ThemePalette::color(p.text_primary),
                        font_weight: FontWeight::SemiBold,
                        font_size: 12.5,
                        text_wrapping: TextWrapping::Wrap,
                    }
                    TextBlock {
                        text: description.clone(),
                        foreground: ThemePalette::color(p.text_secondary),
                        font_size: 11.5,
                        text_wrapping: TextWrapping::Wrap,
                    }
                    TextBlock {
                        text: url.clone(),
                        foreground: ThemePalette::color(p.text_tertiary),
                        font_size: 10.5,
                    }
                }
            }
        },
    });

    let excerpt_for_reply: String = message
        .text
        .lines()
        .next()
        .unwrap_or("Attachment")
        .chars()
        .take(64)
        .collect();
    let has_avatar = !outgoing && show_sender;

    let out_grad = linear_gradient(&[
        (0.0, ThemePalette::color(p.bubble_out_bg)),
        (1.0, ThemePalette::color(p.bubble_out_bg_end)),
    ]);

    let bubble_content = rsx! {
        StackPanel {
            spacing: 6.0,

            // Forwarded banner
            if let Some(fwd) = &message.forwarded_from {
                StackPanel {
                    orientation: Orientation::Horizontal,
                    spacing: 5.0,
                    vertical_alignment: VerticalAlignment::Center,
                    { vector_icon(ICON_FORWARD, 12.0, p.accent_light) }
                    TextBlock {
                        text: format!("Forwarded from {fwd}"),
                        foreground: ThemePalette::color(p.accent_light),
                        font_size: 11.5,
                        font_weight: FontWeight::SemiBold,
                    }
                }
            }

            // Sender name (clean Telegram group header)
            if !outgoing && show_sender {
                TextBlock {
                    text: message.sender_name.clone(),
                    foreground: ThemePalette::color(message.sender_color),
                    font_weight: FontWeight::SemiBold,
                    font_size: 12.5,
                }
            }

            // Reply quote strip
            if let Some(reply) = &message.reply_to {
                Border {
                    background: ThemePalette::color(if outgoing { 0x26FFFFFF } else { p.accent_subtle }),
                    border_brush: ThemePalette::color(p.quote_bar),
                    border_thickness: (3.0, 0.0, 0.0, 0.0),
                    corner_radius: Radius::CONTROL,
                    padding: (8.0, 5.0),
                    StackPanel {
                        spacing: 1.0,
                        TextBlock {
                            text: reply.sender_name.clone(),
                            foreground: ThemePalette::color(p.accent_light),
                            font_weight: FontWeight::SemiBold,
                            font_size: 11.5,
                        }
                        TextBlock {
                            text: reply.excerpt.clone(),
                            foreground: ThemePalette::color(p.text_secondary),
                            font_size: 11.5,
                        }
                    }
                }
            }

            // Rich Markdown body
            if !message.text.trim().is_empty() {
                RichMarkdownView {
                    markdown: message.text.clone(),
                    theme: theme,
                    font_size: 13.5,
                }
            }

            // Rich Attachment card
            if let Some(att_el) = attachment_el {
                { att_el }
            }

            // Interactive Bot Inline Keyboard
            if !message.inline_keyboard.is_empty() {
                StackPanel {
                    spacing: 5.0,
                    for row_entry in message.inline_keyboard.iter().enumerate() {
                        StackPanel {
                            key: row_entry.0,
                            orientation: Orientation::Horizontal,
                            spacing: 6.0,
                            for btn_entry in row_entry.1.iter().enumerate() {
                                Button {
                                    key: btn_entry.0,
                                    class: if btn_entry.1.accent { "fg-accent" } else { "fg-pill" },
                                    padding: (11.0, 6.0),
                                    font_size: 12.0,
                                    on_click: {
                                        let cb = on_action.clone();
                                        let data = btn_entry.1.callback_data.clone();
                                        move |_| (cb.0)(chat_id, MessageAction::BotCallback(data.clone()))
                                    },
                                    { btn_entry.1.text.clone() }
                                }
                            }
                        }
                    }
                }
            }

            // Compact On-Demand Action & Quick-Reaction Drawer (ONLY shown when user taps "⋯"!)
            if show_menu.get() {
                Border {
                    background: ThemePalette::color(p.surface_bg),
                    border_brush: ThemePalette::color(p.border_subtle),
                    border_thickness: 1.0,
                    corner_radius: Radius::SURFACE,
                    padding: (8.0, 6.0),
                    StackPanel {
                        spacing: 6.0,
                        // Quick Reactions Row
                        WrapPanel {
                            orientation: Orientation::Horizontal,
                            for q_entry in QUICK_REACTIONS.iter().enumerate() {
                                Button {
                                    key: 100 + q_entry.0,
                                    class: "fg-ghost",
                                    padding: (6.0, 3.0),
                                    margin: (0.0, 0.0, 3.0, 0.0),
                                    font_size: 13.0,
                                    on_click: {
                                        let emoji = *q_entry.1;
                                        let cb = on_action.clone();
                                        move |_| {
                                            (cb.0)(chat_id, MessageAction::ToggleReaction(msg_id, emoji.to_string()));
                                            show_menu.set(false);
                                        }
                                    },
                                    { *q_entry.1 }
                                }
                            }
                        }
                        // Compact Actions Row
                        WrapPanel {
                            orientation: Orientation::Horizontal,
                            Button {
                                class: "fg-pill",
                                padding: (9.0, 3.0),
                                margin: (0.0, 0.0, 4.0, 2.0),
                                font_size: 11.0,
                                on_click: {
                                    let cb = on_action.clone();
                                    let preview = ReplyPreview {
                                        message_id: msg_id,
                                        sender_name: message.sender_name.clone(),
                                        excerpt: excerpt_for_reply.clone(),
                                    };
                                    move |_| {
                                        (cb.0)(chat_id, MessageAction::Reply(preview.clone()));
                                        show_menu.set(false);
                                    }
                                },
                                "Reply"
                            }
                            Button {
                                class: "fg-pill",
                                padding: (9.0, 3.0),
                                margin: (0.0, 0.0, 4.0, 2.0),
                                font_size: 11.0,
                                on_click: {
                                    let cb = on_action.clone();
                                    let copy_payload = if !message.text.trim().is_empty() {
                                        message.text.clone()
                                    } else {
                                        excerpt_for_reply.clone()
                                    };
                                    move |_| {
                                        (cb.0)(chat_id, MessageAction::CopyText(copy_payload.clone()));
                                        show_menu.set(false);
                                    }
                                },
                                "Copy"
                            }
                            Button {
                                class: "fg-pill",
                                padding: (9.0, 3.0),
                                margin: (0.0, 0.0, 4.0, 2.0),
                                font_size: 11.0,
                                on_click: {
                                    let cb = on_action.clone();
                                    move |_| {
                                        (cb.0)(chat_id, MessageAction::TogglePin(msg_id));
                                        show_menu.set(false);
                                    }
                                },
                                if message.pinned { "Unpin" } else { "Pin" }
                            }
                            Button {
                                class: "fg-pill",
                                padding: (9.0, 3.0),
                                margin: (0.0, 0.0, 4.0, 2.0),
                                font_size: 11.0,
                                on_click: {
                                    let cb = on_action.clone();
                                    move |_| {
                                        (cb.0)(chat_id, MessageAction::ForwardToSaved(msg_id));
                                        show_menu.set(false);
                                    }
                                },
                                "Forward"
                            }
                            if outgoing {
                                Button {
                                    class: "fg-pill",
                                    padding: (9.0, 3.0),
                                    margin: (0.0, 0.0, 4.0, 2.0),
                                    font_size: 11.0,
                                    on_click: {
                                        let cb = on_action.clone();
                                        let txt = message.text.clone();
                                        move |_| {
                                            (cb.0)(chat_id, MessageAction::StartEdit(msg_id, txt.clone()));
                                            show_menu.set(false);
                                        }
                                    },
                                    "Edit"
                                }
                                Button {
                                    class: "fg-pill",
                                    padding: (9.0, 3.0),
                                    margin: (0.0, 0.0, 4.0, 2.0),
                                    font_size: 11.0,
                                    on_click: {
                                        let cb = on_action.clone();
                                        move |_| {
                                            (cb.0)(chat_id, MessageAction::Delete(msg_id));
                                            show_menu.set(false);
                                        }
                                    },
                                    "Delete"
                                }
                            }
                        }
                    }
                }
            }

            // Clean Telegram Footer: Reactions + quiet "⋯" menu button on left; compact time + ✓✓ on right!
            DockPanel {
                StackPanel {
                    DockPanel.dock: Dock::Right,
                    orientation: Orientation::Horizontal,
                    spacing: 5.0,
                    margin: (10.0, 0.0, 0.0, 0.0),
                    vertical_alignment: VerticalAlignment::Bottom,
                    if message.pinned {
                        Border {
                            vertical_alignment: VerticalAlignment::Center,
                            { vector_icon(ICON_PIN, 11.0, p.accent_light) }
                        }
                    }
                    if let Some(views) = message.views {
                        TextBlock {
                            text: format!("{views} views"),
                            foreground: ThemePalette::color(meta_fg),
                            font_size: 10.0,
                            vertical_alignment: VerticalAlignment::Center,
                        }
                    }
                    if message.edited {
                        TextBlock {
                            text: "edited",
                            foreground: ThemePalette::color(meta_fg),
                            font_size: 10.0,
                            vertical_alignment: VerticalAlignment::Center,
                        }
                    }
                    TextBlock {
                        text: message.timestamp.clone(),
                        foreground: ThemePalette::color(meta_fg),
                        font_size: 10.5,
                        vertical_alignment: VerticalAlignment::Center,
                    }
                    if outgoing {
                        TextBlock {
                            text: status_glyph,
                            foreground: ThemePalette::color(p.accent_light),
                            font_weight: FontWeight::Bold,
                            font_size: 11.0,
                            vertical_alignment: VerticalAlignment::Center,
                        }
                    }
                }

                WrapPanel {
                    DockPanel.dock: Dock::Left,
                    orientation: Orientation::Horizontal,
                    for r_entry in message.reactions.iter().enumerate() {
                        Button {
                            key: r_entry.0,
                            class: if r_entry.1.chosen_by_me { "fg-pill-active" } else { "fg-pill" },
                            padding: (8.0, 2.0),
                            margin: (0.0, 1.0, 5.0, 1.0),
                            font_size: 11.5,
                            on_click: {
                                let cb = on_action.clone();
                                let emoji = r_entry.1.emoji.clone();
                                move |_| (cb.0)(chat_id, MessageAction::ToggleReaction(msg_id, emoji.clone()))
                            },
                            { format!("{} {}", r_entry.1.emoji, r_entry.1.count) }
                        }
                    }
                    Button {
                        class: if show_menu.get() { "fg-pill-active" } else { "fg-ghost" },
                        min_width: 24.0,
                        min_height: 22.0,
                        padding: (5.0, 2.0),
                        margin: (0.0, 1.0, 2.0, 1.0),
                        on_click: move |_| show_menu.update(|v| *v = !*v),
                        { vector_icon(ICON_MORE, 13.0, meta_fg) }
                    }
                }
            }
        }
    };

    rsx! {
        Grid {
            column_definitions: if has_avatar {
                [px(40.0), star(1.0)]
            } else {
                [px(0.0), star(1.0)]
            },
            margin: (0.0, 3.5),

            if has_avatar {
                Border {
                    Grid.column: 0,
                    margin: (0.0, 0.0, 8.0, 0.0),
                    vertical_alignment: VerticalAlignment::Bottom,
                    AvatarBadge {
                        initials: initials,
                        color_hex: message.sender_color,
                        size: 32.0,
                        is_online: false,
                        has_story: false,
                        theme: theme,
                    }
                }
            }

            if outgoing {
                Border {
                    Grid.column: 1,
                    horizontal_alignment: HorizontalAlignment::Right,
                    margin: (36.0, 0.0, 0.0, 0.0),
                    max_width: 540.0,
                    background: out_grad,
                    border_brush: ThemePalette::color(bubble_border),
                    border_thickness: 1.0,
                    corner_radius: bubble_radius,
                    padding: (13.0, 9.0, 13.0, 8.0),
                    { bubble_content }
                }
            } else {
                Border {
                    Grid.column: 1,
                    horizontal_alignment: HorizontalAlignment::Left,
                    margin: (0.0, 0.0, 28.0, 0.0),
                    max_width: 540.0,
                    background: ThemePalette::color(p.bubble_in_bg),
                    border_brush: ThemePalette::color(bubble_border),
                    border_thickness: 1.0,
                    corner_radius: bubble_radius,
                    padding: (13.0, 9.0, 13.0, 8.0),
                    { bubble_content }
                }
            }
        }
    }
}
