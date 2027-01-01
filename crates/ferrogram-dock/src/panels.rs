//! Two side panels around a middle part.
//!
//! A pinned panel has its own space beside the middle. A panel at the edge leaves only a narrow
//! strip there and slides over the middle when it is opened. A hidden panel leaves nothing, and
//! slides over the middle too when something opens it. The panel is the same control in all three
//! states, so what it shows keeps its place.

use ferrogram_theme::{Palette, Radius, Theme};
use ferroui_base::input::{Cursor, InputElement, StandardCursorType};
use ferroui_base::animation::easings::CubicEaseOut;
use ferroui_base::layout::{HorizontalAlignment, Layoutable};
use ferroui_base::{Ref, Visual};
use ferroui_view::prelude::*;
use ferroui_view::transition_eased;
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Beside the middle.
    Pinned,
    /// A strip at the edge; the panel slides out when it is needed.
    Edge,
    Hidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// The width of the strip of a panel at the edge.
pub const STRIP: f64 = 44.0;
/// The least space left to the middle.
pub const MIDDLE: f64 = 380.0;

#[derive(Clone)]
pub struct Panel {
    pub place: Memo<Place>,
    /// The width it was given last.
    pub width: Memo<f64>,
    pub least: f64,
    pub most: f64,
    /// Whether it is open over the middle. It means nothing while the panel is pinned.
    pub open: Signal<bool>,
    /// Keeps a new width, when the user lets the edge go.
    pub resized: Rc<dyn Fn(f64)>,
    pub view: Rc<dyn Fn() -> Element>,
    pub strip: Rc<dyn Fn() -> Element>,
}

/// The width of a panel in a window: what was asked for, when the middle keeps enough.
pub fn fitted(width: f64, least: f64, most: f64, window: f64, taken: f64) -> f64 {
    let room = (window - taken - MIDDLE).max(least);
    width.clamp(least, most.min(room).max(least))
}

#[component]
pub fn Panels(theme: Memo<Theme>, left: Panel, right: Panel, middle: Rc<dyn Fn() -> Element>) -> Element {
    let window = signal(1280.0_f64);
    let moving = signal(None::<(Side, f64)>);

    let wanted = move |side: Side, panel: &Panel| match moving.get() {
        Some((moved, width)) if moved == side => width,
        _ => panel.width.get(),
    };
    let left_width = {
        let left = left.clone();
        memo(move |_| fitted(wanted(Side::Left, &left), left.least, left.most, window.get(), 0.0))
    };
    let space = |panel: &Panel, width: Memo<f64>| {
        let place = panel.place;
        memo(move |_| match place.get() {
            Place::Pinned => width.get(),
            Place::Edge => STRIP,
            Place::Hidden => 0.0,
        })
    };
    let left_space = space(&left, left_width);
    let right_width = {
        let right = right.clone();
        memo(move |_| {
            let taken = if right.place.get() == Place::Pinned { left_space.get() } else { 0.0 };
            fitted(wanted(Side::Right, &right), right.least, right.most, window.get(), taken)
        })
    };
    let right_space = space(&right, right_width);

    let over = {
        let (left, right) = (left.clone(), right.clone());
        memo(move |_| {
            let is_over = |panel: &Panel| panel.place.get() != Place::Pinned && panel.open.get();
            is_over(&left) || is_over(&right)
        })
    };
    let (close_left, close_right) = (left.open, right.open);

    rsx! {
        Grid {
            clip_to_bounds: true,
            on_size_changed: move |e| {
                window.set_if_changed(e.new_size().width);
            },
            Border {
                margin: move || (left_space.get(), 0.0, right_space.get(), 0.0),
                { middle() }
            }
            Strip { side: Side::Left, panel: left.clone(), theme }
            Strip { side: Side::Right, panel: right.clone(), theme }
            // A press beside an open panel closes it and does nothing else.
            Border {
                is_visible: move || over.get(),
                background: Palette::color(0x01000000),
                on_pointer_pressed: move |e| {
                    close_left.set_if_changed(false);
                    close_right.set_if_changed(false);
                    e.set_handled(true);
                },
            }
            PanelFrame { side: Side::Left, panel: left, width: left_width, moving, theme }
            PanelFrame { side: Side::Right, panel: right, width: right_width, moving, theme }
        }
    }
}

#[component]
fn Strip(side: Side, panel: Panel, theme: Memo<Theme>) -> Element {
    let place = panel.place;
    let strip = panel.strip;
    rsx! {
        Border {
            width: STRIP,
            horizontal_alignment: match side {
                Side::Left => HorizontalAlignment::Left,
                Side::Right => HorizontalAlignment::Right,
            },
            is_visible: move || place.get() == Place::Edge,
            background: move || Palette::color(theme.get().palette().sidebar_bg),
            border_brush: move || Palette::color(theme.get().palette().divider),
            border_thickness: match side {
                Side::Left => (0.0, 0.0, 1.0, 0.0),
                Side::Right => (1.0, 0.0, 0.0, 0.0),
            },
            { strip() }
        }
    }
}

#[component]
fn PanelFrame(
    side: Side,
    panel: Panel,
    width: Memo<f64>,
    moving: Signal<Option<(Side, f64)>>,
    theme: Memo<Theme>,
) -> Element {
    let place = panel.place;
    let open = panel.open;
    let pinned = move || place.get() == Place::Pinned;
    let shown = memo(move |_| pinned() || open.get());
    let view = panel.view.clone();
    let slide = transitions([
        transition_eased(Layoutable::margin_property(), ms(170), CubicEaseOut::new()),
        transition(Visual::opacity_property(), ms(120)),
    ]);
    let edge_radius = move || {
        if pinned() {
            return (0.0, 0.0, 0.0, 0.0);
        }
        match side {
            Side::Left => (0.0, Radius::SURFACE, Radius::SURFACE, 0.0),
            Side::Right => (Radius::SURFACE, 0.0, 0.0, Radius::SURFACE),
        }
    };
    rsx! {
        Border {
            width: move || width.get(),
            horizontal_alignment: match side {
                Side::Left => HorizontalAlignment::Left,
                Side::Right => HorizontalAlignment::Right,
            },
            // Open at the edge, it lies beside its strip.
            margin: move || {
                let strip = if place.get() == Place::Edge { STRIP } else { 0.0 };
                let gap = if shown.get() { strip } else { strip - 24.0 };
                match side {
                    Side::Left => (gap, 0.0, 0.0, 0.0),
                    Side::Right => (0.0, 0.0, gap, 0.0),
                }
            },
            is_visible: move || shown.get(),
            opacity: move || if shown.get() { 1.0 } else { 0.0 },
            transitions: slide,
            background: move || Palette::color(theme.get().palette().sidebar_bg),
            border_brush: move || {
                let p = theme.get().palette();
                Palette::color(if pinned() { p.divider } else { p.border_subtle })
            },
            border_thickness: match side {
                Side::Left => (0.0, 0.0, 1.0, 0.0),
                Side::Right => (1.0, 0.0, 0.0, 0.0),
            },
            corner_radius: edge_radius,
            box_shadow: move || {
                let strength = if pinned() { 0 } else if theme.get().dark { 0x80000000 } else { 0x33000000 };
                shadow(0.0, 6.0, 28.0, argb(strength))
            },
            Grid {
                { view() }
                Grip { side, panel: panel.clone(), width, moving, theme }
            }
        }
    }
}

/// The edge that changes the width of a panel.
#[component]
fn Grip(
    side: Side,
    panel: Panel,
    width: Memo<f64>,
    moving: Signal<Option<(Side, f64)>>,
    theme: Memo<Theme>,
) -> Element {
    let start: Rc<Cell<Option<(f64, f64)>>> = Rc::new(Cell::new(None));
    let over = signal(false);
    let element: NodeRef<ferroui_controls::Border> = NodeRef::new();
    let sign = match side {
        Side::Left => 1.0,
        Side::Right => -1.0,
    };
    let active = move || over.get() || moving.get().is_some_and(|(moved, _)| moved == side);
    let (pressed, moved, released) = (start.clone(), start.clone(), start);
    let resized = panel.resized.clone();
    let (least, most) = (panel.least, panel.most);
    rsx! {
        Border {
            node_ref(element),
            width: 7.0,
            horizontal_alignment: match side {
                Side::Left => HorizontalAlignment::Right,
                Side::Right => HorizontalAlignment::Left,
            },
            background: Palette::color(0x00000000),
            cursor: Cursor::new(StandardCursorType::SizeWestEast),
            on_pointer_entered: move |_| over.set(true),
            on_pointer_exited: move |_| over.set(false),
            on_pointer_pressed: move |e| {
                if let Some(control) = element.get() {
                    // The position in the window: the edge itself moves.
                    pressed.set(Some((e.get_position(None).x, width.get_untracked())));
                    let control: Ref<InputElement> = control.upcast();
                    e.pointer().capture(Some(&control));
                    e.set_handled(true);
                }
            },
            on_pointer_moved: move |e| {
                if let Some((from, width)) = moved.get() {
                    let next = width + (e.get_position(None).x - from) * sign;
                    moving.set_if_changed(Some((side, next.round().clamp(least, most))));
                }
            },
            on_pointer_released: move |e| {
                if released.take().is_some() {
                    e.pointer().capture(None);
                    if moving.get_untracked().is_some() {
                        resized(width.get_untracked());
                        moving.set(None);
                    }
                }
            },
            Border {
                width: 2.0,
                is_hit_test_visible: false,
                horizontal_alignment: match side {
                    Side::Left => HorizontalAlignment::Right,
                    Side::Right => HorizontalAlignment::Left,
                },
                opacity: move || if active() { 1.0 } else { 0.0 },
                background: move || Palette::color(theme.get().palette().accent),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferroui_platform_core::FerroLocator;
    use ferroui_windowing_contracts::input::StandardCursorType;
    use ferroui_windowing_contracts::platform::{ICursorFactory, ICursorImpl};

    /// The splitters ask the platform for a pointer.
    struct NoPointer;

    impl ICursorImpl for NoPointer {
        fn dispose(&self) {}

        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    }

    impl ICursorFactory for NoPointer {
        fn get_cursor(&self, _: StandardCursorType) -> Rc<dyn ICursorImpl> {
            Rc::new(NoPointer)
        }
    }

    #[test]
    fn a_panel_leaves_enough_to_the_middle() {
        assert_eq!(fitted(340.0, 260.0, 520.0, 1400.0, 0.0), 340.0);
        assert_eq!(fitted(900.0, 260.0, 520.0, 1400.0, 0.0), 520.0);
        assert_eq!(fitted(500.0, 260.0, 520.0, 1100.0, 340.0), 380.0);
        // A very narrow window gives the panel its least width.
        assert_eq!(fitted(500.0, 260.0, 520.0, 500.0, 100.0), 260.0);
    }

    #[test]
    fn the_middle_makes_room_only_for_pinned_panels() {
        FerroLocator::current_mutable().bind::<dyn ICursorFactory>().to_constant(Rc::new(NoPointer));
        let owner = Owner::new_root();
        owner.with(|| {
            let place = signal(Place::Pinned);
            let opened = signal(false);
            let panel = move |place: Signal<Place>| Panel {
                place: memo(move |_| place.get()),
                width: memo(|_| 300.0),
                least: 200.0,
                most: 500.0,
                open: opened,
                resized: Rc::new(|_| {}),
                view: Rc::new(|| border().into_element()),
                strip: Rc::new(|| border().into_element()),
            };
            let middle: NodeRef<ferroui_controls::Border> = NodeRef::new();
            let view = rsx! {
                Panels {
                    theme: memo(|_| Theme::default()),
                    left: panel(place),
                    right: panel(signal(Place::Hidden)),
                    middle: Rc::new(move || rsx! { Border { node_ref(middle) } }) as Rc<dyn Fn() -> Element>,
                }
            };
            let root = view.mount();
            let space = || middle.get().and_then(|m| m.parent()).and_then(|p| p.cast::<ferroui_controls::Border>());
            assert_eq!(space().expect("the middle is in a border").margin().left, 300.0);
            place.set(Place::Edge);
            assert_eq!(space().expect("the middle stays").margin().left, STRIP);
            place.set(Place::Hidden);
            assert_eq!(space().expect("the middle stays").margin().left, 0.0);
            drop(root);
        });
        owner.dispose();
    }
}
