//! Extensive `TreeDataGrid` #5: Real-Time **ProGPU & Telegram Protocol Telemetry Log** TreeDataGrid.

use ferrogram_core::{ActivityEvent, ConnectionMode};
use ferrogram_theme::{ThemePalette, ThemePreset};
use ferroui_base::collections::FerroList;
use ferroui_base::layout::{Orientation, VerticalAlignment};
use ferroui_base::media::FontWeight;
use ferroui_controls::{GridLength, GridUnitType};
use ferroui_controls_treedatagrid::{TreeDataGridSourceExtensions, TreeDataGridSourceRef};
use ferroui_treedatagrid_core::{Accessor, FlatTreeDataGridSource, Models};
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

/// Real-time diagnostics & transport telemetry panel backed by `TreeDataGrid`.
#[component(rerender)]
pub fn ActivityTelemetryGrid(
    events: Vec<ActivityEvent>,
    connection: ConnectionMode,
    theme: ThemePreset,
) -> Element {
    let p = theme.palette();

    let rows: Vec<Rc<ActivityRow>> = events
        .into_iter()
        .map(|e| {
            Rc::new(ActivityRow {
                id: e.id,
                timestamp: e.timestamp,
                protocol: e.protocol,
                summary: e.summary,
                latency: format!("{} ms", e.latency_ms),
                status: e.status,
            })
        })
        .collect();

    let models = Rc::new(FerroList::from_items(rows)) as Models<ActivityRow>;
    let proto_tpl = template(move |row: ActivityRow| {
        let color = match row.protocol.as_str() {
            "ProGPU" => 0xFF0EA5E9,
            "WinUI 3" => 0xFF8B5CF6,
            "FerroDock" => 0xFFF59E0B,
            "BotAPI" => 0xFF06B6D4,
            "PDF" => 0xFFDC2626,
            _ => 0xFF10B981,
        };
        rsx! {
            Border {
                background: ThemePalette::color(color),
                corner_radius: 4.0,
                padding: (5.0, 2.0),
                margin: (4.0, 3.0),
                vertical_alignment: VerticalAlignment::Center,
                TextBlock {
                    text: row.protocol.clone(),
                    foreground: "White",
                    font_weight: FontWeight::Bold,
                    font_size: 9.5,
                }
            }
        }
    });

    let source = FlatTreeDataGridSource::new(models)
        .with_template_column(Some(Rc::new("Layer".to_string())), proto_tpl, None, |o| {
            o.width = GridLength::from_pixels(72.0);
        })
        .with_text_column(
            Some(Rc::new("Event".to_string())),
            Accessor::member("Event", |r: &Rc<ActivityRow>| r.summary.clone()),
            |o| {
                o.width = GridLength::new(1.0, GridUnitType::Star);
            },
        )
        .with_text_column(
            Some(Rc::new("ms".to_string())),
            Accessor::member("ms", |r: &Rc<ActivityRow>| r.latency.clone()),
            |o| {
                o.width = GridLength::from_pixels(48.0);
            },
        );

    let source_ref = TreeDataGridSourceRef::of::<ActivityRow, _>(source);

    rsx! {
        Grid {
            row_definitions: [auto(), star(1.0)],
            background: ThemePalette::color(p.sidebar_bg),
            Border {
                Grid.row: 0,
                padding: (10.0, 8.0),
                border_brush: ThemePalette::color(p.border_subtle),
                border_thickness: (0.0, 0.0, 0.0, 1.0),
                StackPanel {
                    spacing: 4.0,
                    TextBlock {
                        text: "TELEMETRY & TRANSPORT LOG",
                        foreground: ThemePalette::color(p.text_tertiary),
                        font_weight: FontWeight::Bold,
                        font_size: 10.0,
                    }
                    StackPanel {
                        orientation: Orientation::Horizontal,
                        spacing: 6.0,
                        vertical_alignment: VerticalAlignment::Center,
                        Border {
                            width: 8.0,
                            height: 8.0,
                            corner_radius: 4.0,
                            background: ThemePalette::color(p.online_green),
                        }
                        TextBlock {
                            text: connection.short_label(),
                            foreground: ThemePalette::color(p.text_primary),
                            font_size: 11.5,
                            font_weight: FontWeight::SemiBold,
                        }
                    }
                }
            }
            Border {
                Grid.row: 1,
                TreeDataGrid {
                    source: source_ref,
                    can_user_resize_columns: true,
                    can_user_sort_columns: true,
                }
            }
        }
    }
}
