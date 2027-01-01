//! The background of a chat: a gradient, two soft lights and a pattern of small icons.

use crate::icons;
use ferrogram_theme::{Palette, Theme};
use ferroui_base::input::InputElementImpl;
use ferroui_base::interactivity::InteractiveImpl;
use ferroui_base::layout::LayoutableImpl;
use ferroui_base::media::immutable::{
    ImmutableGradientStop, ImmutableLinearGradientBrush, ImmutableRadialGradientBrush,
    ImmutableSolidColorBrush,
};
use ferroui_base::media::{DrawingContext, GradientSpreadMethod, IBrush};
use ferroui_base::{
    ferro_class, ferro_class_info, ferro_impl_classes, instantiate, FerroObjectImpl, Matrix, Rect,
    Ref, RelativePoint, RelativeScalar, RelativeUnit, Size, StyledElementImpl, VisualImpl,
};
use ferroui_controls::{Control, ControlImpl};
use ferroui_view::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

/// Custom background of a chat or of the sign-in page.
#[repr(C)]
pub struct WallpaperControl {
    base: Control,
    theme: Cell<Theme>,
    sparse: Cell<bool>,
}

ferro_class!(WallpaperControl: Control);
ferro_class_info!(WallpaperControl { new: WallpaperControl::new });
ferro_impl_classes!(
    WallpaperControl: FerroObjectImpl,
    StyledElementImpl,
    InteractiveImpl,
    InputElementImpl,
    ControlImpl
);

impl LayoutableImpl for WallpaperControl {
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

impl VisualImpl for WallpaperControl {
    fn render(this: &Self, context: &mut DrawingContext) {
        let sz = this.bounds().size();
        if sz.width < 2.0 || sz.height < 2.0 {
            return;
        }
        let p = this.theme.get().palette();
        let full = Rect::new(0.0, 0.0, sz.width, sz.height);
        let clip_state = context.push_clip(full);

        let base_stops = [
            ImmutableGradientStop::new(0.0, Palette::color(p.wallpaper_top)),
            ImmutableGradientStop::new(1.0, Palette::color(p.wallpaper_bottom)),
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

        let login_mode = this.sparse.get();

        let glow_a_argb = p.wallpaper_glow_a;
        if (glow_a_argb >> 24) > 0 {
            let ga_stops = [
                ImmutableGradientStop::new(0.0, Palette::color(glow_a_argb)),
                ImmutableGradientStop::new(1.0, Palette::color(glow_a_argb & 0x00FF_FFFF)),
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

        let glow_b_argb = p.wallpaper_glow_b;
        if (glow_b_argb >> 24) > 0 {
            let gb_stops = [
                ImmutableGradientStop::new(0.0, Palette::color(glow_b_argb)),
                ImmutableGradientStop::new(1.0, Palette::color(glow_b_argb & 0x00FF_FFFF)),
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

        let motif_argb = p.wallpaper_motif;
        if (motif_argb >> 24) > 0 {
            let motif_brush: Rc<dyn IBrush> =
                Rc::new(ImmutableSolidColorBrush::new(Palette::color(motif_argb)));

            const MOTIFS: [&str; 8] = [
                icons::PLANE,
                icons::CHAT,
                icons::STAR,
                icons::SMILE,
                icons::PICTURE,
                icons::MICROPHONE,
                icons::GIFT,
                icons::BOOKMARK,
            ];
            // A small one shows the same pattern, smaller.
            let small = if sz.width < 220.0 { 0.34 } else { 1.0 };
            let (cell_x, cell_y) = if login_mode { (200.0, 170.0) } else { (104.0 * small, 92.0 * small) };
            let columns = (sz.width / cell_x).ceil() as usize + 1;
            let rows = (sz.height / cell_y).ceil() as usize + 1;
            for row in 0..rows.min(40) {
                for column in 0..columns.min(40) {
                    let number = row * 31 + column * 17;
                    let shift = if row % 2 == 1 { cell_x * 0.5 } else { 0.0 };
                    let x = column as f64 * cell_x + shift + ((number % 23) as f64 - 10.0) * small;
                    let y = row as f64 * cell_y + (number % 19) as f64 * small;
                    let size = (24.0 + (number % 3) as f64 * 5.0) * small;
                    let angle = ((number % 7) as f64 - 3.0) * 9.0_f64.to_radians();
                    let (sin, cos) = angle.sin_cos();
                    let state = context.push_transform(Matrix::new(cos, sin, -sin, cos, x, y));
                    icons::draw(context, MOTIFS[(row * 3 + column * 5) % MOTIFS.len()], 0.0, 0.0, size, &motif_brush);
                    context.pop(state);
                }
            }
        }

        context.pop(clip_state);
    }
}

impl WallpaperControl {
    pub fn construct() -> Self {
        Self { base: Control::construct(), theme: Cell::new(Theme::default()), sparse: Cell::new(false) }
    }

    pub fn new() -> Ref<Self> {
        instantiate(Self::construct())
    }
}

/// The background of a chat, or with fewer and larger lights that of the sign-in page.
#[component(rerender)]
pub fn Wallpaper(theme: Theme, #[prop(default = false)] sparse: bool) -> Element {
    let control = use_hook(|| {
        let control = WallpaperControl::new();
        control.set_is_hit_test_visible(false);
        control
    });
    if control.theme.replace(theme) != theme || control.sparse.replace(sparse) != sparse {
        control.invalidate_visual();
    }
    Element::Existing(control.upcast())
}
