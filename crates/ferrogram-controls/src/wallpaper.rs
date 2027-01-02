//! The background of a chat: a gradient, two soft lights and a pattern of small icons.

use crate::icons;
use ferrogram_core::Backdrop;
use ferrogram_theme::{mix, with_alpha, Palette, Theme};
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
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Custom background of a chat or of the sign-in page.
#[repr(C)]
pub struct WallpaperControl {
    base: Control,
    theme: Cell<Theme>,
    sparse: Cell<bool>,
    backdrop: RefCell<Option<Rc<Backdrop>>>,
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
        if let Some(backdrop) = this.backdrop.borrow().as_ref() {
            let motif = draw_colors(context, full, backdrop, this.theme.get());
            draw_motifs(context, sz, motif, false);
            return context.pop(clip_state);
        }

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

        draw_motifs(context, sz, p.wallpaper_motif, login_mode);
        context.pop(clip_state);
    }
}

/// The small drawings on a background, in one colour.
fn draw_motifs(context: &mut DrawingContext, sz: Size, motif_argb: u32, login_mode: bool) {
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
}

/// A light in a background: the colour in the middle, and nothing of it at the edge.
fn light(color: u32, x: f64, y: f64, radius: f64) -> Rc<dyn IBrush> {
    let stops = [ImmutableGradientStop::new(0.0, Palette::color(color)), ImmutableGradientStop::new(1.0, Palette::color(color & 0x00FF_FFFF))];
    let center = Some(RelativePoint::new(x, y, RelativeUnit::Relative));
    let radius = Some(RelativeScalar::new(radius, RelativeUnit::Relative));
    Rc::new(ImmutableRadialGradientBrush::new(&stops, 1.0, None, None, GradientSpreadMethod::Pad, center, center, radius, radius, None))
}

/// The colours of a chat with its own background. Gives the colour of its drawings, or 0.
fn draw_colors(context: &mut DrawingContext, full: Rect, backdrop: &Backdrop, theme: Theme) -> u32 {
    let through = backdrop.intensity < 0;
    let shade = |color: u32| match (through, theme.dark && !backdrop.dark) {
        // The colours shine through the drawings, on nearly black.
        (true, _) => mix(color, 0xFF05080C, 0.30),
        // A light one is toned down in a dark interface.
        (false, true) => mix(color, 0xFF0B1118, 0.34),
        _ => color | 0xFF00_0000,
    };
    let colors: Vec<u32> = backdrop.colors.iter().map(|&color| shade(color)).collect();
    let middle = shade(backdrop.middle());
    match colors.as_slice() {
        [] => context.fill_rectangle(&Palette::brush(if theme.dark { 0xFF0F141A } else { 0xFFDCE3E9 }), full, 0.0),
        &[color] => context.fill_rectangle(&Palette::brush(color), full, 0.0),
        &[first, second] => {
            let (sin, cos) = (backdrop.rotation as f64).to_radians().sin_cos();
            // From edge to edge in this direction.
            let half = (sin.abs() + cos.abs()) / 2.0;
            let at = |side: f64| Some(RelativePoint::new(0.5 - sin * half * side, 0.5 + cos * half * side, RelativeUnit::Relative));
            let stops = [ImmutableGradientStop::new(0.0, Palette::color(first)), ImmutableGradientStop::new(1.0, Palette::color(second))];
            let brush: Rc<dyn IBrush> = Rc::new(ImmutableLinearGradientBrush::new(&stops, 1.0, None, None, GradientSpreadMethod::Pad, at(-1.0), at(1.0), None));
            context.fill_rectangle(&brush, full, 0.0);
        }
        colors => {
            context.fill_rectangle(&Palette::brush(middle), full, 0.0);
            for (&color, (x, y)) in colors.iter().zip([(0.80, 0.10), (0.30, 0.22), (0.20, 0.90), (0.72, 0.75)]) {
                context.fill_rectangle(&light(color, x, y, 0.72), full, 0.0);
            }
        }
    }
    let strength = (backdrop.intensity.unsigned_abs().min(100) * 0x30 / 100).min(0x30);
    match (backdrop.pattern, through, theme.dark && !backdrop.dark) {
        (false, ..) => 0,
        (_, true, _) => with_alpha(mix(0xFFFFFFFF, backdrop.middle(), 0.45), strength * 2),
        (_, _, true) => with_alpha(0xFFFFFFFF, strength / 2),
        _ => with_alpha(0xFF10202E, strength),
    }
}

impl WallpaperControl {
    pub fn construct() -> Self {
        Self { base: Control::construct(), theme: Cell::new(Theme::default()), sparse: Cell::new(false), backdrop: RefCell::new(None) }
    }

    pub fn new() -> Ref<Self> {
        instantiate(Self::construct())
    }
}

/// The background of a chat, or with fewer and larger lights that of the sign-in page. A chat can have
/// its own `backdrop`.
#[component(rerender)]
pub fn Wallpaper(theme: Theme, #[prop(default = false)] sparse: bool, #[prop(default = None)] backdrop: Option<Rc<Backdrop>>) -> Element {
    let control = use_hook(|| {
        let control = WallpaperControl::new();
        control.set_is_hit_test_visible(false);
        control
    });
    let other = *control.backdrop.borrow() != backdrop;
    *control.backdrop.borrow_mut() = backdrop;
    if control.theme.replace(theme) != theme || control.sparse.replace(sparse) != sparse || other {
        control.invalidate_visual();
    }
    Element::Existing(control.upcast())
}
