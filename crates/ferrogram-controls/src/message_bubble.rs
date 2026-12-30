//! Full-featured Telegram `MessageBubble` declarative control supporting Markdown rich text,
//! FerroText code cards, PDF viewer cards, Markdown article cards, voice notes, polls, media,
//! link previews, bot inline keyboards, reactions, read receipts, and quick message actions.

use crate::avatar::AvatarBadge;
use crate::callbacks::{
    MessageAction, MessageActionCallback, OpenArtifactCallback, OpenArtifactRequest,
};
use crate::poll_card::PollCard;
use crate::waveform::VoiceNotePlayer;
use ferrogram_core::{Attachment, DeliveryStatus, Message, ReplyPreview};
use ferrogram_markdown::RichMarkdownView;
use ferrogram_theme::{ThemePalette, ThemePreset};
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::media::{FontFamily, FontWeight, TextWrapping};
use ferroui_controls::Dock;
use ferroui_view::prelude::*;
use std::rc::Rc;

const QUICK_REACTIONS: &[&str] = &["⭐", "♥", "👌", "🦀", "😀", "★"];

/// Renders a single Telegram message bubble with all rich attachments & interactive actions.
#[component(rerender)]
pub fn MessageBubble(
    message: Message,
    show_sender: bool,
    theme: ThemePreset,
    on_action: MessageActionCallback,
    on_open_artifact: OpenArtifactCallback,
) -> Element {
    let p = theme.palette();
    let show_react_bar = use_signal(|| false);

    let outgoing = message.is_outgoing;
    let chat_id = message.chat_id;
    let msg_id = message.id;

    let bubble_bg = if outgoing {
        p.bubble_out_bg
    } else {
        p.bubble_in_bg
    };
    let bubble_border = if outgoing {
        p.bubble_out_border
    } else {
        p.bubble_in_border
    };
    let bubble_radius = if outgoing {
        (14.0, 14.0, 4.0, 14.0)
    } else {
        (14.0, 14.0, 14.0, 4.0)
    };

    let initials: String = message
        .sender_name
        .split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(2)
        .collect::<String>()
        .to_uppercase();

    let status_glyph = match &message.status {
        DeliveryStatus::Sending => "◦",
        DeliveryStatus::Sent => "✓",
        DeliveryStatus::Read => "✓✓",
        DeliveryStatus::Scheduled(when) => {
            let _ = when;
            "○"
        }
        DeliveryStatus::Failed(_) => "!",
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
            let preview_lines: String = code.lines().take(7).collect::<Vec<_>>().join("\n");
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
                    corner_radius: 10.0,
                    padding: (10.0, 8.0),
                    StackPanel {
                        spacing: 6.0,
                        DockPanel {
                            Button {
                                DockPanel.dock: Dock::Right,
                                class: "fg-accent",
                                padding: (9.0, 4.0),
                                font_size: 11.5,
                                on_click: move |_| (open_cb.0)(req.clone()),
                                "Open in FerroText ↗"
                            }
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 6.0,
                                vertical_alignment: VerticalAlignment::Center,
                                Border {
                                    background: ThemePalette::color(p.accent_subtle),
                                    corner_radius: 4.0,
                                    padding: (5.0, 2.0),
                                    TextBlock {
                                        text: language.to_uppercase(),
                                        foreground: ThemePalette::color(p.accent_light),
                                        font_weight: FontWeight::Bold,
                                        font_size: 10.0,
                                    }
                                }
                                TextBlock {
                                    text: filename.clone(),
                                    foreground: ThemePalette::color(p.text_primary),
                                    font_weight: FontWeight::SemiBold,
                                    font_size: 12.5,
                                }
                                TextBlock {
                                    text: format!("· {total_lines} lines"),
                                    foreground: ThemePalette::color(p.text_tertiary),
                                    font_size: 11.0,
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
                            corner_radius: 6.0,
                            padding: (8.0, 6.0),
                            TextBlock {
                                text: preview_lines,
                                foreground: ThemePalette::color(p.text_primary),
                                font_family: FontFamily::parse("fonts:FerroGram#Noto Mono")
                                    .unwrap_or_else(|_| FontFamily::new("monospace")),
                                font_size: 11.5,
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
            rsx! {
                Border {
                    background: ThemePalette::color(p.surface_bg),
                    border_brush: ThemePalette::color(p.border_strong),
                    border_thickness: 1.0,
                    corner_radius: 10.0,
                    padding: (12.0, 10.0),
                    StackPanel {
                        spacing: 8.0,
                        Grid {
                            column_definitions: [auto(), star(1.0)],
                            Border {
                                Grid.column: 0,
                                width: 38.0,
                                height: 44.0,
                                margin: (0.0, 0.0, 10.0, 0.0),
                                corner_radius: 7.0,
                                background: ThemePalette::color(0xFFDC2626),
                                vertical_alignment: VerticalAlignment::Center,
                                TextBlock {
                                    text: "PDF",
                                    foreground: "White",
                                    font_weight: FontWeight::Bold,
                                    font_size: 11.0,
                                    horizontal_alignment: HorizontalAlignment::Center,
                                    vertical_alignment: VerticalAlignment::Center,
                                }
                            }
                            StackPanel {
                                Grid.column: 1,
                                spacing: 2.0,
                                vertical_alignment: VerticalAlignment::Center,
                                TextBlock {
                                    text: title.clone(),
                                    foreground: ThemePalette::color(p.text_primary),
                                    font_weight: FontWeight::SemiBold,
                                    font_size: 13.0,
                                    text_wrapping: TextWrapping::Wrap,
                                }
                                TextBlock {
                                    text: format!("{filename} · {page_count} pages · {size_kb} KB"),
                                    foreground: ThemePalette::color(p.text_secondary),
                                    font_size: 11.0,
                                    text_wrapping: TextWrapping::Wrap,
                                }
                                TextBlock {
                                    text: format!("Author: {author}"),
                                    foreground: ThemePalette::color(p.text_tertiary),
                                    font_size: 10.5,
                                    text_wrapping: TextWrapping::Wrap,
                                }
                            }
                        }
                        Button {
                            class: "fg-accent",
                            horizontal_alignment: HorizontalAlignment::Left,
                            padding: (10.0, 5.0),
                            font_size: 11.5,
                            on_click: move |_| (open_cb.0)(req.clone()),
                            "Open PDF Viewer ↗"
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
                    border_thickness: (3.0, 1.0, 1.0, 1.0),
                    corner_radius: 8.0,
                    padding: (12.0, 10.0),
                    StackPanel {
                        spacing: 6.0,
                        StackPanel {
                            orientation: Orientation::Horizontal,
                            spacing: 6.0,
                            TextBlock {
                                text: "INSTANT VIEW · MARKDOWN",
                                foreground: ThemePalette::color(p.accent_light),
                                font_weight: FontWeight::Bold,
                                font_size: 10.0,
                            }
                            TextBlock {
                                text: format!("· {read_minutes} min read · {author}"),
                                foreground: ThemePalette::color(p.text_tertiary),
                                font_size: 10.5,
                            }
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
                            class: "fg-accent",
                            horizontal_alignment: HorizontalAlignment::Left,
                            padding: (10.0, 5.0),
                            font_size: 11.5,
                            on_click: move |_| (open_cb.0)(req.clone()),
                            "Open in Markdown Studio ↗"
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
            ])
            .horizontal();
            rsx! {
                Border {
                    corner_radius: 10.0,
                    background: grad,
                    padding: (14.0, 14.0),
                    StackPanel {
                        spacing: 6.0,
                        StackPanel {
                            orientation: Orientation::Horizontal,
                            spacing: 8.0,
                            Border {
                                background: ThemePalette::color(0x55000000),
                                corner_radius: 4.0,
                                padding: (6.0, 2.0),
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
                corner_radius: 6.0,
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

    let excerpt_for_reply: String = message.text.lines().next().unwrap_or("Attachment").chars().take(64).collect();
    let has_avatar = !outgoing && show_sender;

    rsx! {
        Grid {
            column_definitions: if has_avatar {
                [px(40.0), star(1.0)]
            } else {
                [px(0.0), star(1.0)]
            },
            margin: (0.0, 3.0),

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

            Border {
                Grid.column: 1,
                horizontal_alignment: if outgoing { HorizontalAlignment::Right } else { HorizontalAlignment::Left },
                margin: if outgoing { (28.0, 0.0, 0.0, 0.0) } else { (0.0, 0.0, 18.0, 0.0) },
                max_width: 600.0,
                background: ThemePalette::color(bubble_bg),
                border_brush: ThemePalette::color(bubble_border),
                border_thickness: 1.0,
                corner_radius: bubble_radius,
                padding: (12.0, 9.0),

                StackPanel {
                    spacing: 6.0,

                    // Forwarded banner
                    if let Some(fwd) = &message.forwarded_from {
                        TextBlock {
                            text: format!("↪ Forwarded from {fwd}"),
                            foreground: ThemePalette::color(p.accent_light),
                            font_size: 11.5,
                            font_weight: FontWeight::SemiBold,
                        }
                    }

                    // Sender header (for incoming group/channel messages)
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
                            background: ThemePalette::color(p.accent_subtle),
                            border_brush: ThemePalette::color(p.quote_bar),
                            border_thickness: (3.0, 0.0, 0.0, 0.0),
                            corner_radius: 5.0,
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

                    // Rich Markdown body (with TextMate syntax highlighting!)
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
                                            padding: (10.0, 5.0),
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

                    // Emoji Reactions Bar
                    if !message.reactions.is_empty() || show_react_bar.get() {
                        WrapPanel {
                            orientation: Orientation::Horizontal,
                            for r_entry in message.reactions.iter().enumerate() {
                                Button {
                                    key: r_entry.0,
                                    class: if r_entry.1.chosen_by_me { "fg-pill-active" } else { "fg-pill" },
                                    padding: (7.0, 2.0),
                                    margin: (0.0, 2.0, 5.0, 2.0),
                                    font_size: 11.5,
                                    on_click: {
                                        let cb = on_action.clone();
                                        let emoji = r_entry.1.emoji.clone();
                                        move |_| (cb.0)(chat_id, MessageAction::ToggleReaction(msg_id, emoji.clone()))
                                    },
                                    { format!("{} {}", r_entry.1.emoji, r_entry.1.count) }
                                }
                            }
                            if show_react_bar.get() {
                                for q_entry in QUICK_REACTIONS.iter().enumerate() {
                                    Button {
                                        key: 100 + q_entry.0,
                                        class: "fg-ghost",
                                        padding: (5.0, 2.0),
                                        margin: (0.0, 2.0, 2.0, 2.0),
                                        font_size: 12.0,
                                        on_click: {
                                            let emoji = *q_entry.1;
                                            let cb = on_action.clone();
                                            move |_| {
                                                (cb.0)(chat_id, MessageAction::ToggleReaction(msg_id, emoji.to_string()));
                                                show_react_bar.set(false);
                                            }
                                        },
                                        { *q_entry.1 }
                                    }
                                }
                            }
                        }
                    }

                    // Footer: Action buttons + Metadata (views, pinned, edited, time, ✓✓)
                    DockPanel {
                        StackPanel {
                            DockPanel.dock: Dock::Right,
                            orientation: Orientation::Horizontal,
                            spacing: 6.0,
                            vertical_alignment: VerticalAlignment::Center,
                            if message.pinned {
                                TextBlock {
                                    text: "★",
                                    font_size: 10.5,
                                    foreground: ThemePalette::color(p.accent_light),
                                }
                            }
                            if let Some(views) = message.views {
                                TextBlock {
                                    text: format!("◦ {views}"),
                                    foreground: ThemePalette::color(p.text_tertiary),
                                    font_size: 10.5,
                                }
                            }
                            if message.edited {
                                TextBlock {
                                    text: "edited",
                                    foreground: ThemePalette::color(p.text_tertiary),
                                    font_size: 10.5,
                                }
                            }
                            TextBlock {
                                text: message.timestamp.clone(),
                                foreground: ThemePalette::color(p.text_tertiary),
                                font_size: 10.5,
                            }
                            if outgoing {
                                TextBlock {
                                    text: status_glyph,
                                    foreground: ThemePalette::color(p.accent_light),
                                    font_weight: FontWeight::Bold,
                                    font_size: 11.0,
                                }
                            }
                        }

                        // Compact interactive message action strip
                        StackPanel {
                            DockPanel.dock: Dock::Left,
                            orientation: Orientation::Horizontal,
                            spacing: 2.0,
                            Button {
                                class: "fg-ghost",
                                padding: (5.0, 1.0),
                                font_size: 10.5,
                                on_click: {
                                    let cb = on_action.clone();
                                    let preview = ReplyPreview {
                                        message_id: msg_id,
                                        sender_name: message.sender_name.clone(),
                                        excerpt: excerpt_for_reply.clone(),
                                    };
                                    move |_| (cb.0)(chat_id, MessageAction::Reply(preview.clone()))
                                },
                                "Reply"
                            }
                            Button {
                                class: "fg-ghost",
                                padding: (5.0, 1.0),
                                font_size: 10.5,
                                on_click: move |_| show_react_bar.update(|v| *v = !*v),
                                "+★"
                            }
                            Button {
                                class: "fg-ghost",
                                padding: (5.0, 1.0),
                                font_size: 10.5,
                                on_click: {
                                    let cb = on_action.clone();
                                    move |_| (cb.0)(chat_id, MessageAction::TogglePin(msg_id))
                                },
                                if message.pinned { "Unpin" } else { "Pin" }
                            }
                            Button {
                                class: "fg-ghost",
                                padding: (5.0, 1.0),
                                font_size: 10.5,
                                on_click: {
                                    let cb = on_action.clone();
                                    move |_| (cb.0)(chat_id, MessageAction::ForwardToSaved(msg_id))
                                },
                                "Fwd"
                            }
                            if outgoing {
                                Button {
                                    class: "fg-ghost",
                                    padding: (5.0, 1.0),
                                    font_size: 10.5,
                                    on_click: {
                                        let cb = on_action.clone();
                                        let txt = message.text.clone();
                                        move |_| (cb.0)(chat_id, MessageAction::StartEdit(msg_id, txt.clone()))
                                    },
                                    "Edit"
                                }
                                Button {
                                    class: "fg-ghost",
                                    padding: (5.0, 1.0),
                                    font_size: 10.5,
                                    on_click: {
                                        let cb = on_action.clone();
                                        move |_| (cb.0)(chat_id, MessageAction::Delete(msg_id))
                                    },
                                    "Del"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
