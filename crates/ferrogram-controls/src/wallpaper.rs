//! Bespoke ProGPU atmospheric Telegram wallpaper control (`ChatWallpaperControl`).
//!
//! Renders layered multi-stop linear & radial aurora gradients plus delicate, GPU-accelerated
//! translucent Telegram vector motifs (paper planes, chat bubbles, stars, code chevrons)
//! natively via `DrawingContext` — pre-parsed once for ultra-fast rendering on desktop & WebGPU!

use crate::icons::{parse_geom, ICON_CHATS, ICON_CODE, ICON_STAR, ICON_TELEGRAM};
use ferrogram_theme::{ThemePalette, ThemePreset};
use ferroui_base::input::InputElementImpl;
use ferroui_base::interactivity::InteractiveImpl;
use ferroui_base::layout::LayoutableImpl;
use ferroui_base::media::immutable::{
    ImmutableGradientStop, ImmutableLinearGradientBrush, ImmutableRadialGradientBrush,
    ImmutableSolidColorBrush,
};
use ferroui_base::media::{Color, DrawingContext, Geometry, GradientSpreadMethod, IBrush};
use ferroui_base::{
    ferro_class, ferro_class_info, ferro_impl_classes, instantiate, FerroObjectImpl, Matrix, Rect,
    Ref, RelativePoint, RelativeScalar, RelativeUnit, Size, StyledElementImpl, VisualImpl,
};
use ferroui_controls::{Control, ControlImpl};
use ferroui_view::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

/// Visual mode for the ProGPU atmospheric wallpaper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallpaperVariant {
    /// Authentic Telegram chat thread backdrop: layered aurora tint + subtle tiled vector motifs.
    ChatPattern,
    /// Serene ambient Login backdrop: radial aurora glow with sparse floating Telegram accents.
    LoginAmbient,
}

/// Custom ProGPU-drawn Telegram atmospheric wallpaper (`ferro_class!`).
#[repr(C)]
pub struct ChatWallpaperControl {
    base: Control,
    top_color: Cell<u32>,
    bottom_color: Cell<u32>,
    glow_a: Cell<u32>,
    glow_b: Cell<u32>,
    motif_color: Cell<u32>,
    is_login_ambient: Cell<bool>,
    // Pre-parsed once at construction so render() never re-parses SVG paths!
    cached_motifs: [Option<Ref<Geometry>>; 4],
}

ferro_class!(ChatWallpaperControl: Control);
ferro_class_info!(ChatWallpaperControl { new: ChatWallpaperControl::new });
ferro_impl_classes!(
    ChatWallpaperControl: FerroObjectImpl,
    StyledElementImpl,
    InteractiveImpl,
    InputElementImpl,
    ControlImpl
);

impl LayoutableImpl for ChatWallpaperControl {
    fn measure_override(_this: &Self, available_size: Size) -> Size {
        let w = if available_size.width.is_finite() {
            available_size.width
        } else {
            0.0
        };
        let h = if available_size.height.is_finite() {
            available_size.height
        } else {
            0.0
        };
        Size::new(w, h)
    }
}

impl VisualImpl for ChatWallpaperControl {
    fn render(this: &Self, context: &mut DrawingContext) {
        let sz = this.bounds().size();
        if sz.width < 2.0 || sz.height < 2.0 {
            return;
        }
        let full = Rect::new(0.0, 0.0, sz.width, sz.height);
        let clip_state = context.push_clip(full);

        // 1. Smooth diagonal base gradient
        let base_stops = [
            ImmutableGradientStop::new(0.0, ThemePalette::color(this.top_color.get())),
            ImmutableGradientStop::new(1.0, ThemePalette::color(this.bottom_color.get())),
        ];
        let base_brush: Rc<dyn IBrush> = Rc::new(ImmutableLinearGradientBrush::new(
            &base_stops,
            1.0,
            None,
            None,
            GradientSpreadMethod::Pad,
            Some(RelativePoint::new(0.15, 0.0, RelativeUnit::Relative)),
            Some(RelativePoint::new(0.85, 1.0, RelativeUnit::Relative)),
            None,
        ));
        context.fill_rectangle(&base_brush, full, 0.0);

        let login_mode = this.is_login_ambient.get();

        // 2. Soft radial aurora glows
        let glow_a_argb = this.glow_a.get();
        if (glow_a_argb >> 24) > 0 {
            let ga_stops = [
                ImmutableGradientStop::new(0.0, ThemePalette::color(glow_a_argb)),
                ImmutableGradientStop::new(1.0, Color::from_argb(0, 0, 0, 0)),
            ];
            let ga_center = if login_mode {
                RelativePoint::new(0.50, 0.16, RelativeUnit::Relative)
            } else {
                RelativePoint::new(0.18, 0.18, RelativeUnit::Relative)
            };
            let ga_brush: Rc<dyn IBrush> = Rc::new(ImmutableRadialGradientBrush::new(
                &ga_stops,
                1.0,
                None,
                None,
                GradientSpreadMethod::Pad,
                Some(ga_center),
                Some(ga_center),
                Some(RelativeScalar::new(0.55, RelativeUnit::Relative)),
                Some(RelativeScalar::new(0.55, RelativeUnit::Relative)),
                None,
            ));
            context.fill_rectangle(&ga_brush, full, 0.0);
        }

        let glow_b_argb = this.glow_b.get();
        if (glow_b_argb >> 24) > 0 {
            let gb_stops = [
                ImmutableGradientStop::new(0.0, ThemePalette::color(glow_b_argb)),
                ImmutableGradientStop::new(1.0, Color::from_argb(0, 0, 0, 0)),
            ];
            let gb_center = if login_mode {
                RelativePoint::new(0.82, 0.84, RelativeUnit::Relative)
            } else {
                RelativePoint::new(0.86, 0.80, RelativeUnit::Relative)
            };
            let gb_brush: Rc<dyn IBrush> = Rc::new(ImmutableRadialGradientBrush::new(
                &gb_stops,
                1.0,
                None,
                None,
                GradientSpreadMethod::Pad,
                Some(gb_center),
                Some(gb_center),
                Some(RelativeScalar::new(0.52, RelativeUnit::Relative)),
                Some(RelativeScalar::new(0.52, RelativeUnit::Relative)),
                None,
            ));
            context.fill_rectangle(&gb_brush, full, 0.0);
        }

        // 3. Delicate airy translucent Telegram vector motifs (cached geometries, fast GPU batch)
        let motif_argb = this.motif_color.get();
        if (motif_argb >> 24) > 0 {
            let motif_brush: Rc<dyn IBrush> =
                Rc::new(ImmutableSolidColorBrush::new(ThemePalette::color(motif_argb)));

            let cell_x = if login_mode { 220.0 } else { 180.0 };
            let cell_y = if login_mode { 195.0 } else { 155.0 };
            let cols = ((sz.width / cell_x).ceil() as usize + 1).min(10);
            let rows = ((sz.height / cell_y).ceil() as usize + 1).min(8);

            for r in 0..rows {
                for c in 0..cols {
                    if login_mode && (r + c) % 2 == 1 {
                        continue;
                    }
                    let idx = (r * 3 + c) % 4;
                    let Some(geom) = &this.cached_motifs[idx] else {
                        continue;
                    };
                    let stagger = if r % 2 == 1 { cell_x * 0.5 } else { 0.0 };
                    let x = (c as f64) * cell_x + stagger + 24.0;
                    let y = (r as f64) * cell_y + (((c * 17 + r * 31) % 23) as f64) + 18.0;
                    if x > sz.width + 20.0 || y > sz.height + 20.0 {
                        continue;
                    }
                    let angle_deg = match (r + c * 2) % 5 {
                        0 => -16.0_f64,
                        1 => 14.0,
                        2 => -8.0,
                        3 => 20.0,
                        _ => 6.0,
                    };
                    let scale = if login_mode { 0.96 } else { 0.90 };
                    let rad = angle_deg.to_radians();
                    let cos = rad.cos() * scale;
                    let sin = rad.sin() * scale;
                    let m = Matrix::new(cos, sin, -sin, cos, x, y);
                    let xf = context.push_transform(m);
                    context.draw_geometry(Some(&motif_brush), None, geom);
                    context.pop(xf);
                }
            }
        }

        context.pop(clip_state);
    }
}

impl ChatWallpaperControl {
    pub fn construct() -> Self {
        Self {
            base: Control::construct(),
            top_color: Cell::new(0xFF0B1220),
            bottom_color: Cell::new(0xFF111D30),
            glow_a: Cell::new(0x2C2AABEE),
            glow_b: Cell::new(0x226366F1),
            motif_color: Cell::new(0x0E93C5FD),
            is_login_ambient: Cell::new(false),
            cached_motifs: [
                parse_geom(ICON_TELEGRAM),
                parse_geom(ICON_CHATS),
                parse_geom(ICON_STAR),
                parse_geom(ICON_CODE),
            ],
        }
    }

    pub fn new() -> Ref<Self> {
        instantiate(Self::construct())
    }

    pub fn apply_palette(&self, p: ThemePalette, variant: WallpaperVariant) {
        let is_login = variant == WallpaperVariant::LoginAmbient;
        let changed = self.top_color.get() != p.wallpaper_top
            || self.bottom_color.get() != p.wallpaper_bottom
            || self.glow_a.get() != p.wallpaper_glow_a
            || self.glow_b.get() != p.wallpaper_glow_b
            || self.motif_color.get() != p.wallpaper_motif
            || self.is_login_ambient.get() != is_login;
        if changed {
            self.top_color.set(p.wallpaper_top);
            self.bottom_color.set(p.wallpaper_bottom);
            self.glow_a.set(p.wallpaper_glow_a);
            self.glow_b.set(p.wallpaper_glow_b);
            self.motif_color.set(p.wallpaper_motif);
            self.is_login_ambient.set(is_login);
            self.invalidate_visual();
        }
    }
}

/// Declarative ProGPU atmospheric Telegram wallpaper component.
#[component(rerender)]
pub fn ChatWallpaper(theme: ThemePreset, variant: WallpaperVariant) -> Element {
    let p = theme.palette();
    let ctrl = use_hook(|| {
        let c = ChatWallpaperControl::new();
        c.set_is_hit_test_visible(false);
        c
    });
    ctrl.apply_palette(p, variant);
    Element::Existing(ctrl.upcast())
}
