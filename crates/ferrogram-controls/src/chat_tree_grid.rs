//! Extensive `TreeDataGrid` #1: Hierarchical Telegram **Chats & Supergroup Forum Topics**
//! with Folder tabs, live filter search, expandable forum topic rows, rich custom WinUI 3
//! avatar/badge templates, and instant chat/topic switching.

use crate::avatar::AvatarBadge;
use crate::callbacks::{ChatSelectCallback, FolderSelectCallback};
use ferrogram_core::{Chat, ChatFolder, ChatId, FolderId, TopicId};
use ferrogram_theme::{ThemePalette, ThemePreset};
use ferroui_base::collections::FerroList;
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::media::FontWeight;
use ferroui_controls::{Dock, GridLength, GridUnitType};
use ferroui_controls_treedatagrid::{
    HierarchicalTreeDataGridSourceExtensions, TreeDataGridSourceRef, TreeDataGridTemplateColumn,
};
use ferroui_treedatagrid_core::{HierarchicalTreeDataGridSource, Models};
use ferroui_view::prelude::*;
use std::rc::Rc;

/// A row in the hierarchical Telegram Chats & Forum Topics TreeDataGrid.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatTreeRow {
    pub chat_id: ChatId,
    pub topic_id: Option<TopicId>,
    pub title: String,
    pub preview: String,
    pub timestamp: String,
    pub initials: String,
    pub avatar_color: u32,
    pub kind_badge: String,
    pub unread_count: u32,
    pub is_pinned: bool,
    pub is_muted: bool,
    pub is_verified: bool,
    pub is_online: bool,
    pub is_active: bool,
    pub children: Vec<Rc<ChatTreeRow>>,
}

impl ChatTreeRow {
    fn from_chat(chat: &Chat, active_chat_id: ChatId, touch_friendly: bool) -> Rc<Self> {
        let truncate = |s: &str, max_chars: usize| -> String {
            let clean = s.replace("**", "").replace('`', "");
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
        };
        let title_limit = if touch_friendly { 28 } else { 19 };
        let preview_limit = if touch_friendly { 42 } else { 23 };

        let children: Vec<Rc<ChatTreeRow>> = chat
            .topics
            .iter()
            .map(|t| {
                Rc::new(ChatTreeRow {
                    chat_id: chat.id,
                    topic_id: Some(t.id),
                    title: format!("# {}", truncate(&t.title, title_limit)),
                    preview: truncate(&t.last_message_preview, preview_limit),
                    timestamp: t.last_timestamp.clone(),
                    initials: t.icon_badge.clone(),
                    avatar_color: t.icon_color,
                    kind_badge: "TOPIC".to_string(),
                    unread_count: t.unread_count,
                    is_pinned: t.is_pinned,
                    is_muted: false,
                    is_verified: false,
                    is_online: false,
                    is_active: chat.id == active_chat_id && chat.active_topic_id == Some(t.id),
                    children: vec![],
                })
            })
            .collect();

        Rc::new(ChatTreeRow {
            chat_id: chat.id,
            topic_id: None,
            title: truncate(&chat.title, title_limit),
            preview: truncate(&chat.last_preview(), preview_limit),
            timestamp: chat.last_timestamp(),
            initials: chat.initials.clone(),
            avatar_color: chat.avatar_color,
            kind_badge: chat.kind.label().to_string(),
            unread_count: chat.unread_count,
            is_pinned: chat.is_pinned,
            is_muted: chat.is_muted,
            is_verified: chat.is_verified,
            is_online: chat.online_count > 0,
            is_active: chat.id == active_chat_id && chat.active_topic_id.is_none(),
            children,
        })
    }

    fn child_models(&self) -> Option<Models<ChatTreeRow>> {
        if self.children.is_empty() {
            None
        } else {
            Some(Rc::new(FerroList::from_items(self.children.clone())) as Models<ChatTreeRow>)
        }
    }
}

/// Reusable hierarchical Telegram Chats & Forum Topics `TreeDataGrid` panel.
#[component(rerender)]
pub fn ChatTreeGrid(
    folders: Vec<ChatFolder>,
    active_folder: FolderId,
    chats: Vec<Chat>,
    active_chat_id: ChatId,
    theme: ThemePreset,
    touch_friendly: bool,
    on_select_folder: FolderSelectCallback,
    on_select_chat: ChatSelectCallback,
) -> Element {
    let p = theme.palette();
    let filter = use_signal(String::new);

    let q = filter.get().trim().to_ascii_lowercase();
    let rows: Vec<Rc<ChatTreeRow>> = chats
        .iter()
        .filter(|c| {
            q.is_empty()
                || c.title.to_ascii_lowercase().contains(&q)
                || c.username.to_ascii_lowercase().contains(&q)
                || c.last_preview().to_ascii_lowercase().contains(&q)
                || c.topics
                    .iter()
                    .any(|t| t.title.to_ascii_lowercase().contains(&q))
        })
        .map(|c| ChatTreeRow::from_chat(c, active_chat_id, touch_friendly))
        .collect();

    let count_label = format!("{} chats", rows.len());
    let is_empty = rows.is_empty();

    // Build hierarchical TreeDataGrid source with custom declarative templates
    let models = Rc::new(FerroList::from_items(rows)) as Models<ChatTreeRow>;
    let main_col = TreeDataGridTemplateColumn::new();
    main_col.set_cell_template(Some(template(move |row: ChatTreeRow| {
        let is_topic = row.topic_id.is_some();
        let avatar_size = if is_topic {
            if touch_friendly { 28.0 } else { 22.0 }
        } else if touch_friendly {
            40.0
        } else {
            32.0
        };
        let title_size = if is_topic {
            if touch_friendly { 13.0 } else { 11.5 }
        } else if touch_friendly {
            14.5
        } else {
            12.5
        };
        let preview_size = if touch_friendly { 12.0 } else { 10.5 };
        rsx! {
            Grid {
                column_definitions: [auto(), star(1.0), auto()],
                margin: if touch_friendly { (4.0, 8.0, 8.0, 8.0) } else { (2.0, 4.0, 6.0, 4.0) },
                vertical_alignment: VerticalAlignment::Center,
                Border {
                    Grid.column: 0,
                    margin: (0.0, 0.0, 10.0, 0.0),
                    vertical_alignment: VerticalAlignment::Center,
                    AvatarBadge {
                        initials: row.initials.clone(),
                        color_hex: row.avatar_color,
                        size: avatar_size,
                        is_online: row.is_online && !is_topic,
                        has_story: row.is_verified && !is_topic,
                        theme: theme,
                    }
                }
                Border {
                    Grid.column: 1,
                    clip_to_bounds: true,
                    vertical_alignment: VerticalAlignment::Center,
                    StackPanel {
                        spacing: if touch_friendly { 3.0 } else { 1.5 },
                        vertical_alignment: VerticalAlignment::Center,
                        StackPanel {
                            orientation: Orientation::Horizontal,
                            spacing: 4.0,
                            TextBlock {
                                text: row.title.clone(),
                                foreground: if row.is_active {
                                    ThemePalette::color(p.accent_light)
                                } else {
                                    ThemePalette::color(p.text_primary)
                                },
                                font_weight: if row.is_active || row.unread_count > 0 {
                                    FontWeight::SemiBold
                                } else {
                                    FontWeight::Medium
                                },
                                font_size: title_size,
                            }
                            if row.is_verified {
                                TextBlock {
                                    text: "✓",
                                    foreground: ThemePalette::color(p.accent_light),
                                    font_weight: FontWeight::Bold,
                                    font_size: 11.0,
                                }
                            }
                            if row.is_pinned {
                                TextBlock {
                                    text: "★",
                                    foreground: ThemePalette::color(p.accent_light),
                                    font_size: 10.0,
                                }
                            }
                            if row.is_muted {
                                TextBlock {
                                    text: "∅",
                                    foreground: ThemePalette::color(p.text_tertiary),
                                    font_size: 10.0,
                                }
                            }
                        }
                        TextBlock {
                            text: row.preview.clone(),
                            foreground: ThemePalette::color(p.text_secondary),
                            font_size: preview_size,
                        }
                    }
                }
                StackPanel {
                    Grid.column: 2,
                    spacing: 3.0,
                    margin: (8.0, 0.0, 2.0, 0.0),
                    horizontal_alignment: HorizontalAlignment::Right,
                    vertical_alignment: VerticalAlignment::Center,
                    TextBlock {
                        text: row.timestamp.clone(),
                        foreground: ThemePalette::color(p.text_tertiary),
                        font_size: if touch_friendly { 11.0 } else { 10.0 },
                        horizontal_alignment: HorizontalAlignment::Right,
                    }
                    if row.unread_count > 0 {
                        Border {
                            background: if row.is_muted {
                                ThemePalette::color(p.badge_muted_bg)
                            } else {
                                ThemePalette::color(p.badge_unread_bg)
                            },
                            corner_radius: 10.0,
                            padding: if touch_friendly { (7.0, 2.0) } else { (5.5, 1.0) },
                            horizontal_alignment: HorizontalAlignment::Right,
                            TextBlock {
                                text: row.unread_count.to_string(),
                                foreground: ThemePalette::color(p.text_on_accent),
                                font_weight: FontWeight::Bold,
                                font_size: if touch_friendly { 10.5 } else { 9.5 },
                            }
                        }
                    }
                }
            }
        }
    })));

    let source = HierarchicalTreeDataGridSource::new(models)
        .with_hierarchical_expander_column(
            Some(Rc::new(if touch_friendly {
                "Chats".to_string()
            } else {
                "Chats & Forum Topics".to_string()
            })),
            &main_col,
            |row: &Rc<ChatTreeRow>| row.child_models(),
            |o| {
                o.width = GridLength::new(1.0, GridUnitType::Star);
            },
        );
    source.expand_all();

    if let Some(sel) = source.row_selection() {
        let sel_ref = sel.clone();
        let cb = on_select_chat.clone();
        let _ = sel.add_selection_changed(Rc::new(move |_| {
            if let Some(item) = sel_ref.base().selected_item() {
                (cb.0)(item.chat_id, item.topic_id);
            }
        }));
    }

    let source_ref = TreeDataGridSourceRef::of::<ChatTreeRow, _>(source);

    rsx! {
        Grid {
            row_definitions: [auto(), auto(), star(1.0)],
            background: ThemePalette::color(p.sidebar_bg),

            // Search & Filter Header
            Border {
                Grid.row: 0,
                padding: if touch_friendly { (12.0, 10.0) } else { (10.0, 8.0) },
                border_brush: ThemePalette::color(p.border_subtle),
                border_thickness: (0.0, 0.0, 0.0, 1.0),
                StackPanel {
                    spacing: 6.0,
                    if !touch_friendly {
                        DockPanel {
                            TextBlock {
                                DockPanel.dock: Dock::Right,
                                text: count_label,
                                foreground: ThemePalette::color(p.text_tertiary),
                                font_size: 10.5,
                                vertical_alignment: VerticalAlignment::Center,
                            }
                            TextBlock {
                                text: "CONVERSATIONS (TREEDATAGRID)",
                                foreground: ThemePalette::color(p.text_tertiary),
                                font_weight: FontWeight::Bold,
                                font_size: 10.0,
                                vertical_alignment: VerticalAlignment::Center,
                            }
                        }
                    }
                    TextBox {
                        class: "fg-input",
                        min_height: if touch_friendly { 40.0 } else { 30.0 },
                        placeholder_text: "Search chats, @handles, topics...",
                        text: filter.two_way(),
                        font_size: if touch_friendly { 14.0 } else { 12.0 },
                        padding: if touch_friendly { (12.0, 8.0) } else { (8.0, 5.0) },
                    }
                }
            }

            // Folder Tabs Bar
            Border {
                Grid.row: 1,
                background: ThemePalette::color(p.header_bg),
                border_brush: ThemePalette::color(p.border_subtle),
                border_thickness: (0.0, 0.0, 0.0, 1.0),
                padding: if touch_friendly { (10.0, 6.0) } else { (8.0, 5.0) },
                WrapPanel {
                    orientation: Orientation::Horizontal,
                    for folder in &folders {
                        Button {
                            key: folder.id.0 as i64,
                            class: if folder.id == active_folder { "fg-pill-active" } else { "fg-ghost" },
                            min_height: if touch_friendly { 34.0 } else { 24.0 },
                            padding: if touch_friendly { (11.0, 5.0) } else { (7.0, 2.0) },
                            margin: (0.0, 2.0, 5.0, 2.0),
                            font_size: if touch_friendly { 12.5 } else { 11.0 },
                            on_click: {
                                let fid = folder.id;
                                let cb = on_select_folder.clone();
                                move |_| (cb.0)(fid)
                            },
                            { folder.name.clone() }
                        }
                    }
                }
            }

            // Virtualized Hierarchical TreeDataGrid (or clean empty state while syncing live Telegram)
            Border {
                Grid.row: 2,
                background: ThemePalette::color(p.sidebar_bg),
                if is_empty {
                    Border {
                        padding: (20.0, 28.0),
                        StackPanel {
                            spacing: 6.0,
                            horizontal_alignment: HorizontalAlignment::Center,
                            TextBlock {
                                text: "No conversations in this folder",
                                foreground: ThemePalette::color(p.text_primary),
                                font_weight: FontWeight::SemiBold,
                                font_size: 14.0,
                                horizontal_alignment: HorizontalAlignment::Center,
                            }
                            TextBlock {
                                text: "Live Telegram dialogs appear here automatically once synced.",
                                foreground: ThemePalette::color(p.text_secondary),
                                font_size: 12.0,
                                horizontal_alignment: HorizontalAlignment::Center,
                            }
                        }
                    }
                } else {
                    TreeDataGrid {
                        source: source_ref,
                        can_user_resize_columns: !touch_friendly,
                        can_user_sort_columns: false,
                    }
                }
            }
        }
    }
}
