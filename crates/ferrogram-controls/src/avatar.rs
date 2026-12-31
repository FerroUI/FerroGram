//! Reusable Telegram × WinUI 3 Avatar badge control with lush dual-stop diagonal ProGPU
//! gradients (matching Telegram macOS/iOS peer avatars), optional story ring, and presence dot.

use ferrogram_theme::{ThemePalette, ThemePreset};
use ferroui_base::layout::{HorizontalAlignment, VerticalAlignment};
use ferroui_base::media::FontWeight;
use ferroui_view::prelude::*;

/// Computes a luminous top-left highlight & deeper bottom-right stop from a base ARGB peer color
/// so every Telegram avatar feels tactile and modern instead of flat.
fn avatar_gradient_stops(color_hex: u32) -> (u32, u32) {
    let r = ((color_hex >> 16) & 0xFF) as f32;
    let g = ((color_hex >> 8) & 0xFF) as f32;
    let b = (color_hex & 0xFF) as f32;

    let lr = (r + (255.0 - r) * 0.28).min(255.0) as u32;
    let lg = (g + (255.0 - g) * 0.24).min(255.0) as u32;
    let lb = (b + (255.0 - b) * 0.30).min(255.0) as u32;

    let dr = (r * 0.78) as u32;
    let dg = (g * 0.74) as u32;
    let db = (b * 0.88).min(255.0) as u32;

    (
        0xFF000000 | (lr << 16) | (lg << 8) | lb,
        0xFF000000 | (dr << 16) | (dg << 8) | db,
    )
}

/// Circular Telegram avatar control with luminous diagonal gradient, optional story halo,
/// and online presence dot.
#[component(rerender)]
pub fn AvatarBadge(
    initials: String,
    color_hex: u32,
    #[prop(default = 40.0)] size: f64,
    #[prop(default = false)] is_online: bool,
    #[prop(default = false)] has_story: bool,
    theme: ThemePreset,
) -> Element {
    let p = theme.palette();
    let radius = size / 2.0;
    let font_size = (size * 0.36).clamp(9.5, 22.0);
    let ring_pad = if has_story { 2.0 } else { 0.0 };
    let total = size + ring_pad * 2.0;
    let dot_size = (size * 0.28).clamp(9.0, 13.0);

    let (top_col, bot_col) = avatar_gradient_stops(color_hex);
    let grad = linear_gradient(&[
        (0.0, ThemePalette::color(top_col)),
        (1.0, ThemePalette::color(bot_col)),
    ]);

    rsx! {
        Grid {
            width: total,
            height: total,
            vertical_alignment: VerticalAlignment::Center,

            // Optional Telegram story halo ring
            Border {
                width: total,
                height: total,
                corner_radius: total / 2.0,
                border_brush: if has_story {
                    ThemePalette::color(p.accent_light)
                } else {
                    ThemePalette::color(0x00000000)
                },
                border_thickness: if has_story { 1.6 } else { 0.0 },
                padding: ring_pad,

                Border {
                    width: size,
                    height: size,
                    corner_radius: radius,
                    background: grad,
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

            // Crisp online presence dot
            if is_online {
                Border {
                    width: dot_size,
                    height: dot_size,
                    corner_radius: dot_size / 2.0,
                    background: ThemePalette::color(p.online_green),
                    border_brush: ThemePalette::color(p.sidebar_bg),
                    border_thickness: 2.0,
                    horizontal_alignment: HorizontalAlignment::Right,
                    vertical_alignment: VerticalAlignment::Bottom,
                }
            }
        }
    }
}
