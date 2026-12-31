//! Live Telegram Group Voice Chat Stage panel with animated ProGPU audio level visualizer.

use crate::avatar::AvatarBadge;
use crate::callbacks::VoiceControlCallback;
use crate::waveform::AudioWaveformControl;
use ferrogram_core::VoiceCallState;
use ferrogram_theme::{ThemePalette, ThemePreset};
use ferroui_base::layout::{Orientation, VerticalAlignment};
use ferroui_base::media::FontWeight;
use ferroui_view::prelude::*;

/// Reusable live voice stage dock panel.
#[component(rerender)]
pub fn VoiceStagePanel(
    call: VoiceCallState,
    theme: ThemePreset,
    on_control: VoiceControlCallback,
) -> Element {
    let p = theme.palette();
    let mins = call.elapsed_secs / 60;
    let secs = call.elapsed_secs % 60;

    let bars: Vec<f32> = (0..18)
        .map(|i| {
            let phase = ((call.elapsed_secs as usize + i * 3) % 10) as f32 / 10.0;
            if call.active && !call.self_deafened {
                (0.2 + phase * 0.75).min(0.98)
            } else {
                0.15
            }
        })
        .collect();

    let meter = use_hook(AudioWaveformControl::new);
    meter.update_waveform(
        &bars,
        if call.active { 0.72 } else { 0.0 },
        p.online_green,
        p.border_strong,
    );

    rsx! {
        Border {
            background: ThemePalette::color(p.sidebar_bg),
            padding: (12.0, 8.0),
            Grid {
                column_definitions: [auto(), star(1.0), auto()],

                // Left: Call title, timer & ProGPU audio visualizer
                StackPanel {
                    Grid.column: 0,
                    orientation: Orientation::Horizontal,
                    spacing: 10.0,
                    vertical_alignment: VerticalAlignment::Center,
                    Border {
                        width: 9.0,
                        height: 9.0,
                        corner_radius: 4.5,
                        background: if call.active {
                            ThemePalette::color(p.online_green)
                        } else {
                            ThemePalette::color(p.text_tertiary)
                        },
                        vertical_alignment: VerticalAlignment::Center,
                    }
                    StackPanel {
                        spacing: 1.0,
                        TextBlock {
                            text: call.title.clone(),
                            foreground: ThemePalette::color(p.text_primary),
                            font_weight: FontWeight::SemiBold,
                            font_size: 12.0,
                        }
                        TextBlock {
                            text: if call.active {
                                format!("LIVE · {mins:02}:{secs:02} · {} speakers · Opus 48kHz", call.participants.len())
                            } else {
                                "Voice stage idle — click Join to connect".to_string()
                            },
                            foreground: ThemePalette::color(p.text_secondary),
                            font_size: 10.5,
                        }
                    }
                    Border {
                        width: 112.0,
                        vertical_alignment: VerticalAlignment::Center,
                        { Element::Existing(meter.upcast()) }
                    }
                }

                // Center: Participant badges (bounded inside star column)
                Border {
                    Grid.column: 1,
                    clip_to_bounds: true,
                    margin: (12.0, 0.0),
                    vertical_alignment: VerticalAlignment::Center,
                    StackPanel {
                        orientation: Orientation::Horizontal,
                        spacing: 8.0,
                        vertical_alignment: VerticalAlignment::Center,
                        for part in &call.participants {
                            Border {
                                key: part.user_id.0 as i64,
                                background: ThemePalette::color(p.card_bg),
                                border_brush: if part.is_speaking {
                                    ThemePalette::color(p.online_green)
                                } else {
                                    ThemePalette::color(p.border_subtle)
                                },
                                border_thickness: if part.is_speaking { 1.5 } else { 1.0 },
                                corner_radius: 15.0,
                                padding: (5.0, 3.0, 9.0, 3.0),
                                StackPanel {
                                    orientation: Orientation::Horizontal,
                                    spacing: 5.0,
                                    vertical_alignment: VerticalAlignment::Center,
                                    AvatarBadge {
                                        initials: part.initials.clone(),
                                        color_hex: part.avatar_color,
                                        size: 22.0,
                                        is_online: part.is_speaking,
                                        has_story: false,
                                        theme: theme,
                                    }
                                    TextBlock {
                                        text: format!(
                                            "{}{}",
                                            part.name.split_whitespace().next().unwrap_or(&part.name),
                                            if part.hand_raised { " (hand)" } else if part.is_muted { " (muted)" } else { "" }
                                        ),
                                        foreground: ThemePalette::color(p.text_primary),
                                        font_size: 11.0,
                                    }
                                }
                            }
                        }
                    }
                }

                // Right: Voice controls (always pinned & visible)
                StackPanel {
                    Grid.column: 2,
                    orientation: Orientation::Horizontal,
                    spacing: 5.0,
                    vertical_alignment: VerticalAlignment::Center,
                    Button {
                        class: if call.self_muted { "fg-pill" } else { "fg-pill-active" },
                        padding: (8.0, 4.0),
                        font_size: 11.0,
                        on_click: {
                            let cb = on_control.clone();
                            move |_| (cb.0)("mute")
                        },
                        if call.self_muted { "Muted" } else { "● Mic" }
                    }
                    Button {
                        class: if call.self_deafened { "fg-pill-active" } else { "fg-pill" },
                        padding: (8.0, 4.0),
                        font_size: 11.0,
                        on_click: {
                            let cb = on_control.clone();
                            move |_| (cb.0)("deafen")
                        },
                        if call.self_deafened { "Deaf" } else { "Audio" }
                    }
                    Button {
                        class: if call.screen_sharing { "fg-pill-active" } else { "fg-pill" },
                        padding: (8.0, 4.0),
                        font_size: 11.0,
                        on_click: {
                            let cb = on_control.clone();
                            move |_| (cb.0)("screen")
                        },
                        if call.screen_sharing { "Sharing" } else { "Share" }
                    }
                    Button {
                        class: if call.active { "fg-pill" } else { "fg-accent" },
                        padding: (9.0, 4.0),
                        font_size: 11.0,
                        on_click: {
                            let cb = on_control.clone();
                            move |_| (cb.0)("toggle_join")
                        },
                        if call.active { "Leave" } else { "Join" }
                    }
                }
            }
        }
    }
}
