//! A sticker that moves: its file is unpacked and read once, and its frames are drawn while it can
//! be seen.

use crate::lottie::Animation;
use ferrogram_core::Blob;
use ferroui_base::input::InputElementImpl;
use ferroui_base::interactivity::InteractiveImpl;
use ferroui_base::layout::LayoutableImpl;
use ferroui_base::media::{DrawingContext, MediaContext};
use ferroui_base::{
    ferro_class, ferro_class_info, ferro_impl_classes, ferro_thread_local, instantiate, FerroObjectImpl, Rect, Ref,
    Size, StyledElementImpl, VisualImpl, VisualTreeAttachmentEventArgs,
};
use ferroui_controls::{Control, ControlImpl};
use ferroui_view::prelude::*;
use std::cell::{Cell, RefCell};
use std::io::Read;
use std::rc::Rc;

/// Stickers have at most 64 KB; what they unpack to is bounded as well.
const LARGEST: u64 = 6 << 20;
/// How many files are kept.
const KEPT: usize = 32;
/// The pictures of a second, for a few stickers on the screen and for many.
const FAST: f64 = 60.0;
const CALM: f64 = 30.0;
const FEW: usize = 2;

type Known = Vec<(Blob, Option<Rc<Animation>>)>;

ferro_thread_local! {
    static KNOWN: RefCell<Known> = const { RefCell::new(Vec::new()) };
    /// The time of the last picture of the screen, how many stickers were seen in it so far, and
    /// how many in the one before.
    static CROWD: Cell<(f64, usize, usize)> = const { Cell::new((0.0, 0, 0)) };
}

/// The animation in a file, if it is one.
pub fn animation(bytes: &Blob) -> Option<Rc<Animation>> {
    KNOWN.with(|known| {
        let mut known = known.borrow_mut();
        let found = known.iter().position(|(other, _)| Rc::ptr_eq(&other.0, &bytes.0));
        let entry = match found {
            Some(at) => known.remove(at),
            None => (bytes.clone(), read(&bytes.0).map(Rc::new)),
        };
        let animation = entry.1.clone();
        known.insert(0, entry);
        known.truncate(KEPT);
        animation
    })
}

fn read(bytes: &[u8]) -> Option<Animation> {
    let mut text = String::new();
    if bytes.starts_with(&[0x1f, 0x8b]) {
        flate2::read::GzDecoder::new(bytes).take(LARGEST).read_to_string(&mut text).ok()?;
    } else {
        text = std::str::from_utf8(bytes).ok()?.to_string();
    }
    Animation::read(&text)
}

/// Counts a sticker that is seen, and says how many there are.
fn crowd(now: f64) -> usize {
    CROWD.with(|crowd| {
        let (time, here, before) = crowd.get();
        let (here, before) = if time == now { (here + 1, before) } else { (1, here) };
        crowd.set((now, here, before));
        here.max(before)
    })
}

#[repr(C)]
pub struct MovingControl {
    base: Control,
    animation: RefCell<Option<Rc<Animation>>>,
    /// The time of the first frame, in seconds.
    began: Cell<Option<f64>>,
    frame: Cell<f64>,
    /// A frame was asked for and has not come yet.
    asked: Cell<bool>,
}

ferro_class!(MovingControl: Control);
ferro_class_info!(MovingControl { new: MovingControl::new });
ferro_impl_classes!(
    MovingControl: FerroObjectImpl,
    StyledElementImpl,
    InteractiveImpl,
    InputElementImpl,
    ControlImpl
);

impl LayoutableImpl for MovingControl {
    fn measure_override(_this: &Self, available: Size) -> Size {
        let finite = |value: f64| if value.is_finite() { value } else { 0.0 };
        Size::new(finite(available.width), finite(available.height))
    }
}

impl VisualImpl for MovingControl {
    fn render(this: &Self, context: &mut DrawingContext) {
        let Some(animation) = this.animation.borrow().clone() else { return };
        let (size, whole) = (this.bounds().size(), animation.size());
        let part = (size.width / whole.width).min(size.height / whole.height);
        let (width, height) = (whole.width * part, whole.height * part);
        let space = Rect::new((size.width - width) / 2.0, (size.height - height) / 2.0, width, height);
        animation.draw(context, this.frame.get(), space);
    }

    fn on_attached_to_visual_tree(this: &Self, _e: &VisualTreeAttachmentEventArgs) {
        this.ask();
    }
}

impl MovingControl {
    pub fn construct() -> Self {
        Self {
            base: Control::construct(),
            animation: RefCell::new(None),
            began: Cell::new(None),
            frame: Cell::new(0.0),
            asked: Cell::new(false),
        }
    }

    pub fn new() -> Ref<Self> {
        instantiate(Self::construct())
    }

    /// Asks for the next picture of the screen. Nothing runs while the control is not in a window.
    fn ask(&self) {
        if self.asked.get() || self.animation.borrow().is_none() || !self.is_attached_to_visual_tree() {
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
        let Some(animation) = self.animation.borrow().clone() else { return };
        let began = self.began.get().unwrap_or(now);
        self.began.set(Some(began));
        if !self.seen() {
            return;
        }
        let step = (animation.rate() / if crowd(now) > FEW { CALM } else { FAST }).ceil().max(1.0);
        let frame = ((now - began).max(0.0) * animation.rate() / step).floor() * step % animation.frames();
        if frame != self.frame.get() {
            self.frame.set(frame);
            self.invalidate_visual();
        }
    }

    /// Whether a part of it is inside what the lists around it show.
    fn seen(&self) -> bool {
        self.is_effectively_visible()
            && self.get_transformed_bounds().is_some_and(|bounds| {
                bounds.bounds.transform_to_aabb(bounds.transform).intersects(bounds.clip)
            })
    }
}

/// A sticker that moves, as large as its place.
#[component(rerender)]
pub fn Moving(animation: Rc<Animation>) -> Element {
    let control = use_hook(|| {
        let control = MovingControl::new();
        control.set_is_hit_test_visible(false);
        control
    });
    let same = control.animation.borrow().as_ref().is_some_and(|known| Rc::ptr_eq(known, &animation));
    if !same {
        *control.animation.borrow_mut() = Some(animation);
        control.began.set(None);
        control.frame.set(0.0);
        control.invalidate_visual();
        control.ask();
    }
    Element::Existing(control.upcast())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferrogram_core::art::Mood;
    use ferrogram_core::robot::moving_sticker;
    use std::io::Write;

    #[test]
    fn a_packed_sticker_is_read_once() {
        for (mood, _) in Mood::ALL {
            let plain = moving_sticker(mood);
            let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            packed.write_all(&plain).unwrap();
            let file = Blob(packed.finish().unwrap().into());
            let first = animation(&file).expect("an animation");
            assert_eq!((150.0, 60.0), (first.frames(), first.rate()));
            assert!(Rc::ptr_eq(&first, &animation(&file).unwrap()));
            assert!(animation(&Blob(plain.into())).is_some());
        }
    }

    #[test]
    fn many_stickers_are_counted() {
        assert_eq!([1, 2, 3], [crowd(1.0), crowd(1.0), crowd(1.0)]);
        assert_eq!([3, 3], [crowd(2.0), crowd(2.0)]);
        assert_eq!([2, 1], [crowd(3.0), crowd(4.0)]);
    }

    #[test]
    fn what_is_no_sticker_is_refused() {
        assert!(animation(&Blob(vec![0x1f, 0x8b, 1, 2].into())).is_none());
        assert!(animation(&Blob(b"<html>".to_vec().into())).is_none());
    }
}
