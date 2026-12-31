//! Extensive `TreeDataGrid` #1: Modern borderless hierarchical Telegram **Chats & Forum Topics**
//! with sleek pill search, single-row folder tabs, collapsed-by-default expandable forum groups,
//! lush gradient avatars, and instant chat/topic switching.

use crate::avatar::AvatarBadge;
use crate::callbacks::{ChatSelectCallback, FolderSelectCallback};
use crate::icons::{vector_icon, ICON_BELL_OFF, ICON_PIN, ICON_SEARCH};
use ferrogram_core::{Chat, ChatFolder, ChatId, FolderId, TopicId};
use ferrogram_theme::{ThemePalette, ThemePreset};
use ferroui_base::collections::FerroList;
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::media::FontWeight;
use ferroui_controls::{GridLength, GridUnitType};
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
    pub topic_count: usize,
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
        let title_limit = if touch_friendly { 21 } else { 17 };
        let preview_limit = if touch_friendly { 29 } else { 22 };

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
                    topic_count: 0,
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
            topic_count: chat.topics.len(),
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

fn short_folder_label(name: &str) -> &str {
    match name {
        "All Chats" => "All",
        "Engineering" => "Dev",
        "Bots & Cloud" => "Bots",
        other => other,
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

    let is_empty = rows.is_empty();

    // Build sleek borderless hierarchical TreeDataGrid source (forum topics collapsed by default!)
    let models = Rc::new(FerroList::from_items(rows)) as Models<ChatTreeRow>;
    let main_col = TreeDataGridTemplateColumn::new();
    main_col.set_cell_template(Some(template(move |row: ChatTreeRow| {
        let is_topic = row.topic_id.is_some();
        let avatar_size = if is_topic {
            if touch_friendly { 30.0 } else { 26.0 }
        } else if touch_friendly {
            44.0
        } else {
            40.0
        };
        let title_size = if is_topic {
            if touch_friendly { 13.0 } else { 12.0 }
        } else if touch_friendly {
            14.5
        } else {
            13.0
        };
        let preview_size = if touch_friendly { 12.0 } else { 11.5 };

        rsx! {
            Border {
                background: if row.is_active {
                    ThemePalette::color(p.selection_bg)
                } else {
                    ThemePalette::color(0x00000000)
                },
                corner_radius: 12.0,
                // Right margin clears TreeDataGridExpanderCell's 20px left chevron + scrollbar so
                // timestamps & unread badges are NEVER clipped on desktop, tablet, or mobile!
                margin: if touch_friendly { (0.0, 2.0, 28.0, 2.0) } else { (0.0, 2.0, 26.0, 2.0) },
                padding: if touch_friendly { (8.0, 8.0) } else { (7.0, 7.0) },

                Grid {
                    column_definitions: [auto(), star(1.0), auto()],
                    vertical_alignment: VerticalAlignment::Center,

                    // Left: Tactile gradient Telegram avatar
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

                    // Center: Title + subtle badges on row 1, clean preview on row 2
                    Border {
                        Grid.column: 1,
                        clip_to_bounds: true,
                        vertical_alignment: VerticalAlignment::Center,
                        StackPanel {
                            spacing: 3.0,
                            vertical_alignment: VerticalAlignment::Center,
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 5.0,
                                vertical_alignment: VerticalAlignment::Center,
                                TextBlock {
                                    text: row.title.clone(),
                                    foreground: ThemePalette::color(p.text_primary),
                                    font_weight: if row.is_active || row.unread_count > 0 {
                                        FontWeight::SemiBold
                                    } else {
                                        FontWeight::Medium
                                    },
                                    font_size: title_size,
                                }
                                if row.is_verified {
                                    Border {
                                        width: 14.0,
                                        height: 14.0,
                                        corner_radius: 7.0,
                                        background: ThemePalette::color(p.accent),
                                        vertical_alignment: VerticalAlignment::Center,
                                        TextBlock {
                                            text: "✓",
                                            foreground: ThemePalette::color(p.text_on_accent),
                                            font_weight: FontWeight::Bold,
                                            font_size: 8.5,
                                            horizontal_alignment: HorizontalAlignment::Center,
                                            vertical_alignment: VerticalAlignment::Center,
                                        }
                                    }
                                }
                                if row.topic_count > 0 && !is_topic {
                                    Border {
                                        background: ThemePalette::color(p.accent_subtle),
                                        corner_radius: 6.0,
                                        padding: (5.0, 1.0),
                                        vertical_alignment: VerticalAlignment::Center,
                                        TextBlock {
                                            text: format!("{} topics", row.topic_count),
                                            foreground: ThemePalette::color(p.accent_light),
                                            font_size: 9.5,
                                            font_weight: FontWeight::SemiBold,
                                        }
                                    }
                                }
                                if row.is_muted {
                                    Border {
                                        vertical_alignment: VerticalAlignment::Center,
                                        { vector_icon(ICON_BELL_OFF, 11.0, p.text_tertiary) }
                                    }
                                }
                            }
                            TextBlock {
                                text: row.preview.clone(),
                                foreground: if row.is_active {
                                    ThemePalette::color(p.text_primary)
                                } else {
                                    ThemePalette::color(p.text_secondary)
                                },
                                font_size: preview_size,
                            }
                        }
                    }

                    // Right: Crisp timestamp + Telegram unread pill or subtle pin vector icon
                    StackPanel {
                        Grid.column: 2,
                        spacing: 5.0,
                        margin: (8.0, 0.0, 2.0, 0.0),
                        horizontal_alignment: HorizontalAlignment::Right,
                        vertical_alignment: VerticalAlignment::Center,
                        TextBlock {
                            text: row.timestamp.clone(),
                            foreground: if row.unread_count > 0 && !row.is_muted {
                                ThemePalette::color(p.accent_light)
                            } else {
                                ThemePalette::color(p.text_tertiary)
                            },
                            font_size: if touch_friendly { 11.0 } else { 10.5 },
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
                                min_width: 20.0,
                                padding: (6.0, 1.5),
                                horizontal_alignment: HorizontalAlignment::Right,
                                TextBlock {
                                    text: row.unread_count.to_string(),
                                    foreground: ThemePalette::color(p.text_on_accent),
                                    font_weight: FontWeight::Bold,
                                    font_size: 10.0,
                                    horizontal_alignment: HorizontalAlignment::Center,
                                }
                            }
                        } else if row.is_pinned {
                            Border {
                                horizontal_alignment: HorizontalAlignment::Right,
                                { vector_icon(ICON_PIN, 12.0, p.text_tertiary) }
                            }
                        }
                    }
                }
            }
        }
    })));

    let source = HierarchicalTreeDataGridSource::new(models).with_hierarchical_expander_column(
        Some(Rc::new("Chats".to_string())),
        &main_col,
        |row: &Rc<ChatTreeRow>| row.child_models(),
        |o| {
            o.width = GridLength::new(1.0, GridUnitType::Star);
        },
    );
    // Keep forum topics neatly collapsed by default (expandable with 1 click on the chevron!)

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

    // Keep folder strip cleanly single-row (up to 5 primary folders)
    let visible_folders: Vec<&ChatFolder> = folders.iter().take(5).collect();

    rsx! {
        Grid {
            row_definitions: [auto(), auto(), star(1.0)],
            background: ThemePalette::color(p.sidebar_bg),

            // 1. Sleek Telegram Pill Search Input (no clunky spreadsheet label!)
            Border {
                Grid.row: 0,
                padding: if touch_friendly { (12.0, 10.0, 12.0, 6.0) } else { (10.0, 10.0, 10.0, 6.0) },
                Border {
                    background: ThemePalette::color(p.input_bg),
                    border_brush: ThemePalette::color(p.border_subtle),
                    border_thickness: 1.0,
                    corner_radius: 20.0,
                    padding: (12.0, 2.0, 8.0, 2.0),
                    Grid {
                        column_definitions: [auto(), star(1.0)],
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
                            min_height: if touch_friendly { 36.0 } else { 32.0 },
                            placeholder_text: "Search",
                            text: filter.two_way(),
                            font_size: if touch_friendly { 14.0 } else { 13.0 },
                            padding: (0.0, 6.0),
                            vertical_alignment: VerticalAlignment::Center,
                        }
                    }
                }
            }

            // 2. Single-Row Sleek Telegram Folder Underline Tabs
            Border {
                Grid.row: 1,
                border_brush: ThemePalette::color(p.divider),
                border_thickness: (0.0, 0.0, 0.0, 1.0),
                padding: if touch_friendly { (10.0, 2.0, 10.0, 0.0) } else { (8.0, 2.0, 8.0, 0.0) },
                StackPanel {
                    orientation: Orientation::Horizontal,
                    spacing: 2.0,
                    for folder in visible_folders {
                        Button {
                            key: folder.id.0 as i64,
                            class: "fg-ghost",
                            min_height: if touch_friendly { 36.0 } else { 32.0 },
                            padding: if touch_friendly { (10.0, 4.0) } else { (8.0, 4.0) },
                            on_click: {
                                let fid = folder.id;
                                let cb = on_select_folder.clone();
                                move |_| (cb.0)(fid)
                            },
                            StackPanel {
                                spacing: 4.0,
                                horizontal_alignment: HorizontalAlignment::Center,
                                TextBlock {
                                    text: short_folder_label(&folder.name),
                                    foreground: if folder.id == active_folder {
                                        ThemePalette::color(p.accent_light)
                                    } else {
                                        ThemePalette::color(p.text_secondary)
                                    },
                                    font_size: if touch_friendly { 13.0 } else { 12.0 },
                                    font_weight: if folder.id == active_folder {
                                        FontWeight::SemiBold
                                    } else {
                                        FontWeight::Medium
                                    },
                                }
                                Border {
                                    height: 2.5,
                                    corner_radius: 1.5,
                                    background: if folder.id == active_folder {
                                        ThemePalette::color(p.accent)
                                    } else {
                                        ThemePalette::color(0x00000000)
                                    },
                                }
                            }
                        }
                    }
                }
            }

            // 3. Headerless, Borderless Virtualized Hierarchical TreeDataGrid
            Border {
                Grid.row: 2,
                background: ThemePalette::color(p.sidebar_bg),
                padding: (4.0, 4.0, 4.0, 4.0),
                if is_empty {
                    Border {
                        padding: (20.0, 32.0),
                        StackPanel {
                            spacing: 6.0,
                            horizontal_alignment: HorizontalAlignment::Center,
                            TextBlock {
                                text: "No chats here yet",
                                foreground: ThemePalette::color(p.text_primary),
                                font_weight: FontWeight::SemiBold,
                                font_size: 14.0,
                                horizontal_alignment: HorizontalAlignment::Center,
                            }
                            TextBlock {
                                text: "Your Telegram conversations appear here automatically.",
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
