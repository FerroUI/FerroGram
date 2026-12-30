//! Reusable WinUI 3 Telegram Avatar badge control with initials, optional story ring,
//! online presence indicator dot, and verified/bot accents.

use ferrogram_theme::{ThemePalette, ThemePreset};
use ferroui_base::layout::{HorizontalAlignment, VerticalAlignment};
use ferroui_base::media::FontWeight;
use ferroui_view::prelude::*;

/// Circular Telegram avatar control with initials, optional story halo, and online presence dot.
#[component(rerender)]
pub fn AvatarBadge(
    initials: String,
    color_hex: u32,
    #[prop(default = 38.0)] size: f64,
    #[prop(default = false)] is_online: bool,
    #[prop(default = false)] has_story: bool,
    theme: ThemePreset,
) -> Element {
    let p = theme.palette();
    let radius = size / 2.0;
    let font_size = (size * 0.37).clamp(9.5, 22.0);
    let ring_pad = if has_story { 2.0 } else { 0.0 };
    let total = size + ring_pad * 2.0;
    let dot_size = (size * 0.28).clamp(8.0, 13.0);

    rsx! {
        Grid {
            width: total,
            height: total,
            vertical_alignment: VerticalAlignment::Center,

            // Story halo border (if peer has active story)
            Border {
                width: total,
                height: total,
                corner_radius: total / 2.0,
                border_brush: if has_story {
                    ThemePalette::color(p.accent_light)
                } else {
                    ThemePalette::color(0x00000000)
                },
                border_thickness: if has_story { 1.8 } else { 0.0 },
                padding: ring_pad,

                Border {
                    width: size,
                    height: size,
                    corner_radius: radius,
                    background: ThemePalette::color(color_hex),
                    TextBlock {
                        text: initials,
                        foreground: "White",
                        font_weight: FontWeight::SemiBold,
                        font_size: font_size,
                        horizontal_alignment: HorizontalAlignment::Center,
                        vertical_alignment: VerticalAlignment::Center,
                    }
                }
            }

            // Online green presence indicator dot
            if is_online {
                Border {
                    width: dot_size,
                    height: dot_size,
                    corner_radius: dot_size / 2.0,
                    background: ThemePalette::color(p.online_green),
                    border_brush: ThemePalette::color(p.sidebar_bg),
                    border_thickness: 1.8,
                    horizontal_alignment: HorizontalAlignment::Right,
                    vertical_alignment: VerticalAlignment::Bottom,
                }
            }
        }
    }
}
