//! The bars of a voice message. A press on them moves to that moment.

use ferrogram_theme::Palette;
use ferroui_base::input::{InputElement, InputElementImpl, InputElementImplExt, PointerEventArgs, PointerPressedEventArgs, PointerReleasedEventArgs};
use ferroui_base::interactivity::InteractiveImpl;
use ferroui_base::layout::LayoutableImpl;
use ferroui_base::media::DrawingContext;
use ferroui_base::{
    ferro_class, ferro_class_info, ferro_impl_classes, instantiate, FerroObjectImpl, Rect, Ref, Size,
    StyledElementImpl, VisualImpl,
};
use ferroui_controls::{Control, ControlImpl};
use ferroui_view::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Called with the part from 0 to 1 that was pressed.
#[derive(Clone)]
pub struct Seek(pub Rc<dyn Fn(f64)>);

impl PartialEq for Seek {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

#[repr(C)]
pub struct WaveformControl {
    base: Control,
    /// Values from 0 to 31.
    bars: RefCell<Rc<[u8]>>,
    part: Cell<f64>,
    played: Cell<u32>,
    rest: Cell<u32>,
    seek: RefCell<Option<Seek>>,
    pressed: Cell<bool>,
}

ferro_class!(WaveformControl: Control);
ferro_class_info!(WaveformControl { new: WaveformControl::new });
ferro_impl_classes!(WaveformControl: FerroObjectImpl, StyledElementImpl, InteractiveImpl, ControlImpl);

impl LayoutableImpl for WaveformControl {
    fn measure_override(_this: &Self, available: Size) -> Size {
        Size::new(if available.width.is_finite() { available.width } else { 180.0 }, 24.0)
    }
}

impl InputElementImpl for WaveformControl {
    fn on_pointer_pressed(this: &Self, e: &PointerPressedEventArgs) {
        Self::parent_on_pointer_pressed(this, e);
        if this.seek.borrow().is_some() && e.get_current_point(Some(this)).properties.is_left_button_pressed {
            this.pressed.set(true);
            let element: Ref<InputElement> = this.to_ref().upcast();
            e.pointer().capture(Some(&element));
            // A finger looks for a place in it, and does not swipe.
            e.prevent_gesture_recognition();
            e.set_handled(true);
        }
    }

    fn on_pointer_moved(this: &Self, e: &PointerEventArgs) {
        Self::parent_on_pointer_moved(this, e);
        if this.pressed.get() {
            this.part.set(this.part_at(e.get_position(Some(this)).x));
            this.invalidate_visual();
        }
    }

    fn on_pointer_released(this: &Self, e: &PointerReleasedEventArgs) {
        Self::parent_on_pointer_released(this, e);
        if this.pressed.replace(false) {
            e.pointer().capture(None);
            e.set_handled(true);
            let part = this.part_at(e.get_position(Some(this)).x);
            let seek = this.seek.borrow().clone();
            if let Some(seek) = seek {
                (seek.0)(part);
            }
        }
    }
}

impl VisualImpl for WaveformControl {
    fn render(this: &Self, context: &mut DrawingContext) {
        let size = this.bounds().size();
        context.fill_rectangle(&Palette::brush(0), Rect::new(0.0, 0.0, size.width, size.height), 0.0);
        let bars = this.bars.borrow();
        let bars = resample(&bars, ((size.width + 2.0) / 4.0).floor().max(1.0) as usize);
        let played = Palette::brush(this.played.get());
        let rest = Palette::brush(this.rest.get());
        let end = this.part.get() * bars.len() as f64;
        for (index, value) in bars.iter().enumerate() {
            let height = (2.0 + *value as f64 / 31.0 * (size.height - 4.0)).round();
            let brush = if (index as f64) < end { &played } else { &rest };
            let bar = Rect::new(index as f64 * 4.0, size.height - height, 2.0, height);
            context.fill_rectangle(brush, bar, 1.0);
        }
    }
}

impl WaveformControl {
    pub fn construct() -> Self {
        Self {
            base: Control::construct(),
            bars: RefCell::new(Rc::from([0_u8; 0])),
            part: Cell::new(0.0),
            played: Cell::new(0),
            rest: Cell::new(0),
            seek: RefCell::new(None),
            pressed: Cell::new(false),
        }
    }

    pub fn new() -> Ref<Self> {
        instantiate(Self::construct())
    }

    fn part_at(&self, x: f64) -> f64 {
        (x / self.bounds().width.max(1.0)).clamp(0.0, 1.0)
    }
}

/// The loudest value of each part, for as many bars as there is room for.
pub fn resample(values: &[u8], count: usize) -> Vec<u8> {
    if values.is_empty() {
        return vec![0; count];
    }
    (0..count)
        .map(|index| {
            let from = index * values.len() / count;
            let to = ((index + 1) * values.len()).div_ceil(count).clamp(from + 1, values.len());
            values[from..to].iter().copied().max().unwrap_or(0)
        })
        .collect()
}

#[component(rerender)]
pub fn Waveform(bars: Rc<[u8]>, part: f64, played: u32, rest: u32, #[prop(default = None)] seek: Option<Seek>) -> Element {
    let control = use_hook(WaveformControl::new);
    *control.bars.borrow_mut() = bars;
    if !control.pressed.get() {
        control.part.set(part);
    }
    control.played.set(played);
    control.rest.set(rest);
    *control.seek.borrow_mut() = seek;
    control.invalidate_visual();
    Element::Existing(control.upcast())
}

#[cfg(test)]
mod tests {
    use super::resample;

    #[test]
    fn bars_keep_their_peaks() {
        assert_eq!(resample(&[1, 9, 2, 3, 30, 4], 3), [9, 3, 30]);
        assert_eq!(resample(&[5, 7], 4), [5, 5, 7, 7]);
        assert_eq!(resample(&[], 3), [0, 0, 0]);
    }
}
