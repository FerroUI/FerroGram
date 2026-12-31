//! Reusable WinUI 3 Telegram `MessageComposer` control with Markdown formatting toolbar,
//! live Markdown preview drawer, Emoji picker tray, Reply/Edit banner, Schedule send, and
//! rich attachment quick-senders (Code, PDF, Poll, Voice).

use crate::callbacks::{ComposerSubmit, ComposerSubmitCallback};
use ferrogram_core::sample_pdfs::progpu_architecture_pdf;
use ferrogram_core::{Attachment, ChatId, MessageId, PollOption, ReplyPreview};
use ferrogram_markdown::RichMarkdownView;
use ferrogram_theme::{ThemePalette, ThemePreset};
use ferroui_base::input::{Key, KeyEventArgs, KeyModifiers};
use ferroui_base::layout::{Orientation, VerticalAlignment};
use ferroui_base::media::FontWeight;
use ferroui_controls::Dock;
use ferroui_view::prelude::*;

const EMOJI_BANK: &[&str] = &[
    "😀", "🦀", "⭐", "👌", "♥", "★", "◆", "❖", "☀", "✓", "↗", "→",
];

/// Callback to clear active reply or edit state in parent chat thread.
#[derive(Clone)]
pub struct CancelContextCallback(pub std::rc::Rc<dyn Fn()>);
impl PartialEq for CancelContextCallback {
    fn eq(&self, other: &Self) -> bool {
        std::rc::Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Reusable WinUI 3 Telegram message composer.
#[component(rerender)]
pub fn MessageComposer(
    chat_id: ChatId,
    chat_title: String,
    reply_to: Option<ReplyPreview>,
    editing: Option<(MessageId, String)>,
    theme: ThemePreset,
    compact_mode: bool,
    on_submit: ComposerSubmitCallback,
    on_cancel_context: CancelContextCallback,
) -> Element {
    let p = theme.palette();
    let draft = use_signal(String::new);
    let last_edit_id = use_signal(|| Option::<MessageId>::None);
    let show_preview = use_signal(|| false);
    let show_emojis = use_signal(|| false);
    let show_attach = use_signal(|| false);
    let show_format = use_signal(|| false);
    let schedule_mode = use_signal(|| false);

    // Sync composer text when entering edit mode
    let cur_edit_id = editing.as_ref().map(|(id, _)| *id);
    if cur_edit_id != last_edit_id.get() {
        last_edit_id.set(cur_edit_id);
        if let Some((_, existing_text)) = &editing {
            draft.set(existing_text.clone());
        }
    }

    let do_send = {
        let on_submit = on_submit.clone();
        let on_cancel = on_cancel_context.clone();
        let reply = reply_to.clone();
        let edit_state = editing.clone();
        move || {
            let text = draft.get();
            if text.trim().is_empty() {
                return;
            }
            if let Some((mid, _)) = edit_state.clone() {
                (on_submit.0)(
                    chat_id,
                    ComposerSubmit::Edit {
                        message_id: mid,
                        new_text: text,
                    },
                );
            } else {
                let scheduled = schedule_mode.get().then(|| "Tomorrow 09:00".to_string());
                (on_submit.0)(
                    chat_id,
                    ComposerSubmit::Send {
                        text,
                        reply_to: reply.clone(),
                        attachment: None,
                        scheduled,
                    },
                );
            }
            draft.set(String::new());
            schedule_mode.set(false);
            (on_cancel.0)();
        }
    };

    let format_bar_visible = !compact_mode || show_format.get();
    let btn_min_h = if compact_mode { 40.0 } else { 34.0 };

    rsx! {
        Border {
            background: ThemePalette::color(p.header_bg),
            border_brush: ThemePalette::color(p.border_subtle),
            border_thickness: (0.0, 1.0, 0.0, 0.0),
            padding: if compact_mode { (8.0, 6.0) } else { (12.0, 8.0) },
            StackPanel {
                spacing: 6.0,

                // Reply or Edit Context Banner
                if let Some((mid, _)) = &editing {
                    Border {
                        background: ThemePalette::color(p.accent_subtle),
                        border_brush: ThemePalette::color(p.accent),
                        border_thickness: (3.0, 0.0, 0.0, 0.0),
                        corner_radius: 6.0,
                        padding: (8.0, 5.0),
                        DockPanel {
                            Button {
                                DockPanel.dock: Dock::Right,
                                class: "fg-ghost",
                                padding: (8.0, 3.0),
                                on_click: {
                                    let cancel = on_cancel_context.clone();
                                    move |_| {
                                        draft.set(String::new());
                                        (cancel.0)();
                                    }
                                },
                                "✗"
                            }
                            TextBlock {
                                text: format!("Editing message #{}", mid.0),
                                foreground: ThemePalette::color(p.accent_light),
                                font_weight: FontWeight::SemiBold,
                                font_size: 12.0,
                                vertical_alignment: VerticalAlignment::Center,
                            }
                        }
                    }
                } else if let Some(rep) = &reply_to {
                    Border {
                        background: ThemePalette::color(p.accent_subtle),
                        border_brush: ThemePalette::color(p.quote_bar),
                        border_thickness: (3.0, 0.0, 0.0, 0.0),
                        corner_radius: 6.0,
                        padding: (8.0, 5.0),
                        DockPanel {
                            Button {
                                DockPanel.dock: Dock::Right,
                                class: "fg-ghost",
                                padding: (8.0, 3.0),
                                on_click: {
                                    let cancel = on_cancel_context.clone();
                                    move |_| (cancel.0)()
                                },
                                "✗"
                            }
                            StackPanel {
                                spacing: 1.0,
                                TextBlock {
                                    text: format!("Replying to {}", rep.sender_name),
                                    foreground: ThemePalette::color(p.accent_light),
                                    font_weight: FontWeight::SemiBold,
                                    font_size: 11.5,
                                }
                                TextBlock {
                                    text: rep.excerpt.clone(),
                                    foreground: ThemePalette::color(p.text_secondary),
                                    font_size: 11.5,
                                }
                            }
                        }
                    }
                }

                // Live Markdown Preview Drawer
                if show_preview.get() && !draft.get().trim().is_empty() {
                    Border {
                        background: ThemePalette::color(p.surface_bg),
                        border_brush: ThemePalette::color(p.border_subtle),
                        border_thickness: 1.0,
                        corner_radius: 8.0,
                        padding: (10.0, 8.0),
                        StackPanel {
                            spacing: 4.0,
                            TextBlock {
                                text: "LIVE MARKDOWN PREVIEW",
                                foreground: ThemePalette::color(p.text_tertiary),
                                font_size: 9.5,
                                font_weight: FontWeight::Bold,
                            }
                            RichMarkdownView {
                                markdown: draft.get(),
                                theme: theme,
                                font_size: 13.0,
                            }
                        }
                    }
                }

                // Emoji Picker Tray
                if show_emojis.get() {
                    Border {
                        background: ThemePalette::color(p.surface_bg),
                        border_brush: ThemePalette::color(p.border_subtle),
                        border_thickness: 1.0,
                        corner_radius: 8.0,
                        padding: (8.0, 6.0),
                        WrapPanel {
                            orientation: Orientation::Horizontal,
                            for em_entry in EMOJI_BANK.iter().enumerate() {
                                Button {
                                    key: em_entry.0,
                                    class: "fg-ghost",
                                    min_height: 36.0,
                                    padding: (8.0, 4.0),
                                    font_size: 15.0,
                                    on_click: {
                                        let em = *em_entry.1;
                                        move |_| draft.update(|s| s.push_str(em))
                                    },
                                    { *em_entry.1 }
                                }
                            }
                        }
                    }
                }

                // Quick Attachment Tray (WrapPanel prevents narrow overflow!)
                if show_attach.get() {
                    Border {
                        background: ThemePalette::color(p.surface_bg),
                        border_brush: ThemePalette::color(p.border_subtle),
                        border_thickness: 1.0,
                        corner_radius: 8.0,
                        padding: (8.0, 6.0),
                        WrapPanel {
                            orientation: Orientation::Horizontal,
                            Button {
                                class: "fg-pill",
                                min_height: 36.0,
                                padding: (10.0, 5.0),
                                margin: (0.0, 0.0, 6.0, 4.0),
                                font_size: 11.5,
                                on_click: {
                                    let on_submit = on_submit.clone();
                                    move |_| {
                                        (on_submit.0)(
                                            chat_id,
                                            ComposerSubmit::Send {
                                                text: "Shared a quick Rust snippet — click **Open in FerroText** to edit!".to_string(),
                                                reply_to: None,
                                                attachment: Some(Attachment::CodeSnippet {
                                                    id: format!("snippet-{}", chat_id.0),
                                                    filename: "quick_snippet.rs".to_string(),
                                                    language: "rust".to_string(),
                                                    code: "fn main() {\n    println!(\"Hello from FerroGram ProGPU!\");\n}\n".to_string(),
                                                    description: "Shared directly from composer".to_string(),
                                                }),
                                                scheduled: None,
                                            },
                                        );
                                        show_attach.set(false);
                                    }
                                },
                                "🦀 Send Code"
                            }
                            Button {
                                class: "fg-pill",
                                min_height: 36.0,
                                padding: (10.0, 5.0),
                                margin: (0.0, 0.0, 6.0, 4.0),
                                font_size: 11.5,
                                on_click: {
                                    let on_submit = on_submit.clone();
                                    move |_| {
                                        let pdf = progpu_architecture_pdf();
                                        (on_submit.0)(
                                            chat_id,
                                            ComposerSubmit::Send {
                                                text: "Attached **FerroUI_ProGPU_Architecture.pdf** for review.".to_string(),
                                                reply_to: None,
                                                attachment: Some(Attachment::PdfDocument {
                                                    id: format!("pdf-attach-{}", chat_id.0),
                                                    title: pdf.title,
                                                    filename: pdf.filename,
                                                    page_count: pdf.page_count,
                                                    size_kb: ((pdf.bytes.len() / 1024).max(1)) as u32,
                                                    author: pdf.author,
                                                    bytes: pdf.bytes,
                                                }),
                                                scheduled: None,
                                            },
                                        );
                                        show_attach.set(false);
                                    }
                                },
                                "⬒ Attach PDF"
                            }
                            Button {
                                class: "fg-pill",
                                min_height: 36.0,
                                padding: (10.0, 5.0),
                                margin: (0.0, 0.0, 6.0, 4.0),
                                font_size: 11.5,
                                on_click: {
                                    let on_submit = on_submit.clone();
                                    move |_| {
                                        (on_submit.0)(
                                            chat_id,
                                            ComposerSubmit::Send {
                                                text: "Quick team check-in:".to_string(),
                                                reply_to: None,
                                                attachment: Some(Attachment::Poll {
                                                    id: format!("poll-attach-{}", chat_id.0),
                                                    question: "Ready for release deployment?".to_string(),
                                                    options: vec![
                                                        PollOption { text: "Ship to main now ⭐".to_string(), votes: 1, chosen_by_me: true },
                                                        PollOption { text: "Run one more ProGPU pass".to_string(), votes: 0, chosen_by_me: false },
                                                    ],
                                                    is_anonymous: false,
                                                    allows_multiple: false,
                                                    is_quiz: false,
                                                    correct_option: None,
                                                    explanation: None,
                                                    closed: false,
                                                }),
                                                scheduled: None,
                                            },
                                        );
                                        show_attach.set(false);
                                    }
                                },
                                "★ Quick Poll"
                            }
                            Button {
                                class: "fg-pill",
                                min_height: 36.0,
                                padding: (10.0, 5.0),
                                margin: (0.0, 0.0, 6.0, 4.0),
                                font_size: 11.5,
                                on_click: {
                                    let on_submit = on_submit.clone();
                                    move |_| {
                                        (on_submit.0)(
                                            chat_id,
                                            ComposerSubmit::Send {
                                                text: String::new(),
                                                reply_to: None,
                                                attachment: Some(Attachment::VoiceNote {
                                                    id: format!("voice-attach-{}", chat_id.0),
                                                    duration_secs: 14,
                                                    waveform: vec![0.2, 0.5, 0.9, 0.7, 0.4, 0.85, 0.95, 0.6, 0.35, 0.75, 0.88, 0.5, 0.3, 0.62, 0.42, 0.2],
                                                    transcript: Some("Quick voice check-in from FerroGram WebGPU!".to_string()),
                                                    listened: true,
                                                }),
                                                scheduled: None,
                                            },
                                        );
                                        show_attach.set(false);
                                    }
                                },
                                "● Voice Note"
                            }
                        }
                    }
                }

                // Markdown Formatting Mini-Bar (WrapPanel — zero button collisions at any width!)
                if format_bar_visible {
                    WrapPanel {
                        orientation: Orientation::Horizontal,
                        Button {
                            class: "fg-ghost",
                            padding: (7.0, 3.0),
                            margin: (0.0, 0.0, 4.0, 2.0),
                            font_size: 11.0,
                            font_weight: FontWeight::Bold,
                            on_click: move |_| draft.update(|s| s.push_str("**bold**")),
                            "B"
                        }
                        Button {
                            class: "fg-ghost",
                            padding: (7.0, 3.0),
                            margin: (0.0, 0.0, 4.0, 2.0),
                            font_size: 11.0,
                            on_click: move |_| draft.update(|s| s.push_str("*italic*")),
                            "I"
                        }
                        Button {
                            class: "fg-ghost",
                            padding: (7.0, 3.0),
                            margin: (0.0, 0.0, 4.0, 2.0),
                            font_size: 11.0,
                            on_click: move |_| draft.update(|s| s.push_str("`code`")),
                            "</>"
                        }
                        Button {
                            class: "fg-ghost",
                            padding: (7.0, 3.0),
                            margin: (0.0, 0.0, 4.0, 2.0),
                            font_size: 11.0,
                            on_click: move |_| draft.update(|s| s.push_str("||spoiler||")),
                            "||"
                        }
                        Button {
                            class: if show_preview.get() { "fg-pill-active" } else { "fg-ghost" },
                            padding: (8.0, 3.0),
                            margin: (0.0, 0.0, 4.0, 2.0),
                            font_size: 11.0,
                            on_click: move |_| show_preview.update(|v| *v = !*v),
                            "Preview"
                        }
                        Button {
                            class: if schedule_mode.get() { "fg-pill-active" } else { "fg-ghost" },
                            padding: (8.0, 3.0),
                            margin: (0.0, 0.0, 0.0, 2.0),
                            font_size: 11.0,
                            on_click: move |_| schedule_mode.update(|v| *v = !*v),
                            if schedule_mode.get() { "Scheduled" } else { "Schedule" }
                        }
                    }
                }

                // Input Row: Attach · TextBox · (Aa on mobile) · Emoji · Send
                Grid {
                    column_definitions: [auto(), star(1.0), auto(), auto(), auto()],
                    Button {
                        Grid.column: 0,
                        class: if show_attach.get() { "fg-pill-active" } else { "fg-ghost" },
                        min_width: btn_min_h,
                        min_height: btn_min_h,
                        padding: (8.0, 6.0),
                        margin: (0.0, 0.0, 5.0, 0.0),
                        font_weight: FontWeight::Bold,
                        font_size: 15.0,
                        on_click: move |_| {
                            show_attach.update(|v| *v = !*v);
                            show_emojis.set(false);
                        },
                        "+"
                    }
                    TextBox {
                        Grid.column: 1,
                        class: "fg-input",
                        min_height: btn_min_h,
                        placeholder_text: if compact_mode {
                            "Message...".to_string()
                        } else {
                            format!("Message {chat_title} (Markdown supported, Enter to send)...")
                        },
                        text: draft.two_way(),
                        font_size: if compact_mode { 14.0 } else { 13.0 },
                        padding: (10.0, 8.0),
                        on_key_down: {
                            let send = do_send.clone();
                            move |e: &KeyEventArgs| {
                                if e.key == Key::Return && !e.key_modifiers.contains(KeyModifiers::SHIFT) {
                                    e.set_handled(true);
                                    send();
                                }
                            }
                        },
                    }
                    if compact_mode {
                        Button {
                            Grid.column: 2,
                            class: if show_format.get() { "fg-pill-active" } else { "fg-ghost" },
                            min_width: 36.0,
                            min_height: btn_min_h,
                            padding: (7.0, 6.0),
                            margin: (5.0, 0.0, 2.0, 0.0),
                            font_size: 12.0,
                            font_weight: FontWeight::SemiBold,
                            on_click: move |_| show_format.update(|v| *v = !*v),
                            "Aa"
                        }
                    }
                    Button {
                        Grid.column: 3,
                        class: if show_emojis.get() { "fg-pill-active" } else { "fg-ghost" },
                        min_width: 36.0,
                        min_height: btn_min_h,
                        padding: (7.0, 6.0),
                        margin: (4.0, 0.0, 5.0, 0.0),
                        on_click: move |_| {
                            show_emojis.update(|v| *v = !*v);
                            show_attach.set(false);
                        },
                        "😀"
                    }
                    Button {
                        Grid.column: 4,
                        class: "fg-accent",
                        min_height: btn_min_h,
                        padding: if compact_mode { (12.0, 7.0) } else { (14.0, 7.0) },
                        font_weight: FontWeight::SemiBold,
                        on_click: move |_| do_send(),
                        if editing.is_some() {
                            "Save"
                        } else if schedule_mode.get() {
                            "Sched"
                        } else {
                            "Send"
                        }
                    }
                }
            }
        }
    }
}
