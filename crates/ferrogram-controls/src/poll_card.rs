//! Interactive Telegram Poll card component with live percentages and WinUI 3 ProgressBars.

use crate::callbacks::{MessageAction, MessageActionCallback};
use ferrogram_core::{ChatId, MessageId, PollOption};
use ferrogram_theme::{Radius, ThemePalette, ThemePreset};
use ferroui_base::layout::{HorizontalAlignment, VerticalAlignment};
use ferroui_base::media::{FontWeight, TextWrapping};
use ferroui_view::prelude::*;

/// Interactive Telegram Poll / Quiz card.
#[component(rerender)]
pub fn PollCard(
    chat_id: ChatId,
    message_id: MessageId,
    question: String,
    options: Vec<PollOption>,
    is_anonymous: bool,
    allows_multiple: bool,
    theme: ThemePreset,
    on_action: MessageActionCallback,
) -> Element {
    let p = theme.palette();
    let total_votes: u32 = options.iter().map(|o| o.votes).sum();
    let poll_kind = match (is_anonymous, allows_multiple) {
        (true, true) => "Anonymous Multiple-Choice Poll",
        (true, false) => "Anonymous Poll",
        (false, true) => "Public Multiple-Choice Poll",
        (false, false) => "Public Poll",
    };

    rsx! {
        Border {
            background: ThemePalette::color(p.surface_bg),
            border_brush: ThemePalette::color(p.border_subtle),
            border_thickness: 1.0,
            corner_radius: Radius::SURFACE,
            padding: (12.0, 10.0),
            StackPanel {
                spacing: 8.0,
                StackPanel {
                    spacing: 2.0,
                    TextBlock {
                        text: question,
                        foreground: ThemePalette::color(p.text_primary),
                        font_weight: FontWeight::SemiBold,
                        font_size: 13.5,
                        text_wrapping: TextWrapping::Wrap,
                    }
                    TextBlock {
                        text: format!("{poll_kind} · {total_votes} votes"),
                        foreground: ThemePalette::color(p.text_tertiary),
                        font_size: 11.0,
                    }
                }
                for entry in options.iter().enumerate() {
                    Button {
                        key: entry.0,
                        class: if entry.1.chosen_by_me { "fg-pill-active" } else { "fg-ghost" },
                        horizontal_alignment: HorizontalAlignment::Stretch,
                        horizontal_content_alignment: HorizontalAlignment::Stretch,
                        padding: (8.0, 6.0),
                        corner_radius: Radius::CONTROL,
                        on_click: {
                            let idx = entry.0;
                            let cb = on_action.clone();
                            move |_| {
                                (cb.0)(chat_id, MessageAction::VotePoll(message_id, idx));
                            }
                        },
                        StackPanel {
                            spacing: 4.0,
                            Grid {
                                column_definitions: [auto(), star(1.0), auto()],
                                TextBlock {
                                    Grid.column: 0,
                                    text: if entry.1.chosen_by_me { "✓" } else { "○" },
                                    foreground: if entry.1.chosen_by_me {
                                        ThemePalette::color(p.accent_light)
                                    } else {
                                        ThemePalette::color(p.text_tertiary)
                                    },
                                    font_weight: FontWeight::Bold,
                                    font_size: 12.0,
                                    vertical_alignment: VerticalAlignment::Top,
                                    margin: (0.0, 1.0, 6.0, 0.0),
                                }
                                TextBlock {
                                    Grid.column: 1,
                                    text: entry.1.text.clone(),
                                    foreground: ThemePalette::color(p.text_primary),
                                    font_size: 12.5,
                                    text_wrapping: TextWrapping::Wrap,
                                    margin: (0.0, 0.0, 8.0, 0.0),
                                }
                                TextBlock {
                                    Grid.column: 2,
                                    text: {
                                        let pct = if total_votes > 0 {
                                            ((entry.1.votes as f64 / total_votes as f64) * 100.0).round() as u32
                                        } else {
                                            0
                                        };
                                        format!("{pct}%")
                                    },
                                    foreground: if entry.1.chosen_by_me {
                                        ThemePalette::color(p.accent_light)
                                    } else {
                                        ThemePalette::color(p.text_secondary)
                                    },
                                    font_weight: FontWeight::SemiBold,
                                    font_size: 11.5,
                                    vertical_alignment: VerticalAlignment::Top,
                                }
                            }
                            ProgressBar {
                                minimum: 0.0,
                                maximum: 100.0,
                                value: if total_votes > 0 {
                                    ((entry.1.votes as f64 / total_votes as f64) * 100.0).round()
                                } else {
                                    0.0
                                },
                                height: 5.0,
                                foreground: if entry.1.chosen_by_me {
                                    ThemePalette::color(p.accent)
                                } else {
                                    ThemePalette::color(p.border_strong)
                                },
                                background: ThemePalette::color(p.code_bg),
                            }
                        }
                    }
                }
            }
        }
    }
}
