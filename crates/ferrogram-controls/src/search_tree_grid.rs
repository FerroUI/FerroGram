//! Extensive `TreeDataGrid` #4: Modern full-width **Global Full-Text Message & Artifact Search**
//! backed by `FlatTreeDataGridSource`, live container-width sizing, pill search bar,
//! responsive `WrapPanel` filter chips, and rich 2-line hit cards.

use crate::callbacks::{ChatSelectCallback, SearchQueryChangedCallback};
use crate::icons::{vector_icon, ICON_CLOSE, ICON_SEARCH};
use ferrogram_core::{ChatId, SearchResult};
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
pub struct SearchHitRow {
    pub chat_id: ChatId,
    pub chat_title: String,
    pub sender_name: String,
    pub snippet: String,
    pub kind_badge: String,
    pub timestamp: String,
}

/// Callback that executes a search against the workspace.
#[derive(Clone)]
pub struct SearchQueryProvider(pub Rc<dyn Fn(&str) -> Vec<SearchResult>>);
impl PartialEq for SearchQueryProvider {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

fn truncate_text(s: &str, max_chars: usize) -> String {
    let clean = s.replace("**", "").replace('`', "").replace('\n', " ");
    if clean.chars().count() > max_chars {
        format!(
            "{}…",
            clean
                .chars()
                .take(max_chars.saturating_sub(1))
                .collect::<String>()
        )
    } else {
        clean
    }
}

/// Global full-text search panel backed by a full-width responsive `TreeDataGrid`.
#[component(rerender)]
pub fn GlobalSearchTreeGrid(
    initial_query: String,
    theme: ThemePreset,
    search_provider: SearchQueryProvider,
    on_jump_to_chat: ChatSelectCallback,
    #[prop(default = None)] on_query_changed: Option<SearchQueryChangedCallback>,
) -> Element {
    let p = theme.palette();
    let query = use_signal(|| initial_query.clone());
    let last_notified_query = use_hook(|| Rc::new(std::cell::RefCell::new(initial_query.clone())));
    let kind_filter = use_signal(|| "ALL".to_string());
    let panel_width = use_signal(|| 0_i32);

    let current_query = query.get();
    if *last_notified_query.borrow() != current_query {
        *last_notified_query.borrow_mut() = current_query.clone();
        if let Some(ref cb) = on_query_changed {
            (cb.0)(current_query.clone());
        }
    }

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
    let snippet_limit = ((col_px - 36.0).max(140.0) / 7.2) as usize;
    let title_limit = ((col_px - 150.0).max(90.0) / 8.0) as usize;

    let raw_hits = (search_provider.0)(&current_query);
    let active_kind = kind_filter.get();
    let rows: Vec<Rc<SearchHitRow>> = raw_hits
        .into_iter()
        .filter(|h| active_kind == "ALL" || h.kind_badge == active_kind)
        .map(|h| {
            let combined = if h.sender_name.is_empty() {
                h.snippet
            } else {
                format!("{}: {}", h.sender_name, h.snippet)
            };
            Rc::new(SearchHitRow {
                chat_id: h.chat_id,
                chat_title: truncate_text(&h.chat_title, title_limit.clamp(14, 48)),
                sender_name: String::new(),
                snippet: truncate_text(&combined, snippet_limit.clamp(22, 115)),
                kind_badge: h.kind_badge,
                timestamp: h.timestamp,
            })
        })
        .collect();
    let count = rows.len();
    let is_empty = rows.is_empty();

    let models = Rc::new(FerroList::from_items(rows)) as Models<SearchHitRow>;
    let hit_tpl = template(move |row: SearchHitRow| {
        let badge_color = match row.kind_badge.as_str() {
            "PDF" => 0xFFDC2626,
            "CODE" => 0xFF2AABEE,
            "ARTICLE" => 0xFF8B5CF6,
            "POLL" => 0xFFF59E0B,
            "VOICE" => 0xFF10B981,
            "CLOUD" => 0xFF0EA5E9,
            _ => p.badge_muted_bg,
        };
        let meta_line = if row.sender_name.is_empty() {
            row.snippet.clone()
        } else {
            format!("{}: {}", row.sender_name, row.snippet)
        };

        rsx! {
            Border {
                horizontal_alignment: HorizontalAlignment::Stretch,
                border_brush: ThemePalette::color(p.divider),
                border_thickness: (0.0, 0.0, 0.0, 1.0),
                padding: (10.0, 9.0),
                StackPanel {
                    spacing: 5.0,
                    Grid {
                        column_definitions: [auto(), star(1.0), auto()],
                        vertical_alignment: VerticalAlignment::Center,

                        // Colored type badge
                        Border {
                            Grid.column: 0,
                            background: ThemePalette::color(badge_color),
                            corner_radius: Radius::MICRO,
                            padding: (6.0, 2.0),
                            margin: (0.0, 0.0, 8.0, 0.0),
                            vertical_alignment: VerticalAlignment::Center,
                            TextBlock {
                                text: row.kind_badge.clone(),
                                foreground: "White",
                                font_weight: FontWeight::Bold,
                                font_size: 9.5,
                            }
                        }

                        // Chat title
                        Border {
                            Grid.column: 1,
                            clip_to_bounds: true,
                            vertical_alignment: VerticalAlignment::Center,
                            TextBlock {
                                text: row.chat_title.clone(),
                                foreground: ThemePalette::color(p.text_primary),
                                font_weight: FontWeight::SemiBold,
                                font_size: 13.5,
                            }
                        }

                        // Right-aligned timestamp
                        TextBlock {
                            Grid.column: 2,
                            margin: (8.0, 0.0, 2.0, 0.0),
                            text: row.timestamp.clone(),
                            foreground: ThemePalette::color(p.text_tertiary),
                            font_size: 11.0,
                            vertical_alignment: VerticalAlignment::Center,
                        }
                    }

                    // Match snippet preview
                    Border {
                        clip_to_bounds: true,
                        TextBlock {
                            text: meta_line,
                            foreground: ThemePalette::color(p.text_secondary),
                            font_size: 12.0,
                        }
                    }
                }
            }
        }
    });

    let source = FlatTreeDataGridSource::new(models).with_template_column(
        Some(Rc::new("Results".to_string())),
        hit_tpl,
        None,
        |o| {
            o.width = col_width;
        },
    );

    if let Some(sel) = source.row_selection() {
        let sel_ref = sel.clone();
        let cb = on_jump_to_chat.clone();
        let _ = sel.add_selection_changed(Rc::new(move |_| {
            if let Some(item) = sel_ref.base().selected_item() {
                (cb.0)(item.chat_id, None);
            }
        }));
    }

    let source_ref = TreeDataGridSourceRef::of::<SearchHitRow, _>(source);

    let filter_chips: [(&str, &str); 6] = [
        ("ALL", "All"),
        ("PDF", "PDF"),
        ("CODE", "Code"),
        ("ARTICLE", "Articles"),
        ("POLL", "Polls"),
        ("VOICE", "Voice"),
    ];

    rsx! {
        Grid {
            row_definitions: [auto(), star(1.0)],
            background: ThemePalette::color(p.sidebar_bg),

            // 1. Crisp WinUI 3 Search Header + Wrapped Filter Chips
            Border {
                Grid.row: 0,
                padding: (12.0, 10.0, 12.0, 8.0),
                border_brush: ThemePalette::color(p.divider),
                border_thickness: (0.0, 0.0, 0.0, 1.0),
                StackPanel {
                    spacing: 8.0,
                    Border {
                        background: ThemePalette::color(p.input_bg),
                        border_brush: ThemePalette::color(p.border_subtle),
                        border_thickness: 1.0,
                        corner_radius: Radius::CONTROL,
                        padding: (10.0, 1.0, 8.0, 1.0),
                        Grid {
                            column_definitions: [auto(), star(1.0), auto(), auto()],
                            Border {
                                Grid.column: 0,
                                margin: (0.0, 0.0, 8.0, 0.0),
                                vertical_alignment: VerticalAlignment::Center,
                                { vector_icon(ICON_SEARCH, 15.0, p.text_tertiary) }
                            }
                            TextBox {
                                Grid.column: 1,
                                background: ThemePalette::color(0x00000000),
                                border_thickness: 0.0,
                                min_height: 36.0,
                                placeholder_text: "Search messages, PDFs, code, polls",
                                text: query.two_way(),
                                font_size: 13.5,
                                padding: (0.0, 6.0),
                                vertical_alignment: VerticalAlignment::Center,
                            }
                            if !current_query.is_empty() {
                                Button {
                                    Grid.column: 2,
                                    class: "fg-ghost",
                                    min_width: 26.0,
                                    min_height: 26.0,
                                    padding: (4.0, 3.0),
                                    vertical_alignment: VerticalAlignment::Center,
                                    on_click: move |_| query.set(String::new()),
                                    { vector_icon(ICON_CLOSE, 13.0, p.text_tertiary) }
                                }
                            }
                            Border {
                                Grid.column: 3,
                                background: ThemePalette::color(p.accent_subtle),
                                corner_radius: Radius::MICRO,
                                padding: (7.0, 2.0),
                                margin: (6.0, 0.0, 0.0, 0.0),
                                vertical_alignment: VerticalAlignment::Center,
                                TextBlock {
                                    text: format!("{count}"),
                                    foreground: ThemePalette::color(p.accent_light),
                                    font_size: 11.0,
                                    font_weight: FontWeight::Bold,
                                }
                            }
                        }
                    }

                    WrapPanel {
                        orientation: Orientation::Horizontal,
                        for chip in filter_chips {
                            Button {
                                key: chip.0,
                                class: if active_kind == chip.0 { "fg-pill-active" } else { "fg-pill" },
                                min_height: 30.0,
                                padding: (10.0, 3.0),
                                margin: (0.0, 0.0, 5.0, 4.0),
                                font_size: 11.5,
                                on_click: move |_| kind_filter.set(chip.0.to_string()),
                                { chip.1 }
                            }
                        }
                    }
                }
            }

            // 2. Full-Width Borderless Virtualized Search Results TreeDataGrid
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
                            spacing: 8.0,
                            horizontal_alignment: HorizontalAlignment::Center,
                            { vector_icon(ICON_SEARCH, 32.0, p.text_tertiary) }
                            TextBlock {
                                text: "No matching messages or files",
                                foreground: ThemePalette::color(p.text_primary),
                                font_weight: FontWeight::SemiBold,
                                font_size: 14.0,
                                horizontal_alignment: HorizontalAlignment::Center,
                            }
                            TextBlock {
                                text: "Try another keyword or clear the category filter.",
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
