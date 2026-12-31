//! Native ProGPU `DrawingContext` canvas control for rendering parsed PDF pages
//! with crisp vector paths, typography, paper elevation, and search highlights.

use crate::parser::{ParsedPdfPage, PdfDrawOp, PdfSearchHit};
use ferroui_base::input::InputElementImpl;
use ferroui_base::interactivity::InteractiveImpl;
use ferroui_base::layout::LayoutableImpl;
use ferroui_base::media::immutable::{ImmutablePen, ImmutableSolidColorBrush};
use ferroui_base::media::{
    BoxShadows, Color, DrawingContext, FlowDirection, FontFamily, FontStyle, FontWeight,
    FormattedText, IBrush, IPen, Typeface,
};
use ferroui_base::utilities::Locale;
use ferroui_base::{
    ferro_class, ferro_class_info, ferro_impl_classes, instantiate, FerroObjectImpl, Point, Rect,
    Ref, Size, StyledElementImpl, VisualImpl,
};
use ferroui_controls::{Control, ControlImpl};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const DIPS_PER_POINT: f64 = 96.0 / 72.0;

/// Hardware-accelerated FerroUI custom `Control` that draws a single `ParsedPdfPage`
/// via `DrawingContext` (ProGPU on desktop and WebGPU in browser).
#[repr(C)]
pub struct PdfPageCanvas {
    base: Control,
    page: RefCell<Option<ParsedPdfPage>>,
    zoom: Cell<f64>,
    highlights: RefCell<Vec<(PdfSearchHit, bool)>>,
}

ferro_class!(PdfPageCanvas: Control);
ferro_class_info!(PdfPageCanvas { new: PdfPageCanvas::new });
ferro_impl_classes!(
    PdfPageCanvas: FerroObjectImpl,
    StyledElementImpl,
    InteractiveImpl,
    InputElementImpl,
    ControlImpl
);

impl LayoutableImpl for PdfPageCanvas {
    fn measure_override(this: &Self, _available_size: Size) -> Size {
        let zoom = this.zoom.get();
        if let Some(page) = this.page.borrow().as_ref() {
            Size::new(
                (page.width_pt * DIPS_PER_POINT * zoom).ceil(),
                (page.height_pt * DIPS_PER_POINT * zoom).ceil(),
            )
        } else {
            Size::new(400.0, 520.0)
        }
    }
}

impl VisualImpl for PdfPageCanvas {
    fn render(this: &Self, context: &mut DrawingContext) {
        let Some(page) = this.page.borrow().clone() else {
            return;
        };
        let zoom = this.zoom.get();
        let scale = DIPS_PER_POINT * zoom;
        let width = page.width_pt * scale;
        let height = page.height_pt * scale;
        let bounds = Rect::new(0.0, 0.0, width, height);

        // Crisp architectural paper sheet (zero rounded-vs-square corner bleed under full-bleed banners)
        let paper: Rc<dyn IBrush> = Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(
            255, 255, 255,
        )));
        let border_pen: Rc<dyn IPen> = Rc::new(ImmutablePen::with_brush(
            Some(Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(
                203, 213, 225,
            )))),
            1.0,
        ));
        context.draw_rectangle(
            Some(&paper),
            Some(&border_pen),
            bounds,
            0.0,
            0.0,
            &BoxShadows::default(),
        );

        let clip = context.push_clip(bounds);

        let sans_regular = Typeface::with_style(
            FontFamily::default(),
            FontStyle::Normal,
            FontWeight::Normal,
            ferroui_base::media::FontStretch::Normal,
        );
        let sans_bold = Typeface::with_style(
            FontFamily::default(),
            FontStyle::Normal,
            FontWeight::SemiBold,
            ferroui_base::media::FontStretch::Normal,
        );
        let mono_face = Typeface::with_style(
            FontFamily::parse("fonts:FerroGram#Noto Mono")
                .unwrap_or_else(|_| FontFamily::new("monospace")),
            FontStyle::Normal,
            FontWeight::Normal,
            ferroui_base::media::FontStretch::Normal,
        );

        for op in &page.ops {
            match op {
                PdfDrawOp::FillRect { x, y, w, h, rgb } => {
                    let top_y = (page.height_pt - (*y + *h)) * scale;
                    let r = Rect::new(*x * scale, top_y, *w * scale, *h * scale);
                    let brush: Rc<dyn IBrush> = Rc::new(ImmutableSolidColorBrush::new(
                        Color::from_rgb(rgb.0, rgb.1, rgb.2),
                    ));
                    context.fill_rectangle(&brush, r, 0.0);
                }
                PdfDrawOp::StrokeRect {
                    x,
                    y,
                    w,
                    h,
                    line_width,
                    rgb,
                } => {
                    let top_y = (page.height_pt - (*y + *h)) * scale;
                    let r = Rect::new(*x * scale, top_y, *w * scale, *h * scale);
                    let pen: Rc<dyn IPen> = Rc::new(ImmutablePen::with_brush(
                        Some(Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(
                            rgb.0, rgb.1, rgb.2,
                        )))),
                        (*line_width * scale).max(0.75),
                    ));
                    context.draw_rectangle_outline(&pen, r, 0.0);
                }
                PdfDrawOp::StrokeLine {
                    x1,
                    y1,
                    x2,
                    y2,
                    line_width,
                    rgb,
                } => {
                    let p1 = Point::new(*x1 * scale, (page.height_pt - *y1) * scale);
                    let p2 = Point::new(*x2 * scale, (page.height_pt - *y2) * scale);
                    let pen: Rc<dyn IPen> = Rc::new(ImmutablePen::with_brush(
                        Some(Rc::new(ImmutableSolidColorBrush::new(Color::from_rgb(
                            rgb.0, rgb.1, rgb.2,
                        )))),
                        (*line_width * scale).max(0.75),
                    ));
                    context.draw_line(&pen, p1, p2);
                }
                PdfDrawOp::Text {
                    x,
                    y,
                    font_size,
                    bold,
                    mono,
                    rgb,
                    text,
                } => {
                    let em = (*font_size * scale).max(4.0);
                    let top_y = (page.height_pt - *y) * scale - em * 0.85;
                    let brush: Rc<dyn IBrush> = Rc::new(ImmutableSolidColorBrush::new(
                        Color::from_rgb(rgb.0, rgb.1, rgb.2),
                    ));
                    let typeface = if *mono {
                        mono_face.clone()
                    } else if *bold {
                        sans_bold.clone()
                    } else {
                        sans_regular.clone()
                    };
                    let ft = FormattedText::new(
                        text,
                        Locale::UNKNOWN,
                        FlowDirection::LeftToRight,
                        typeface,
                        em,
                        Some(brush),
                    );
                    context.draw_text(&ft, Point::new(*x * scale, top_y));
                }
            }
        }

        // Draw search highlight overlays on top of vector/text content
        for (hit, is_active) in this.highlights.borrow().iter() {
            let top_y = (page.height_pt - (hit.y + hit.h)) * scale;
            let rect = Rect::new(hit.x * scale, top_y, hit.w * scale, hit.h * scale);
            let color = if *is_active {
                Color::from_argb(0x99, 0xFF, 0x7A, 0x00)
            } else {
                Color::from_argb(0x70, 0xFF, 0xE6, 0x00)
            };
            let brush: Rc<dyn IBrush> = Rc::new(ImmutableSolidColorBrush::new(color));
            context.fill_rectangle(&brush, rect, 2.0);
        }

        context.pop(clip);
    }
}

impl PdfPageCanvas {
    pub fn construct() -> Self {
        Self {
            base: Control::construct(),
            page: RefCell::new(None),
            zoom: Cell::new(1.0),
            highlights: RefCell::new(Vec::new()),
        }
    }

    pub fn new() -> Ref<Self> {
        instantiate(Self::construct())
    }

    pub fn set_content(
        &self,
        page: ParsedPdfPage,
        zoom: f64,
        highlights: Vec<(PdfSearchHit, bool)>,
    ) {
        *self.page.borrow_mut() = Some(page);
        self.zoom.set(zoom.clamp(0.4, 2.5));
        *self.highlights.borrow_mut() = highlights;
        self.invalidate_measure();
        self.invalidate_visual();
    }
}
