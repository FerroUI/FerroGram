//! Responsive Telegram Group Voice Chat Stage panel with animated ProGPU audio level visualizer.
//! Adapts cleanly between a spacious vertical stage card on Mobile/narrow panes (`< 680px`)
//! and a sleek single-row horizontal bar when docked across the bottom on Desktop.

use crate::avatar::AvatarBadge;
use crate::callbacks::VoiceControlCallback;
use crate::icons::{vector_icon, ICON_CALL, ICON_VOICE};
use crate::waveform::AudioWaveformControl;
use ferrogram_core::VoiceCallState;
use ferrogram_theme::{Radius, ThemePalette, ThemePreset};
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::media::{FontWeight, TextWrapping};
use ferroui_controls::primitives::ScrollBarVisibility;
use ferroui_view::prelude::*;

/// Reusable responsive live voice stage panel.
#[component(rerender)]
pub fn VoiceStagePanel(
    call: VoiceCallState,
    theme: ThemePreset,
    on_control: VoiceControlCallback,
) -> Element {
    let p = theme.palette();
    let panel_width = use_signal(|| 0_i32);
    let is_narrow = panel_width.get() > 0 && panel_width.get() < 680;

    let mins = call.elapsed_secs / 60;
    let secs = call.elapsed_secs % 60;

    let bars: Vec<f32> = (0..22)
        .map(|i| {
            let phase = ((call.elapsed_secs as usize + i * 3) % 10) as f32 / 10.0;
            if call.active && !call.self_deafened {
                (0.22 + phase * 0.74).min(0.98)
            } else {
                0.15
            }
        })
        .collect();

    let meter = AudioWaveformControl::new();
    meter.update_waveform(
        &bars,
        if call.active { 0.72 } else { 0.0 },
        p.online_green,
        p.border_strong,
    );

    let status_line = if call.active {
        format!(
            "LIVE · {mins:02}:{secs:02} · {} speakers · Opus 48kHz",
            call.participants.len()
        )
    } else {
        "Voice stage idle — tap Join to connect".to_string()
    };

    let stage_body: Element = if is_narrow {
        rsx! {
            Grid {
                row_definitions: [star(1.0), auto()],
                background: ThemePalette::color(p.window_bg),

                // Scrollable Stage Hero + Speaker Cards
                ScrollViewer {
                    Grid.row: 0,
                    vertical_scroll_bar_visibility: ScrollBarVisibility::Auto,
                    Border {
                        padding: (14.0, 14.0),
                        StackPanel {
                            spacing: 14.0,

                            // Stage Hero Card with ProGPU Audio Visualizer
                            Border {
                                background: ThemePalette::color(p.surface_elevated),
                                border_brush: ThemePalette::color(if call.active { p.online_green } else { p.border_subtle }),
                                border_thickness: 1.0,
                                corner_radius: Radius::SURFACE,
                                padding: (16.0, 14.0),
                                StackPanel {
                                    spacing: 12.0,
                                    Grid {
                                        column_definitions: [auto(), star(1.0), auto()],
                                        vertical_alignment: VerticalAlignment::Center,
                                        Border {
                                            Grid.column: 0,
                                            width: 38.0,
                                            height: 38.0,
                                            corner_radius: Radius::CONTROL,
                                            background: ThemePalette::color(if call.active { p.accent_subtle } else { p.card_bg }),
                                            margin: (0.0, 0.0, 12.0, 0.0),
                                            Grid {
                                                Border {
                                                    horizontal_alignment: HorizontalAlignment::Center,
                                                    vertical_alignment: VerticalAlignment::Center,
                                                    { vector_icon(ICON_VOICE, 19.0, if call.active { p.online_green } else { p.text_secondary }) }
                                                }
                                            }
                                        }
                                        StackPanel {
                                            Grid.column: 1,
                                            spacing: 3.0,
                                            vertical_alignment: VerticalAlignment::Center,
                                            TextBlock {
                                                text: call.title.clone(),
                                                foreground: ThemePalette::color(p.text_primary),
                                                font_weight: FontWeight::Bold,
                                                font_size: 15.0,
                                                text_wrapping: TextWrapping::Wrap,
                                            }
                                            TextBlock {
                                                text: status_line.clone(),
                                                foreground: ThemePalette::color(if call.active { p.online_green } else { p.text_secondary }),
                                                font_size: 11.5,
                                                font_weight: FontWeight::Medium,
                                            }
                                        }
                                        Border {
                                            Grid.column: 2,
                                            background: ThemePalette::color(if call.active { p.online_green } else { p.card_bg }),
                                            corner_radius: Radius::MICRO,
                                            padding: (7.0, 2.5),
                                            vertical_alignment: VerticalAlignment::Center,
                                            TextBlock {
                                                text: if call.active { "ON AIR" } else { "IDLE" },
                                                foreground: ThemePalette::color(if call.active { p.text_on_accent } else { p.text_tertiary }),
                                                font_size: 10.0,
                                                font_weight: FontWeight::Bold,
                                            }
                                        }
                                    }

                                    // Full-Width ProGPU Live Spectrum Card
                                    Border {
                                        background: ThemePalette::color(p.surface_bg),
                                        border_brush: ThemePalette::color(p.divider),
                                        border_thickness: 1.0,
                                        corner_radius: Radius::CONTROL,
                                        padding: (12.0, 10.0),
                                        { Element::Existing(meter.upcast()) }
                                    }
                                }
                            }

                            // Section Title
                            TextBlock {
                                text: format!("Speakers ({})", call.participants.len()),
                                foreground: ThemePalette::color(p.text_secondary),
                                font_size: 12.0,
                                font_weight: FontWeight::SemiBold,
                            }

                            // Full-width Speaker Cards
                            StackPanel {
                                spacing: 8.0,
                                for part in &call.participants {
                                    Border {
                                        key: part.user_id.0 as i64,
                                        background: ThemePalette::color(p.surface_elevated),
                                        border_brush: if part.is_speaking {
                                            ThemePalette::color(p.online_green)
                                        } else {
                                            ThemePalette::color(p.border_subtle)
                                        },
                                        border_thickness: if part.is_speaking { 1.5 } else { 1.0 },
                                        corner_radius: Radius::SURFACE,
                                        padding: (12.0, 10.0),
                                        Grid {
                                            column_definitions: [auto(), star(1.0), auto()],
                                            vertical_alignment: VerticalAlignment::Center,
                                            Border {
                                                Grid.column: 0,
                                                margin: (0.0, 0.0, 11.0, 0.0),
                                                AvatarBadge {
                                                    initials: part.initials.clone(),
                                                    color_hex: part.avatar_color,
                                                    size: 38.0,
                                                    is_online: part.is_speaking,
                                                    has_story: false,
                                                    theme: theme,
                                                }
                                            }
                                            StackPanel {
                                                Grid.column: 1,
                                                spacing: 2.0,
                                                vertical_alignment: VerticalAlignment::Center,
                                                TextBlock {
                                                    text: part.name.clone(),
                                                    foreground: ThemePalette::color(p.text_primary),
                                                    font_weight: FontWeight::SemiBold,
                                                    font_size: 13.5,
                                                }
                                                TextBlock {
                                                    text: if part.is_speaking {
                                                        "Speaking now"
                                                    } else if part.hand_raised {
                                                        "Hand raised"
                                                    } else if part.is_muted {
                                                        "Microphone muted"
                                                    } else {
                                                        "Listening"
                                                    },
                                                    foreground: ThemePalette::color(if part.is_speaking { p.online_green } else { p.text_secondary }),
                                                    font_size: 11.5,
                                                }
                                            }
                                            Border {
                                                Grid.column: 2,
                                                background: ThemePalette::color(if part.is_speaking { p.accent_subtle } else { p.card_bg }),
                                                corner_radius: Radius::MICRO,
                                                padding: (7.0, 2.5),
                                                vertical_alignment: VerticalAlignment::Center,
                                                TextBlock {
                                                    text: if part.is_speaking {
                                                        "LIVE"
                                                    } else if part.hand_raised {
                                                        "HAND"
                                                    } else if part.is_muted {
                                                        "MUTED"
                                                    } else {
                                                        "OK"
                                                    },
                                                    foreground: ThemePalette::color(if part.is_speaking { p.accent_light } else { p.text_tertiary }),
                                                    font_size: 10.0,
                                                    font_weight: FontWeight::Bold,
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // Bottom Touch-Friendly Voice Action Bar (5 equal columns, zero overflow!)
                Border {
                    Grid.row: 1,
                    background: ThemePalette::color(p.header_bg),
                    border_brush: ThemePalette::color(p.divider),
                    border_thickness: (0.0, 1.0, 0.0, 0.0),
                    padding: (10.0, 10.0),
                    Grid {
                        column_definitions: [star(1.0), star(1.0), star(1.0), star(1.0), star(1.0)],
                        Button {
                            Grid.column: 0,
                            class: if call.self_muted { "fg-pill" } else { "fg-pill-active" },
                            min_height: 42.0,
                            margin: (0.0, 0.0, 3.0, 0.0),
                            horizontal_alignment: HorizontalAlignment::Stretch,
                            font_size: 11.5,
                            font_weight: FontWeight::SemiBold,
                            on_click: {
                                let cb = on_control.clone();
                                move |_| (cb.0)("mute")
                            },
                            if call.self_muted { "Muted" } else { "Mic On" }
                        }
                        Button {
                            Grid.column: 1,
                            class: if call.self_deafened { "fg-pill-active" } else { "fg-pill" },
                            min_height: 42.0,
                            margin: (2.0, 0.0, 2.0, 0.0),
                            horizontal_alignment: HorizontalAlignment::Stretch,
                            font_size: 11.5,
                            font_weight: FontWeight::Medium,
                            on_click: {
                                let cb = on_control.clone();
                                move |_| (cb.0)("deafen")
                            },
                            if call.self_deafened { "Deaf" } else { "Audio" }
                        }
                        Button {
                            Grid.column: 2,
                            class: if call.participants.iter().any(|pt| pt.name.contains("(You)") && pt.hand_raised) {
                                "fg-pill-active"
                            } else {
                                "fg-pill"
                            },
                            min_height: 42.0,
                            margin: (2.0, 0.0, 2.0, 0.0),
                            horizontal_alignment: HorizontalAlignment::Stretch,
                            font_size: 11.5,
                            font_weight: FontWeight::Medium,
                            on_click: {
                                let cb = on_control.clone();
                                move |_| (cb.0)("hand")
                            },
                            "Hand"
                        }
                        Button {
                            Grid.column: 3,
                            class: if call.screen_sharing { "fg-pill-active" } else { "fg-pill" },
                            min_height: 42.0,
                            margin: (2.0, 0.0, 3.0, 0.0),
                            horizontal_alignment: HorizontalAlignment::Stretch,
                            font_size: 11.5,
                            font_weight: FontWeight::Medium,
                            on_click: {
                                let cb = on_control.clone();
                                move |_| (cb.0)("screen")
                            },
                            if call.screen_sharing { "Live" } else { "Share" }
                        }
                        Button {
                            Grid.column: 4,
                            class: if call.active { "fg-pill" } else { "fg-accent" },
                            min_height: 42.0,
                            margin: (2.0, 0.0, 0.0, 0.0),
                            horizontal_alignment: HorizontalAlignment::Stretch,
                            font_size: 11.5,
                            font_weight: FontWeight::SemiBold,
                            on_click: {
                                let cb = on_control.clone();
                                move |_| (cb.0)("toggle_join")
                            },
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 4.0,
                                horizontal_alignment: HorizontalAlignment::Center,
                                vertical_alignment: VerticalAlignment::Center,
                                { vector_icon(ICON_CALL, 13.0, if call.active { p.danger } else { p.text_on_accent }) }
                                TextBlock {
                                    text: if call.active { "Leave" } else { "Join" },
                                    foreground: ThemePalette::color(if call.active { p.danger } else { p.text_on_accent }),
                                    font_size: 11.5,
                                    font_weight: FontWeight::SemiBold,
                                }
                            }
                        }
                    }
                }
            }
        }
    } else {
        rsx! {
            Border {
                background: ThemePalette::color(p.sidebar_bg),
                padding: (14.0, 10.0),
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
                            spacing: 2.0,
                            TextBlock {
                                text: call.title.clone(),
                                foreground: ThemePalette::color(p.text_primary),
                                font_weight: FontWeight::SemiBold,
                                font_size: 13.0,
                            }
                            TextBlock {
                                text: status_line.clone(),
                                foreground: ThemePalette::color(p.text_secondary),
                                font_size: 11.0,
                            }
                        }
                        Border {
                            width: 116.0,
                            vertical_alignment: VerticalAlignment::Center,
                            { Element::Existing(meter.upcast()) }
                        }
                    }

                    // Center: Participant pills
                    Border {
                        Grid.column: 1,
                        clip_to_bounds: true,
                        margin: (14.0, 0.0),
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
                                    corner_radius: Radius::CONTROL,
                                    padding: (5.0, 3.0, 10.0, 3.0),
                                    StackPanel {
                                        orientation: Orientation::Horizontal,
                                        spacing: 6.0,
                                        vertical_alignment: VerticalAlignment::Center,
                                        AvatarBadge {
                                            initials: part.initials.clone(),
                                            color_hex: part.avatar_color,
                                            size: 24.0,
                                            is_online: part.is_speaking,
                                            has_story: false,
                                            theme: theme,
                                        }
                                        TextBlock {
                                            text: format!(
                                                "{}{}",
                                                part.name.split_whitespace().next().unwrap_or(&part.name),
                                                if part.hand_raised { " · hand" } else if part.is_muted { " · muted" } else { "" }
                                            ),
                                            foreground: ThemePalette::color(p.text_primary),
                                            font_size: 11.5,
                                            font_weight: FontWeight::Medium,
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Right: Voice controls
                    StackPanel {
                        Grid.column: 2,
                        orientation: Orientation::Horizontal,
                        spacing: 6.0,
                        vertical_alignment: VerticalAlignment::Center,
                        Button {
                            class: if call.self_muted { "fg-pill" } else { "fg-pill-active" },
                            padding: (10.0, 5.0),
                            font_size: 11.5,
                            on_click: {
                                let cb = on_control.clone();
                                move |_| (cb.0)("mute")
                            },
                            if call.self_muted { "Muted" } else { "Mic On" }
                        }
                        Button {
                            class: if call.self_deafened { "fg-pill-active" } else { "fg-pill" },
                            padding: (10.0, 5.0),
                            font_size: 11.5,
                            on_click: {
                                let cb = on_control.clone();
                                move |_| (cb.0)("deafen")
                            },
                            if call.self_deafened { "Deaf" } else { "Audio" }
                        }
                        Button {
                            class: if call.participants.iter().any(|pt| pt.name.contains("(You)") && pt.hand_raised) {
                                "fg-pill-active"
                            } else {
                                "fg-pill"
                            },
                            padding: (10.0, 5.0),
                            font_size: 11.5,
                            on_click: {
                                let cb = on_control.clone();
                                move |_| (cb.0)("hand")
                            },
                            "Raise Hand"
                        }
                        Button {
                            class: if call.screen_sharing { "fg-pill-active" } else { "fg-pill" },
                            padding: (10.0, 5.0),
                            font_size: 11.5,
                            on_click: {
                                let cb = on_control.clone();
                                move |_| (cb.0)("screen")
                            },
                            if call.screen_sharing { "Sharing" } else { "Share" }
                        }
                        Button {
                            class: if call.active { "fg-pill" } else { "fg-accent" },
                            padding: (12.0, 5.0),
                            font_size: 11.5,
                            font_weight: FontWeight::SemiBold,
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
    };

    rsx! {
        Border {
            background: ThemePalette::color(p.sidebar_bg),
            on_size_changed: move |args| {
                let w = args.new_size().width.floor() as i32;
                if w > 100 && (panel_width.get() - w).abs() >= 4 {
                    panel_width.set(w);
                }
            },
            { stage_body }
        }
    }
}
