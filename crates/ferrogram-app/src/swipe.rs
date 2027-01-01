//! What a finger does by moving sideways: it goes back to the page before, answers a message, or goes to
//! the folder beside the one that is shown.

use crate::common::*;
use crate::message_list::message_near;
use crate::shell::{folder_beside, open_folder};
use ferroui_base::input::gesture_recognizers::SwipeGestureRecognizer;
use ferroui_base::input::{InputElement, PointerPressedEventArgs, SwipeGestureEventArgs};
use ferroui_base::interactivity::{Interactive, RoutingStrategies};
use ferroui_base::media::immutable::ImmutableTransform;
use ferroui_base::media::MediaContext;
use ferroui_base::{Matrix, Point};
use std::cell::{Cell, RefCell};

/// How far a finger goes until lifting it does something.
const ENOUGH: f64 = 64.0;
/// How far a finger goes before it is a swipe. More than a list needs to scroll, which comes first.
const START: f64 = 16.0;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Side {
    Back,
    Reply,
    /// The folder it goes to, and whether that is the one before.
    Folder(i32, bool),
}

/// What a swipe shows while it lasts.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Pull {
    side: Side,
    /// The part of the way that is enough.
    part: f64,
    y: f64,
}

struct Swipe {
    thread: Option<ThreadKey>,
    pressed: Cell<Point>,
    way: Cell<f64>,
    /// What this swipe is for, once that is known. A swipe for nothing stays one.
    side: Cell<Option<Option<Side>>>,
    message: RefCell<Option<(Ref<Control>, MessageRef)>>,
    pull: Signal<Option<Pull>>,
}

impl Swipe {
    fn begin(&self, area: &Ref<Grid>, left: bool) -> Option<Side> {
        if self.thread.is_none() && ui().is_phone() && !ui().can_go_back() && ui().query.with(String::is_empty) {
            return folder_beside(if left { 1 } else { -1 }).map(|id| Side::Folder(id, !left));
        }
        if !left {
            let back = match self.thread {
                Some(thread) => ui().is_phone() || thread.topic.is_some(),
                None => ui().can_go_back(),
            };
            return back.then_some(Side::Back);
        }
        let (row, message) = message_near(self.thread?, area, self.pressed.get())?;
        *self.message.borrow_mut() = Some((row, message));
        Some(Side::Reply)
    }

    fn moved(&self, area: &Ref<Grid>, e: &SwipeGestureEventArgs) {
        e.set_handled(true);
        self.way.set(self.way.get() - e.delta().x);
        let side = self.side.get().unwrap_or_else(|| {
            let side = untrack(|| self.begin(area, e.delta().x > 0.0));
            self.side.set(Some(side));
            side
        });
        let Some(side) = side else { return };
        let way = if matches!(side, Side::Back | Side::Folder(_, true)) { self.way.get() } else { -self.way.get() }.max(0.0);
        if let Some((row, _)) = self.message.borrow().as_ref() {
            shift(row, -pulled(way));
        }
        self.pull.set_if_changed(Some(Pull { side, part: (way / ENOUGH).min(1.0), y: self.pressed.get().y }));
    }

    fn ended(&self) {
        self.way.set(0.0);
        self.side.set(None);
        let message = self.message.borrow_mut().take();
        if !self.pull.is_alive() {
            return;
        }
        let Some(Pull { side, part, .. }) = self.pull.get_untracked() else { return };
        self.pull.set(None);
        if let Some((row, _)) = &message {
            shift_back(row.clone());
        }
        if part < 1.0 {
            return;
        }
        match (side, self.thread, message) {
            (Side::Reply, Some(thread), Some((_, message))) => ui().reply_to(thread, &message, String::new()),
            (Side::Folder(id, _), ..) => open_folder(id),
            (Side::Back, Some(_), _) if !untrack(|| ui().is_phone()) => ui().leave_chat(),
            (Side::Back, ..) => {
                ui().back();
            }
            _ => {}
        }
    }
}

/// How far a message follows a finger: less and less.
fn pulled(way: f64) -> f64 {
    88.0 * (1.0 - (-way / 88.0).exp())
}

fn shift(row: &Ref<Control>, x: f64) {
    row.set_render_transform(if x == 0.0 { None } else { Some(Rc::new(ImmutableTransform::new(Matrix::create_translation(x, 0.0)))) });
}

/// Lets a message slide to its place again.
fn shift_back(row: Ref<Control>) {
    let Some(from) = row.render_transform().map(|moved| moved.value().m31) else { return };
    slide(row, from, None);
}

fn slide(row: Ref<Control>, from: f64, began: Option<f64>) {
    MediaContext::instance().request_animation_frame(move |time| {
        let now = time.total_seconds();
        let began = began.unwrap_or(now);
        let left = 1.0 - ((now - began) / 0.18).clamp(0.0, 1.0);
        shift(&row, from * left * left * left);
        if left > 0.0 {
            slide(row, from, Some(began));
        }
    });
}

/// Takes the swipes over what it holds. In the messages of a thread a swipe to the left answers one.
#[component(rerender, always)]
pub fn SwipeArea(#[prop(default = None)] thread: Option<ThreadKey>, children: Element) -> Element {
    let area: NodeRef<Grid> = use_hook(NodeRef::new);
    let swipe: Rc<Swipe> = use_hook(|| {
        Rc::new(Swipe {
            thread,
            pressed: Cell::default(),
            way: Cell::new(0.0),
            side: Cell::new(None),
            message: RefCell::default(),
            pull: signal(None),
        })
    });
    let (pressed, moved, ended) = (swipe.clone(), swipe.clone(), swipe.clone());
    rsx! {
        Grid {
            node_ref(area),
            with(move |root| {
                let recognizer = SwipeGestureRecognizer::new();
                recognizer.set_can_horizontally_swipe(true);
                recognizer.set_can_vertically_swipe(false);
                recognizer.set_threshold(START);
                root.gesture_recognizers().add(recognizer);
                let (at, pressed) = (root.downgrade(), pressed.clone());
                let _ = root.add_handler_with(
                    InputElement::pointer_pressed_event(),
                    move |_: &Interactive, e: &PointerPressedEventArgs| {
                        if let Some(root) = at.upgrade() {
                            pressed.pressed.set(e.get_position(Some(&root)));
                        }
                    },
                    RoutingStrategies::TUNNEL,
                    true,
                );
            }),
            on_swipe_gesture: move |e| {
                if let Some(area) = Some(area).filter(|_| moved.pull.is_alive()).and_then(|area| area.get()) {
                    moved.moved(&area, e);
                }
            },
            on_swipe_gesture_ended: move |_| ended.ended(),
            { children }
            SwipeMark { pull: swipe.pull }
        }
    }
}

/// The sign of what happens when the finger is lifted.
#[component(rerender)]
fn SwipeMark(pull: Signal<Option<Pull>>) -> Element {
    let p = theme().palette();
    let Some(Pull { side, part, y }) = pull.get() else { return border().is_visible(false).into_element() };
    let (path, edge) = match side {
        Side::Back => (icons::BACK, HorizontalAlignment::Left),
        Side::Reply => (icons::REPLY, HorizontalAlignment::Right),
        Side::Folder(_, true) => (icons::LEFT, HorizontalAlignment::Left),
        Side::Folder(_, false) => (icons::RIGHT, HorizontalAlignment::Right),
    };
    let ready = part >= 1.0;
    rsx! {
        Border {
            width: 38.0,
            height: 38.0,
            corner_radius: 19.0,
            margin: (12.0, (y - 19.0).max(6.0), 12.0, 0.0),
            horizontal_alignment: edge,
            vertical_alignment: VerticalAlignment::Top,
            is_hit_test_visible: false,
            opacity: part,
            background: color(if ready { p.accent_fill } else { p.surface_elevated }),
            Icon { path, size: 20.0, color: if ready { p.text_on_accent } else { p.text_primary } }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_follows_a_finger_less_and_less() {
        assert_eq!(pulled(0.0), 0.0);
        assert!(pulled(20.0) > 15.0);
        assert!(pulled(ENOUGH) > 40.0 && pulled(ENOUGH) < ENOUGH);
        assert!(pulled(1000.0) <= 88.0);
    }
}
