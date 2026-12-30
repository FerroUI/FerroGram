//! Extensive `TreeDataGrid` #3: Hierarchical **Chat Inspector & Shared Files / PDFs / Code / Members**
//! TreeDataGrid — clicking any PDF, Code Snippet, or Markdown Article opens it straight into
//! its dedicated FerroDock workbench tab!

use crate::callbacks::{OpenArtifactCallback, OpenArtifactRequest};
use ferrogram_core::{ArtifactKind, Attachment, Chat, SharedArtifact};
use ferrogram_theme::{ThemePalette, ThemePreset};
use ferroui_base::collections::FerroList;
use ferroui_base::layout::{Orientation, VerticalAlignment};
use ferroui_base::media::FontWeight;
use ferroui_controls::{GridLength, GridUnitType};
use ferroui_controls_treedatagrid::{
    HierarchicalTreeDataGridSourceExtensions, TreeDataGridSourceExtensions, TreeDataGridSourceRef,
    TreeDataGridTemplateColumn,
};
use ferroui_treedatagrid_core::{Accessor, HierarchicalTreeDataGridSource, Models};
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

/// Hierarchical Chat Info, Shared Files, Code Snippets, PDFs, Markdown Articles & Members TreeDataGrid.
#[component(rerender)]
pub fn SharedFilesTreeGrid(
    chat: Chat,
    artifacts: Vec<SharedArtifact>,
    theme: ThemePreset,
    on_open_artifact: OpenArtifactCallback,
) -> Element {
    let p = theme.palette();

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
                subtitle: "Click item to open in FerroDock".to_string(),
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

    let models = Rc::new(FerroList::from_items(roots)) as Models<SharedNode>;
    let name_col = TreeDataGridTemplateColumn::new();
    name_col.set_cell_template(Some(template(move |row: SharedNode| {
        rsx! {
            StackPanel {
                orientation: Orientation::Horizontal,
                spacing: 7.0,
                margin: (2.0, 4.0),
                vertical_alignment: VerticalAlignment::Center,
                Border {
                    background: ThemePalette::color(row.badge_color),
                    corner_radius: 4.0,
                    padding: (5.0, 1.0),
                    vertical_alignment: VerticalAlignment::Center,
                    TextBlock {
                        text: row.badge.clone(),
                        foreground: "White",
                        font_weight: FontWeight::Bold,
                        font_size: 9.5,
                    }
                }
                StackPanel {
                    spacing: 1.0,
                    TextBlock {
                        text: row.title.clone(),
                        foreground: ThemePalette::color(p.text_primary),
                        font_weight: if row.is_group { FontWeight::SemiBold } else { FontWeight::Normal },
                        font_size: 12.0,
                    }
                    if !row.subtitle.is_empty() {
                        TextBlock {
                            text: row.subtitle.clone(),
                            foreground: ThemePalette::color(p.text_tertiary),
                            font_size: 10.5,
                        }
                    }
                }
            }
        }
    })));

    let source = HierarchicalTreeDataGridSource::new(models)
        .with_hierarchical_expander_column(
            Some(Rc::new("Shared Media, Docs & Members".to_string())),
            &name_col,
            |row: &Rc<SharedNode>| row.child_models(),
            |o| {
                o.width = GridLength::new(1.0, GridUnitType::Star);
            },
        )
        .with_text_column(
            Some(Rc::new("Time".to_string())),
            Accessor::member("Time", |r: &Rc<SharedNode>| r.timestamp.clone()),
            |o| {
                o.width = GridLength::from_pixels(54.0);
            },
        );
    source.expand_all();

    if let Some(sel) = source.row_selection() {
        let sel_ref = sel.clone();
        let messages = chat.messages.clone();
        let cb = on_open_artifact.clone();
        let _ = sel.add_selection_changed(Rc::new(move |_| {
            let Some(item) = sel_ref.base().selected_item() else {
                return;
            };
            if item.is_group {
                return;
            }
            for msg in &messages {
                if let Some(att) = &msg.attachment {
                    match att {
                        Attachment::CodeSnippet { id, filename, language, code, .. }
                            if id == &item.id =>
                        {
                            (cb.0)(OpenArtifactRequest::Code {
                                id: id.clone(),
                                filename: filename.clone(),
                                language: language.clone(),
                                code: code.clone(),
                            });
                            return;
                        }
                        Attachment::PdfDocument { id, title, filename, bytes, .. }
                            if id == &item.id =>
                        {
                            (cb.0)(OpenArtifactRequest::Pdf {
                                id: id.clone(),
                                title: title.clone(),
                                filename: filename.clone(),
                                bytes: Rc::new(bytes.clone()),
                            });
                            return;
                        }
                        Attachment::MarkdownArticle { id, title, markdown, .. }
                            if id == &item.id =>
                        {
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
        }));
    }

    let source_ref = TreeDataGridSourceRef::of::<SharedNode, _>(source);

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
                    spacing: 3.0,
                    TextBlock {
                        text: format!("INSPECTOR · {}", chat.title),
                        foreground: ThemePalette::color(p.accent_light),
                        font_weight: FontWeight::Bold,
                        font_size: 10.5,
                    }
                    TextBlock {
                        text: chat.description.clone(),
                        foreground: ThemePalette::color(p.text_secondary),
                        font_size: 11.5,
                    }
                }
            }
            Border {
                Grid.row: 1,
                TreeDataGrid {
                    source: source_ref,
                    can_user_resize_columns: true,
                    can_user_sort_columns: false,
                }
            }
        }
    }
}
