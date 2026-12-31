//! Modern floating-pill Telegram `MessageComposer` control with pure-ProGPU `PathIcon` controls
//! (paperclip Attach, collapsible `Aa` Markdown & Live Preview drawer, Smiley Emoji tray,
//! Reply/Edit context banner, and circular Telegram-blue paper-plane Send button).

use crate::callbacks::{ComposerSubmit, ComposerSubmitCallback, DraftChangedCallback};
use crate::icons::{
    vector_icon, ICON_ATTACH, ICON_CLOSE, ICON_CODE, ICON_PDF, ICON_POLL, ICON_SEND, ICON_SMILE,
    ICON_VOICE,
};
use ferrogram_core::sample_pdfs::progpu_architecture_pdf;
use ferrogram_core::{Attachment, ChatId, MessageId, PollOption, ReplyPreview};
use ferrogram_markdown::RichMarkdownView;
use ferrogram_theme::{Radius, ThemePalette, ThemePreset};
use ferroui_base::input::{Key, KeyEventArgs, KeyModifiers};
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::media::FontWeight;
use ferroui_controls::Dock;
use ferroui_view::prelude::*;

const EMOJI_BANK: &[&str] = &["😀", "🦀", "⭐", "👌", "♥", "★", "✓", "↗", "→"];

/// Callback to clear active reply or edit state in parent chat thread.
#[derive(Clone)]
pub struct CancelContextCallback(pub std::rc::Rc<dyn Fn()>);
impl PartialEq for CancelContextCallback {
    fn eq(&self, other: &Self) -> bool {
        std::rc::Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Reusable floating-pill Telegram × WinUI 3 message composer with per-chat draft persistence.
#[component(rerender)]
pub fn MessageComposer(
    chat_id: ChatId,
    chat_title: String,
    #[prop(default = String::new())] initial_draft: String,
    reply_to: Option<ReplyPreview>,
    editing: Option<(MessageId, String)>,
    theme: ThemePreset,
    compact_mode: bool,
    on_submit: ComposerSubmitCallback,
    on_cancel_context: CancelContextCallback,
    #[prop(default = None)] on_draft_changed: Option<DraftChangedCallback>,
) -> Element {
    let p = theme.palette();
    let draft = use_signal(|| initial_draft.clone());
    let last_chat_id = use_hook(|| std::rc::Rc::new(std::cell::Cell::new(chat_id)));
    let last_prop_draft = use_hook(|| std::rc::Rc::new(std::cell::RefCell::new(initial_draft.clone())));
    let last_saved_draft = use_hook(|| std::rc::Rc::new(std::cell::RefCell::new(initial_draft.clone())));
    let last_edit_id = use_hook(|| std::rc::Rc::new(std::cell::Cell::new(Option::<MessageId>::None)));
    let show_preview = use_signal(|| false);
    let show_emojis = use_signal(|| false);
    let show_attach = use_signal(|| false);
    let show_format = use_signal(|| false);
    let schedule_mode = use_signal(|| false);

    // Restore saved per-chat draft when switching conversations
    if last_chat_id.get() != chat_id {
        last_chat_id.set(chat_id);
        draft.set(initial_draft.clone());
        *last_prop_draft.borrow_mut() = initial_draft.clone();
        *last_saved_draft.borrow_mut() = initial_draft.clone();
        last_edit_id.set(None);
        show_emojis.set(false);
        show_attach.set(false);
        show_format.set(false);
        schedule_mode.set(false);
    } else if editing.is_none() && *last_prop_draft.borrow() != initial_draft {
        *last_prop_draft.borrow_mut() = initial_draft.clone();
        if *last_saved_draft.borrow() != initial_draft {
            draft.set(initial_draft.clone());
            *last_saved_draft.borrow_mut() = initial_draft.clone();
        }
    }

    // Sync composer text when entering edit mode
    let cur_edit_id = editing.as_ref().map(|(id, _)| *id);
    if cur_edit_id != last_edit_id.get() {
        last_edit_id.set(cur_edit_id);
        if let Some((_, existing_text)) = &editing {
            draft.set(existing_text.clone());
        }
    }

    // Persist draft changes back to workspace when not editing an existing message
    if editing.is_none() {
        let current_draft = draft.get();
        if *last_saved_draft.borrow() != current_draft {
            *last_saved_draft.borrow_mut() = current_draft.clone();
            if let Some(ref cb) = on_draft_changed {
                (cb.0)(chat_id, current_draft);
            }
        }
    }

    let do_send = {
        let on_submit = on_submit.clone();
        let on_cancel = on_cancel_context.clone();
        let on_draft = on_draft_changed.clone();
        let saved_ref = last_saved_draft.clone();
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
            saved_ref.borrow_mut().clear();
            if let Some(ref cb) = on_draft {
                (cb.0)(chat_id, String::new());
            }
            schedule_mode.set(false);
            (on_cancel.0)();
        }
    };

    let send_grad = linear_gradient(&[
        (0.0, ThemePalette::color(p.accent_light)),
        (1.0, ThemePalette::color(p.accent_dark)),
    ]);
    let send_btn_size = if compact_mode { 40.0 } else { 42.0 };

    rsx! {
        Border {
            padding: if compact_mode { (10.0, 6.0, 10.0, 10.0) } else { (18.0, 6.0, 18.0, 14.0) },
            StackPanel {
                spacing: 6.0,
                max_width: 780.0,
                horizontal_alignment: HorizontalAlignment::Stretch,

                // Reply or Edit Context Floating Banner
                if let Some((mid, _)) = &editing {
                    Border {
                        background: ThemePalette::color(p.composer_bg),
                        border_brush: ThemePalette::color(p.accent),
                        border_thickness: (3.0, 1.0, 1.0, 1.0),
                        corner_radius: Radius::SURFACE,
                        padding: (12.0, 7.0),
                        DockPanel {
                            Button {
                                DockPanel.dock: Dock::Right,
                                class: "fg-ghost",
                                min_width: 28.0,
                                min_height: 28.0,
                                padding: (5.0, 4.0),
                                on_click: {
                                    let cancel = on_cancel_context.clone();
                                    move |_| {
                                        draft.set(String::new());
                                        (cancel.0)();
                                    }
                                },
                                { vector_icon(ICON_CLOSE, 14.0, p.text_secondary) }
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
                        background: ThemePalette::color(p.composer_bg),
                        border_brush: ThemePalette::color(p.quote_bar),
                        border_thickness: (3.0, 1.0, 1.0, 1.0),
                        corner_radius: Radius::SURFACE,
                        padding: (12.0, 7.0),
                        DockPanel {
                            Button {
                                DockPanel.dock: Dock::Right,
                                class: "fg-ghost",
                                min_width: 28.0,
                                min_height: 28.0,
                                padding: (5.0, 4.0),
                                on_click: {
                                    let cancel = on_cancel_context.clone();
                                    move |_| (cancel.0)()
                                },
                                { vector_icon(ICON_CLOSE, 14.0, p.text_secondary) }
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
                        background: ThemePalette::color(p.composer_bg),
                        border_brush: ThemePalette::color(p.border_subtle),
                        border_thickness: 1.0,
                        corner_radius: Radius::SURFACE,
                        padding: (12.0, 9.0),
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

                // Emoji Picker Floating Shelf
                if show_emojis.get() {
                    Border {
                        background: ThemePalette::color(p.composer_bg),
                        border_brush: ThemePalette::color(p.border_subtle),
                        border_thickness: 1.0,
                        corner_radius: Radius::SURFACE,
                        padding: (10.0, 6.0),
                        WrapPanel {
                            orientation: Orientation::Horizontal,
                            for em_entry in EMOJI_BANK.iter().enumerate() {
                                Button {
                                    key: em_entry.0,
                                    class: "fg-ghost",
                                    min_height: 36.0,
                                    padding: (9.0, 4.0),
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

                // Quick Attachment Floating Shelf (pure ProGPU vector icons!)
                if show_attach.get() {
                    Border {
                        background: ThemePalette::color(p.composer_bg),
                        border_brush: ThemePalette::color(p.border_subtle),
                        border_thickness: 1.0,
                        corner_radius: Radius::SURFACE,
                        padding: (10.0, 8.0),
                        WrapPanel {
                            orientation: Orientation::Horizontal,
                            Button {
                                class: "fg-pill",
                                min_height: 36.0,
                                padding: (11.0, 5.0),
                                margin: (0.0, 0.0, 6.0, 4.0),
                                on_click: {
                                    let on_submit = on_submit.clone();
                                    move |_| {
                                        (on_submit.0)(
                                            chat_id,
                                            ComposerSubmit::Send {
                                                text: "Shared a Rust snippet — click **Open IDE** to edit in FerroText!".to_string(),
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
                                StackPanel {
                                    orientation: Orientation::Horizontal,
                                    spacing: 6.0,
                                    vertical_alignment: VerticalAlignment::Center,
                                    { vector_icon(ICON_CODE, 14.0, p.accent_light) }
                                    TextBlock {
                                        text: "Code Snippet",
                                        font_size: 12.0,
                                        foreground: ThemePalette::color(p.text_primary),
                                    }
                                }
                            }
                            Button {
                                class: "fg-pill",
                                min_height: 36.0,
                                padding: (11.0, 5.0),
                                margin: (0.0, 0.0, 6.0, 4.0),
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
                                StackPanel {
                                    orientation: Orientation::Horizontal,
                                    spacing: 6.0,
                                    vertical_alignment: VerticalAlignment::Center,
                                    { vector_icon(ICON_PDF, 14.0, 0xFFEF4444) }
                                    TextBlock {
                                        text: "Attach PDF",
                                        font_size: 12.0,
                                        foreground: ThemePalette::color(p.text_primary),
                                    }
                                }
                            }
                            Button {
                                class: "fg-pill",
                                min_height: 36.0,
                                padding: (11.0, 5.0),
                                margin: (0.0, 0.0, 6.0, 4.0),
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
                                StackPanel {
                                    orientation: Orientation::Horizontal,
                                    spacing: 6.0,
                                    vertical_alignment: VerticalAlignment::Center,
                                    { vector_icon(ICON_POLL, 14.0, p.accent_light) }
                                    TextBlock {
                                        text: "Poll",
                                        font_size: 12.0,
                                        foreground: ThemePalette::color(p.text_primary),
                                    }
                                }
                            }
                            Button {
                                class: "fg-pill",
                                min_height: 36.0,
                                padding: (11.0, 5.0),
                                margin: (0.0, 0.0, 6.0, 4.0),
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
                                StackPanel {
                                    orientation: Orientation::Horizontal,
                                    spacing: 6.0,
                                    vertical_alignment: VerticalAlignment::Center,
                                    { vector_icon(ICON_VOICE, 14.0, p.online_green) }
                                    TextBlock {
                                        text: "Voice Note",
                                        font_size: 12.0,
                                        foreground: ThemePalette::color(p.text_primary),
                                    }
                                }
                            }
                        }
                    }
                }

                // Collapsible Markdown Formatting Mini-Bar (toggled via subtle "Aa" button!)
                if show_format.get() {
                    Border {
                        background: ThemePalette::color(p.composer_bg),
                        border_brush: ThemePalette::color(p.border_subtle),
                        border_thickness: 1.0,
                        corner_radius: Radius::SURFACE,
                        padding: (8.0, 5.0),
                        WrapPanel {
                            orientation: Orientation::Horizontal,
                            Button {
                                class: "fg-ghost",
                                padding: (8.0, 3.0),
                                margin: (0.0, 0.0, 4.0, 2.0),
                                font_size: 11.5,
                                font_weight: FontWeight::Bold,
                                on_click: move |_| draft.update(|s| s.push_str("**bold**")),
                                "B"
                            }
                            Button {
                                class: "fg-ghost",
                                padding: (8.0, 3.0),
                                margin: (0.0, 0.0, 4.0, 2.0),
                                font_size: 11.5,
                                on_click: move |_| draft.update(|s| s.push_str("*italic*")),
                                "I"
                            }
                            Button {
                                class: "fg-ghost",
                                padding: (8.0, 3.0),
                                margin: (0.0, 0.0, 4.0, 2.0),
                                font_size: 11.5,
                                on_click: move |_| draft.update(|s| s.push_str("`code`")),
                                "</>"
                            }
                            Button {
                                class: "fg-ghost",
                                padding: (8.0, 3.0),
                                margin: (0.0, 0.0, 4.0, 2.0),
                                font_size: 11.5,
                                on_click: move |_| draft.update(|s| s.push_str("||spoiler||")),
                                "Spoiler"
                            }
                            Button {
                                class: if show_preview.get() { "fg-pill-active" } else { "fg-ghost" },
                                padding: (9.0, 3.0),
                                margin: (0.0, 0.0, 4.0, 2.0),
                                font_size: 11.5,
                                on_click: move |_| show_preview.update(|v| *v = !*v),
                                "Preview"
                            }
                            Button {
                                class: if schedule_mode.get() { "fg-pill-active" } else { "fg-ghost" },
                                padding: (9.0, 3.0),
                                margin: (0.0, 0.0, 0.0, 2.0),
                                font_size: 11.5,
                                on_click: move |_| schedule_mode.update(|v| *v = !*v),
                                if schedule_mode.get() { "Scheduled" } else { "Schedule" }
                            }
                        }
                    }
                }

                // Crisp Fluent 2 Composer Bar + Matching Rounded-Square Paper-Plane Send Button
                Grid {
                    column_definitions: [star(1.0), auto()],
                    vertical_alignment: VerticalAlignment::Center,

                    // Left Fluent 2 Elevated Input Container (8px outer / 3px pad / 6px concentric inner controls)
                    Border {
                        Grid.column: 0,
                        background: ThemePalette::color(p.composer_bg),
                        border_brush: ThemePalette::color(p.border_subtle),
                        border_thickness: 1.0,
                        corner_radius: Radius::SURFACE,
                        padding: (4.0, 3.0, 4.0, 3.0),
                        margin: (0.0, 0.0, 8.0, 0.0),
                        Grid {
                            column_definitions: [auto(), star(1.0), auto(), auto()],
                            vertical_alignment: VerticalAlignment::Center,

                            // Paperclip Attach Button
                            Button {
                                Grid.column: 0,
                                class: if show_attach.get() { "fg-pill-active" } else { "fg-ghost" },
                                min_width: 34.0,
                                min_height: 34.0,
                                corner_radius: Radius::CONTROL,
                                padding: (7.0, 5.0),
                                on_click: move |_| {
                                    show_attach.update(|v| *v = !*v);
                                    show_emojis.set(false);
                                },
                                { vector_icon(ICON_ATTACH, 18.0, if show_attach.get() { p.accent_light } else { p.text_secondary }) }
                            }

                            // Borderless TextBox inside composer bar
                            TextBox {
                                Grid.column: 1,
                                background: ThemePalette::color(0x00000000),
                                border_thickness: 0.0,
                                min_height: 34.0,
                                placeholder_text: if compact_mode {
                                    "Message".to_string()
                                } else {
                                    format!("Message {chat_title}...")
                                },
                                text: draft.two_way(),
                                font_size: if compact_mode { 14.5 } else { 13.5 },
                                padding: (6.0, 6.0),
                                vertical_alignment: VerticalAlignment::Center,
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

                            // Subtle Markdown Format Toggle ("Aa")
                            Button {
                                Grid.column: 2,
                                class: if show_format.get() { "fg-pill-active" } else { "fg-ghost" },
                                min_width: 32.0,
                                min_height: 34.0,
                                corner_radius: Radius::CONTROL,
                                padding: (6.0, 4.0),
                                font_size: 12.0,
                                font_weight: FontWeight::SemiBold,
                                on_click: move |_| show_format.update(|v| *v = !*v),
                                TextBlock {
                                    text: "Aa",
                                    foreground: ThemePalette::color(if show_format.get() { p.accent_light } else { p.text_tertiary }),
                                    font_size: 12.0,
                                    font_weight: FontWeight::SemiBold,
                                }
                            }

                            // Smiley Emoji Button
                            Button {
                                Grid.column: 3,
                                class: if show_emojis.get() { "fg-pill-active" } else { "fg-ghost" },
                                min_width: 34.0,
                                min_height: 34.0,
                                corner_radius: Radius::CONTROL,
                                padding: (7.0, 5.0),
                                on_click: move |_| {
                                    show_emojis.update(|v| *v = !*v);
                                    show_attach.set(false);
                                },
                                { vector_icon(ICON_SMILE, 18.0, if show_emojis.get() { p.accent_light } else { p.text_secondary }) }
                            }
                        }
                    }

                    // Right: Sleek Fluent 2 Rounded-Square Telegram Paper-Plane Send Button
                    Button {
                        Grid.column: 1,
                        class: "fg-ghost",
                        width: send_btn_size,
                        height: send_btn_size,
                        min_width: send_btn_size,
                        min_height: send_btn_size,
                        corner_radius: Radius::SURFACE,
                        padding: 0.0,
                        vertical_alignment: VerticalAlignment::Center,
                        on_click: move |_| do_send(),
                        Border {
                            width: send_btn_size,
                            height: send_btn_size,
                            corner_radius: Radius::SURFACE,
                            background: send_grad,
                            Grid {
                                Border {
                                    horizontal_alignment: HorizontalAlignment::Center,
                                    vertical_alignment: VerticalAlignment::Center,
                                    margin: (2.0, 0.0, 0.0, 0.0),
                                    { vector_icon(ICON_SEND, 18.0, 0xFFFFFFFF) }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
