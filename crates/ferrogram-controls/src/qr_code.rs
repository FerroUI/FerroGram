//! The QR code of the sign-in page.

use crate::icons;
use ferrogram_mtproto::QrMatrix;
use ferrogram_theme::{Palette, Radius};
use ferroui_base::input::InputElementImpl;
use ferroui_base::interactivity::InteractiveImpl;
use ferroui_base::layout::{HorizontalAlignment, LayoutableImpl, VerticalAlignment};
use ferroui_base::media::DrawingContext;
use ferroui_base::{
    ferro_class, ferro_class_info, ferro_impl_classes, instantiate, FerroObjectImpl, Rect, Ref, Size,
    StyledElementImpl, VisualImpl,
};
use ferroui_controls::{Control, ControlImpl};
use ferroui_view::prelude::*;
use std::cell::{Cell, RefCell};

#[repr(C)]
pub struct QrCodeControl {
    base: Control,
    matrix: RefCell<Option<QrMatrix>>,
    accent: Cell<u32>,
    side: Cell<f64>,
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
    fn measure_override(this: &Self, _available: Size) -> Size {
        Size::new(this.side.get(), this.side.get())
    }
}

impl VisualImpl for QrCodeControl {
    fn render(this: &Self, context: &mut DrawingContext) {
        let side = this.side.get();
        // Cameras need a light margin and dark modules, whatever the theme.
        let white = Palette::brush(0xFFFFFFFF);
        context.fill_rectangle(&white, Rect::new(0.0, 0.0, side, side), Radius::DIALOG as f32);
        let matrix = this.matrix.borrow();
        let Some(matrix) = matrix.as_ref().filter(|matrix| matrix.size > 0) else { return };

        let count = matrix.size as f64;
        let cell = side / (count + 6.0);
        let at = |index: f64| (index + 3.0) * cell;
        let ink = Palette::brush(0xFF10202E);
        // The code is written with enough redundancy to lose its middle to the emblem.
        let clear = count * 0.105;
        let eye = |x: usize, y: usize| {
            (x < 7 && y < 7) || (x + 7 >= matrix.size && y < 7) || (x < 7 && y + 7 >= matrix.size)
        };
        for y in 0..matrix.size {
            let mut x = 0;
            while x < matrix.size {
                let dark = |x: usize| {
                    let (dx, dy) = (x as f64 + 0.5 - count / 2.0, y as f64 + 0.5 - count / 2.0);
                    matrix.get(x, y) && !eye(x, y) && dx.hypot(dy) >= clear
                };
                if !dark(x) {
                    x += 1;
                    continue;
                }
                let start = x;
                while x < matrix.size && dark(x) {
                    x += 1;
                }
                // Modules in a row are one bar, so that no seams appear between them.
                let bar = Rect::new(at(start as f64), at(y as f64), (x - start) as f64 * cell, cell);
                context.fill_rectangle(&ink, bar, (cell * 0.45) as f32);
            }
        }
        for (x, y) in [(0.0, 0.0), (count - 7.0, 0.0), (0.0, count - 7.0)] {
            let square = |inset: f64| {
                Rect::new(at(x + inset), at(y + inset), (7.0 - inset * 2.0) * cell, (7.0 - inset * 2.0) * cell)
            };
            context.fill_rectangle(&ink, square(0.0), (cell * 2.0) as f32);
            context.fill_rectangle(&white, square(1.0), (cell * 1.3) as f32);
            context.fill_rectangle(&ink, square(2.0), (cell * 0.9) as f32);
        }
        let radius = side * 0.085;
        let middle = side / 2.0;
        let emblem = Rect::new(middle - radius, middle - radius, radius * 2.0, radius * 2.0);
        context.fill_rectangle(&Palette::brush(this.accent.get()), emblem, radius as f32);
        let size = radius * 1.15;
        icons::draw(context, icons::PLANE, middle - size * 0.53, middle - size * 0.48, size, &white);
    }
}

impl QrCodeControl {
    pub fn construct() -> Self {
        Self { base: Control::construct(), matrix: RefCell::new(None), accent: Cell::new(0), side: Cell::new(220.0) }
    }

    pub fn new() -> Ref<Self> {
        let this = instantiate(Self::construct());
        this.set_horizontal_alignment(HorizontalAlignment::Center);
        this.set_vertical_alignment(VerticalAlignment::Center);
        this
    }
}

#[component(rerender)]
pub fn QrCode(matrix: Option<QrMatrix>, size: f64, accent: u32) -> Element {
    let control = use_hook(QrCodeControl::new);
    *control.matrix.borrow_mut() = matrix;
    control.accent.set(accent);
    if control.side.replace(size) != size {
        control.invalidate_measure();
    }
    control.invalidate_visual();
    Element::Existing(control.upcast())
}
