//! The surface of a message: a rectangle with a round or a nearly straight edge at each corner.
//!
//! It is drawn from rectangles whose corners are all alike, which the renderer groups with the
//! surfaces inside the message and keeps in their order.

use ferrogram_theme::Palette;
use ferroui_base::input::InputElementImpl;
use ferroui_base::interactivity::InteractiveImpl;
use ferroui_base::layout::LayoutableImpl;
use ferroui_base::media::DrawingContext;
use ferroui_base::{
    ferro_class, ferro_class_info, ferro_impl_classes, instantiate, CornerRadius, FerroObjectImpl, Rect, Ref, Size,
    StyledElementImpl, VisualImpl,
};
use ferroui_controls::{Control, ControlImpl};
use ferroui_view::prelude::*;
use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    fill: u32,
    shadow: u32,
    edge: u32,
    corners: CornerRadius,
}

#[repr(C)]
pub struct SurfaceControl {
    base: Control,
    look: Cell<Look>,
}

ferro_class!(SurfaceControl: Control);
ferro_class_info!(SurfaceControl { new: SurfaceControl::new });
ferro_impl_classes!(SurfaceControl: FerroObjectImpl, StyledElementImpl, InteractiveImpl, InputElementImpl, ControlImpl);

impl LayoutableImpl for SurfaceControl {
    fn measure_override(_this: &Self, _available: Size) -> Size {
        Size::new(0.0, 0.0)
    }
}

/// The rectangles that make the surface, each with the radius of its corners. The first is the whole
/// surface with the largest radius; each other one fills a corner that is less round.
fn pieces(size: Size, corners: CornerRadius) -> Vec<(Rect, f64)> {
    let half = size.width.min(size.height) / 2.0;
    let all = [corners.top_left, corners.top_right, corners.bottom_right, corners.bottom_left];
    let large = all.into_iter().fold(0.0, f64::max).min(half);
    let mut pieces = vec![(Rect::new(0.0, 0.0, size.width, size.height), large)];
    for (at, radius) in all.into_iter().enumerate() {
        if radius < large {
            let right = at == 1 || at == 2;
            let bottom = at >= 2;
            // Twice the radius, so that the other corners of the piece stay inside the surface.
            let side = (large * 2.0).min(half * 2.0);
            let piece = Rect::new(
                if right { size.width - side } else { 0.0 },
                if bottom { size.height - side } else { 0.0 },
                side,
                side,
            );
            pieces.push((piece, radius));
        }
    }
    pieces
}

/// The surface inside a line of its own shape.
fn draw_with_edge(context: &mut DrawingContext, size: Size, look: Look) {
    let edge = Palette::brush(look.edge);
    for (piece, radius) in pieces(size, look.corners) {
        context.fill_rectangle(&edge, piece, radius as f32);
    }
    let less = |radius: f64| (radius - 1.0).max(0.0);
    let corners = CornerRadius::new(
        less(look.corners.top_left),
        less(look.corners.top_right),
        less(look.corners.bottom_right),
        less(look.corners.bottom_left),
    );
    let fill = Palette::brush(look.fill);
    for (piece, radius) in pieces(Size::new(size.width - 2.0, size.height - 2.0), corners) {
        context.fill_rectangle(&fill, Rect::new(piece.x + 1.0, piece.y + 1.0, piece.width, piece.height), radius as f32);
    }
}

impl VisualImpl for SurfaceControl {
    fn render(this: &Self, context: &mut DrawingContext) {
        let size = this.bounds().size();
        if size.width < 1.0 || size.height < 1.0 {
            return;
        }
        let look = this.look.get();
        if look.edge >> 24 > 0 {
            return draw_with_edge(context, size, look);
        }
        let pieces = pieces(size, look.corners);
        if look.shadow >> 24 > 0 {
            let brush = Palette::brush(look.shadow);
            let (whole, radius) = pieces[0];
            context.fill_rectangle(&brush, Rect::new(0.0, 1.0, whole.width, whole.height), radius as f32);
        }
        let brush = Palette::brush(look.fill);
        for (piece, radius) in pieces {
            context.fill_rectangle(&brush, piece, radius as f32);
        }
    }
}

impl SurfaceControl {
    pub fn construct() -> Self {
        let look = Look { fill: 0, shadow: 0, edge: 0, corners: CornerRadius::uniform(0.0) };
        Self { base: Control::construct(), look: Cell::new(look) }
    }

    pub fn new() -> Ref<Self> {
        instantiate(Self::construct())
    }
}

/// Fills its space with an opaque colour.
#[component(rerender)]
pub fn Surface(fill: u32, #[prop(default = 0)] shadow: u32, #[prop(default = 0)] edge: u32, corners: CornerRadius) -> Element {
    let control = use_hook(SurfaceControl::new);
    let look = Look { fill, shadow, edge, corners };
    if control.look.replace(look) != look {
        control.invalidate_visual();
    }
    Element::Existing(control.upcast())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_corner_that_is_less_round_gets_a_piece_of_its_own() {
        let size = Size::new(200.0, 60.0);
        assert_eq!(pieces(size, CornerRadius::uniform(14.0)).len(), 1);
        let pieces = pieces(size, CornerRadius::new(14.0, 14.0, 4.0, 14.0));
        assert_eq!(pieces.len(), 2);
        assert_eq!(pieces[1], (Rect::new(172.0, 32.0, 28.0, 28.0), 4.0));
    }

    #[test]
    fn a_low_surface_is_not_rounder_than_its_half() {
        let pieces = pieces(Size::new(100.0, 20.0), CornerRadius::new(4.0, 14.0, 14.0, 14.0));
        assert_eq!(pieces[0].1, 10.0);
        assert_eq!(pieces[1].0, Rect::new(0.0, 0.0, 20.0, 20.0));
    }
}
