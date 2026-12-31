//! Extensive `TreeDataGrid` #3: Modern full-width hierarchical **Chat Info, Shared Files,
//! PDFs, Code Snippets, Articles & Group Members** `TreeDataGrid`.
//! Tapping any PDF, Code Snippet, or Markdown Article opens it straight into its workbench!

use crate::avatar::AvatarBadge;
use crate::callbacks::{
    ChatSelectCallback, ContactSelectCallback, OpenArtifactCallback, OpenArtifactRequest,
};
use crate::icons::{vector_icon, ICON_FOLDER};
use ferrogram_core::{ArtifactKind, Attachment, Chat, SharedArtifact, UserId};
use ferrogram_theme::{Radius, ThemePalette, ThemePreset};
use ferroui_base::collections::FerroList;
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::media::{FontWeight, TextWrapping};
use ferroui_controls::{GridLength, GridUnitType};
use ferroui_controls_treedatagrid::{
    HierarchicalTreeDataGridSourceExtensions, TreeDataGridSourceRef, TreeDataGridTemplateColumn,
};
use ferroui_treedatagrid_core::{HierarchicalTreeDataGridSource, Models};
use ferroui_view::prelude::*;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub struct SharedNode {
    pub id: String,
    pub is_group: bool,
    pub badge: String,
    pub badge_color: u32,
    pub title: String,
    pub subtitle: String,
    pub timestamp: String,
    pub children: Vec<Rc<SharedNode>>,
}

impl SharedNode {
    fn child_models(&self) -> Option<Models<SharedNode>> {
        if self.children.is_empty() {
            None
        } else {
            Some(Rc::new(FerroList::from_items(self.children.clone())) as Models<SharedNode>)
        }
    }
}

/// Full-width hierarchical Chat Inspector & Shared Media `TreeDataGrid`.
#[component(rerender)]
pub fn SharedFilesTreeGrid(
    chat: Chat,
    artifacts: Vec<SharedArtifact>,
    theme: ThemePreset,
    on_open_artifact: OpenArtifactCallback,
    #[prop(default = None)] on_open_contact: Option<ContactSelectCallback>,
    #[prop(default = None)] on_jump_to_chat: Option<ChatSelectCallback>,
) -> Element {
    let p = theme.palette();
    let panel_width = use_signal(|| 0_i32);

    let measured_w = panel_width.get();
    let effective_w = if measured_w > 120 {
        measured_w as f64
    } else {
        340.0
    };
    let col_px = (effective_w - 8.0).max(200.0);
    let col_width = if measured_w > 120 {
        GridLength::from_pixels(col_px)
    } else {
        GridLength::new(1.0, GridUnitType::Star)
    };

    let categories: &[(&str, u32, ArtifactKind)] = &[
        ("PDF", 0xFFDC2626, ArtifactKind::Pdf),
        ("CODE", 0xFF2AABEE, ArtifactKind::Code),
        ("MD", 0xFF8B5CF6, ArtifactKind::Article),
        ("VOICE", 0xFF10B981, ArtifactKind::Voice),
        ("POLL", 0xFFF59E0B, ArtifactKind::Poll),
        ("PIN", 0xFF6366F1, ArtifactKind::Pinned),
    ];

    let mut roots: Vec<Rc<SharedNode>> = Vec::new();
    for &(badge, color, ref kind) in categories {
        let items: Vec<Rc<SharedNode>> = artifacts
            .iter()
            .filter(|a| &a.kind == kind)
            .map(|a| {
                Rc::new(SharedNode {
                    id: a.id.clone(),
                    is_group: false,
                    badge: badge.to_string(),
                    badge_color: color,
                    title: a.title.clone(),
                    subtitle: a.subtitle.clone(),
                    timestamp: a.timestamp.clone(),
                    children: vec![],
                })
            })
            .collect();
        if !items.is_empty() {
            roots.push(Rc::new(SharedNode {
                id: format!("cat-{badge}"),
                is_group: true,
                badge: format!("{}", items.len()),
                badge_color: color,
                title: kind.category_name().to_string(),
                subtitle: "Tap any item to open".to_string(),
                timestamp: String::new(),
                children: items,
            }));
        }
    }

    if !chat.members.is_empty() {
        let member_nodes: Vec<Rc<SharedNode>> = chat
            .members
            .iter()
            .map(|m| {
                Rc::new(SharedNode {
                    id: format!("member-{}", m.user_id.0),
                    is_group: false,
                    badge: m.role.label().to_uppercase(),
                    badge_color: m.avatar_color,
                    title: m.name.clone(),
                    subtitle: format!("{} · {}", m.username, m.presence.display_text()),
                    timestamp: String::new(),
                    children: vec![],
                })
            })
            .collect();
        roots.push(Rc::new(SharedNode {
            id: "cat-members".to_string(),
            is_group: true,
            badge: format!("{}", member_nodes.len()),
            badge_color: p.online_green,
            title: "Group Members".to_string(),
            subtitle: format!("{} online", chat.online_count),
            timestamp: String::new(),
            children: member_nodes,
        }));
    }

    let is_empty = roots.is_empty();
    let models = Rc::new(FerroList::from_items(roots)) as Models<SharedNode>;

    // Explicitly apply full-width column sizing directly on TreeDataGridTemplateColumn!
    let name_col = TreeDataGridTemplateColumn::new();
    name_col.set_width(col_width);
    name_col.set_cell_template(Some(template(move |row: SharedNode| {
        rsx! {
            Border {
                horizontal_alignment: HorizontalAlignment::Stretch,
                background: if row.is_group {
                    ThemePalette::color(p.surface_bg)
                } else {
                    ThemePalette::color(0x00000000)
                },
                corner_radius: if row.is_group { Radius::SURFACE } else { Radius::CONTROL },
                margin: (0.0, 2.0, 4.0, 2.0),
                padding: if row.is_group { (8.0, 7.0) } else { (8.0, 6.5) },
                Grid {
                    column_definitions: [auto(), star(1.0), auto()],
                    vertical_alignment: VerticalAlignment::Center,

                    Border {
                        Grid.column: 0,
                        background: ThemePalette::color(row.badge_color),
                        corner_radius: Radius::MICRO,
                        min_width: if row.is_group { 22.0 } else { 36.0 },
                        padding: (6.0, 2.0),
                        margin: (0.0, 0.0, 9.0, 0.0),
                        vertical_alignment: VerticalAlignment::Center,
                        TextBlock {
                            text: row.badge.clone(),
                            foreground: "White",
                            font_weight: FontWeight::Bold,
                            font_size: 9.5,
                            horizontal_alignment: HorizontalAlignment::Center,
                        }
                    }

                    Border {
                        Grid.column: 1,
                        clip_to_bounds: true,
                        vertical_alignment: VerticalAlignment::Center,
                        StackPanel {
                            spacing: 2.0,
                            TextBlock {
                                text: row.title.clone(),
                                foreground: ThemePalette::color(p.text_primary),
                                font_weight: if row.is_group { FontWeight::SemiBold } else { FontWeight::Medium },
                                font_size: if row.is_group { 13.0 } else { 12.5 },
                            }
                            if !row.subtitle.is_empty() {
                                TextBlock {
                                    text: row.subtitle.clone(),
                                    foreground: ThemePalette::color(p.text_tertiary),
                                    font_size: 11.0,
                                }
                            }
                        }
                    }

                    if !row.timestamp.is_empty() {
                        TextBlock {
                            Grid.column: 2,
                            margin: (8.0, 0.0, 2.0, 0.0),
                            text: row.timestamp.clone(),
                            foreground: ThemePalette::color(p.text_tertiary),
                            font_size: 10.5,
                            vertical_alignment: VerticalAlignment::Center,
                        }
                    }
                }
            }
        }
    })));

    let source = HierarchicalTreeDataGridSource::new(models).with_hierarchical_expander_column(
        Some(Rc::new("Shared Media, Docs & Members".to_string())),
        &name_col,
        |row: &Rc<SharedNode>| row.child_models(),
        |o| {
            o.width = col_width;
        },
    );
    source.expand_all();

    if let Some(sel) = source.row_selection() {
        let sel_ref = sel.clone();
        let messages = chat.messages.clone();
        let chat_id = chat.id;
        let cb = on_open_artifact.clone();
        let contact_cb = on_open_contact.clone();
        let jump_cb = on_jump_to_chat.clone();
        let _ = sel.add_selection_changed(Rc::new(move |_| {
            let Some(item) = sel_ref.base().selected_item() else {
                return;
            };
            if item.is_group {
                return;
            }
            // Clicking a group member opens a direct chat with them
            if let Some(raw_uid) = item.id.strip_prefix("member-") {
                if let Ok(uid) = raw_uid.parse::<u64>() {
                    if let Some(ref ccb) = contact_cb {
                        (ccb.0)(UserId(uid));
                    }
                }
                return;
            }
            for msg in &messages {
                if let Some(att) = &msg.attachment {
                    match att {
                        Attachment::CodeSnippet {
                            id,
                            filename,
                            language,
                            code,
                            ..
                        } if id == &item.id => {
                            (cb.0)(OpenArtifactRequest::Code {
                                id: id.clone(),
                                filename: filename.clone(),
                                language: language.clone(),
                                code: code.clone(),
                            });
                            return;
                        }
                        Attachment::PdfDocument {
                            id,
                            title,
                            filename,
                            bytes,
                            ..
                        } if id == &item.id => {
                            (cb.0)(OpenArtifactRequest::Pdf {
                                id: id.clone(),
                                title: title.clone(),
                                filename: filename.clone(),
                                bytes: Rc::new(bytes.clone()),
                            });
                            return;
                        }
                        Attachment::MarkdownArticle {
                            id,
                            title,
                            markdown,
                            ..
                        } if id == &item.id => {
                            (cb.0)(OpenArtifactRequest::Markdown {
                                id: id.clone(),
                                title: title.clone(),
                                markdown: markdown.clone(),
                            });
                            return;
                        }
                        _ => {}
                    }
                }
            }
            // Voice notes, polls, and pinned messages jump straight back to the conversation
            if let Some(ref jcb) = jump_cb {
                (jcb.0)(chat_id, None);
            }
        }));
    }

    let source_ref = TreeDataGridSourceRef::of::<SharedNode, _>(source);
    let total_artifacts = artifacts.len();

    rsx! {
        Grid {
            row_definitions: [auto(), star(1.0)],
            background: ThemePalette::color(p.sidebar_bg),

            // 1. Rich Telegram Chat Profile Summary Header Card
            Border {
                Grid.row: 0,
                padding: (12.0, 12.0),
                border_brush: ThemePalette::color(p.divider),
                border_thickness: (0.0, 0.0, 0.0, 1.0),
                StackPanel {
                    spacing: 9.0,
                    Grid {
                        column_definitions: [auto(), star(1.0), auto()],
                        vertical_alignment: VerticalAlignment::Center,
                        Border {
                            Grid.column: 0,
                            margin: (0.0, 0.0, 11.0, 0.0),
                            AvatarBadge {
                                initials: chat.initials.clone(),
                                color_hex: chat.avatar_color,
                                size: 42.0,
                                is_online: chat.online_count > 0,
                                has_story: chat.is_verified,
                                theme: theme,
                            }
                        }
                        Border {
                            Grid.column: 1,
                            clip_to_bounds: true,
                            vertical_alignment: VerticalAlignment::Center,
                            StackPanel {
                                spacing: 2.0,
                                StackPanel {
                                    orientation: Orientation::Horizontal,
                                    spacing: 5.0,
                                    vertical_alignment: VerticalAlignment::Center,
                                    TextBlock {
                                        text: chat.title.clone(),
                                        foreground: ThemePalette::color(p.text_primary),
                                        font_weight: FontWeight::SemiBold,
                                        font_size: 14.5,
                                    }
                                    if chat.is_verified {
                                        Border {
                                            width: 15.0,
                                            height: 15.0,
                                            corner_radius: 7.5,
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
                                }
                                TextBlock {
                                    text: if chat.member_count > 0 {
                                        format!("{} members · {} online", chat.member_count, chat.online_count)
                                    } else {
                                        chat.username.clone()
                                    },
                                    foreground: ThemePalette::color(p.accent_light),
                                    font_size: 11.5,
                                }
                            }
                        }
                        Border {
                            Grid.column: 2,
                            background: ThemePalette::color(p.accent_subtle),
                            corner_radius: Radius::MICRO,
                            padding: (8.0, 3.0),
                            vertical_alignment: VerticalAlignment::Center,
                            TextBlock {
                                text: format!("{total_artifacts} files"),
                                foreground: ThemePalette::color(p.accent_light),
                                font_size: 10.5,
                                font_weight: FontWeight::SemiBold,
                            }
                        }
                    }
                    if !chat.description.is_empty() {
                        TextBlock {
                            text: chat.description.clone(),
                            foreground: ThemePalette::color(p.text_secondary),
                            font_size: 12.0,
                            text_wrapping: TextWrapping::Wrap,
                        }
                    }
                }
            }

            // 2. Full-Width Borderless Hierarchical Shared Files & Members TreeDataGrid
            Border {
                Grid.row: 1,
                background: ThemePalette::color(p.sidebar_bg),
                padding: (2.0, 4.0, 4.0, 4.0),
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
                            { vector_icon(ICON_FOLDER, 32.0, p.text_tertiary) }
                            TextBlock {
                                text: "No shared files yet",
                                foreground: ThemePalette::color(p.text_primary),
                                font_weight: FontWeight::SemiBold,
                                font_size: 14.0,
                                horizontal_alignment: HorizontalAlignment::Center,
                            }
                            TextBlock {
                                text: "PDFs, code snippets, articles, and polls shared here will appear in this inspector.",
                                foreground: ThemePalette::color(p.text_secondary),
                                font_size: 12.0,
                                text_wrapping: TextWrapping::Wrap,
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
