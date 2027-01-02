//! A graph over time: lines, steps, bars on top of each other, or the parts of a whole.
//!
//! Two controls lie on each other. The lower one draws the graph, which changes seldom. The upper one
//! draws what the pointer is at, which changes with each move, and needs nothing of the graph again.

use crate::text_view::label;
use ferrogram_core::stats::{number, Axis, Graph, GraphKind};
use ferrogram_theme::{with_alpha, Palette, Theme};
use ferroui_base::input::{InputElementImpl, InputElementImplExt, PointerEventArgs, PointerPressedEventArgs, PointerReleasedEventArgs};
use ferroui_base::interactivity::InteractiveImpl;
use ferroui_base::layout::LayoutableImpl;
use ferroui_base::media::immutable::{ImmutablePen, ImmutableSolidColorBrush};
use ferroui_base::media::{BoxShadows, DrawingContext, Geometry, IPen, PenLineCap, PenLineJoin, StreamGeometry};
use ferroui_base::platform::IGeometryContext;
use ferroui_base::{
    ferro_class, ferro_class_info, ferro_impl_classes, instantiate, FerroObjectImpl, Point, Rect, Ref, Size, StyledElementImpl, VisualImpl,
};
use ferroui_controls::{Control, ControlImpl};
use ferroui_view::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// The room below the graph for its dates, and above it for the highest number.
const BELOW: f64 = 22.0;
const ABOVE: f64 = 10.0;
/// The size of the numbers and dates, and the width of one of their digits.
const SMALL: f64 = 10.5;
const DIGIT: f64 = 6.6;
/// The space between two parts that touch each other.
const GAP: f64 = 1.5;

/// What a graph shows of its points, and how.
#[derive(Clone, PartialEq)]
pub struct ChartLook {
    pub graph: Rc<Graph>,
    /// The lines that are left out.
    pub off: Vec<bool>,
    /// The first point that is shown, and the one after the last.
    pub from: usize,
    pub to: usize,
    pub theme: Theme,
}

/// Called with the number of the point that was pressed.
#[derive(Clone)]
pub struct PointPress(pub Rc<dyn Fn(usize)>);

impl PartialEq for PointPress {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Where everything is for a size.
struct Plot<'a> {
    look: &'a ChartLook,
    area: Rect,
    low: f64,
    high: f64,
    /// From one line across to the next.
    step: f64,
    /// The sums of the lines that are shown, for bars and parts.
    sums: Vec<f64>,
}

/// The next number above `value` that is good to read: 1, 2, 2.5 or 5 and zeros, and never a part of one.
fn step_above(value: f64) -> f64 {
    let value = value.max(1.0);
    let power = 10_f64.powf(value.log10().floor());
    let steps = [1.0, 2.0, 2.5, 5.0, 10.0].into_iter().map(|step| step * power);
    steps.filter(|step| step.fract() == 0.0).find(|&step| step >= value - 1e-9).unwrap_or(10.0 * power)
}

impl<'a> Plot<'a> {
    fn of(look: &'a ChartLook, size: Size) -> Self {
        let shown = || look.graph.lines.iter().zip(&look.off).filter(|(_, off)| !**off).map(|(line, _)| &line.values[look.from..look.to]);
        let sums: Vec<f64> = (0..look.to - look.from).map(|at| shown().map(|values| values[at]).sum()).collect();
        let (mut low, mut high) = match look.graph.kind {
            GraphKind::Areas => (0.0, 100.0),
            GraphKind::Bars => (0.0, sums.iter().copied().fold(0.0, f64::max)),
            _ => shown().flatten().fold((f64::MAX, 0.0_f64), |(low, high), &value| (low.min(value), high.max(value))),
        };
        let mut step = 25.0;
        if look.graph.kind != GraphKind::Areas {
            // A line that moves far from zero, such as the number of members, is shown where it moves.
            if look.graph.kind != GraphKind::Lines || low > high || high - low > low {
                low = 0.0;
            }
            step = step_above((high - low) / 4.0);
            low = (low / step).floor() * step;
            high = (high / step).ceil() * step;
            // What never changes is a line in the middle.
            if high <= low {
                (low, high) = ((low - step).max(0.0), high + step);
            }
        }
        // The numbers stand beside the graph, and on it where it fills everything.
        let beside = match look.graph.kind {
            GraphKind::Areas => 0.0,
            _ => steps(low, high, step).map(|value| axis_number(value, step).chars().count()).max().unwrap_or(0) as f64 * DIGIT + 8.0,
        };
        let area = Rect::new(beside, ABOVE, (size.width - beside).max(1.0), (size.height - ABOVE - BELOW).max(1.0));
        Self { look, area, low, high, step, sums }
    }

    /// The points that have their date below the graph: as many as there is room for. Hours are those of a clock.
    fn dated(&self) -> Vec<usize> {
        let count = self.count();
        let every = (count as f64 / (self.area.width / 64.0).floor().max(1.0)).ceil().max(1.0) as usize;
        let at = &self.look.graph.at[self.look.from..self.look.to];
        let good = |needed: i64, hour: i64| [1, 2, 3, 4, 6, 8, 12, 24, 48].into_iter().map(|hours| hours * hour).find(|&every| every >= needed).unwrap_or(needed);
        match self.look.graph.axis {
            Axis::Times if count > 1 => {}
            Axis::Hours => return (0..count).step_by(good(every as i64, 1) as usize).collect(),
            _ => return (0..count).step_by(every).collect(),
        }
        let every = good((at[1] - at[0]).max(1) * every as i64, 3_600_000);
        (0..count).filter(|&point| at[point] % every == 0).collect()
    }

    fn count(&self) -> usize {
        self.look.to - self.look.from
    }

    /// Bars and steps have a width, and lines go from edge to edge.
    fn has_width(&self) -> bool {
        matches!(self.look.graph.kind, GraphKind::Bars | GraphKind::Steps)
    }

    fn slot(&self) -> f64 {
        self.area.width / if self.has_width() { self.count() } else { self.count() - 1 }.max(1) as f64
    }

    /// The middle of the point `at`, counted from the first that is shown.
    fn x(&self, at: usize) -> f64 {
        self.area.x + self.slot() * (at as f64 + if self.has_width() { 0.5 } else { 0.0 })
    }

    fn y(&self, value: f64) -> f64 {
        self.area.bottom() - (value - self.low) / (self.high - self.low).max(1e-9) * self.area.height
    }

    fn nearest(&self, x: f64) -> usize {
        let at = (x - self.area.x) / self.slot() - if self.has_width() { 0.5 } else { 0.0 };
        (at.round().max(0.0) as usize).min(self.count() - 1)
    }

    /// The upper edge of each line at a point, from the lowest line up, for bars and parts.
    fn stack(&self, at: usize) -> Vec<f64> {
        let whole = if self.look.graph.kind == GraphKind::Areas { self.sums[at].max(1e-9) / 100.0 } else { 1.0 };
        let mut sum = 0.0;
        let lines = self.look.graph.lines.iter().zip(&self.look.off);
        lines
            .map(|(line, off)| {
                if !off {
                    sum += line.values[self.look.from + at] / whole;
                }
                sum
            })
            .collect()
    }
}

fn shape(draw: impl FnOnce(&mut dyn IGeometryContext)) -> Ref<Geometry> {
    let made = StreamGeometry::new();
    {
        let mut context = made.open();
        draw(&mut context);
    }
    made.upcast()
}

fn pen(color: u32, width: f64) -> Rc<dyn IPen> {
    let ink = Rc::new(ImmutableSolidColorBrush::from_uint32(color));
    Rc::new(ImmutablePen::new(Some(ink), width, None, PenLineCap::Round, PenLineJoin::Round, 10.0))
}

/// The numbers of the lines across.
fn steps(low: f64, high: f64, step: f64) -> impl Iterator<Item = f64> {
    (0..).map(move |at| low + step * at as f64).take_while(move |&value| value <= high + step * 0.01)
}

/// A number at the axis, as short as it can be without being that of the next line too.
fn axis_number(value: f64, step: f64) -> String {
    let short = |unit: f64, name: &str| {
        let places = (0..3).find(|&places| (step * 10_f64.powi(places) / unit).fract() < 1e-6)?;
        Some(format!("{:.*}{name}", places as usize, value / unit))
    };
    let found = match value.abs().max(step) {
        0.0..10_000.0 => None,
        10_000.0..1_000_000.0 => short(1000.0, "K"),
        _ => short(1_000_000.0, "M"),
    };
    found.unwrap_or_else(|| number(value))
}

// ---- The graph ------------------------------------------------------------------------------

#[repr(C)]
pub struct ChartControl {
    base: Control,
    look: RefCell<Option<ChartLook>>,
}

ferro_class!(ChartControl: Control);
ferro_class_info!(ChartControl { new: ChartControl::new });
ferro_impl_classes!(ChartControl: FerroObjectImpl, StyledElementImpl, InteractiveImpl, InputElementImpl, ControlImpl, LayoutableImpl);

impl ChartControl {
    pub fn construct() -> Self {
        Self { base: Control::construct(), look: RefCell::new(None) }
    }

    pub fn new() -> Ref<Self> {
        instantiate(Self::construct())
    }
}

impl VisualImpl for ChartControl {
    fn render(this: &Self, context: &mut DrawingContext) {
        let look = this.look.borrow();
        let Some(look) = look.as_ref() else { return };
        let plot = Plot::of(look, this.bounds().size());
        let p = look.theme.palette();
        let parts = look.graph.kind == GraphKind::Areas;
        if !parts {
            lines_across(context, &plot, &p);
        }
        match look.graph.kind {
            GraphKind::Lines | GraphKind::Steps => lines(context, &plot),
            GraphKind::Bars => bars(context, &plot),
            GraphKind::Areas => areas(context, &plot, p.card_bg),
        }
        if parts {
            lines_across(context, &plot, &p);
        }
        // None of the dates is cut.
        let mut free = 0.0;
        for at in plot.dated() {
            let text = label(&look.graph.label(look.from + at, true), SMALL, p.text_secondary);
            let x = (plot.x(at) - text.width() / 2.0).max(0.0);
            if x >= free && x + text.width() <= plot.area.right() {
                text.draw(context, Point::new(x, plot.area.bottom() + 6.0));
                free = x + text.width() + 10.0;
            }
        }
    }
}

/// The lines across with their numbers, quiet and behind the graph.
fn lines_across(context: &mut DrawingContext, plot: &Plot, p: &Palette) {
    let ink = Palette::brush(with_alpha(p.text_primary, 0x1C));
    let parts = plot.look.graph.kind == GraphKind::Areas;
    for value in steps(plot.low, plot.high, plot.step) {
        let y = plot.y(value).round();
        context.fill_rectangle(&ink, Rect::new(plot.area.x, y, plot.area.width, 1.0), 0.0);
        if !parts {
            let text = label(&axis_number(value, plot.step), SMALL, p.text_secondary);
            text.draw(context, Point::new(plot.area.x - 8.0 - text.width(), y - text.height() / 2.0));
        } else if value == 50.0 || value == 100.0 {
            label(&format!("{value:.0} %"), SMALL, 0xFFFFFFFF).draw(context, Point::new(plot.area.x + 4.0, y + 2.0));
        }
    }
}

fn lines(context: &mut DrawingContext, plot: &Plot) {
    let dark = plot.look.theme.dark;
    let steps = plot.look.graph.kind == GraphKind::Steps;
    let count = plot.count();
    // With little room for each of them, steps are a line.
    let steps = steps && plot.slot() >= 4.0;
    for (line, _) in plot.look.graph.lines.iter().zip(&plot.look.off).filter(|(_, off)| !**off) {
        let values = &line.values[plot.look.from..plot.look.to];
        let path = shape(|path| {
            for (at, &value) in values.iter().enumerate() {
                let (x, y) = (plot.x(at), plot.y(value));
                let half = if steps { plot.slot() / 2.0 } else { 0.0 };
                match at {
                    0 => path.begin_figure(Point::new(x - half, y), false),
                    _ => path.line_to(Point::new(x - half, y), true),
                }
                if steps {
                    path.line_to(Point::new(x + half, y), true);
                }
            }
            path.end_figure(false);
        });
        context.draw_geometry(None, Some(&pen(line.tint.color(dark), if count > 400 { 1.5 } else { 2.0 })), &path);
    }
}

fn bars(context: &mut DrawingContext, plot: &Plot) {
    let dark = plot.look.theme.dark;
    let slot = plot.slot();
    let width = if slot >= 5.0 { slot - GAP } else { slot };
    let stacks: Vec<Vec<f64>> = (0..plot.count()).map(|at| plot.stack(at)).collect();
    for (number, (line, _)) in plot.look.graph.lines.iter().zip(&plot.look.off).enumerate().filter(|(_, (_, off))| !**off) {
        let path = shape(|path| {
            for (at, stack) in stacks.iter().enumerate() {
                let under = number.checked_sub(1).map_or(0.0, |under| stack[under]);
                let (top, mut bottom) = (plot.y(stack[number]), plot.y(under));
                if under > 0.0 && bottom - top > GAP * 2.0 {
                    bottom -= GAP;
                }
                if bottom - top < 0.25 {
                    continue;
                }
                let left = plot.x(at) - width / 2.0;
                path.begin_figure(Point::new(left, top), true);
                path.line_to(Point::new(left + width, top), true);
                path.line_to(Point::new(left + width, bottom), true);
                path.line_to(Point::new(left, bottom), true);
                path.end_figure(true);
            }
        });
        context.draw_geometry(Some(&Palette::brush(line.tint.color(dark))), None, &path);
    }
}

fn areas(context: &mut DrawingContext, plot: &Plot, surface: u32) {
    let dark = plot.look.theme.dark;
    let stacks: Vec<Vec<f64>> = (0..plot.count()).map(|at| plot.stack(at)).collect();
    let edge = pen(surface, GAP);
    for (number, (line, _)) in plot.look.graph.lines.iter().zip(&plot.look.off).enumerate().filter(|(_, (_, off))| !**off) {
        let under = |at: usize| number.checked_sub(1).map_or(0.0, |under| stacks[at][under]);
        let path = shape(|path| {
            path.begin_figure(Point::new(plot.x(0), plot.y(under(0))), true);
            (0..stacks.len()).for_each(|at| path.line_to(Point::new(plot.x(at), plot.y(stacks[at][number])), true));
            (0..stacks.len()).rev().for_each(|at| path.line_to(Point::new(plot.x(at), plot.y(under(at))), true));
            path.end_figure(true);
        });
        context.draw_geometry(Some(&Palette::brush(line.tint.color(dark))), None, &path);
        if number > 0 {
            let path = shape(|path| {
                path.begin_figure(Point::new(plot.x(0), plot.y(under(0))), false);
                (1..stacks.len()).for_each(|at| path.line_to(Point::new(plot.x(at), plot.y(under(at))), true));
                path.end_figure(false);
            });
            context.draw_geometry(None, Some(&edge), &path);
        }
    }
}

// ---- What the pointer is at -----------------------------------------------------------------

#[repr(C)]
pub struct ChartPointer {
    base: Control,
    look: RefCell<Option<ChartLook>>,
    at: Cell<Option<usize>>,
    press: RefCell<Option<PointPress>>,
    down: Cell<Option<f64>>,
}

ferro_class!(ChartPointer: Control);
ferro_class_info!(ChartPointer { new: ChartPointer::new });
ferro_impl_classes!(ChartPointer: FerroObjectImpl, StyledElementImpl, InteractiveImpl, ControlImpl, LayoutableImpl);

impl ChartPointer {
    pub fn construct() -> Self {
        Self { base: Control::construct(), look: RefCell::new(None), at: Cell::new(None), press: RefCell::new(None), down: Cell::new(None) }
    }

    pub fn new() -> Ref<Self> {
        instantiate(Self::construct())
    }

    fn show(&self, at: Option<usize>) {
        if self.at.replace(at) != at {
            self.invalidate_visual();
        }
    }

    fn point_at(&self, x: f64) -> Option<usize> {
        self.look.borrow().as_ref().map(|look| Plot::of(look, self.bounds().size()).nearest(x))
    }
}

impl InputElementImpl for ChartPointer {
    fn on_pointer_pressed(this: &Self, e: &PointerPressedEventArgs) {
        Self::parent_on_pointer_pressed(this, e);
        let x = e.get_position(Some(this)).x;
        this.down.set(Some(x));
        this.show(this.point_at(x));
    }

    fn on_pointer_moved(this: &Self, e: &PointerEventArgs) {
        Self::parent_on_pointer_moved(this, e);
        let x = e.get_position(Some(this)).x;
        // A finger that moves on is no press.
        if this.down.get().is_some_and(|down| (down - x).abs() > 6.0) {
            this.down.set(None);
        }
        this.show(this.point_at(x));
    }

    fn on_pointer_released(this: &Self, e: &PointerReleasedEventArgs) {
        Self::parent_on_pointer_released(this, e);
        let at = this.down.take().and_then(|x| this.point_at(x));
        let press = this.press.borrow().clone();
        let from = this.look.borrow().as_ref().map_or(0, |look| look.from);
        if let (Some(at), Some(press)) = (at, press) {
            (press.0)(from + at);
        }
    }

    fn on_pointer_exited(this: &Self, e: &PointerEventArgs) {
        Self::parent_on_pointer_exited(this, e);
        this.down.set(None);
        this.show(None);
    }
}

impl VisualImpl for ChartPointer {
    fn render(this: &Self, context: &mut DrawingContext) {
        let size = this.bounds().size();
        // It takes the pointer everywhere.
        context.fill_rectangle(&Palette::brush(0), Rect::new(0.0, 0.0, size.width, size.height), 0.0);
        let look = this.look.borrow();
        let (Some(look), Some(at)) = (look.as_ref(), this.at.get()) else { return };
        let plot = Plot::of(look, size);
        let at = at.min(plot.count() - 1);
        let (p, dark) = (look.theme.palette(), look.theme.dark);
        let graph = &look.graph;
        let x = plot.x(at);
        context.fill_rectangle(&Palette::brush(with_alpha(p.text_primary, 0x66)), Rect::new((x - 0.5).round(), plot.area.y, 1.0, plot.area.height), 0.0);
        let shown: Vec<_> = graph.lines.iter().zip(&look.off).filter(|(_, off)| !**off).map(|(line, _)| (line, line.values[look.from + at])).collect();
        if matches!(graph.kind, GraphKind::Lines | GraphKind::Steps) {
            for (line, value) in &shown {
                let y = plot.y(*value);
                context.fill_rectangle(&Palette::brush(p.card_bg), Rect::new(x - 6.0, y - 6.0, 12.0, 12.0), 6.0);
                context.fill_rectangle(&Palette::brush(line.tint.color(dark)), Rect::new(x - 4.0, y - 4.0, 8.0, 8.0), 4.0);
            }
        }

        // The words beside it: the date, and each line with its value.
        let sum = plot.sums[at].max(1e-9);
        let head = label(&graph.label(look.from + at, false), 11.0, p.text_secondary);
        let rows: Vec<_> = shown
            .iter()
            .map(|(line, value)| {
                let value = match graph.kind {
                    GraphKind::Areas => format!("{:.1} %", value / sum * 100.0),
                    _ => number(*value),
                };
                (line.tint.color(dark), label(&line.name, 11.5, p.text_secondary), label(&value, 11.5, p.text_primary))
            })
            .collect();
        let names = rows.iter().map(|(_, name, _)| name.width()).fold(0.0, f64::max);
        let values = rows.iter().map(|(.., value)| value.width()).fold(0.0, f64::max);
        let width = (names + values + 14.0 + 18.0).max(head.width()) + 20.0;
        let height = 28.0 + rows.len() as f64 * 18.0 + 4.0;
        // On the side where there is room for it.
        let left = if x + 12.0 + width <= size.width { x + 12.0 } else { (x - 12.0 - width).max(0.0) };
        let card = Rect::new(left, 2.0, width, height);
        let edge: Rc<dyn IPen> = pen(with_alpha(p.text_primary, 0x30), 1.0);
        context.draw_rectangle(Some(&Palette::brush(p.surface_elevated)), Some(&edge), card, 7.0, 7.0, &BoxShadows::default());
        head.draw(context, Point::new(left + 10.0, 8.0));
        for (row, (ink, name, value)) in rows.iter().enumerate() {
            let y = 27.0 + row as f64 * 18.0;
            context.fill_rectangle(&Palette::brush(*ink), Rect::new(left + 10.0, y + 4.0, 8.0, 8.0), 4.0);
            name.draw(context, Point::new(left + 24.0, y));
            value.draw(context, Point::new(left + width - 10.0 - value.width(), y));
        }
    }
}

/// A graph, with the values of the point that is under the pointer.
#[component(rerender)]
pub fn Chart(look: ChartLook, height: f64, #[prop(default = None)] press: Option<PointPress>) -> Element {
    let (graph, pointer) = use_hook(|| (ChartControl::new(), ChartPointer::new()));
    *pointer.press.borrow_mut() = press;
    let changed = graph.look.borrow().as_ref() != Some(&look);
    if changed {
        *graph.look.borrow_mut() = Some(look.clone());
        *pointer.look.borrow_mut() = Some(look);
        pointer.at.set(None);
        graph.invalidate_visual();
        pointer.invalidate_visual();
    }
    rsx! {
        Panel {
            height: height,
            { Element::Existing(graph.upcast()) }
            { Element::Existing(pointer.upcast()) }
        }
    }
}

/// The points that are shown when a graph has more of them than can be read at once.
pub fn last_points(graph: &Graph, days: usize) -> (usize, usize) {
    let count = graph.len();
    match (graph.axis, days) {
        (Axis::Days, 1..) => (count.saturating_sub(days), count),
        _ => (0, count),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferrogram_core::stats::{GraphLine, Tint};

    fn look(kind: GraphKind, lines: &[&[f64]]) -> ChartLook {
        let lines: Vec<GraphLine> = lines.iter().map(|values| GraphLine { name: String::new(), tint: Tint::Blue, values: values.to_vec() }).collect();
        let count = lines[0].values.len();
        let graph = Graph { kind, axis: Axis::Days, at: (0..count as i64).map(|day| day * 86_400_000).collect(), lines, apart: false };
        ChartLook { off: vec![false; graph.lines.len()], from: 0, to: count, graph: Rc::new(graph), theme: Theme::default() }
    }

    #[test]
    fn the_numbers_at_the_axis_are_good_to_read() {
        assert_eq!((step_above(3.1), step_above(21.0), step_above(240.0), step_above(1.0)), (5.0, 25.0, 250.0, 1.0));
        let shown = look(GraphKind::Lines, &[&[12_100.0, 12_480.0]]);
        let plot = Plot::of(&shown, Size::new(300.0, 200.0));
        assert!(plot.low >= 12_000.0 && plot.low <= 12_100.0 && plot.high >= 12_480.0, "{} to {}", plot.low, plot.high);
        let words: Vec<String> = steps(plot.low, plot.high, plot.step).map(|value| axis_number(value, plot.step)).collect();
        assert_eq!(words, ["12.1K", "12.2K", "12.3K", "12.4K", "12.5K"]);
        let shown = look(GraphKind::Lines, &[&[2.0, 90.0]]);
        assert_eq!(Plot::of(&shown, Size::new(300.0, 200.0)).low, 0.0);
        // Seven members stay seven, in the middle and without halves.
        let shown = look(GraphKind::Lines, &[&[7.0, 7.0]]);
        let plot = Plot::of(&shown, Size::new(300.0, 200.0));
        assert_eq!((plot.low, plot.high, plot.step), (6.0, 8.0, 1.0));
        assert_eq!([axis_number(950.0, 50.0), axis_number(2_500_000.0, 500_000.0), axis_number(10_025.0, 25.0)], ["950", "2.5M", "10 025"]);
    }

    #[test]
    fn hours_are_those_of_a_clock() {
        let mut shown = look(GraphKind::Steps, &[&[1.0; 60]]);
        let graph = Rc::get_mut(&mut shown.graph).unwrap();
        (graph.axis, graph.at) = (Axis::Times, (5..65).map(|hour| hour * 3_600_000).collect());
        let plot = Plot::of(&shown, Size::new(300.0, 200.0));
        let words: Vec<String> = plot.dated().into_iter().map(|at| shown.graph.label(at, true)).collect();
        assert_eq!(words, ["Jan 2", "Jan 3"]);
        let plot = Plot::of(&shown, Size::new(420.0, 200.0));
        let words: Vec<String> = plot.dated().into_iter().map(|at| shown.graph.label(at, true)).collect();
        assert_eq!(words, ["12:00", "Jan 2", "12:00", "Jan 3", "12:00"]);
    }

    #[test]
    fn bars_lie_on_each_other_and_parts_are_of_a_hundred() {
        let shown = look(GraphKind::Bars, &[&[1.0, 2.0], &[3.0, 4.0]]);
        let plot = Plot::of(&shown, Size::new(300.0, 200.0));
        assert_eq!((plot.stack(1), plot.high >= 6.0), (vec![2.0, 6.0], true));
        let mut shown = look(GraphKind::Areas, &[&[1.0, 1.0], &[3.0, 1.0]]);
        assert_eq!(Plot::of(&shown, Size::new(300.0, 200.0)).stack(0), [25.0, 100.0]);
        shown.off[0] = true;
        assert_eq!(Plot::of(&shown, Size::new(300.0, 200.0)).stack(0), [0.0, 100.0]);
    }

    #[test]
    fn the_pointer_finds_the_nearest_point() {
        let shown = look(GraphKind::Lines, &[&[1.0, 2.0, 3.0]]);
        let plot = Plot::of(&shown, Size::new(300.0, 200.0));
        assert_eq!([plot.nearest(-5.0), plot.nearest(140.0), plot.nearest(400.0)], [0, 1, 2]);
        let shown = look(GraphKind::Bars, &[&[1.0, 2.0, 3.0]]);
        assert_eq!(Plot::of(&shown, Size::new(300.0, 200.0)).nearest(210.0), 2);
    }
}
