//! A photo that is cropped, turned and drawn on before it is sent.

use ferrogram_theme::Palette;
use ferroui_base::input::{
    Cursor, InputElement, InputElementImpl, InputElementImplExt, PointerEventArgs, PointerPressedEventArgs, PointerReleasedEventArgs, PointerType,
    StandardCursorType,
};
use ferroui_base::interactivity::InteractiveImpl;
use ferroui_base::layout::LayoutableImpl;
use ferroui_base::media::imaging::{
    Bitmap, BitmapEncoderOptions, BitmapInterpolationMode, JpegBitmapEncoderOptions, PngBitmapEncoderOptions, RenderTargetBitmap,
};
use ferroui_base::media::immutable::{ImmutablePen, ImmutableSolidColorBrush};
use ferroui_base::media::{DrawingContext, Geometry, IPen, PenLineCap, PenLineJoin, RenderOptions, StreamGeometry};
use ferroui_base::platform::IGeometryContext;
use ferroui_base::{
    ferro_class, ferro_class_info, ferro_impl_classes, instantiate, FerroObjectImpl, Matrix, PixelSize, Point, Rect, Ref, Size, StyledElementImpl,
    Vector, VisualImpl,
};
use ferroui_controls::{Control, ControlImpl};
use ferroui_view::prelude::*;
use std::cell::{Cell, RefCell};
use std::f64::consts::FRAC_PI_2;
use std::rc::Rc;

/// The smallest part of a photo that can be cut out, in pixels of the screen.
const LEAST: f64 = 48.0;
/// How far from the edge of the frame it can be taken.
const REACH: f64 = 22.0;
/// The room around the photo while it is cropped, so that its frame can be taken.
const MARGIN: f64 = 18.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brush {
    Pen,
    /// Wide, and what is below shines through.
    Marker,
    /// A line with a point at its end.
    Arrow,
}

/// A line that was drawn, in pixels of the photo as it was before anything was done to it.
#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub brush: Brush,
    pub color: u32,
    pub width: f64,
    pub points: Vec<Point>,
}

/// What was done to a photo.
#[derive(Clone, Debug, PartialEq)]
pub struct Edits {
    /// Quarter turns with the clock.
    pub turns: u8,
    /// Left and right are exchanged, after it was turned.
    pub flipped: bool,
    /// The part that stays, of the turned photo: all of it goes from 0 to 1.
    pub crop: Rect,
    pub strokes: Vec<Rc<Stroke>>,
}

const WHOLE: Rect = Rect::new(0.0, 0.0, 1.0, 1.0);

impl Default for Edits {
    fn default() -> Self {
        Self { turns: 0, flipped: false, crop: WHOLE, strokes: Vec::new() }
    }
}

impl Edits {
    /// The size of the whole photo, turned.
    fn whole(&self, photo: Size) -> Size {
        if self.turns % 2 == 0 { photo } else { Size::new(photo.height, photo.width) }
    }

    /// The size of the part that stays.
    pub fn size(&self, photo: Size) -> Size {
        let whole = self.whole(photo);
        Size::new((whole.width * self.crop.width).max(1.0), (whole.height * self.crop.height).max(1.0))
    }

    /// From the photo as it was to the turned one.
    fn matrix(&self, photo: Size) -> Matrix {
        let whole = self.whole(photo);
        Matrix::create_translation(-photo.width / 2.0, -photo.height / 2.0)
            * Matrix::create_rotation(FRAC_PI_2 * f64::from(self.turns % 4))
            * Matrix::create_scale(if self.flipped { -1.0 } else { 1.0 }, 1.0)
            * Matrix::create_translation(whole.width / 2.0, whole.height / 2.0)
    }

    /// Turns what is seen a quarter against the clock, as the button of other applications does.
    pub fn turned(&self) -> Self {
        let Rect { x, y, width, height } = self.crop;
        let step = if self.flipped { 1 } else { 3 };
        Self { turns: (self.turns + step) % 4, crop: Rect::new(y, 1.0 - x - width, height, width), ..self.clone() }
    }

    pub fn mirrored(&self) -> Self {
        let Rect { x, y, width, height } = self.crop;
        Self { flipped: !self.flipped, crop: Rect::new(1.0 - x - width, y, width, height), ..self.clone() }
    }

    /// The largest part with this shape, around the middle of the one before.
    pub fn shaped(&self, photo: Size, ratio: f64) -> Self {
        let whole = self.whole(photo);
        let (width, height) = if whole.width / whole.height > ratio {
            (whole.height * ratio / whole.width, 1.0)
        } else {
            (1.0, whole.width / ratio / whole.height)
        };
        let middle = self.crop.center();
        let x = (middle.x - width / 2.0).clamp(0.0, 1.0 - width);
        let y = (middle.y - height / 2.0).clamp(0.0, 1.0 - height);
        Self { crop: Rect::new(x, y, width, height), ..self.clone() }
    }

    pub fn with_stroke(&self, stroke: Stroke) -> Self {
        let mut all = self.clone();
        all.strokes.push(Rc::new(stroke));
        all
    }

    pub fn is_nothing(&self) -> bool {
        *self == Self::default()
    }
}

/// The side of the frame that is moved on each axis: -1 the first, 1 the last, 0 none of them.
type Grip = (i8, i8);

/// The frame after a side of it, or all of it, was moved. Everything is in pixels of the screen.
fn dragged(frame: Rect, grip: Grip, by: Vector, room: Rect, ratio: Option<f64>) -> Rect {
    if grip == (0, 0) {
        let x = (frame.x + by.x).clamp(room.x, (room.right() - frame.width).max(room.x));
        let y = (frame.y + by.y).clamp(room.y, (room.bottom() - frame.height).max(room.y));
        return Rect::new(x, y, frame.width, frame.height);
    }
    let along = |side: i8, from: f64, to: f64, by: f64, first: f64, last: f64| match side {
        -1 => ((from + by).clamp(first, (to - LEAST).max(first)), to),
        1 => (from, (to + by).clamp((from + LEAST).min(last), last)),
        _ => (from, to),
    };
    let (left, right) = along(grip.0, frame.x, frame.right(), by.x, room.x, room.right());
    let (top, bottom) = along(grip.1, frame.y, frame.bottom(), by.y, room.y, room.bottom());
    let free = Rect::new(left, top, right - left, bottom - top);
    let Some(ratio) = ratio else { return free };
    // The side that was moved more leads, and the other follows as far as there is room.
    let wide = match grip {
        (_, 0) => free.width,
        (0, _) => free.height * ratio,
        _ => free.width.max(free.height * ratio),
    };
    let space = |side: i8, from: f64, to: f64, first: f64, last: f64| match side {
        -1 => to - first,
        1 => last - from,
        _ => 2.0 * ((from + to) / 2.0 - first).min(last - (from + to) / 2.0),
    };
    let most = space(grip.0, frame.x, frame.right(), room.x, room.right())
        .min(space(grip.1, frame.y, frame.bottom(), room.y, room.bottom()) * ratio);
    let width = wide.max(LEAST.max(LEAST * ratio)).min(most);
    let height = width / ratio;
    let place = |side: i8, from: f64, to: f64, size: f64| match side {
        -1 => to - size,
        1 => from,
        _ => (from + to - size) / 2.0,
    };
    Rect::new(place(grip.0, frame.x, frame.right(), width), place(grip.1, frame.y, frame.bottom(), height), width, height)
}

/// Where a photo of this size stands in a space.
fn fitted(size: Size, space: Rect) -> Rect {
    let part = (space.width / size.width.max(1.0)).min(space.height / size.height.max(1.0)).max(0.0);
    let (width, height) = (size.width * part, size.height * part);
    Rect::new(space.x + (space.width - width) / 2.0, space.y + (space.height - height) / 2.0, width, height)
}

fn path(stroke: &Stroke) -> Option<Ref<Geometry>> {
    let points = &stroke.points;
    let first = *points.first()?;
    let made = StreamGeometry::new();
    {
        let mut context = made.open();
        context.begin_figure(first, false);
        // The line goes through the middles between the points, so that it has no corners.
        for pair in points.windows(2).skip(1) {
            context.quadratic_bezier_to(pair[0], middle(pair[0], pair[1]), true);
        }
        let last = points[points.len() - 1];
        // A press without a move is a dot.
        context.line_to(if points.len() == 1 { Point::new(last.x + 0.01, last.y) } else { last }, true);
        context.end_figure(false);
        if let (Brush::Arrow, Some((left, right))) = (stroke.brush, head(points, stroke.width)) {
            context.begin_figure(left, false);
            context.line_to(last, true);
            context.line_to(right, true);
            context.end_figure(false);
        }
    }
    Some(made.upcast())
}

fn middle(a: Point, b: Point) -> Point {
    Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0)
}

/// The two ends of the point of an arrow. It looks along the last part of the line.
fn head(points: &[Point], width: f64) -> Option<(Point, Point)> {
    let last = *points.last()?;
    let far = |point: &&Point| (last.x - point.x).hypot(last.y - point.y) >= width * 2.5;
    let from = points.iter().rev().find(far)?;
    let angle = (last.y - from.y).atan2(last.x - from.x);
    let end = |turn: f64| Point::new(last.x - (angle + turn).cos() * width * 4.5, last.y - (angle + turn).sin() * width * 4.5);
    Some((end(0.55), end(-0.55)))
}

fn draw(context: &mut DrawingContext, stroke: &Stroke) {
    let Some(path) = path(stroke) else { return };
    let (color, width) = match stroke.brush {
        Brush::Marker => ((stroke.color & 0x00FF_FFFF) | 0x7300_0000, stroke.width * 3.0),
        _ => (stroke.color, stroke.width),
    };
    let ink = Rc::new(ImmutableSolidColorBrush::from_uint32(color));
    let pen: Rc<dyn IPen> = Rc::new(ImmutablePen::new(Some(ink), width, None, PenLineCap::Round, PenLineJoin::Round, 10.0));
    context.draw_geometry(None, Some(&pen), &path);
}

/// What the pointer does on the photo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Task {
    /// It changes the frame, which may have to keep its shape.
    Crop { ratio: Option<f64>, round: bool },
    /// It draws. The width is a part of the longest side of the photo.
    Draw { brush: Brush, color: u32, width: f64 },
    /// Nothing: the photo fills the whole space.
    Show,
}

/// Called with the photo after each change.
#[derive(Clone)]
pub struct Changed(pub Rc<dyn Fn(Edits)>);

impl PartialEq for Changed {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// A frame that is being moved.
#[derive(Clone, Copy, Debug)]
struct Drag {
    grip: Grip,
    from: Point,
    frame: Rect,
}

#[repr(C)]
pub struct PhotoCanvas {
    base: Control,
    photo: RefCell<Option<Rc<Bitmap>>>,
    edits: RefCell<Edits>,
    task: Cell<Task>,
    drag: Cell<Option<Drag>>,
    stroke: RefCell<Option<Stroke>>,
    changed: RefCell<Option<Changed>>,
}

ferro_class!(PhotoCanvas: Control);
ferro_class_info!(PhotoCanvas { new: PhotoCanvas::new });
ferro_impl_classes!(PhotoCanvas: FerroObjectImpl, StyledElementImpl, InteractiveImpl, ControlImpl);

impl LayoutableImpl for PhotoCanvas {
    fn measure_override(_this: &Self, available: Size) -> Size {
        let finite = |value: f64| if value.is_finite() { value } else { 0.0 };
        Size::new(finite(available.width), finite(available.height))
    }
}

impl PhotoCanvas {
    pub fn construct() -> Self {
        Self {
            base: Control::construct(),
            photo: RefCell::new(None),
            edits: RefCell::new(Edits::default()),
            task: Cell::new(Task::Show),
            drag: Cell::new(None),
            stroke: RefCell::new(None),
            changed: RefCell::new(None),
        }
    }

    pub fn new() -> Ref<Self> {
        instantiate(Self::construct())
    }

    fn photo_size(&self) -> Size {
        self.photo.borrow().as_ref().map_or(Size::new(1.0, 1.0), |photo| {
            let size = photo.pixel_size();
            Size::new(f64::from(size.width), f64::from(size.height))
        })
    }

    /// Where the whole turned photo stands.
    fn room(&self) -> Rect {
        let edits = self.edits.borrow();
        let photo = self.photo_size();
        let all = Rect::from_size(self.bounds().size());
        if let Task::Crop { .. } = self.task.get() {
            let inner = Rect::new(all.x + MARGIN, all.y + MARGIN, (all.width - 2.0 * MARGIN).max(1.0), (all.height - 2.0 * MARGIN).max(1.0));
            return fitted(edits.whole(photo), inner);
        }
        // Only the part that stays is seen.
        let seen = fitted(edits.size(photo), all);
        let (width, height) = (seen.width / edits.crop.width, seen.height / edits.crop.height);
        Rect::new(seen.x - edits.crop.x * width, seen.y - edits.crop.y * height, width, height)
    }

    /// Where the part that stays is seen.
    fn frame(&self) -> Rect {
        let (room, crop) = (self.room(), self.edits.borrow().crop);
        Rect::new(room.x + crop.x * room.width, room.y + crop.y * room.height, crop.width * room.width, crop.height * room.height)
    }

    /// From the photo as it was to what is seen.
    fn view(&self) -> Matrix {
        let (room, photo) = (self.room(), self.photo_size());
        let edits = self.edits.borrow();
        let part = room.width / edits.whole(photo).width.max(1.0);
        edits.matrix(photo) * Matrix::create_scale(part, part) * Matrix::create_translation(room.x, room.y)
    }

    fn grip_at(&self, point: Point, reach: f64) -> Option<Grip> {
        let frame = self.frame();
        if point.x < frame.x - reach || point.x > frame.right() + reach || point.y < frame.y - reach || point.y > frame.bottom() + reach {
            return None;
        }
        let side = |at: f64, first: f64, last: f64| {
            let reach = reach.min((last - first) / 3.0);
            if at < first + reach { -1 } else if at > last - reach { 1 } else { 0 }
        };
        Some((side(point.x, frame.x, frame.right()), side(point.y, frame.y, frame.bottom())))
    }

    fn tell(&self, edits: Edits) {
        let changed = self.changed.borrow().clone();
        if let Some(Changed(changed)) = changed {
            changed(edits);
        }
    }

    fn cursor_at(&self, point: Point) -> StandardCursorType {
        match self.task.get() {
            Task::Draw { .. } if self.frame().contains(point) => StandardCursorType::Cross,
            Task::Crop { .. } => match self.grip_at(point, REACH) {
                Some((0, 0)) => StandardCursorType::SizeAll,
                Some((_, 0)) => StandardCursorType::SizeWestEast,
                Some((0, _)) => StandardCursorType::SizeNorthSouth,
                Some((-1, -1)) => StandardCursorType::TopLeftCorner,
                Some((1, -1)) => StandardCursorType::TopRightCorner,
                Some((-1, _)) => StandardCursorType::BottomLeftCorner,
                Some(_) => StandardCursorType::BottomRightCorner,
                None => StandardCursorType::Arrow,
            },
            _ => StandardCursorType::Arrow,
        }
    }
}

impl InputElementImpl for PhotoCanvas {
    fn on_pointer_pressed(this: &Self, e: &PointerPressedEventArgs) {
        Self::parent_on_pointer_pressed(this, e);
        if this.photo.borrow().is_none() || !e.get_current_point(Some(this)).properties.is_left_button_pressed {
            return;
        }
        let at = e.get_position(Some(this));
        match this.task.get() {
            Task::Crop { .. } => {
                let reach = if e.pointer().type_() == PointerType::Mouse { REACH } else { REACH * 1.5 };
                let Some(grip) = this.grip_at(at, reach) else { return };
                this.drag.set(Some(Drag { grip, from: at, frame: this.frame() }));
            }
            Task::Draw { brush, color, width } if this.frame().contains(at) => {
                let Some(back) = this.view().try_invert() else { return };
                let size = this.photo_size();
                let width = width * size.width.max(size.height);
                this.stroke.replace(Some(Stroke { brush, color, width, points: vec![back.transform(at)] }));
            }
            _ => return,
        }
        let element: Ref<InputElement> = this.to_ref().upcast();
        e.pointer().capture(Some(&element));
        e.prevent_gesture_recognition();
        e.set_handled(true);
        this.invalidate_visual();
    }

    fn on_pointer_moved(this: &Self, e: &PointerEventArgs) {
        Self::parent_on_pointer_moved(this, e);
        let at = e.get_position(Some(this));
        if let Some(drag) = this.drag.get() {
            let ratio = match this.task.get() {
                Task::Crop { ratio, .. } => ratio,
                _ => None,
            };
            let room = this.room();
            let frame = dragged(drag.frame, drag.grip, Vector::new(at.x - drag.from.x, at.y - drag.from.y), room, ratio);
            this.edits.borrow_mut().crop =
                Rect::new((frame.x - room.x) / room.width, (frame.y - room.y) / room.height, frame.width / room.width, frame.height / room.height);
            this.invalidate_visual();
            return;
        }
        let view = this.view();
        let drawn = this.stroke.borrow_mut().as_mut().zip(view.try_invert()).map(|(stroke, back)| {
            // Everything the pointer did since the last frame belongs to the line.
            for point in e.get_intermediate_points(Some(this)) {
                let last = view.transform(stroke.points[stroke.points.len() - 1]);
                if (point.position.x - last.x).hypot(point.position.y - last.y) >= 2.0 {
                    stroke.points.push(back.transform(point.position));
                }
            }
        });
        if drawn.is_some() {
            return this.invalidate_visual();
        }
        this.set_cursor(Some(Cursor::new(this.cursor_at(at))));
    }

    fn on_pointer_released(this: &Self, e: &PointerReleasedEventArgs) {
        Self::parent_on_pointer_released(this, e);
        let stroke = this.stroke.take();
        let drag = this.drag.take();
        if stroke.is_none() && drag.is_none() {
            return;
        }
        e.pointer().capture(None);
        e.set_handled(true);
        let now = this.edits.borrow().clone();
        match stroke {
            Some(stroke) => this.tell(now.with_stroke(stroke)),
            None => this.tell(now),
        }
        this.invalidate_visual();
    }
}

impl VisualImpl for PhotoCanvas {
    fn render(this: &Self, context: &mut DrawingContext) {
        let all = Rect::from_size(this.bounds().size());
        // The whole space takes the pointer.
        context.fill_rectangle(&Palette::brush(0), all, 0.0);
        let photo = this.photo.borrow();
        let Some(photo) = photo.as_ref() else { return };
        let size = this.photo_size();
        let (frame, view, task) = (this.frame(), this.view(), this.task.get());
        let clip = (!matches!(task, Task::Crop { .. })).then(|| context.push_clip(frame));
        let moved = context.push_transform(view);
        let options = context.push_render_options(RenderOptions { bitmap_interpolation_mode: BitmapInterpolationMode::HighQuality, ..Default::default() });
        context.draw_image(&**photo, Rect::from_size(size));
        context.pop(options);
        let inside = context.push_clip(Rect::from_size(size));
        for stroke in &this.edits.borrow().strokes {
            draw(context, stroke);
        }
        if let Some(stroke) = this.stroke.borrow().as_ref() {
            draw(context, stroke);
        }
        context.pop(inside);
        context.pop(moved);
        if let Some(clip) = clip {
            context.pop(clip);
        }
        if let Task::Crop { round, .. } = task {
            draw_frame(context, this.room(), frame, this.drag.get().is_some(), round);
        }
    }
}

/// What is cut off, and the frame around what stays.
fn draw_frame(context: &mut DrawingContext, room: Rect, frame: Rect, held: bool, round: bool) {
    let dark = Palette::brush(0xA6000000);
    let (right, bottom) = (frame.right(), frame.bottom());
    for cut in [
        Rect::new(room.x, room.y, room.width, frame.y - room.y),
        Rect::new(room.x, bottom, room.width, room.bottom() - bottom),
        Rect::new(room.x, frame.y, frame.x - room.x, frame.height),
        Rect::new(right, frame.y, room.right() - right, frame.height),
    ] {
        if cut.width > 0.0 && cut.height > 0.0 {
            context.fill_rectangle(&dark, cut, 0.0);
        }
    }
    let (white, soft) = (Palette::brush(0xFFFFFFFF), Palette::brush(0x80FFFFFF));
    if round {
        let line: Rc<dyn IPen> = Rc::new(ImmutablePen::from_uint32(0xB3FFFFFF, 1.5));
        context.draw_ellipse(None, Some(&line), frame);
    }
    for side in [
        Rect::new(frame.x, frame.y, frame.width, 1.0),
        Rect::new(frame.x, bottom - 1.0, frame.width, 1.0),
        Rect::new(frame.x, frame.y, 1.0, frame.height),
        Rect::new(right - 1.0, frame.y, 1.0, frame.height),
    ] {
        context.fill_rectangle(&white, side, 0.0);
    }
    if held {
        // Thirds help to place what matters.
        for part in [1.0 / 3.0, 2.0 / 3.0] {
            context.fill_rectangle(&soft, Rect::new(frame.x + frame.width * part, frame.y, 1.0, frame.height), 0.0);
            context.fill_rectangle(&soft, Rect::new(frame.x, frame.y + frame.height * part, frame.width, 1.0), 0.0);
        }
    }
    let arm = 20.0_f64.min(frame.width / 3.0).min(frame.height / 3.0);
    for (x, y) in [(frame.x, frame.y), (right, frame.y), (frame.x, bottom), (right, bottom)] {
        let (left, top) = (x == frame.x, y == frame.y);
        let (x0, y0) = (if left { x - 2.0 } else { x + 2.0 - arm }, if top { y - 2.0 } else { y + 2.0 - arm });
        context.fill_rectangle(&white, Rect::new(x0, y - 2.0, arm, 4.0), 0.0);
        context.fill_rectangle(&white, Rect::new(x - 2.0, y0, 4.0, arm), 0.0);
    }
}

/// The photo with everything that was done to it, as a file, with its size. Its longest side is at most `most` pixels.
pub fn finished(photo: &Rc<Bitmap>, edits: &Edits, most: f64, png: bool) -> Option<(Vec<u8>, i32, i32)> {
    let canvas = PhotoCanvas::new();
    *canvas.photo.borrow_mut() = Some(photo.clone());
    *canvas.edits.borrow_mut() = edits.clone();
    let size = edits.size(canvas.photo_size());
    let part = (most / size.width.max(size.height)).min(1.0);
    let (width, height) = ((size.width * part).round().max(1.0), (size.height * part).round().max(1.0));
    let size = Size::new(width, height);
    canvas.measure(size);
    canvas.arrange(Rect::from_size(size));
    let picture = RenderTargetBitmap::new(PixelSize::new(width as i32, height as i32));
    picture.render(&canvas.upcast());
    let options = match png {
        true => BitmapEncoderOptions::Png(PngBitmapEncoderOptions::default()),
        false => BitmapEncoderOptions::Jpeg(JpegBitmapEncoderOptions { quality: 90 }),
    };
    let mut file = std::io::Cursor::new(Vec::new());
    picture.save(&mut file, &options).ok()?;
    Some((file.into_inner(), width as i32, height as i32))
}

/// A photo to work on.
#[component(rerender)]
pub fn PhotoEditor(photo: Option<Rc<Bitmap>>, edits: Edits, task: Task, changed: Changed) -> Element {
    let canvas = use_hook(PhotoCanvas::new);
    let same = match (&photo, &*canvas.photo.borrow()) {
        (Some(new), Some(old)) => Rc::ptr_eq(new, old),
        (None, None) => true,
        _ => false,
    };
    if !same {
        *canvas.photo.borrow_mut() = photo;
    }
    *canvas.edits.borrow_mut() = edits;
    canvas.task.set(task);
    *canvas.changed.borrow_mut() = Some(changed);
    canvas.invalidate_visual();
    Element::Existing(canvas.upcast())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHOTO: Size = Size::new(400.0, 200.0);

    fn near(a: Rect, b: Rect) {
        let off = (a.x - b.x).abs() + (a.y - b.y).abs() + (a.width - b.width).abs() + (a.height - b.height).abs();
        assert!(off < 1e-6, "{a:?} is not {b:?}");
    }

    /// Where a point of the photo is seen, in parts of the whole.
    fn seen(edits: &Edits, x: f64, y: f64) -> (f64, f64) {
        let whole = edits.whole(PHOTO);
        let at = edits.matrix(PHOTO).transform(Point::new(x, y));
        ((at.x / whole.width * 1000.0).round() / 1000.0, (at.y / whole.height * 1000.0).round() / 1000.0)
    }

    #[test]
    fn a_turn_goes_against_the_clock_also_in_the_mirror() {
        let once = Edits::default().turned();
        assert_eq!(once.size(PHOTO), Size::new(200.0, 400.0));
        // The upper right corner goes to the upper left.
        assert_eq!(seen(&once, 400.0, 0.0), (0.0, 0.0));
        let mirrored = Edits::default().mirrored();
        assert_eq!(seen(&mirrored, 0.0, 0.0), (1.0, 0.0));
        // The corner that is seen at the upper right goes to the upper left here as well.
        assert_eq!(seen(&mirrored.turned(), 0.0, 0.0), (0.0, 0.0));
        let four = once.turned().turned().turned();
        assert!(four.is_nothing());
    }

    #[test]
    fn what_was_cut_out_stays_the_same_when_it_is_turned_or_mirrored() {
        let part = Edits { crop: Rect::new(0.1, 0.2, 0.3, 0.4), ..Edits::default() };
        // The corner of the part in pixels of the photo, and where it is seen afterwards.
        let corner = (0.4 * 400.0, 0.2 * 200.0);
        let turned = part.turned();
        let (x, y) = seen(&turned, corner.0, corner.1);
        assert!((x - turned.crop.x).abs() < 1e-3 && (y - turned.crop.y).abs() < 1e-3);
        let mirrored = part.mirrored();
        let (x, y) = seen(&mirrored, corner.0, corner.1);
        assert!((x - mirrored.crop.x).abs() < 1e-3 && (y - mirrored.crop.y).abs() < 1e-3);
        near(part.mirrored().mirrored().crop, part.crop);
    }

    #[test]
    fn a_shape_takes_as_much_as_it_can() {
        near(Edits::default().shaped(PHOTO, 1.0).crop, Rect::new(0.25, 0.0, 0.5, 1.0));
        near(Edits::default().shaped(PHOTO, 4.0).crop, Rect::new(0.0, 0.25, 1.0, 0.5));
        let right = Edits { crop: Rect::new(0.8, 0.0, 0.2, 1.0), ..Edits::default() };
        near(right.shaped(PHOTO, 1.0).crop, Rect::new(0.5, 0.0, 0.5, 1.0));
    }

    #[test]
    fn the_frame_stays_on_the_photo_and_keeps_its_shape() {
        let room = Rect::new(0.0, 0.0, 400.0, 200.0);
        let frame = Rect::new(100.0, 50.0, 100.0, 100.0);
        near(dragged(frame, (0, 0), Vector::new(-500.0, 30.0), room, None), Rect::new(0.0, 80.0, 100.0, 100.0));
        near(dragged(frame, (1, 0), Vector::new(1000.0, 7.0), room, None), Rect::new(100.0, 50.0, 300.0, 100.0));
        // A side does not go over the other one.
        near(dragged(frame, (-1, -1), Vector::new(1000.0, 1000.0), room, None), Rect::new(200.0 - LEAST, 150.0 - LEAST, LEAST, LEAST));
        let square = dragged(frame, (1, 1), Vector::new(1000.0, 0.0), room, Some(1.0));
        near(square, Rect::new(100.0, 50.0, 150.0, 150.0));
        let wide = dragged(frame, (1, 0), Vector::new(20.0, 0.0), room, Some(1.0));
        near(wide, Rect::new(100.0, 40.0, 120.0, 120.0));
    }

    #[test]
    fn an_arrow_has_a_point_when_it_is_long_enough() {
        let line = [Point::new(0.0, 0.0), Point::new(50.0, 0.0), Point::new(100.0, 0.0)];
        let (left, right) = head(&line, 4.0).unwrap();
        assert!(left.x < 100.0 && right.x < 100.0 && (left.y + right.y).abs() < 1e-9 && left.y != right.y);
        assert!(head(&line[..1], 4.0).is_none());
    }
}
