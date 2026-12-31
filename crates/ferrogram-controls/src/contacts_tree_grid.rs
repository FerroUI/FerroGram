//! Extensive `TreeDataGrid` #2: Modern full-width Telegram **Contacts Directory**
//! backed by `FlatTreeDataGridSource`, live container-width sizing, sleek pill search,
//! lush gradient avatars, verified & bot pills, and tap-to-message integration.

use crate::avatar::AvatarBadge;
use crate::callbacks::ContactSelectCallback;
use crate::icons::{vector_icon, ICON_CLOSE, ICON_CONTACTS, ICON_SEARCH};
use ferrogram_core::{User, UserId};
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
pub struct ContactRow {
    pub user_id: UserId,
    pub full_name: String,
    pub handle: String,
    pub bio: String,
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
            bio: u.bio.clone(),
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

fn truncate_chars(s: &str, max_chars: usize) -> String {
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

/// Full-width, searchable, responsive Telegram Contacts `TreeDataGrid` panel.
#[component(rerender)]
pub fn ContactsTreeGrid(
    users: Vec<User>,
    theme: ThemePreset,
    on_open_contact: ContactSelectCallback,
) -> Element {
    let p = theme.palette();
    let filter = use_signal(String::new);
    let panel_width = use_signal(|| 0_i32);

    let filter_raw = filter.get();
    let q = filter_raw.trim().to_ascii_lowercase();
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

    let total_count = rows.len();
    let online_count = rows.iter().filter(|r| r.is_online).count();
    let is_empty = rows.is_empty();

    let measured_w = panel_width.get();
    let effective_w = if measured_w > 120 {
        measured_w as f64
    } else {
        360.0
    };
    let is_wide = effective_w >= 580.0;
    let is_compact = effective_w < 360.0;

    // Exact full-width pixel sizing guarantees 100% horizontal fill across Mobile (390/430px),
    // Desktop Sidebar (~340px), Tablet (844px), and Full-Width Desktop (1390px)!
    let col_px = (effective_w - 14.0).max(200.0);
    let col_width = if measured_w > 120 {
        GridLength::from_pixels(col_px)
    } else {
        GridLength::new(1.0, GridUnitType::Star)
    };
    let bio_limit = ((effective_w - 300.0).max(120.0) / 7.2) as usize;

    let models = Rc::new(FerroList::from_items(rows)) as Models<ContactRow>;
    let contact_tpl = template(move |row: ContactRow| {
        let avatar_size = if is_compact { 38.0 } else { 44.0 };
        let subtitle_text = if is_wide && !row.bio.is_empty() {
            format!("{} · {}", row.presence_text, truncate_chars(&row.bio, bio_limit.clamp(20, 72)))
        } else {
            row.presence_text.clone()
        };
        let groups_label = match row.mutual_groups {
            0 => String::new(),
            1 => "1 group".to_string(),
            n => format!("{n} groups"),
        };

        rsx! {
            Border {
                horizontal_alignment: HorizontalAlignment::Stretch,
                background: ThemePalette::color(0x00000000),
                border_brush: ThemePalette::color(p.divider),
                border_thickness: (0.0, 0.0, 0.0, 1.0),
                padding: if is_wide { (14.0, 10.0) } else { (10.0, 9.0) },
                Grid {
                    column_definitions: [auto(), star(1.0), auto()],
                    vertical_alignment: VerticalAlignment::Center,

                    // Left: Gradient Telegram Avatar with online dot & verified ring
                    Border {
                        Grid.column: 0,
                        margin: (0.0, 0.0, 12.0, 0.0),
                        vertical_alignment: VerticalAlignment::Center,
                        AvatarBadge {
                            initials: row.initials.clone(),
                            color_hex: row.avatar_color,
                            size: avatar_size,
                            is_online: row.is_online,
                            has_story: row.is_verified,
                            theme: theme,
                        }
                    }

                    // Center: Name + Verified/Bot Badges + Presence/Bio
                    Border {
                        Grid.column: 1,
                        clip_to_bounds: true,
                        vertical_alignment: VerticalAlignment::Center,
                        StackPanel {
                            spacing: 3.0,
                            vertical_alignment: VerticalAlignment::Center,
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 6.0,
                                vertical_alignment: VerticalAlignment::Center,
                                TextBlock {
                                    text: row.full_name.clone(),
                                    foreground: ThemePalette::color(p.text_primary),
                                    font_weight: FontWeight::SemiBold,
                                    font_size: if is_compact { 13.5 } else { 14.5 },
                                }
                                if row.is_verified {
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
                                            font_size: 9.0,
                                            horizontal_alignment: HorizontalAlignment::Center,
                                            vertical_alignment: VerticalAlignment::Center,
                                        }
                                    }
                                }
                                if row.is_bot {
                                    Border {
                                        background: ThemePalette::color(p.accent_subtle),
                                        corner_radius: Radius::MICRO,
                                        padding: (6.0, 1.5),
                                        vertical_alignment: VerticalAlignment::Center,
                                        TextBlock {
                                            text: "BOT",
                                            foreground: ThemePalette::color(p.accent_light),
                                            font_weight: FontWeight::Bold,
                                            font_size: 9.5,
                                        }
                                    }
                                }
                            }
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 5.0,
                                vertical_alignment: VerticalAlignment::Center,
                                if row.is_online {
                                    Border {
                                        width: 7.0,
                                        height: 7.0,
                                        corner_radius: 3.5,
                                        background: ThemePalette::color(p.online_green),
                                        vertical_alignment: VerticalAlignment::Center,
                                    }
                                }
                                TextBlock {
                                    text: subtitle_text,
                                    foreground: if row.is_online {
                                        ThemePalette::color(p.online_green)
                                    } else {
                                        ThemePalette::color(p.text_secondary)
                                    },
                                    font_size: if is_compact { 11.5 } else { 12.0 },
                                }
                            }
                        }
                    }

                    // Right: @username handle + mutual groups tag
                    StackPanel {
                        Grid.column: 2,
                        spacing: 4.0,
                        margin: (10.0, 0.0, 2.0, 0.0),
                        horizontal_alignment: HorizontalAlignment::Right,
                        vertical_alignment: VerticalAlignment::Center,
                        TextBlock {
                            text: row.handle.clone(),
                            foreground: ThemePalette::color(p.accent_light),
                            font_size: if is_compact { 11.0 } else { 12.0 },
                            font_weight: FontWeight::Medium,
                            horizontal_alignment: HorizontalAlignment::Right,
                        }
                        if !groups_label.is_empty() {
                            Border {
                                background: ThemePalette::color(p.card_bg),
                                corner_radius: Radius::MICRO,
                                padding: (6.0, 2.0),
                                horizontal_alignment: HorizontalAlignment::Right,
                                TextBlock {
                                    text: groups_label,
                                    foreground: ThemePalette::color(p.text_tertiary),
                                    font_size: 10.0,
                                    font_weight: FontWeight::Medium,
                                }
                            }
                        }
                    }
                }
            }
        }
    });

    let source = FlatTreeDataGridSource::new(models).with_template_column(
        Some(Rc::new("Contacts".to_string())),
        contact_tpl,
        None,
        |o| {
            o.width = col_width;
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

            // 1. Crisp WinUI 3 Search Input & Live Online Counter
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
                            column_definitions: [auto(), star(1.0), auto()],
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
                                placeholder_text: "Search contacts or @username",
                                text: filter.two_way(),
                                font_size: 13.5,
                                padding: (0.0, 6.0),
                                vertical_alignment: VerticalAlignment::Center,
                            }
                            if !filter_raw.is_empty() {
                                Button {
                                    Grid.column: 2,
                                    class: "fg-ghost",
                                    min_width: 26.0,
                                    min_height: 26.0,
                                    padding: (4.0, 3.0),
                                    vertical_alignment: VerticalAlignment::Center,
                                    on_click: move |_| filter.set(String::new()),
                                    { vector_icon(ICON_CLOSE, 13.0, p.text_tertiary) }
                                }
                            }
                        }
                    }
                    Grid {
                        column_definitions: [star(1.0), auto()],
                        StackPanel {
                            Grid.column: 0,
                            orientation: Orientation::Horizontal,
                            spacing: 6.0,
                            vertical_alignment: VerticalAlignment::Center,
                            Border {
                                width: 7.0,
                                height: 7.0,
                                corner_radius: 3.5,
                                background: ThemePalette::color(p.online_green),
                                vertical_alignment: VerticalAlignment::Center,
                            }
                            TextBlock {
                                text: format!("{total_count} contacts · {online_count} online"),
                                foreground: ThemePalette::color(p.text_secondary),
                                font_size: 11.5,
                                font_weight: FontWeight::Medium,
                            }
                        }
                        TextBlock {
                            Grid.column: 1,
                            text: "Tap to chat",
                            foreground: ThemePalette::color(p.text_tertiary),
                            font_size: 11.0,
                            vertical_alignment: VerticalAlignment::Center,
                        }
                    }
                }
            }

            // 2. Full-Width Borderless Virtualized Contacts TreeDataGrid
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
                            { vector_icon(ICON_CONTACTS, 32.0, p.text_tertiary) }
                            TextBlock {
                                text: "No matching contacts",
                                foreground: ThemePalette::color(p.text_primary),
                                font_weight: FontWeight::SemiBold,
                                font_size: 14.0,
                                horizontal_alignment: HorizontalAlignment::Center,
                            }
                            TextBlock {
                                text: "Try searching by display name or @handle.",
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
