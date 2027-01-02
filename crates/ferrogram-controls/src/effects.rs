//! Animations that play once over the page: the effect of a message goes out from its mark and is gone
//! at its end. One layer draws all that run, and asks for pictures of the screen only while one does.

use crate::lottie::Animation;
use ferroui_base::input::InputElementImpl;
use ferroui_base::interactivity::InteractiveImpl;
use ferroui_base::layout::LayoutableImpl;
use ferroui_base::media::{DrawingContext, MediaContext};
use ferroui_base::{
    ferro_class, ferro_class_info, ferro_impl_classes, ferro_thread_local, instantiate, FerroObjectImpl, Matrix,
    ObjectType, Point, Rect, Ref, StyledElementImpl, Upcast, Visual, VisualImpl, VisualTreeAttachmentEventArgs, WeakRef,
};
use ferroui_controls::{Control, ControlImpl};
use ferroui_view::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The longest side of an effect, and how much of the layer it takes at most.
const SIDE: f64 = 380.0;
const PART: f64 = 0.9;
/// Where in the picture an effect begins: near its right edge. For what others wrote it is turned around.
const BEGINS: (f64, f64) = (0.86, 0.5);
/// How many run at once. Another one takes the place of the oldest.
const MOST: usize = 4;

ferro_thread_local! {
    static LAYERS: RefCell<Vec<WeakRef<EffectsControl>>> = const { RefCell::new(Vec::new()) };
}

struct Running {
    over: WeakRef<Visual>,
    /// The middle of it, as it was seen last: the message can scroll, or be drawn anew.
    place: Option<Point>,
    animation: Rc<Animation>,
    flipped: bool,
    began: Option<f64>,
    frame: f64,
}

#[repr(C)]
pub struct EffectsControl {
    base: Control,
    running: RefCell<Vec<Running>>,
    /// A picture of the screen was asked for and has not come yet.
    asked: Cell<bool>,
}

ferro_class!(EffectsControl: Control);
ferro_class_info!(EffectsControl { new: EffectsControl::new });
ferro_impl_classes!(
    EffectsControl: FerroObjectImpl,
    StyledElementImpl,
    InteractiveImpl,
    InputElementImpl,
    LayoutableImpl,
    ControlImpl
);

/// The place of an effect that begins at `middle`, in a layer of this width.
fn space(middle: Point, width: f64, shape: f64, flipped: bool) -> Rect {
    let side = SIDE.min(width * PART);
    let (wide, high) = if shape >= 1.0 { (side, side / shape) } else { (side * shape, side) };
    let begins = if flipped { 1.0 - BEGINS.0 } else { BEGINS.0 };
    Rect::new(middle.x - wide * begins, middle.y - high * BEGINS.1, wide, high)
}

impl VisualImpl for EffectsControl {
    fn render(this: &Self, context: &mut DrawingContext) {
        for running in this.running.borrow().iter() {
            let (Some(middle), size) = (running.place, running.animation.size()) else { continue };
            let space = space(middle, this.bounds().width, size.width / size.height.max(1.0), running.flipped);
            if running.flipped {
                // Around the middle of its own place.
                let turned = context.push_transform(Matrix::new(-1.0, 0.0, 0.0, 1.0, 2.0 * space.x + space.width, 0.0));
                running.animation.draw(context, running.frame, space);
                context.pop(turned);
            } else {
                running.animation.draw(context, running.frame, space);
            }
        }
    }

    fn on_attached_to_visual_tree(this: &Self, _e: &VisualTreeAttachmentEventArgs) {
        LAYERS.with(|layers| {
            let mut layers = layers.borrow_mut();
            layers.retain(|layer| layer.upgrade().is_some_and(|layer| layer.is_attached_to_visual_tree() && !std::ptr::eq(&*layer, this)));
            layers.push(this.to_ref().downgrade());
        });
    }
}

impl EffectsControl {
    pub fn construct() -> Self {
        Self { base: Control::construct(), running: RefCell::new(Vec::new()), asked: Cell::new(false) }
    }

    pub fn new() -> Ref<Self> {
        instantiate(Self::construct())
    }

    fn ask(&self) {
        if self.asked.get() || self.running.borrow().is_empty() || !self.is_attached_to_visual_tree() {
            return;
        }
        self.asked.set(true);
        let this = self.to_ref().downgrade();
        MediaContext::instance().request_animation_frame(move |time| {
            if let Some(this) = this.upgrade() {
                this.asked.set(false);
                this.advance(time.total_seconds());
                this.ask();
            }
        });
    }

    fn advance(&self, now: f64) {
        let mut running = self.running.borrow_mut();
        running.retain_mut(|running| {
            let began = *running.began.get_or_insert(now);
            running.frame = ((now - began).max(0.0) * running.animation.rate()).floor();
            let over = running.over.upgrade().filter(|over| over.is_attached_to_visual_tree());
            if let Some(over) = over {
                let size = over.bounds().size();
                running.place = over.translate_point(Point::new(size.width / 2.0, size.height / 2.0), self).or(running.place);
            }
            running.frame < running.animation.frames()
        });
        drop(running);
        self.invalidate_visual();
    }
}

/// Plays an effect once, out of an element. Says whether there is a layer over the element.
pub fn play<T: ObjectType + Upcast<Visual>>(over: &Ref<T>, animation: Rc<Animation>, flipped: bool) -> bool {
    let over: Ref<Visual> = over.clone().upcast();
    let layers: Vec<Ref<EffectsControl>> = LAYERS.with(|layers| layers.borrow().iter().filter_map(WeakRef::upgrade).collect());
    // The nearest one: of two chats side by side, and of a dialog over them, each has its own.
    let mut around = over.visual_parent();
    let layer = loop {
        let Some(panel) = around else { break None };
        if let Some(layer) = layers.iter().find(|layer| layer.is_attached_to_visual_tree() && panel.is_visual_ancestor_of(layer)) {
            break Some(layer.clone());
        }
        around = panel.visual_parent();
    };
    let Some(layer) = layer else { return false };
    {
        let mut running = layer.running.borrow_mut();
        // Pressed again, it starts again.
        running.retain(|running| running.over.upgrade().is_none_or(|other| !std::ptr::eq(&*other, &*over)));
        if running.len() >= MOST {
            running.remove(0);
        }
        running.push(Running { over: over.downgrade(), place: None, animation, flipped, began: None, frame: 0.0 });
    }
    layer.ask();
    true
}

/// The layer on which effects play. It lies over what they go out from, in a panel that holds both.
#[component(rerender)]
pub fn EffectsLayer() -> Element {
    let control = use_hook(|| {
        let control = EffectsControl::new();
        control.set_is_hit_test_visible(false);
        control.set_clip_to_bounds(true);
        control
    });
    Element::Existing(control.upcast())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::moving::animation;
    use ferrogram_core::demo_effects;

    #[test]
    fn an_effect_begins_at_its_mark() {
        let own = space(Point::new(700.0, 300.0), 800.0, 1.0, false);
        assert!((own.x + own.width * 0.86 - 700.0).abs() < 1e-9 && (own.y + own.height / 2.0 - 300.0).abs() < 1e-9);
        let other = space(Point::new(100.0, 300.0), 800.0, 1.0, true);
        assert!((other.x + other.width * 0.14 - 100.0).abs() < 1e-9);
        assert_eq!((own.width, space(Point::new(0.0, 0.0), 300.0, 1.0, false).width), (380.0, 270.0));
        let tall = space(Point::new(0.0, 0.0), 800.0, 0.5, false);
        assert_eq!((tall.width, tall.height), (190.0, 380.0));
    }

    #[test]
    fn the_effects_of_the_demo_can_be_read() {
        for effect in demo_effects() {
            let file = effect.animation.bytes().expect("its file");
            let read = animation(file).unwrap_or_else(|| panic!("{}", effect.emoji));
            assert_eq!((60.0, 512.0), (read.rate(), read.size().width));
            assert!((120.0..=240.0).contains(&read.frames()), "{}", effect.emoji);
        }
    }
}
