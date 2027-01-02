//! How things move. `docs/motion.md` says why, and has the table of every animation there is.
//!
//! This is the only file that names a duration, a curve, a distance or a spring. A view says what
//! happens to a part of it: it [`arrives`], it [`leaves`], it has [`moved_from`] another place, it
//! [`beats`]. All of it runs in the compositor: nothing here is called again while something moves.

use ferroui_base::animation::easings::{Easing, IEasing};
use ferroui_base::numerics::Vector2;
use ferroui_base::rendering::composition::animations::{
    AnimationDelayBehavior, AnimationIterationBehavior, AnimationStopBehavior, CompositionEasingFunction,
    ICompositionAnimation, ICompositionAnimationBase, ScalarKeyFrameAnimation,
};
use ferroui_base::rendering::composition::{
    CompositionVisual, Compositor, ElementComposition, ICompositionObjectAnimations,
};
use ferroui_base::threading::{DispatcherPriority, DispatcherTimer};
use ferroui_base::{ferro_thread_local, ObjectType, Point, Rect, Ref, Upcast, Vector3D, Visual, WeakRef};
use ferroui_controls::animation::{BasicConnectedAnimationConfiguration, ConnectedAnimation, ConnectedAnimationService};
use ferroui_controls::hosting::ElementCompositionPreview;
use ferroui_controls::primitives::ToggleButton;
use ferroui_controls::{Button, ScrollViewer};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::time::Duration;

/// The answer to the pointer, and colors.
pub const BLINK: Duration = Duration::from_millis(83);
/// What leaves, and small parts that arrive.
pub const QUICK: Duration = Duration::from_millis(167);
/// What arrives, and what changes its place.
pub const STEADY: Duration = Duration::from_millis(250);
/// Connected animations, and whole pages on a phone.
pub const CALM: Duration = Duration::from_millis(333);
/// Between parts that come in together, for the first [`STEPS`] of them.
pub const STEP: Duration = Duration::from_millis(20);
pub const STEPS: usize = 8;

/// Distances in pixels.
const STEP_IN: f64 = 8.0;
const RISE: f64 = 16.0;

/// How much of it there is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Amount {
    #[default]
    Full,
    /// Nothing changes its place or its size: things fade.
    Calm,
    Off,
}

/// How something arrives or leaves. Away is the same way back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Way {
    /// It is there, or not any more.
    Fade,
    /// A page or a part of it: up by a little.
    Up,
    /// A bar or a notice: up out of the edge below it.
    Rise,
    /// A bar at the top: down out of the edge above it.
    Drop,
    /// A page that lies to the right, and one that lies to the left.
    Right,
    Left,
    /// A page of a phone, which comes from its edge.
    Page,
    /// A panel: by its whole width, out of the edge at its left or at its right.
    FromLeft,
    FromRight,
    /// By its whole height, out of the lower edge: a keyboard.
    FromBelow,
    /// A surface above the others: a picker, a dialog.
    Surface,
    /// What opens below the button that was pressed.
    Menu,
    /// A mark: a counter, a tick, a button that is round.
    Mark,
    /// A mark to be happy about: a reaction, a sticker.
    Joy,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Shape {
    x: f64,
    y: f64,
    scale: f64,
    /// How many of its own widths it goes beside, and of its own heights below.
    widths: f64,
    heights: f64,
    spring: Option<Spring>,
}

impl Shape {
    fn by_its_size(&self) -> bool {
        (self.widths, self.heights) != (0.0, 0.0)
    }

    /// The place beside an element, by its size.
    fn beside(&self) -> String {
        let Shape { widths, heights, .. } = self;
        format!("Vector3(this.Target.Size.X * {widths:?}, this.Target.Size.Y * {heights:?}, 0.0)")
    }
}

impl Way {
    fn shape(self) -> Shape {
        let shape = |x, y, scale, spring| Shape { x, y, scale, widths: 0.0, heights: 0.0, spring };
        match self {
            Way::Fade => shape(0.0, 0.0, 1.0, None),
            Way::Up => shape(0.0, STEP_IN, 1.0, None),
            Way::Rise => shape(0.0, RISE, 1.0, None),
            Way::Drop => shape(0.0, -RISE, 1.0, None),
            Way::Right => shape(RISE, 0.0, 1.0, None),
            Way::Left => shape(-RISE, 0.0, 1.0, None),
            Way::Page => shape(4.0 * RISE, 0.0, 1.0, None),
            Way::FromLeft => Shape { widths: -1.0, ..shape(0.0, 0.0, 1.0, None) },
            Way::FromRight => Shape { widths: 1.0, ..shape(0.0, 0.0, 1.0, None) },
            Way::FromBelow => Shape { heights: 1.0, ..shape(0.0, 0.0, 1.0, None) },
            Way::Surface => shape(0.0, STEP_IN, 0.96, None),
            Way::Menu => shape(0.0, -STEP_IN, 0.96, None),
            Way::Mark => shape(0.0, 0.0, 0.6, Some(FIRM)),
            Way::Joy => shape(0.0, 0.0, 0.6, Some(LIVELY)),
        }
    }
}

/// A spring by its damping and its stiffness, for a mass of one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    damping: f32,
    stiffness: f32,
}

/// Small parts: presses, marks, switches.
pub const FIRM: Spring = Spring { damping: 0.9, stiffness: 1400.0 };
/// Large parts: panels, rows that are swiped, the viewer.
pub const SOFT: Spring = Spring { damping: 0.9, stiffness: 700.0 };
/// What makes happy.
pub const LIVELY: Spring = Spring { damping: 0.6, stiffness: 800.0 };

impl Spring {
    /// The time of one swing of it without its damping.
    pub fn period(self) -> Duration {
        Duration::from_secs_f32(std::f32::consts::TAU / self.stiffness.sqrt())
    }
}

ferro_thread_local! {
    static AMOUNT: Cell<Amount> = const { Cell::new(Amount::Full) };
    static MADE: RefCell<Option<Made>> = const { RefCell::new(None) };
}

pub fn set_amount(amount: Amount) {
    AMOUNT.with(|held| held.set(amount));
}

pub fn amount() -> Amount {
    AMOUNT.with(Cell::get)
}

/// The animations that were made for a compositor: the parts of the window share them, and start
/// them with values of their own.
struct Made {
    compositor: Weak<Compositor>,
    arrivals: HashMap<(Way, usize), Arrival>,
    departures: HashMap<Way, Rc<dyn ICompositionAnimationBase>>,
}

#[derive(Clone)]
struct Arrival {
    group: Rc<dyn ICompositionAnimationBase>,
    /// The part that is told before each start how opaque the element is when it is there.
    opacity: Option<Rc<ScalarKeyFrameAnimation>>,
}

fn with_made<R>(compositor: &Rc<Compositor>, run: impl FnOnce(&mut Made) -> R) -> R {
    MADE.with(|made| {
        let mut made = made.borrow_mut();
        if !made.as_ref().is_some_and(|made| std::ptr::eq(made.compositor.as_ptr(), Rc::as_ptr(compositor))) {
            *made = Some(Made { compositor: Rc::downgrade(compositor), arrivals: HashMap::new(), departures: HashMap::new() });
        }
        run(made.as_mut().expect("it was just made"))
    })
}

// ---- Curves ---------------------------------------------------------------------------------

fn curve(compositor: &Compositor, (x1, y1): (f32, f32), (x2, y2): (f32, f32)) -> Rc<dyn IEasing> {
    let curve = CompositionEasingFunction::create_cubic_bezier_easing_function(compositor, Vector2::new(x1, y1), Vector2::new(x2, y2));
    curve.as_rc().clone()
}

/// What arrives is fast at first and settles.
fn enter(compositor: &Compositor) -> Rc<dyn IEasing> {
    curve(compositor, (0.0, 0.0), (0.0, 1.0))
}

/// What leaves begins slowly.
fn leave(compositor: &Compositor) -> Rc<dyn IEasing> {
    curve(compositor, (1.0, 0.0), (1.0, 1.0))
}

/// From one place to another.
fn travel(compositor: &Compositor) -> Rc<dyn IEasing> {
    curve(compositor, (0.55, 0.55), (0.0, 1.0))
}

fn linear(compositor: &Compositor) -> Rc<dyn IEasing> {
    curve(compositor, (0.0, 0.0), (1.0, 1.0))
}

// ---- Where a visual is ----------------------------------------------------------------------

fn compositor_of(visual: &Visual) -> Option<Rc<Compositor>> {
    visual.presentation_source().and_then(|source| source.renderer().compositor())
}

/// Runs `run` with the compositor's side of `element` before the next frame goes there, when the
/// new layout is known to it.
fn before_frame(element: &Visual, run: impl FnOnce(&Visual, &CompositionVisual) + 'static) {
    let Some(compositor) = compositor_of(element) else { return };
    let element = element.to_ref().downgrade();
    compositor.request_composition_update(move || {
        let Some(element) = element.upgrade() else { return };
        if let Some(composition) = ElementComposition::get_element_visual(&element) {
            run(&element, &composition);
        }
    });
}

/// Scales about the middle from here on.
fn center(element: &Visual, composition: &CompositionVisual) {
    let size = element.bounds().size();
    composition.set_center_point(Vector3D::new(size.width / 2.0, size.height / 2.0, 0.0));
}

fn center_now(element: &Visual) {
    if let Some(composition) = ElementComposition::get_element_visual(element) {
        center(element, &composition);
    }
}

const NO_SCALE: Vector3D = Vector3D { x: 1.0, y: 1.0, z: 1.0 };

fn scale_of(scale: f64) -> Vector3D {
    Vector3D::new(scale, scale, 1.0)
}

// ---- Arriving and leaving -------------------------------------------------------------------

fn arrival(compositor: &Rc<Compositor>, way: Way, step: usize) -> Arrival {
    let shape = way.shape();
    let group = compositor.create_animation_group();
    let time = if shape.spring.is_some() || way == Way::Fade { QUICK } else if way == Way::Page { CALM } else { STEADY };
    // Within a delay it is at its first value. Without one it would be at its last for a frame.
    let delay = Duration::from_millis(1) + STEP * step as u32;

    // A panel comes out of its edge as it is.
    let opacity = (!shape.by_its_size()).then(|| {
        let opacity = compositor.create_scalar_key_frame_animation();
        opacity.set_target(Some("Opacity".to_owned()));
        opacity.insert_key_frame(0.0, 0.0);
        // Not `this.FinalValue`, which is what the property has at the start: an arrival that
        // interrupts another one would end where that one was, and leave the element half faded.
        opacity.insert_expression_key_frame(1.0, "there", Some(Easing::from_rc(linear(compositor))));
        opacity.set_duration(QUICK);
        opacity.set_delay_time(delay);
        opacity.set_delay_behavior(AnimationDelayBehavior::SetInitialValueBeforeDelay);
        group.add(opacity.clone());
        opacity
    });

    if (shape.x, shape.y) != (0.0, 0.0) || shape.by_its_size() {
        let place = compositor.create_vector3d_key_frame_animation();
        place.set_target(Some("Translation".to_owned()));
        match shape.by_its_size() {
            false => place.insert_key_frame(0.0, Vector3D::new(shape.x, shape.y, 0.0)),
            true => place.insert_expression_key_frame(0.0, &shape.beside(), None),
        }
        place.insert_key_frame_with_easing(1.0, Vector3D::default(), enter(compositor));
        place.set_duration(time);
        place.set_delay_time(delay);
        place.set_delay_behavior(AnimationDelayBehavior::SetInitialValueBeforeDelay);
        group.add(place);
    }
    if let Some(spring) = shape.spring {
        group.add(spring_to(compositor, "Scale", Some(scale_of(shape.scale)), NO_SCALE, spring));
    } else if shape.scale != 1.0 {
        let size = compositor.create_vector3d_key_frame_animation();
        size.set_target(Some("Scale".to_owned()));
        size.insert_key_frame(0.0, scale_of(shape.scale));
        size.insert_key_frame_with_easing(1.0, NO_SCALE, enter(compositor));
        size.set_duration(time);
        size.set_delay_time(delay);
        size.set_delay_behavior(AnimationDelayBehavior::SetInitialValueBeforeDelay);
        group.add(size);
    }
    Arrival { group, opacity }
}

fn departure(compositor: &Rc<Compositor>, way: Way) -> Rc<dyn ICompositionAnimationBase> {
    let shape = way.shape();
    let group = compositor.create_animation_group();

    if !shape.by_its_size() {
        let opacity = compositor.create_scalar_key_frame_animation();
        opacity.set_target(Some("Opacity".to_owned()));
        opacity.insert_expression_key_frame(0.0, "this.StartingValue", None);
        opacity.insert_key_frame_with_easing(1.0, 0.0, linear(compositor));
        opacity.set_duration(QUICK);
        group.add(opacity);
    }

    if (shape.x, shape.y) != (0.0, 0.0) || shape.by_its_size() {
        let place = compositor.create_vector3d_key_frame_animation();
        place.set_target(Some("Translation".to_owned()));
        match shape.by_its_size() {
            false => place.insert_key_frame_with_easing(1.0, Vector3D::new(shape.x, shape.y, 0.0), leave(compositor)),
            true => place.insert_expression_key_frame(1.0, &shape.beside(), Some(Easing::from_rc(leave(compositor)))),
        }
        place.set_duration(QUICK);
        group.add(place);
    }
    if shape.scale != 1.0 {
        let size = compositor.create_vector3d_key_frame_animation();
        size.set_target(Some("Scale".to_owned()));
        size.insert_key_frame_with_easing(1.0, scale_of(shape.scale), leave(compositor));
        size.set_duration(QUICK);
        group.add(size);
    }
    group
}

/// What there is of `way` with the amount that is set.
fn allowed(way: Way) -> Option<Way> {
    match amount() {
        Amount::Full => Some(way),
        Amount::Calm => Some(Way::Fade),
        Amount::Off => None,
    }
}

fn play_arrival(element: &Visual, way: Way, step: usize) {
    let Some(way) = allowed(way) else { return };
    before_frame(element, move |element, composition| {
        if !element.is_visible() {
            return;
        }
        let compositor = composition.compositor().clone();
        center(element, composition);
        let animation = with_made(&compositor, |made| {
            made.arrivals.entry((way, step)).or_insert_with(|| arrival(&compositor, way, step)).clone()
        });
        if let Some(opacity) = &animation.opacity {
            opacity.set_scalar_parameter("there", element.opacity() as f32);
        }
        composition.start_animation_group(&*animation.group);
    });
}

/// Each time `element` comes into the window or is shown again, it arrives.
pub fn arrives<T: ObjectType + Upcast<Visual>>(element: &Ref<T>, way: Way) {
    arrives_after(element, way, 0);
}

/// The same as the `step`th of parts that come in together.
pub fn arrives_after<T: ObjectType + Upcast<Visual>>(element: &Ref<T>, way: Way, step: usize) {
    let element: Ref<Visual> = element.clone().upcast();
    let step = step.min(STEPS);
    let weak = element.downgrade();
    element
        .attached_to_visual_tree(move |_| {
            if let Some(element) = weak.upgrade() {
                play_arrival(&element, way, step);
            }
        })
        .detach();
    arrives_when_shown(&element, way, step);
}

/// Each time it is shown again, and not when it comes into the window.
fn arrives_when_shown(element: &Ref<Visual>, way: Way, step: usize) {
    element
        .property_changed(move |e| {
            if e.property() == Visual::is_visible_property().as_property() && e.get_new_value::<bool>() {
                if let Some(element) = e.sender().downcast_ref::<Visual>() {
                    play_arrival(element, way, step);
                }
            }
        })
        .detach();
}

/// Once, when `element` comes into the window for the first time: a row that is new to its list.
pub fn arrives_once<T: ObjectType + Upcast<Visual>>(element: &Ref<T>, way: Way) {
    let element: Ref<Visual> = element.clone().upcast();
    let (weak, done) = (element.downgrade(), Cell::new(false));
    element
        .attached_to_visual_tree(move |_| {
            if let Some(element) = weak.upgrade().filter(|_| !done.replace(true)) {
                play_arrival(&element, way, 0);
            }
        })
        .detach();
}

/// It arrives now, whether it was there before or not: a list that shows another folder.
pub fn arrives_now<T: ObjectType + Upcast<Visual>>(element: &Ref<T>, way: Way) {
    play_arrival(&element.clone().upcast(), way, 0);
}

/// Each time `element` is hidden or taken out of the window, it leaves. It takes no input any more
/// then. Not for the rows of a list: what is taken out is drawn once more for it.
pub fn leaves<T: ObjectType + Upcast<Visual>>(element: &Ref<T>, way: Way) {
    let element: Ref<Visual> = element.clone().upcast();
    let weak = element.downgrade();
    // The amount may have changed since it was there last.
    let prepare = move |element: &WeakRef<Visual>| {
        let Some(element) = element.upgrade() else { return };
        let Some(compositor) = compositor_of(&element) else { return };
        let animation = allowed(way).map(|way| {
            with_made(&compositor, |made| made.departures.entry(way).or_insert_with(|| departure(&compositor, way)).clone())
        });
        ElementComposition::set_implicit_hide_animation(&element, animation);
    };
    let again = weak.clone();
    element.attached_to_visual_tree(move |_| prepare(&weak)).detach();
    element
        .property_changed(move |e| {
            if e.property() == Visual::is_visible_property().as_property() && e.get_new_value::<bool>() {
                prepare(&again);
            }
        })
        .detach();
}

/// `element` is taken out of the window next, and leaves: a row that was deleted. Only for the few
/// that go now.
pub fn leaves_now<T: ObjectType + Upcast<Visual>>(element: &Ref<T>, way: Way) {
    let element: Ref<Visual> = element.clone().upcast();
    let Some(compositor) = compositor_of(&element) else { return };
    let animation = allowed(way).map(|way| {
        with_made(&compositor, |made| made.departures.entry(way).or_insert_with(|| departure(&compositor, way)).clone())
    });
    center_now(&element);
    ElementComposition::set_implicit_hide_animation(&element, animation);
}

/// A panel that is opened and closed. One that is open from the start is there with the window.
pub fn opens_and_closes<T: ObjectType + Upcast<Visual>>(element: &Ref<T>, way: Way) {
    arrives_when_shown(&element.clone().upcast(), way, 0);
    leaves(element, way);
}

/// Both of them, the same way.
pub fn comes_and_goes<T: ObjectType + Upcast<Visual>>(element: &Ref<T>, way: Way) {
    arrives(element, way);
    leaves(element, way);
}

// ---- Changing its place ---------------------------------------------------------------------

/// The layout has put `element` somewhere else, and it was `x` and `y` beside there before: it
/// goes from there. Called before the frame with the new layout. What is still on its way goes on
/// from where it is.
pub fn moved_from<T: ObjectType + Upcast<Visual>>(element: &Ref<T>, x: f64, y: f64) {
    if amount() != Amount::Full || (x, y) == (0.0, 0.0) {
        return;
    }
    before_frame(&element.clone().upcast(), move |_, composition| {
        let compositor = composition.compositor();
        let place = compositor.create_vector3d_key_frame_animation();
        place.insert_expression_key_frame(0.0, &format!("this.StartingValue + Vector3({x:?}, {y:?}, 0.0)"), None);
        place.insert_key_frame_with_easing(1.0, Vector3D::default(), travel(compositor));
        place.set_duration(STEADY);
        place.set_stop_behavior(AnimationStopBehavior::LeaveCurrentValue);
        composition.start_animation("Translation", &*place);
    });
}

/// A new one at the end of others that make room for it: it comes along with them, from `y` below.
pub fn joins<T: ObjectType + Upcast<Visual>>(element: &Ref<T>, y: f64) {
    let whole = amount() == Amount::Full;
    play_arrival(&element.clone().upcast(), Way::Fade, 0);
    if whole {
        moved_from(element, 0.0, y);
    }
}

/// Of several things one has the mark `name`, and `element` is that mark now: it comes from where
/// it was before.
pub fn marks<T: ObjectType + Upcast<Visual>>(element: &Ref<T>, name: &'static str) {
    ferro_thread_local! {
        static PLACES: RefCell<HashMap<&'static str, Point>> = RefCell::default();
    }
    let element: Ref<Visual> = element.clone().upcast();
    let weak = element.downgrade();
    element
        .attached_to_visual_tree(move |_| {
            let Some(element) = weak.upgrade() else { return };
            let Some(compositor) = compositor_of(&element) else { return };
            let weak = weak.clone();
            drop(element);
            compositor.request_composition_update(move || {
                let Some(element) = weak.upgrade() else { return };
                let Some(now) = bounds_in_window(&element).map(|bounds| bounds.position()) else { return };
                let before = PLACES.with(|places| places.borrow_mut().insert(name, now));
                if let Some(before) = before {
                    moved_from(&element, before.x - now.x, before.y - now.y);
                }
            });
        })
        .detach();
}

/// Where an element lies in its window.
fn bounds_in_window(element: &Visual) -> Option<Rect> {
    let root = element.visual_root()?;
    let at = element.translate_point(Point::new(0.0, 0.0), &root)?;
    Some(Rect::new(at.x, at.y, element.bounds().width, element.bounds().height))
}

/// A spring that brings the property `target` to `to`, from where it is or from `from`.
fn spring_to(
    compositor: &Rc<Compositor>,
    target: &str,
    from: Option<Vector3D>,
    to: Vector3D,
    spring: Spring,
) -> Rc<dyn ICompositionAnimation> {
    let animation = compositor.create_spring_vector3_animation();
    animation.set_target(Some(target.to_owned()));
    animation.set_damping_ratio(spring.damping);
    animation.set_period(spring.period());
    animation.set_initial_value(from.map(Into::into));
    animation.set_final_value(Some(to.into()));
    animation
}

/// Lets `element` go where the finger left it: back to its place, or out to `x`, `y`.
pub fn springs_to<T: ObjectType + Upcast<Visual>>(element: &Ref<T>, x: f64, y: f64, spring: Spring) {
    let still = amount() != Amount::Full;
    before_frame(&element.clone().upcast(), move |_, composition| {
        let to = Vector3D::new(x, y, 0.0);
        if still {
            composition.stop_animation("Translation");
            composition.set_translation(to);
        } else {
            composition.start_animation("Translation", &*spring_to(composition.compositor(), "Translation", None, to, spring));
        }
    });
}

/// Holds `element` `x` and `y` beside its place, as the finger says: at once and with any amount.
pub fn follows<T: ObjectType + Upcast<Visual>>(element: &Ref<T>, x: f64, y: f64) {
    if let Some(composition) = ElementComposition::get_element_visual(&element.clone().upcast()) {
        composition.stop_animation("Translation");
        composition.set_translation(Vector3D::new(x, y, 0.0));
    }
}

/// The ground below `moving` fades as far as that is pulled away: to three tenths after `reach`.
pub fn fades_with<T: ObjectType + Upcast<Visual>, M: ObjectType + Upcast<Visual>>(ground: &Ref<T>, moving: &Ref<M>, reach: f64) {
    let moving: Ref<Visual> = moving.clone().upcast();
    before_frame(&ground.clone().upcast(), move |_, composition| {
        let Some(moving) = ElementComposition::get_element_visual(&moving) else { return };
        let opacity = composition.compositor().create_expression_animation_with("Clamp(1.0 - Abs(moving.Translation.Y) / reach, 0.3, 1.0)");
        opacity.set_reference_parameter("moving", moving);
        opacity.set_scalar_parameter("reach", reach as f32);
        composition.start_animation("Opacity", &*opacity);
    });
}

/// At the top of what scrolls: `element` shrinks and fades while it is scrolled out of sight, and
/// goes more slowly than what follows it.
pub fn recedes<T: ObjectType + Upcast<Visual>>(element: &Ref<T>) {
    let element: Ref<Visual> = element.clone().upcast();
    let weak = element.downgrade();
    element
        .attached_to_visual_tree(move |_| {
            let Some(element) = weak.upgrade().filter(|_| amount() == Amount::Full) else { return };
            before_frame(&element, |element, composition| {
                let scroller = std::iter::successors(element.visual_parent(), |parent| parent.visual_parent())
                    .find_map(|parent| parent.downcast::<ScrollViewer>().ok());
                let Some(scroll) = scroller.and_then(|scroller| ElementCompositionPreview::get_scroll_viewer_manipulation_property_set(&scroller)) else {
                    return;
                };
                let size = element.bounds().size();
                composition.set_center_point(Vector3D::new(size.width / 2.0, size.height, 0.0));
                let height = size.height.max(1.0) as f32;
                let part = "Clamp(1.0 + scroll.Translation.Y / height, 0.0, 1.0)";
                for (target, text) in [
                    ("Scale", format!("Vector3(0.6 + 0.4 * {part}, 0.6 + 0.4 * {part}, 1.0)")),
                    ("Opacity", part.to_owned()),
                ] {
                    let animation = composition.compositor().create_expression_animation_with(&text);
                    animation.set_reference_parameter("scroll", scroll.clone());
                    animation.set_scalar_parameter("height", height);
                    composition.start_animation(target, &*animation);
                }
            });
        })
        .detach();
}

// ---- Answers --------------------------------------------------------------------------------

/// How far something of this size gives way when it is pressed: by three pixels at each side, and
/// by eight percent at most.
pub fn pressed_scale(width: f64, height: f64) -> f64 {
    let longest = width.max(height).max(1.0);
    1.0 - (6.0 / longest).min(0.08)
}

fn press(element: &Visual, pressed: bool) {
    if amount() != Amount::Full {
        return;
    }
    before_frame(element, move |element, composition| {
        center(element, composition);
        let size = element.bounds().size();
        let to = if pressed { scale_of(pressed_scale(size.width, size.height)) } else { NO_SCALE };
        composition.start_animation("Scale", &*spring_to(composition.compositor(), "Scale", None, to, FIRM));
    });
}

/// Every button of the application gives way when it is pressed, whoever made it. Called once.
pub fn buttons_give_way() {
    Button::is_pressed_property()
        .changed()
        .add_class_handler::<Button>(|button, e| {
            // Not the parts of a scroll bar, and no check box with the text beside it.
            let kind = button.get_type();
            if std::ptr::eq(kind, Button::TYPE) || std::ptr::eq(kind, ToggleButton::TYPE) {
                press(button, e.get_new_value::<bool>());
            }
        })
        .detach();
}

/// A counter has grown: it beats once.
pub fn beats<T: ObjectType + Upcast<Visual>>(element: &Ref<T>) {
    if amount() != Amount::Full {
        return;
    }
    before_frame(&element.clone().upcast(), |element, composition| {
        center(element, composition);
        let compositor = composition.compositor();
        let size = compositor.create_vector3d_key_frame_animation();
        size.insert_key_frame_with_easing(0.35, scale_of(1.22), enter(compositor));
        size.insert_key_frame_with_easing(1.0, NO_SCALE, travel(compositor));
        size.set_duration(STEADY);
        composition.start_animation("Scale", &*size);
    });
}

/// It shows something else than before: the new mark grows in the place of the old one.
pub fn changes<T: ObjectType + Upcast<Visual>>(element: &Ref<T>) {
    play_arrival(&element.clone().upcast(), Way::Mark, 0);
}

/// Something was wrong: it says no.
pub fn shakes<T: ObjectType + Upcast<Visual>>(element: &Ref<T>) {
    if amount() != Amount::Full {
        return;
    }
    before_frame(&element.clone().upcast(), |_, composition| {
        let compositor = composition.compositor();
        let place = compositor.create_vector3d_key_frame_animation();
        for (at, x) in [(0.15, -6.0), (0.4, 5.0), (0.65, -3.0), (0.85, 1.5), (1.0, 0.0)] {
            place.insert_key_frame(at, Vector3D::new(x, 0.0, 0.0));
        }
        place.set_duration(CALM);
        composition.start_animation("Translation", &*place);
    });
}

/// What was looked for is here: `light`, which lies below it, comes into the window for this and
/// fades.
pub fn lights_up<T: ObjectType + Upcast<Visual>>(light: &Ref<T>) {
    let light: Ref<Visual> = light.clone().upcast();
    let weak = light.downgrade();
    light
        .attached_to_visual_tree(move |_| {
            let Some(light) = weak.upgrade() else { return };
            before_frame(&light, |_, composition| {
                let compositor = composition.compositor();
                let opacity = compositor.create_scalar_key_frame_animation();
                // It has to be seen by who is still looking for it: the one animation that is long.
                opacity.insert_key_frame(0.0, 1.0);
                opacity.insert_key_frame(0.45, 1.0);
                opacity.insert_key_frame_with_easing(1.0, 0.0, linear(compositor));
                opacity.set_duration(LIGHT);
                composition.start_animation("Opacity", &*opacity);
            });
        })
        .detach();
}

/// How long the light of a message that was looked for stays.
pub const LIGHT: Duration = Duration::from_millis(1400);

// ---- What is going on -----------------------------------------------------------------------

/// The time of one round of a loop.
const ROUND: Duration = Duration::from_millis(1200);

/// While it is in the window it says that something is going on: the `index`th of three points.
pub fn waves<T: ObjectType + Upcast<Visual>>(element: &Ref<T>, index: usize) {
    goes_on(element, move |compositor, full| {
        let mut parts: Vec<(&str, Rc<dyn ICompositionAnimation>)> = Vec::new();
        let start = index as f32 * 0.14;
        let opacity = compositor.create_scalar_key_frame_animation();
        for (at, value) in [(0.0, 0.35), (start + 0.01, 0.35), (start + 0.2, 1.0), (start + 0.45, 0.35), (1.0, 0.35)] {
            opacity.insert_key_frame(at, value);
        }
        opacity.set_duration(ROUND);
        opacity.set_iteration_behavior(AnimationIterationBehavior::Forever);
        parts.push(("Opacity", opacity));
        if full {
            let place = compositor.create_vector3d_key_frame_animation();
            for (at, y) in [(0.0, 0.0), (start + 0.01, 0.0), (start + 0.2, -2.5), (start + 0.45, 0.0), (1.0, 0.0)] {
                place.insert_key_frame_with_easing(at, Vector3D::new(0.0, y, 0.0), travel(compositor));
            }
            place.set_duration(ROUND);
            place.set_iteration_behavior(AnimationIterationBehavior::Forever);
            parts.push(("Translation", place));
        }
        parts
    });
}

/// While it is in the window it breathes: the point beside a recording.
pub fn breathes<T: ObjectType + Upcast<Visual>>(element: &Ref<T>) {
    goes_on(element, |compositor, _| {
        let opacity = compositor.create_scalar_key_frame_animation();
        for (at, value) in [(0.0, 1.0), (0.5, 0.25), (1.0, 1.0)] {
            opacity.insert_key_frame_with_easing(at, value, travel(compositor));
        }
        opacity.set_duration(ROUND);
        opacity.set_iteration_behavior(AnimationIterationBehavior::Forever);
        vec![("Opacity", opacity as Rc<dyn ICompositionAnimation>)]
    });
}

/// Starts a loop each time the element comes into the window. Out of it, it has no visual and no
/// loop.
fn goes_on<T: ObjectType + Upcast<Visual>>(
    element: &Ref<T>,
    parts: impl Fn(&Rc<Compositor>, bool) -> Vec<(&'static str, Rc<dyn ICompositionAnimation>)> + Clone + 'static,
) {
    let element: Ref<Visual> = element.clone().upcast();
    let weak = element.downgrade();
    let start = move || {
        let amount = amount();
        let Some(element) = weak.upgrade().filter(|_| amount != Amount::Off) else { return };
        let parts = parts.clone();
        before_frame(&element, move |_, composition| {
            for (target, animation) in parts(composition.compositor(), amount == Amount::Full) {
                composition.start_animation(target, &*animation);
            }
        });
    };
    if element.is_attached_to_visual_tree() {
        start();
    }
    element.attached_to_visual_tree(move |_| start()).detach();
}

// ---- One object in two places ---------------------------------------------------------------

ferro_thread_local! {
    static HOMES: RefCell<HashMap<String, WeakRef<Visual>>> = RefCell::default();
}

/// `element` is where `name` is to be seen: a photo in its message, a face in the list. What opens
/// from there begins here, and what closes comes back here.
pub fn lives<T: ObjectType + Upcast<Visual>>(element: &Ref<T>, name: String) {
    HOMES.with(|homes| {
        let mut homes = homes.borrow_mut();
        if homes.len() > 800 {
            homes.retain(|_, element| element.upgrade().is_some());
        }
        homes.insert(name, element.clone().upcast::<Visual>().downgrade());
    });
}

/// The element where `name` is, when it can be seen in its window.
fn home(name: &str) -> Option<Ref<Visual>> {
    let element = HOMES.with(|homes| homes.borrow().get(name).and_then(WeakRef::upgrade))?;
    if !element.is_attached_to_visual_tree() || !element.is_effectively_visible() {
        return None;
    }
    // Within everything it is clipped by, such as a list.
    let mut seen = Rect::new(0.0, 0.0, element.bounds().width, element.bounds().height);
    let mut inner = element.clone();
    while let Some(outer) = inner.visual_parent() {
        seen = seen.translate(inner.bounds().position().into());
        if outer.clip_to_bounds() {
            seen = seen.intersect(Rect::new(0.0, 0.0, outer.bounds().width, outer.bounds().height));
        }
        inner = outer;
    }
    (seen.width > 8.0 && seen.height > 8.0).then_some(element)
}

/// For so long what has departed waits for where it goes. That comes with the next frames, or not at
/// all: when another page was opened meanwhile, or the place cannot be seen.
const WAITS: Duration = Duration::from_millis(200);

/// What is at `name` is about to be shown somewhere else, as `key`. Called while it is still there.
pub fn departs(key: &str, name: &str) {
    if amount() != Amount::Full {
        return;
    }
    if let Some(source) = home(name) {
        let flight = ConnectedAnimationService::get_for_current_view().prepare_to_animate(key, &source);
        let give_up = move || {
            if !flight.is_consumed() {
                flight.cancel();
            }
        };
        DispatcherTimer::run_once(give_up, WAITS, DispatcherPriority::DEFAULT).detach();
    }
}

/// Goes to `destination`, or goes away when that is not possible.
fn fly(flight: &ConnectedAnimation, destination: &Visual) {
    if !flight.try_start(destination) {
        flight.cancel();
    }
}

fn flight(key: &str) -> Option<Rc<ConnectedAnimation>> {
    let animation = ConnectedAnimationService::get_for_current_view().get_animation(key)?;
    animation.set_configuration(Some(BasicConnectedAnimationConfiguration::new()));
    Some(animation)
}

/// What departed as `key` lands in `element` when that comes into the window. Without a departure
/// it arrives the way `otherwise` says.
pub fn lands<T: ObjectType + Upcast<Visual>>(element: &Ref<T>, key: String, otherwise: Option<Way>) {
    let element: Ref<Visual> = element.clone().upcast();
    let weak = element.downgrade();
    element
        .attached_to_visual_tree(move |_| {
            let Some(element) = weak.upgrade() else { return };
            match (flight(&key), otherwise) {
                (Some(flight), _) => before_frame(&element, move |element, _| fly(&flight, element)),
                (None, Some(way)) => play_arrival(&element, way, 0),
                (None, None) => {}
            }
        })
        .detach();
}

/// What is shown at `from` closes now, and goes back to `to` when that can be seen.
pub fn returns(key: &str, from: &str, to: &str) {
    if amount() != Amount::Full {
        return;
    }
    let (Some(source), Some(destination)) = (home(from), home(to)) else { return };
    ConnectedAnimationService::get_for_current_view().prepare_to_animate(key, &source);
    // It is on its way from now on: what it was in leaves without it.
    source.set_opacity(0.0);
    if let Some(flight) = flight(key) {
        before_frame(&destination, move |destination, _| fly(&flight, destination));
    }
}

/// Sets what all flights have in common. Called once.
pub fn set_flights() {
    let service = ConnectedAnimationService::get_for_current_view();
    service.set_default_duration(CALM);
}

#[cfg(test)]
mod tests {
    use super::*;

    const WAYS: [Way; 14] = [
        Way::Fade,
        Way::Up,
        Way::Rise,
        Way::Drop,
        Way::Right,
        Way::Left,
        Way::Page,
        Way::FromLeft,
        Way::FromRight,
        Way::FromBelow,
        Way::Surface,
        Way::Menu,
        Way::Mark,
        Way::Joy,
    ];

    #[test]
    fn nothing_takes_longer_than_the_guidelines_say() {
        assert!(BLINK < QUICK && QUICK < STEADY && STEADY < CALM);
        assert!(CALM <= Duration::from_millis(333));
        assert!(STEP * STEPS as u32 <= QUICK);
        for spring in [FIRM, SOFT, LIVELY] {
            assert!(spring.period() <= CALM, "{spring:?}");
        }
    }

    #[test]
    fn only_joy_goes_past_its_target() {
        for way in WAYS {
            let goes_past = way.shape().spring.is_some_and(|spring| spring.damping < 0.8);
            assert_eq!(way == Way::Joy, goes_past, "{way:?}");
        }
    }

    #[test]
    fn a_calm_window_only_fades_and_a_still_one_does_nothing() {
        for way in WAYS {
            set_amount(Amount::Calm);
            assert_eq!(Some(Way::Fade), allowed(way));
            set_amount(Amount::Off);
            assert_eq!(None, allowed(way));
            set_amount(Amount::Full);
            assert_eq!(Some(way), allowed(way));
        }
    }

    #[test]
    fn a_wide_part_gives_way_by_as_many_pixels_as_a_small_one() {
        assert_eq!(0.92, pressed_scale(40.0, 40.0));
        assert!((pressed_scale(300.0, 60.0) - 0.98).abs() < 1e-9);
        for width in [1.0, 20.0, 75.0, 200.0, 1000.0] {
            assert!(width * (1.0 - pressed_scale(width, 1.0)) <= 6.0 + 1e-9);
        }
    }
}
