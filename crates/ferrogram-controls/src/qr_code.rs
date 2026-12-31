//! Pure-ProGPU ISO/IEC 18004 QR Code vector control for real Telegram QR Sign-In (`tg://login?token=...`).

use ferrogram_mtproto::QrMatrix;
use ferrogram_theme::{Radius, ThemePalette, ThemePreset};
use ferroui_base::input::InputElementImpl;
use ferroui_base::interactivity::InteractiveImpl;
use ferroui_base::layout::{HorizontalAlignment, LayoutableImpl, VerticalAlignment};
use ferroui_base::media::immutable::ImmutableSolidColorBrush;
use ferroui_base::media::{Color, DrawingContext, IBrush};
use ferroui_base::{
    ferro_class, ferro_class_info, ferro_impl_classes, instantiate, FerroObjectImpl, Rect, Ref,
    Size, StyledElementImpl, VisualImpl,
};
use ferroui_controls::{Control, ControlImpl};
use ferroui_view::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Custom ProGPU-rendered vector QR code control (`ferro_class!`) with a crisp 4-module white
/// quiet zone, rounded Finder eye accents, and a centered Telegram blue circular emblem.
#[repr(C)]
pub struct QrCodeControl {
    base: Control,
    matrix: RefCell<Option<QrMatrix>>,
    accent_color: Cell<u32>,
    preferred_size: Cell<f64>,
}

ferro_class!(QrCodeControl: Control);
ferro_class_info!(QrCodeControl { new: QrCodeControl::new });
ferro_impl_classes!(
    QrCodeControl: FerroObjectImpl,
    StyledElementImpl,
    InteractiveImpl,
    InputElementImpl,
    ControlImpl
);

impl LayoutableImpl for QrCodeControl {
    fn measure_override(this: &Self, available_size: Size) -> Size {
        let pref = this.preferred_size.get().clamp(140.0, 280.0);
        let max_side = available_size.width.min(available_size.height);
        let side = if max_side.is_finite() && max_side > 80.0 {
            pref.min(max_side)
        } else {
            pref
        };
        Size::new(side, side)
    }
}

impl VisualImpl for QrCodeControl {
    fn render(this: &Self, context: &mut DrawingContext) {
        let bounds = this.bounds().size();
        let side = bounds.width.min(bounds.height).max(120.0);
        let origin_x = (bounds.width - side) * 0.5;
        let origin_y = (bounds.height - side) * 0.5;

        let white: Rc<dyn IBrush> = Rc::new(ImmutableSolidColorBrush::new(Color::from_argb(
            255, 255, 255, 255,
        )));
        let ink: Rc<dyn IBrush> = Rc::new(ImmutableSolidColorBrush::new(Color::from_argb(
            255, 13, 21, 34,
        )));
        let accent: Rc<dyn IBrush> = Rc::new(ImmutableSolidColorBrush::new(ThemePalette::color(
            this.accent_color.get(),
        )));

        // Crisp rounded white quiet-zone card so phone cameras always scan reliably even on dark themes
        context.fill_rectangle(
            &white,
            Rect::new(origin_x, origin_y, side, side),
            Radius::SURFACE as f32,
        );

        let mat_ref = this.matrix.borrow();
        let Some(qr) = mat_ref.as_ref() else {
            // Subtle placeholder skeleton while QR token is loading
            let placeholder: Rc<dyn IBrush> = Rc::new(ImmutableSolidColorBrush::new(
                Color::from_argb(255, 226, 232, 240),
            ));
            let pad = side * 0.14;
            context.fill_rectangle(
                &placeholder,
                Rect::new(origin_x + pad, origin_y + pad, side - 2.0 * pad, side - 2.0 * pad),
                Radius::CONTROL as f32,
            );
            return;
        };

        let n = qr.size;
        if n == 0 {
            return;
        }
        // ISO/IEC 18004 standard 4-module quiet zone around the QR symbol
        let quiet = 4.0;
        let total_mods = (n as f64) + 2.0 * quiet;
        let cell = side / total_mods;
        let qr_x = origin_x + quiet * cell;
        let qr_y = origin_y + quiet * cell;

        // Center clear circle radius (~10.2% of QR width -> ~28 modules, <15% of ECC-Q's 25% recovery budget)
        let center_mod = (n as f64) * 0.5;
        let logo_clear_r = (n as f64) * 0.102;

        for y in 0..n {
            for x in 0..n {
                if !qr.get(x, y) {
                    continue;
                }
                let dx = (x as f64 + 0.5) - center_mod;
                let dy = (y as f64 + 0.5) - center_mod;
                if (dx * dx + dy * dy).sqrt() < logo_clear_r {
                    continue;
                }
                let px = qr_x + (x as f64) * cell;
                let py = qr_y + (y as f64) * cell;
                // Slight overlap (0.25px) eliminates subpixel hairline cracks between adjacent dark modules
                let radius = if is_finder_eye(x, y, n) {
                    (cell * 0.12) as f32
                } else {
                    (cell * 0.20) as f32
                };
                context.fill_rectangle(&ink, Rect::new(px, py, cell + 0.25, cell + 0.25), radius);
            }
        }

        // Centered Telegram emblem badge (white halo + Telegram blue circle + crisp geometric bars)
        let badge_r = side * 0.082;
        let cx = origin_x + side * 0.5;
        let cy = origin_y + side * 0.5;
        let halo_r = badge_r + 2.5;
        context.fill_rectangle(
            &white,
            Rect::new(cx - halo_r, cy - halo_r, halo_r * 2.0, halo_r * 2.0),
            halo_r as f32,
        );
        context.fill_rectangle(
            &accent,
            Rect::new(cx - badge_r, cy - badge_r, badge_r * 2.0, badge_r * 2.0),
            badge_r as f32,
        );
        // Clean inner white geometric bars forming an iconic paper-plane / Ferro emblem inside the circle
        let inner = badge_r * 0.44;
        context.fill_rectangle(
            &white,
            Rect::new(cx - inner * 0.85, cy - inner * 0.55, inner * 1.7, inner * 0.34),
            (inner * 0.17) as f32,
        );
        context.fill_rectangle(
            &white,
            Rect::new(cx - inner * 0.85, cy - inner * 0.05, inner * 1.25, inner * 0.34),
            (inner * 0.17) as f32,
        );
        context.fill_rectangle(
            &white,
            Rect::new(cx - inner * 0.85, cy + inner * 0.45, inner * 0.72, inner * 0.34),
            (inner * 0.17) as f32,
        );
    }
}

fn is_finder_eye(x: usize, y: usize, n: usize) -> bool {
    (x < 7 && y < 7) || (x + 7 >= n && y < 7) || (x < 7 && y + 7 >= n)
}

impl QrCodeControl {
    pub fn construct() -> Self {
        Self {
            base: Control::construct(),
            matrix: RefCell::new(None),
            accent_color: Cell::new(0xFF2AABEE),
            preferred_size: Cell::new(220.0),
        }
    }

    pub fn new() -> Ref<Self> {
        instantiate(Self::construct())
    }

    pub fn set_qr(&self, matrix: Option<QrMatrix>, accent_color: u32, preferred_size: f64) {
        *self.matrix.borrow_mut() = matrix;
        self.accent_color.set(accent_color);
        self.preferred_size.set(preferred_size);
        self.invalidate_visual();
    }
}

/// Declarative ProGPU QR Code component with optional loading state.
#[component(rerender)]
pub fn QrCodeView(
    matrix: Option<QrMatrix>,
    size: f64,
    theme: ThemePreset,
) -> Element {
    let p = theme.palette();
    let ctrl = QrCodeControl::new();
    ctrl.set_qr(matrix, p.accent, size);

    rsx! {
        Border {
            horizontal_alignment: HorizontalAlignment::Center,
            vertical_alignment: VerticalAlignment::Center,
            width: size,
            height: size,
            corner_radius: Radius::SURFACE,
            border_brush: ThemePalette::color(p.border_strong),
            border_thickness: 1.0,
            { Element::Existing(ctrl.upcast()) }
        }
    }
}
