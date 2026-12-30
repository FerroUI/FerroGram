//! Extensive `TreeDataGrid` #2: Sortable Telegram **Contacts & Directory** TreeDataGrid.

use crate::avatar::AvatarBadge;
use crate::callbacks::ContactSelectCallback;
use ferrogram_core::{User, UserId};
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
pub struct ContactRow {
    pub user_id: UserId,
    pub full_name: String,
    pub handle: String,
    pub presence_text: String,
    pub is_online: bool,
    pub is_verified: bool,
    pub is_bot: bool,
    pub initials: String,
    pub avatar_color: u32,
    pub mutual_groups: u32,
}

impl ContactRow {
    fn from_user(u: &User) -> Rc<Self> {
        Rc::new(Self {
            user_id: u.id,
            full_name: u.full_name(),
            handle: format!("@{}", u.username),
            presence_text: u.presence.display_text(),
            is_online: u.presence.is_online(),
            is_verified: u.is_verified,
            is_bot: u.is_bot,
            initials: u.initials.clone(),
            avatar_color: u.avatar_color,
            mutual_groups: u.mutual_groups,
        })
    }
}

/// Sortable, searchable Telegram Contacts `TreeDataGrid` panel.
#[component(rerender)]
pub fn ContactsTreeGrid(
    users: Vec<User>,
    theme: ThemePreset,
    on_open_contact: ContactSelectCallback,
) -> Element {
    let p = theme.palette();
    let filter = use_signal(String::new);
    let q = filter.get().trim().to_ascii_lowercase();

    let rows: Vec<Rc<ContactRow>> = users
        .iter()
        .filter(|u| {
            q.is_empty()
                || u.full_name().to_ascii_lowercase().contains(&q)
                || u.username.to_ascii_lowercase().contains(&q)
                || u.bio.to_ascii_lowercase().contains(&q)
        })
        .map(ContactRow::from_user)
        .collect();

    let models = Rc::new(FerroList::from_items(rows)) as Models<ContactRow>;

    let peer_tpl = template(move |row: ContactRow| {
        rsx! {
            StackPanel {
                orientation: Orientation::Horizontal,
                spacing: 8.0,
                margin: (4.0, 4.0),
                vertical_alignment: VerticalAlignment::Center,
                AvatarBadge {
                    initials: row.initials.clone(),
                    color_hex: row.avatar_color,
                    size: 28.0,
                    is_online: row.is_online,
                    has_story: row.is_verified,
                    theme: theme,
                }
                StackPanel {
                    spacing: 1.0,
                    TextBlock {
                        text: format!("{}{}", row.full_name, if row.is_bot { " [BOT]" } else { "" }),
                        foreground: ThemePalette::color(p.text_primary),
                        font_weight: FontWeight::SemiBold,
                        font_size: 12.5,
                    }
                    TextBlock {
                        text: row.presence_text.clone(),
                        foreground: if row.is_online {
                            ThemePalette::color(p.online_green)
                        } else {
                            ThemePalette::color(p.text_tertiary)
                        },
                        font_size: 10.5,
                    }
                }
            }
        }
    });

    let source = FlatTreeDataGridSource::new(models)
        .with_template_column(Some(Rc::new("Contact".to_string())), peer_tpl, None, |o| {
            o.width = GridLength::new(1.5, GridUnitType::Star);
        })
        .with_text_column(
            Some(Rc::new("Handle".to_string())),
            Accessor::member("Handle", |r: &Rc<ContactRow>| r.handle.clone()),
            |o| {
                o.width = GridLength::new(1.0, GridUnitType::Star);
            },
        )
        .with_text_column(
            Some(Rc::new("Shared".to_string())),
            Accessor::member("Shared", |r: &Rc<ContactRow>| r.mutual_groups),
            |o| {
                o.width = GridLength::from_pixels(58.0);
            },
        );

    if let Some(sel) = source.row_selection() {
        let sel_ref = sel.clone();
        let cb = on_open_contact.clone();
        let _ = sel.add_selection_changed(Rc::new(move |_| {
            if let Some(item) = sel_ref.base().selected_item() {
                (cb.0)(item.user_id);
            }
        }));
    }

    let source_ref = TreeDataGridSourceRef::of::<ContactRow, _>(source);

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
                    TextBlock {
                        text: "CONTACTS DIRECTORY (CLICK TO MESSAGE)",
                        foreground: ThemePalette::color(p.text_tertiary),
                        font_weight: FontWeight::Bold,
                        font_size: 10.0,
                    }
                    TextBox {
                        class: "fg-input",
                        placeholder_text: "Search contacts or @username...",
                        text: filter.two_way(),
                        font_size: 12.0,
                        padding: (8.0, 5.0),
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
