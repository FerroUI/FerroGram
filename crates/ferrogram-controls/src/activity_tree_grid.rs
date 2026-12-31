//! Extensive `TreeDataGrid` #5: Modern full-width **ProGPU & MTProto 2.0 Activity Telemetry**
//! backed by `FlatTreeDataGridSource`, live container-width sizing, transport summary card,
//! and responsive event cards with color-coded layer pills & latency badges.

use crate::icons::{vector_icon, ICON_TELEMETRY};
use ferrogram_core::{ActivityEvent, ConnectionMode};
use ferrogram_theme::{Radius, ThemePalette, ThemePreset};
use ferroui_base::collections::FerroList;
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::media::FontWeight;
use ferroui_controls::{GridLength, GridUnitType};
use ferroui_controls_treedatagrid::{TreeDataGridSourceExtensions, TreeDataGridSourceRef};
use ferroui_treedatagrid_core::{FlatTreeDataGridSource, Models};
use ferroui_view::prelude::*;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub struct ActivityRow {
    pub id: u64,
    pub timestamp: String,
    pub protocol: String,
    pub summary: String,
    pub latency: String,
    pub status: String,
}

fn truncate_summary(s: &str, max_chars: usize) -> String {
    if s.chars().count() > max_chars {
        format!(
            "{}…",
            s.chars()
                .take(max_chars.saturating_sub(1))
                .collect::<String>()
        )
    } else {
        s.to_string()
    }
}

/// Real-time diagnostics & transport telemetry panel backed by a full-width `TreeDataGrid`.
#[component(rerender)]
pub fn ActivityTelemetryGrid(
    events: Vec<ActivityEvent>,
    connection: ConnectionMode,
    theme: ThemePreset,
) -> Element {
    let p = theme.palette();
    let panel_width = use_signal(|| 0_i32);

    let measured_w = panel_width.get();
    let effective_w = if measured_w > 120 {
        measured_w as f64
    } else {
        360.0
    };
    let col_px = (effective_w - 14.0).max(200.0);
    let col_width = if measured_w > 120 {
        GridLength::from_pixels(col_px)
    } else {
        GridLength::new(1.0, GridUnitType::Star)
    };
    let summary_limit = ((col_px - 155.0).max(110.0) / 6.7) as usize;

    let event_count = events.len();
    let rows: Vec<Rc<ActivityRow>> = events
        .into_iter()
        .map(|e| {
            Rc::new(ActivityRow {
                id: e.id,
                timestamp: e.timestamp,
                protocol: e.protocol,
                summary: truncate_summary(&e.summary, summary_limit.clamp(22, 110)),
                latency: format!("{} ms", e.latency_ms),
                status: e.status,
            })
        })
        .collect();
    let is_empty = rows.is_empty();

    let models = Rc::new(FerroList::from_items(rows)) as Models<ActivityRow>;
    let event_tpl = template(move |row: ActivityRow| {
        let layer_color = match row.protocol.as_str() {
            "ProGPU" => 0xFF0EA5E9,
            "WinUI 3" => 0xFF8B5CF6,
            "FerroDock" => 0xFFF59E0B,
            "BotAPI" => 0xFF06B6D4,
            "PDF" => 0xFFDC2626,
            _ => 0xFF10B981,
        };
        let status_color = if row.status.eq_ignore_ascii_case("ERR") || row.status.eq_ignore_ascii_case("WARN") {
            p.danger
        } else {
            p.text_tertiary
        };

        rsx! {
            Border {
                horizontal_alignment: HorizontalAlignment::Stretch,
                border_brush: ThemePalette::color(p.divider),
                border_thickness: (0.0, 0.0, 0.0, 1.0),
                padding: (10.0, 8.5),
                Grid {
                    column_definitions: [auto(), star(1.0), auto()],
                    vertical_alignment: VerticalAlignment::Center,

                    // Left: Layer tag
                    Border {
                        Grid.column: 0,
                        background: ThemePalette::color(layer_color),
                        corner_radius: Radius::MICRO,
                        min_width: 64.0,
                        padding: (7.0, 2.5),
                        margin: (0.0, 0.0, 10.0, 0.0),
                        vertical_alignment: VerticalAlignment::Center,
                        TextBlock {
                            text: row.protocol.clone(),
                            foreground: "White",
                            font_weight: FontWeight::Bold,
                            font_size: 9.5,
                            horizontal_alignment: HorizontalAlignment::Center,
                        }
                    }

                    // Center: Event summary + timestamp/status
                    Border {
                        Grid.column: 1,
                        clip_to_bounds: true,
                        vertical_alignment: VerticalAlignment::Center,
                        StackPanel {
                            spacing: 2.0,
                            TextBlock {
                                text: row.summary.clone(),
                                foreground: ThemePalette::color(p.text_primary),
                                font_size: 12.5,
                                font_weight: FontWeight::Medium,
                            }
                            TextBlock {
                                text: format!("{} · {}", row.timestamp, row.status),
                                foreground: ThemePalette::color(status_color),
                                font_size: 10.5,
                            }
                        }
                    }

                    // Right: Latency tag
                    Border {
                        Grid.column: 2,
                        background: ThemePalette::color(p.card_bg),
                        border_brush: ThemePalette::color(p.divider),
                        border_thickness: 1.0,
                        corner_radius: Radius::MICRO,
                        padding: (7.0, 2.5),
                        margin: (8.0, 0.0, 2.0, 0.0),
                        vertical_alignment: VerticalAlignment::Center,
                        TextBlock {
                            text: row.latency.clone(),
                            foreground: ThemePalette::color(p.accent_light),
                            font_size: 10.5,
                            font_weight: FontWeight::SemiBold,
                        }
                    }
                }
            }
        }
    });

    let source = FlatTreeDataGridSource::new(models).with_template_column(
        Some(Rc::new("Telemetry".to_string())),
        event_tpl,
        None,
        |o| {
            o.width = col_width;
        },
    );

    let source_ref = TreeDataGridSourceRef::of::<ActivityRow, _>(source);

    rsx! {
        Grid {
            row_definitions: [auto(), star(1.0)],
            background: ThemePalette::color(p.sidebar_bg),

            // 1. Sleek Live Transport & Engine Summary Header
            Border {
                Grid.row: 0,
                padding: (12.0, 10.0),
                border_brush: ThemePalette::color(p.divider),
                border_thickness: (0.0, 0.0, 0.0, 1.0),
                Border {
                    background: ThemePalette::color(p.surface_elevated),
                    border_brush: ThemePalette::color(p.border_subtle),
                    border_thickness: 1.0,
                    corner_radius: Radius::SURFACE,
                    padding: (12.0, 9.0),
                    Grid {
                        column_definitions: [auto(), star(1.0), auto()],
                        vertical_alignment: VerticalAlignment::Center,
                        Border {
                            Grid.column: 0,
                            width: 32.0,
                            height: 32.0,
                            corner_radius: Radius::CONTROL,
                            background: ThemePalette::color(p.accent_subtle),
                            margin: (0.0, 0.0, 10.0, 0.0),
                            Grid {
                                Border {
                                    horizontal_alignment: HorizontalAlignment::Center,
                                    vertical_alignment: VerticalAlignment::Center,
                                    { vector_icon(ICON_TELEMETRY, 16.0, p.accent_light) }
                                }
                            }
                        }
                        StackPanel {
                            Grid.column: 1,
                            spacing: 2.0,
                            vertical_alignment: VerticalAlignment::Center,
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 6.0,
                                vertical_alignment: VerticalAlignment::Center,
                                Border {
                                    width: 7.5,
                                    height: 7.5,
                                    corner_radius: 3.75,
                                    background: ThemePalette::color(p.online_green),
                                    vertical_alignment: VerticalAlignment::Center,
                                }
                                TextBlock {
                                    text: connection.short_label(),
                                    foreground: ThemePalette::color(p.text_primary),
                                    font_size: 13.0,
                                    font_weight: FontWeight::SemiBold,
                                }
                            }
                            TextBlock {
                                text: "ProGPU · MTProto 2.0 · Live Event Stream",
                                foreground: ThemePalette::color(p.text_tertiary),
                                font_size: 11.0,
                            }
                        }
                        Border {
                            Grid.column: 2,
                            background: ThemePalette::color(p.accent_subtle),
                            corner_radius: Radius::MICRO,
                            padding: (8.0, 3.0),
                            vertical_alignment: VerticalAlignment::Center,
                            TextBlock {
                                text: format!("{event_count} events"),
                                foreground: ThemePalette::color(p.accent_light),
                                font_size: 10.5,
                                font_weight: FontWeight::SemiBold,
                            }
                        }
                    }
                }
            }

            // 2. Full-Width Borderless Virtualized Telemetry TreeDataGrid
            Border {
                Grid.row: 1,
                background: ThemePalette::color(p.sidebar_bg),
                padding: (6.0, 4.0, 6.0, 4.0),
                on_size_changed: move |args| {
                    let w = args.new_size().width.floor() as i32;
                    if w > 120 && (panel_width.get() - w).abs() >= 2 {
                        panel_width.set(w);
                    }
                },
                if is_empty {
                    Border {
                        padding: (24.0, 40.0),
                        StackPanel {
                            spacing: 6.0,
                            horizontal_alignment: HorizontalAlignment::Center,
                            TextBlock {
                                text: "No telemetry events yet",
                                foreground: ThemePalette::color(p.text_primary),
                                font_weight: FontWeight::SemiBold,
                                font_size: 14.0,
                                horizontal_alignment: HorizontalAlignment::Center,
                            }
                            TextBlock {
                                text: "Transport handshakes and ProGPU frame events will stream here.",
                                foreground: ThemePalette::color(p.text_secondary),
                                font_size: 12.0,
                                horizontal_alignment: HorizontalAlignment::Center,
                            }
                        }
                    }
                } else {
                    TreeDataGrid {
                        source: source_ref,
                        show_column_headers: false,
                        can_user_resize_columns: false,
                        can_user_sort_columns: false,
                    }
                }
            }
        }
    }
}
