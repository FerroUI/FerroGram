//! Extensive `TreeDataGrid` #4: Instant **Global Full-Text Message & Artifact Search** TreeDataGrid.

use crate::callbacks::ChatSelectCallback;
use ferrogram_core::{ChatId, SearchResult};
use ferrogram_theme::{ThemePalette, ThemePreset};
use ferroui_base::collections::FerroList;
use ferroui_base::layout::{Orientation, VerticalAlignment};
use ferroui_base::media::FontWeight;
use ferroui_controls::{Dock, GridLength, GridUnitType};
use ferroui_controls_treedatagrid::{TreeDataGridSourceExtensions, TreeDataGridSourceRef};
use ferroui_treedatagrid_core::{Accessor, FlatTreeDataGridSource, Models};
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

/// Global full-text search panel backed by a sortable `TreeDataGrid`.
#[component(rerender)]
pub fn GlobalSearchTreeGrid(
    initial_query: String,
    theme: ThemePreset,
    search_provider: SearchQueryProvider,
    on_jump_to_chat: ChatSelectCallback,
) -> Element {
    let p = theme.palette();
    let query = use_signal(|| initial_query.clone());
    let kind_filter = use_signal(|| "ALL".to_string());

    let raw_hits = (search_provider.0)(&query.get());
    let active_kind = kind_filter.get();
    let rows: Vec<Rc<SearchHitRow>> = raw_hits
        .into_iter()
        .filter(|h| active_kind == "ALL" || h.kind_badge == active_kind)
        .map(|h| {
            Rc::new(SearchHitRow {
                chat_id: h.chat_id,
                chat_title: h.chat_title,
                sender_name: h.sender_name,
                snippet: h.snippet,
                kind_badge: h.kind_badge,
                timestamp: h.timestamp,
            })
        })
        .collect();
    let count = rows.len();

    let models = Rc::new(FerroList::from_items(rows)) as Models<SearchHitRow>;
    let badge_tpl = template(move |row: SearchHitRow| {
        let color = match row.kind_badge.as_str() {
            "PDF" => 0xFFDC2626,
            "CODE" => 0xFF2AABEE,
            "ARTICLE" => 0xFF8B5CF6,
            "POLL" => 0xFFF59E0B,
            "VOICE" => 0xFF10B981,
            _ => p.badge_muted_bg,
        };
        rsx! {
            Border {
                background: ThemePalette::color(color),
                corner_radius: 4.0,
                padding: (5.0, 2.0),
                margin: (4.0, 3.0),
                vertical_alignment: VerticalAlignment::Center,
                TextBlock {
                    text: row.kind_badge.clone(),
                    foreground: "White",
                    font_weight: FontWeight::Bold,
                    font_size: 9.5,
                }
            }
        }
    });

    let source = FlatTreeDataGridSource::new(models)
        .with_template_column(Some(Rc::new("Type".to_string())), badge_tpl, None, |o| {
            o.width = GridLength::from_pixels(62.0);
        })
        .with_text_column(
            Some(Rc::new("Chat".to_string())),
            Accessor::member("Chat", |r: &Rc<SearchHitRow>| r.chat_title.clone()),
            |o| {
                o.width = GridLength::from_pixels(125.0);
            },
        )
        .with_text_column(
            Some(Rc::new("Match".to_string())),
            Accessor::member("Match", |r: &Rc<SearchHitRow>| r.snippet.clone()),
            |o| {
                o.width = GridLength::new(1.0, GridUnitType::Star);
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
                    spacing: 6.0,
                    DockPanel {
                        TextBlock {
                            DockPanel.dock: Dock::Right,
                            text: format!("{count} hits"),
                            foreground: ThemePalette::color(p.accent_light),
                            font_size: 10.5,
                            font_weight: FontWeight::SemiBold,
                        }
                        TextBlock {
                            text: "GLOBAL MESSAGE & ARTIFACT SEARCH",
                            foreground: ThemePalette::color(p.text_tertiary),
                            font_weight: FontWeight::Bold,
                            font_size: 10.0,
                        }
                    }
                    TextBox {
                        class: "fg-input",
                        placeholder_text: "Search all chats, PDFs, Rust code, polls...",
                        text: query.two_way(),
                        font_size: 12.0,
                        padding: (8.0, 5.0),
                    }
                    StackPanel {
                        orientation: Orientation::Horizontal,
                        spacing: 4.0,
                        for tag in ["ALL", "PDF", "CODE", "ARTICLE", "POLL", "VOICE"] {
                            Button {
                                key: tag,
                                class: if active_kind == tag { "fg-pill-active" } else { "fg-ghost" },
                                padding: (6.0, 2.0),
                                font_size: 10.5,
                                on_click: move |_| kind_filter.set(tag.to_string()),
                                { tag }
                            }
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
