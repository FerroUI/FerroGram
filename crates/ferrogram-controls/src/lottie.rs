//! Moving stickers: reads the part of Lottie that stickers may use and draws a frame of it.
//!
//! Stickers consist of layers with groups of curves, fills, gradients, strokes and trims, and of
//! layers inside layers. They have no pictures, no text, no effects and no masks, so a frame is a
//! list of shapes that goes straight to the drawing context.

use ferroui_base::media::immutable::{
    ImmutableDashStyle, ImmutableGradientStop, ImmutableLinearGradientBrush, ImmutablePen,
    ImmutableRadialGradientBrush, ImmutableSolidColorBrush,
};
use ferroui_base::media::{
    Color, DrawingContext, FillRule, Geometry, GradientSpreadMethod, IBrush, IPen, PenLineCap, PenLineJoin,
    StreamGeometry,
};
use ferroui_base::platform::IGeometryContext;
use ferroui_base::{Matrix, Point, Rect, Ref, RelativePoint, RelativeScalar, RelativeUnit, Size};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// How deep groups and layers may lie in each other.
const DEEPEST: usize = 24;
/// The most work a frame may be: the corners of its lines, and some for each paint. Layers can be
/// used many times in each other, so a small file can ask for a picture that never gets done.
const MOST_WORK: usize = 16_000;
const WORK_OF_PAINT: usize = 8;

type Spot = [f64; 2];

// ---- Values that change ---------------------------------------------------------------------

/// A value at a time, and how it gets to the next one.
struct Key {
    time: f64,
    from: Vec<f64>,
    to: Vec<f64>,
    /// The speed of each number, as the two inner points of a curve from 0 to 1.
    ease: Vec<[f64; 4]>,
    hold: bool,
    /// The way of a position when it is not straight: what leads away from it and to the next.
    bend: Option<(Spot, Spot)>,
}

enum Track {
    Still(Vec<f64>),
    Moving(Vec<Key>),
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_array()?.first()?.as_f64())
}

fn numbers(value: &Value) -> Option<Vec<f64>> {
    match value {
        Value::Array(items) => items.iter().map(Value::as_f64).collect(),
        _ => value.as_f64().map(|one| vec![one]),
    }
}

fn spot(value: &Value) -> Spot {
    [0, 1].map(|at| value.get(at).and_then(Value::as_f64).unwrap_or(0.0))
}

impl Track {
    fn read(value: Option<&Value>, usual: &[f64], read: impl Fn(&Value) -> Option<Vec<f64>>) -> Option<Track> {
        let Some(value) = value else { return Some(Track::Still(usual.to_vec())) };
        let inner = value.get("k").unwrap_or(value);
        let keys = match inner.as_array() {
            Some(keys) if keys.first().is_some_and(|key| key.get("t").is_some()) => keys,
            _ => return read(inner).map(Track::Still),
        };
        let first = |value: &Value| match value {
            // A shape in a key stands in a list of its own.
            Value::Array(items) if items.first().is_some_and(Value::is_object) => read(&items[0]),
            _ => read(value),
        };
        let mut steps: Vec<Key> = Vec::with_capacity(keys.len());
        for (at, key) in keys.iter().enumerate() {
            let time = key.get("t").and_then(Value::as_f64)?;
            let Some(from) = key.get("s").and_then(first).or_else(|| steps.last().map(|last| last.to.clone())) else {
                continue;
            };
            let next = keys.get(at + 1).and_then(|next| next.get("s"));
            let to = key.get("e").or(next).and_then(first).unwrap_or_else(|| from.clone());
            let handle = |name: &str, axis: &str| key.get(name).and_then(|h| h.get(axis)).and_then(numbers);
            let ease = match (handle("o", "x"), handle("o", "y"), handle("i", "x"), handle("i", "y")) {
                (Some(x1), Some(y1), Some(x2), Some(y2)) => {
                    let count = x1.len().max(y1.len()).max(x2.len()).max(y2.len());
                    let pick = |list: &[f64], at: usize| list.get(at).or(list.last()).copied().unwrap_or(0.0);
                    (0..count)
                        .map(|at| [pick(&x1, at).clamp(0.0, 1.0), pick(&y1, at), pick(&x2, at).clamp(0.0, 1.0), pick(&y2, at)])
                        .collect()
                }
                _ => Vec::new(),
            };
            let bend = match (key.get("to"), key.get("ti")) {
                (Some(out), Some(into)) => {
                    let (out, into) = (spot(out), spot(into));
                    (out != [0.0; 2] || into != [0.0; 2]).then_some((out, into))
                }
                _ => None,
            };
            let hold = key.get("h").and_then(number).is_some_and(|hold| hold != 0.0);
            steps.push(Key { time, from, to, ease, hold, bend });
        }
        match steps.len() {
            0 => None,
            1 => Some(Track::Still(steps.remove(0).from)),
            _ => Some(Track::Moving(steps)),
        }
    }

    fn plain(value: Option<&Value>, usual: &[f64]) -> Option<Track> {
        Self::read(value, usual, numbers)
    }

    fn still(&self) -> bool {
        matches!(self, Track::Still(_))
    }

    fn at(&self, frame: f64) -> Vec<f64> {
        let keys = match self {
            Track::Still(value) => return value.clone(),
            Track::Moving(keys) => keys,
        };
        let after = keys.partition_point(|key| key.time <= frame);
        if after == 0 {
            return keys[0].from.clone();
        }
        let key = &keys[after - 1];
        let Some(next) = keys.get(after) else { return key.from.clone() };
        if key.hold || key.from.len() != key.to.len() {
            return key.from.clone();
        }
        let part = ((frame - key.time) / (next.time - key.time).max(1e-9)).clamp(0.0, 1.0);
        if let (Some((out, into)), true) = (key.bend, key.from.len() >= 2) {
            let part = key.ease.first().map_or(part, |ease| eased(ease, part));
            let (a, d) = ([key.from[0], key.from[1]], [key.to[0], key.to[1]]);
            let way = [a, [a[0] + out[0], a[1] + out[1]], [d[0] + into[0], d[1] + into[1]], d];
            return Measure::of(&way).spot(&way, part).to_vec();
        }
        let mut last = (f64::NAN, 0.0);
        key.from
            .iter()
            .zip(&key.to)
            .enumerate()
            .map(|(at, (from, to))| {
                let part = match key.ease.get(at).or(key.ease.last()) {
                    // All numbers of a shape go at one speed.
                    Some(_) if at >= key.ease.len() && !last.0.is_nan() => last.1,
                    Some(ease) => eased(ease, part),
                    None => part,
                };
                last = (0.0, part);
                from + (to - from) * part
            })
            .collect()
    }

    fn one(&self, frame: f64) -> f64 {
        match self {
            Track::Still(value) => value.first().copied().unwrap_or(0.0),
            Track::Moving(_) => self.at(frame).first().copied().unwrap_or(0.0),
        }
    }

    fn two(&self, frame: f64) -> Spot {
        let value = self.at(frame);
        let first = value.first().copied().unwrap_or(0.0);
        [first, value.get(1).copied().unwrap_or(first)]
    }
}

/// Where a curve from 0 to 1 is at a part of its time.
fn eased([x1, y1, x2, y2]: &[f64; 4], part: f64) -> f64 {
    let along = |a: f64, b: f64, t: f64| {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    };
    if (x1 - y1).abs() < 1e-9 && (x2 - y2).abs() < 1e-9 {
        return part;
    }
    let (mut low, mut high, mut t) = (0.0, 1.0, part);
    for _ in 0..24 {
        let x = along(*x1, *x2, t) - part;
        if x.abs() < 1e-5 {
            break;
        }
        if x > 0.0 {
            high = t;
        } else {
            low = t;
        }
        t = (low + high) / 2.0;
    }
    along(*y1, *y2, t)
}

// ---- Curves ---------------------------------------------------------------------------------

type Curve = [Spot; 4];

fn between(a: Spot, b: Spot, part: f64) -> Spot {
    [a[0] + (b[0] - a[0]) * part, a[1] + (b[1] - a[1]) * part]
}

fn split(curve: &Curve, at: f64) -> (Curve, Curve) {
    let [a, b, c, d] = *curve;
    let (ab, bc, cd) = (between(a, b, at), between(b, c, at), between(c, d, at));
    let (abc, bcd) = (between(ab, bc, at), between(bc, cd, at));
    let middle = between(abc, bcd, at);
    ([a, ab, abc, middle], [middle, bcd, cd, d])
}

/// The length of a curve, measured at a few places.
struct Measure([f64; Measure::STEPS + 1]);

impl Measure {
    const STEPS: usize = 16;

    fn of(curve: &Curve) -> Self {
        let mut sums = [0.0; Self::STEPS + 1];
        let mut last = curve[0];
        for at in 1..=Self::STEPS {
            let here = split(curve, at as f64 / Self::STEPS as f64).0[3];
            sums[at] = sums[at - 1] + (here[0] - last[0]).hypot(here[1] - last[1]);
            last = here;
        }
        Self(sums)
    }

    fn whole(&self) -> f64 {
        self.0[Self::STEPS]
    }

    /// The place on the curve, from 0 to 1, after a length.
    fn after(&self, length: f64) -> f64 {
        let at = self.0.partition_point(|sum| *sum <= length).clamp(1, Self::STEPS);
        let (low, high) = (self.0[at - 1], self.0[at]);
        let part = if high > low { ((length - low) / (high - low)).clamp(0.0, 1.0) } else { 0.0 };
        (at as f64 - 1.0 + part) / Self::STEPS as f64
    }

    fn spot(&self, curve: &Curve, part: f64) -> Spot {
        // A curve that is driven past its ends goes on straight.
        if !(0.0..=1.0).contains(&part) {
            return between(curve[0], curve[3], part);
        }
        split(curve, self.after(self.whole() * part)).0[3]
    }
}

/// A line of curves.
#[derive(Clone, Default)]
struct Outline {
    curves: Vec<Curve>,
    closed: bool,
}

impl Outline {
    /// From corners of six numbers: the place, and the two handles beside it.
    fn from_corners(corners: &[f64], closed: bool) -> Self {
        let corner = |at: usize| &corners[at * 6..at * 6 + 6];
        let count = corners.len() / 6;
        let join = |a: usize, b: usize| {
            let (a, b) = (corner(a), corner(b));
            [[a[0], a[1]], [a[0] + a[4], a[1] + a[5]], [b[0] + b[2], b[1] + b[3]], [b[0], b[1]]]
        };
        let mut curves: Vec<Curve> = (1..count).map(|at| join(at - 1, at)).collect();
        if closed && count > 1 {
            curves.push(join(count - 1, 0));
        }
        Self { curves, closed }
    }

    fn ellipse(center: Spot, size: Spot) -> Self {
        const ROUND: f64 = 0.552_284_749_831;
        let ([x, y], [w, h]) = (center, [size[0] / 2.0, size[1] / 2.0]);
        let (a, b) = (w * ROUND, h * ROUND);
        let corners = [
            [x, y - h, -a, 0.0, a, 0.0],
            [x + w, y, 0.0, -b, 0.0, b],
            [x, y + h, a, 0.0, -a, 0.0],
            [x - w, y, 0.0, b, 0.0, -b],
        ];
        Self::from_corners(&corners.concat(), true)
    }

    fn rectangle(center: Spot, size: Spot, radius: f64) -> Self {
        let ([x, y], [w, h]) = (center, [size[0].abs() / 2.0, size[1].abs() / 2.0]);
        let r = radius.clamp(0.0, w.min(h));
        if r < 1e-6 {
            let corners = [[x + w, y - h], [x + w, y + h], [x - w, y + h], [x - w, y - h]];
            return Self::from_corners(&corners.map(|[x, y]| [x, y, 0.0, 0.0, 0.0, 0.0]).concat(), true);
        }
        let c = r * 0.552_284_749_831;
        let corners = [
            [x + w, y - h + r, 0.0, -c, 0.0, 0.0],
            [x + w, y + h - r, 0.0, 0.0, 0.0, c],
            [x + w - r, y + h, c, 0.0, 0.0, 0.0],
            [x - w + r, y + h, 0.0, 0.0, -c, 0.0],
            [x - w, y + h - r, 0.0, c, 0.0, 0.0],
            [x - w, y - h + r, 0.0, 0.0, 0.0, -c],
            [x - w + r, y - h, -c, 0.0, 0.0, 0.0],
            [x + w - r, y - h, 0.0, 0.0, c, 0.0],
        ];
        Self::from_corners(&corners.concat(), true)
    }

    fn moved(mut self, matrix: &Matrix) -> Self {
        if !matrix.is_identity() {
            for curve in &mut self.curves {
                for place in curve {
                    let moved = matrix.transform(Point::new(place[0], place[1]));
                    *place = [moved.x, moved.y];
                }
            }
        }
        self
    }

    fn length(&self) -> f64 {
        self.curves.iter().map(|curve| Measure::of(curve).whole()).sum()
    }

    /// The part between two lengths.
    fn cut(&self, from: f64, to: f64, into: &mut Vec<Curve>) {
        let mut before = 0.0;
        for curve in &self.curves {
            let measure = Measure::of(curve);
            let (start, end) = (before, before + measure.whole());
            before = end;
            if end <= from || start >= to || end <= start {
                continue;
            }
            let low = if from > start { measure.after(from - start) } else { 0.0 };
            let high = if to < end { measure.after(to - start) } else { 1.0 };
            let (until, _) = split(curve, high);
            into.push(if low > 0.0 { split(&until, (low / high.max(1e-9)).min(1.0)).1 } else { until });
        }
    }
}

// ---- Lines with a width ---------------------------------------------------------------------

fn minus(a: Spot, b: Spot) -> Spot {
    [a[0] - b[0], a[1] - b[1]]
}

fn unit(a: Spot) -> Option<Spot> {
    let length = a[0].hypot(a[1]);
    (length > 1e-6).then(|| [a[0] / length, a[1] / length])
}

/// The directions at the two ends of a curve.
fn directions([a, b, c, d]: &Curve) -> Option<(Spot, Spot)> {
    let first = [b, c, d].into_iter().find_map(|to| unit(minus(*to, *a)))?;
    let last = [c, b, a].into_iter().find_map(|from| unit(minus(*d, *from)))?;
    Some((first, last))
}

/// The point beside one, to the left of a direction for a positive distance.
fn beside(at: Spot, direction: Spot, far: f64) -> Spot {
    [at[0] + direction[1] * far, at[1] - direction[0] * far]
}

fn straight(from: Spot, to: Spot) -> Curve {
    [from, from, to, to]
}

/// An arc around a middle, by an angle of half a turn at most.
fn arc(middle: Spot, from: Spot, angle: f64, into: &mut Vec<Curve>) {
    let count = (angle.abs() / std::f64::consts::FRAC_PI_2).ceil().max(1.0);
    let step = angle / count;
    let pull = (step / 4.0).tan() * 4.0 / 3.0;
    let mut out = minus(from, middle);
    for _ in 0..count as usize {
        let (sin, cos) = step.sin_cos();
        let next = [out[0] * cos - out[1] * sin, out[0] * sin + out[1] * cos];
        let at = |x: f64, y: f64| [middle[0] + x, middle[1] + y];
        into.push([
            at(out[0], out[1]),
            at(out[0] - out[1] * pull, out[1] + out[0] * pull),
            at(next[0] + next[1] * pull, next[1] - next[0] * pull),
            at(next[0], next[1]),
        ]);
        out = next;
    }
}

/// Cuts a curve until each piece bends only a little.
fn gentle(curve: &Curve, depth: usize, into: &mut Vec<(Curve, Spot, Spot)>) {
    let Some((first, last)) = directions(curve) else { return };
    let middle = unit(minus(curve[2], curve[1])).unwrap_or(first);
    let bend = |a: Spot, b: Spot| a[0] * b[0] + a[1] * b[1] < 0.9;
    if depth < 4 && (bend(first, last) || bend(first, middle) || bend(middle, last)) {
        let (a, b) = split(curve, 0.5);
        gentle(&a, depth + 1, into);
        gentle(&b, depth + 1, into);
    } else {
        into.push((*curve, first, last));
    }
}

/// The areas of a line: one around an open line, and two, one inside the other, for a closed one.
fn widen(line: &Outline, half: f64, look: &Line) -> Vec<Outline> {
    let mut pieces = Vec::new();
    for curve in &line.curves {
        gentle(curve, 0, &mut pieces);
    }
    // One side of the line, as it is walked along.
    let side = |pieces: &[(Curve, Spot, Spot)], round: bool| {
        let mut out: Vec<Curve> = Vec::with_capacity(pieces.len() * 2);
        for (at, (curve, first, last)) in pieces.iter().enumerate() {
            let (a, d) = (beside(curve[0], *first, half), beside(curve[3], *last, half));
            let before = minus(curve[3], curve[0]);
            let now = minus(d, a);
            let part = (now[0].hypot(now[1]) / before[0].hypot(before[1]).max(1e-6)).min(8.0);
            let along = |from: Spot, to: Spot, start: Spot| {
                let way = minus(to, from);
                [start[0] + way[0] * part, start[1] + way[1] * part]
            };
            out.push([a, along(curve[0], curve[1], a), along(curve[3], curve[2], d), d]);
            let next = match pieces.get(at + 1) {
                Some(next) => next,
                None if round => &pieces[0],
                None => continue,
            };
            let (turn, same) = (last[0] * next.1[1] - last[1] * next.1[0], last[0] * next.1[0] + last[1] * next.1[1]);
            let (corner, to) = (next.0[0], beside(next.0[0], next.1, half));
            if turn.abs() < 1e-3 && same > 0.0 {
                if d != to {
                    out.push(straight(d, to));
                }
            } else if turn < 0.0 {
                // The inner side of a corner.
                out.push(straight(d, corner));
                out.push(straight(corner, to));
            } else {
                match look.join {
                    PenLineJoin::Round => arc(corner, d, turn.atan2(same), &mut out),
                    PenLineJoin::Miter if same > -0.99 && 2.0 / (1.0 + same) <= look.miter * look.miter => {
                        let far = half * (1.0 - same) / turn.abs().max(1e-6);
                        let tip = [d[0] + last[0] * far, d[1] + last[1] * far];
                        out.extend([straight(d, tip), straight(tip, to)]);
                    }
                    _ => out.push(straight(d, to)),
                }
            }
        }
        out
    };
    let Some((first, last)) = pieces.first().zip(pieces.last()).map(|(a, b)| (a.1, b.2)) else {
        // A dot, where the ends are round.
        let dot = line.curves.first().filter(|_| look.cap == PenLineCap::Round);
        return dot.map(|curve| Outline::ellipse(curve[0], [half * 2.0; 2])).into_iter().collect();
    };
    let back: Vec<_> = pieces
        .iter()
        .rev()
        .map(|([a, b, c, d], first, last)| ([*d, *c, *b, *a], [-last[0], -last[1]], [-first[0], -first[1]]))
        .collect();
    if line.closed {
        return [side(&pieces, true), side(&back, true)].map(|curves| Outline { curves, closed: true }).into();
    }
    let cap = |at: Spot, way: Spot, out: &mut Vec<Curve>| {
        let (from, to) = (beside(at, way, half), beside(at, [-way[0], -way[1]], half));
        match look.cap {
            PenLineCap::Round => arc(at, from, std::f64::consts::PI, out),
            PenLineCap::Square => {
                let on = |place: Spot| [place[0] + way[0] * half, place[1] + way[1] * half];
                out.extend([straight(from, on(from)), straight(on(from), on(to)), straight(on(to), to)]);
            }
            PenLineCap::Flat => out.push(straight(from, to)),
        }
    };
    let mut curves = side(&pieces, false);
    cap(line.curves[line.curves.len() - 1][3], last, &mut curves);
    curves.extend(side(&back, false));
    cap(line.curves[0][0], [-first[0], -first[1]], &mut curves);
    vec![Outline { curves, closed: true }]
}

/// What a trim leaves of a line: a start and an end, from 0 to 1. An end past 1 goes on at the start.
#[derive(Clone, Copy)]
struct Cut {
    from: f64,
    to: f64,
    /// Every line is cut for itself, or all are one line.
    each: bool,
}

impl Cut {
    fn apply(self, lines: &mut Vec<Outline>) {
        if self.to - self.from >= 1.0 - 1e-9 {
            return;
        }
        if self.to - self.from <= 1e-9 {
            lines.clear();
            return;
        }
        let lengths: Vec<f64> = lines.iter().map(Outline::length).collect();
        let all: f64 = lengths.iter().sum();
        let mut before = 0.0;
        for (line, length) in lines.iter_mut().zip(&lengths) {
            let (start, whole) = if self.each { (0.0, *length) } else { (before, all) };
            before += length;
            let pieces = [(self.from, self.to.min(1.0)), (0.0, self.to - 1.0)];
            let mut curves = Vec::new();
            for (from, to) in pieces {
                let (from, to) = (from * whole - start, to * whole - start);
                if to > 0.0 && from < *length && to > from {
                    line.cut(from.max(0.0), to.min(*length), &mut curves);
                }
            }
            *line = Outline { curves, closed: false };
        }
        lines.retain(|line| !line.curves.is_empty());
    }
}

fn geometry(lines: &[Outline], even_odd: bool) -> Option<Ref<Geometry>> {
    if lines.iter().all(|line| line.curves.is_empty()) {
        return None;
    }
    let made = StreamGeometry::new();
    {
        let mut context = made.open();
        context.set_fill_rule(if even_odd { FillRule::EvenOdd } else { FillRule::NonZero });
        let point = |place: Spot| Point::new(place[0], place[1]);
        for line in lines {
            let mut last: Option<Spot> = None;
            for [a, b, c, d] in &line.curves {
                let joined = last.is_some_and(|last| (last[0] - a[0]).abs() + (last[1] - a[1]).abs() < 1e-3);
                if !joined {
                    if last.is_some() {
                        context.end_figure(false);
                    }
                    context.begin_figure(point(*a), true);
                }
                if a == b && c == d {
                    context.line_to(point(*d), true);
                } else {
                    context.cubic_bezier_to(point(*b), point(*c), point(*d), true);
                }
                last = Some(*d);
            }
            if last.is_some() {
                context.end_figure(line.closed);
            }
        }
    }
    Some(made.upcast())
}

// ---- The document ---------------------------------------------------------------------------

struct Place {
    anchor: Track,
    position: Track,
    /// The height, when it changes on its own.
    height: Option<Track>,
    scale: Track,
    rotation: Track,
    opacity: Track,
    skew: Track,
    skew_axis: Track,
}

impl Place {
    fn read(value: &Value) -> Option<Self> {
        let position = value.get("p");
        let apart = position.filter(|p| p.get("s").is_some_and(|s| s.as_bool() == Some(true) || s.as_i64() == Some(1)));
        let (position, height) = match apart {
            Some(p) => (Track::plain(p.get("x"), &[0.0])?, Some(Track::plain(p.get("y"), &[0.0])?)),
            None => (Track::plain(position, &[0.0, 0.0])?, None),
        };
        Some(Self {
            anchor: Track::plain(value.get("a"), &[0.0, 0.0])?,
            position,
            height,
            scale: Track::plain(value.get("s"), &[100.0, 100.0])?,
            rotation: Track::plain(value.get("r").or(value.get("rz")), &[0.0])?,
            opacity: Track::plain(value.get("o"), &[100.0])?,
            skew: Track::plain(value.get("sk"), &[0.0])?,
            skew_axis: Track::plain(value.get("sa"), &[0.0])?,
        })
    }

    fn still(&self) -> bool {
        [&self.anchor, &self.position, &self.scale, &self.rotation, &self.skew, &self.skew_axis]
            .iter()
            .all(|track| track.still())
            && self.height.as_ref().is_none_or(Track::still)
    }

    fn matrix(&self, frame: f64) -> Matrix {
        let anchor = self.anchor.two(frame);
        let position = match &self.height {
            Some(height) => [self.position.one(frame), height.one(frame)],
            None => self.position.two(frame),
        };
        let scale = self.scale.two(frame);
        let mut matrix = Matrix::create_translation(-anchor[0], -anchor[1])
            * Matrix::create_scale(scale[0] / 100.0, scale[1] / 100.0);
        let skew = self.skew.one(frame);
        if skew != 0.0 {
            let axis = self.skew_axis.one(frame).to_radians();
            matrix = matrix
                * Matrix::create_rotation(axis)
                * Matrix::new(1.0, 0.0, (-skew).to_radians().tan(), 1.0, 0.0, 0.0)
                * Matrix::create_rotation(-axis);
        }
        let rotation = self.rotation.one(frame);
        if rotation != 0.0 {
            matrix = matrix * Matrix::create_rotation(rotation.to_radians());
        }
        matrix * Matrix::create_translation(position[0], position[1])
    }

    fn alpha(&self, frame: f64) -> f64 {
        (self.opacity.one(frame) / 100.0).clamp(0.0, 1.0)
    }
}

enum Ink {
    Plain(Track),
    Gradient { round: bool, start: Track, end: Track, focus: Track, angle: Track, count: usize, stops: Track },
}

struct Line {
    width: Track,
    cap: PenLineCap,
    join: PenLineJoin,
    miter: f64,
    dashes: Vec<Track>,
    shift: Option<Track>,
}

struct Paint {
    ink: Ink,
    opacity: Track,
    even_odd: bool,
    line: Option<Line>,
    /// What it paints never changes, and is made once.
    still: bool,
    made: RefCell<Option<Option<Ref<Geometry>>>>,
}

enum Item {
    Group(Vec<Item>, Box<Place>),
    Path(Track, bool),
    Ellipse(Track, Track),
    Rectangle(Track, Track, Track),
    Trim { start: Track, end: Track, shift: Track, each: bool },
    Paint(Box<Paint>),
}

enum Content {
    Nothing,
    Shapes(Vec<Item>),
    Layers(Rc<Vec<Layer>>),
}

struct Layer {
    id: Option<i64>,
    parent: Option<i64>,
    first: f64,
    last: f64,
    start: f64,
    stretch: f64,
    place: Place,
    content: Content,
    /// Shown only inside (or, with `true`, outside) the layer before it.
    inside: Option<bool>,
    /// Only there to limit the next layer.
    limits: bool,
}

fn corners(value: &Value) -> Option<Vec<f64>> {
    let list = |name: &str| value.get(name).and_then(Value::as_array);
    let (v, i, o) = (list("v")?, list("i")?, list("o")?);
    Some((0..v.len().min(i.len()).min(o.len())).flat_map(|at| [spot(&v[at]), spot(&i[at]), spot(&o[at])].concat()).collect())
}

/// Whether the line of a path is closed: by the first of its shapes.
fn closed(value: &Value) -> bool {
    let inner = value.get("k").unwrap_or(value);
    let shape = match inner.get(0) {
        Some(key) => key.get("s").and_then(|s| s.get(0)).unwrap_or(key),
        None => inner,
    };
    shape.get("c").is_some_and(|c| c.as_bool() == Some(true) || c.as_i64() == Some(1))
}

fn read_items(value: Option<&Value>, depth: usize) -> Option<(Vec<Item>, Option<Place>)> {
    if depth > DEEPEST {
        return None;
    }
    let mut items = Vec::new();
    let mut place = None;
    for item in value.and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default() {
        if item.get("hd").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let track = |name: &str, usual: &[f64]| Track::plain(item.get(name), usual);
        let paint = |ink: Ink, line: Option<Line>| {
            Some(Item::Paint(Box::new(Paint {
                ink,
                opacity: track("o", &[100.0])?,
                even_odd: item.get("r").and_then(Value::as_i64) == Some(2) && line.is_none(),
                line,
                still: false,
                made: RefCell::new(None),
            })))
        };
        let gradient = || {
            let stops = item.get("g")?;
            Some(Ink::Gradient {
                round: item.get("t").and_then(Value::as_i64) == Some(2),
                start: track("s", &[0.0, 0.0])?,
                end: track("e", &[0.0, 0.0])?,
                focus: track("h", &[0.0])?,
                angle: track("a", &[0.0])?,
                count: stops.get("p").and_then(Value::as_u64)? as usize,
                stops: Track::plain(stops.get("k"), &[])?,
            })
        };
        let line = || {
            let mut dashes = Vec::new();
            let mut shift = None;
            for dash in item.get("d").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default() {
                let value = Track::plain(dash.get("v"), &[0.0])?;
                match dash.get("n").and_then(Value::as_str) {
                    Some("o") => shift = Some(value),
                    _ => dashes.push(value),
                }
            }
            Some(Line {
                width: track("w", &[1.0])?,
                cap: match item.get("lc").and_then(Value::as_i64) {
                    Some(1) => PenLineCap::Flat,
                    Some(3) => PenLineCap::Square,
                    _ => PenLineCap::Round,
                },
                join: match item.get("lj").and_then(Value::as_i64) {
                    Some(1) => PenLineJoin::Miter,
                    Some(3) => PenLineJoin::Bevel,
                    _ => PenLineJoin::Round,
                },
                miter: item.get("ml").and_then(Value::as_f64).unwrap_or(4.0).max(1.0),
                dashes,
                shift,
            })
        };
        let read = match item.get("ty").and_then(Value::as_str).unwrap_or_default() {
            "gr" => {
                let (inner, place) = read_items(item.get("it"), depth + 1)?;
                match place {
                    Some(place) => Item::Group(inner, Box::new(place)),
                    None => Item::Group(inner, Box::new(Place::read(&Value::Null)?)),
                }
            }
            "tr" => {
                place = Some(Place::read(item)?);
                continue;
            }
            "sh" => {
                let shape = item.get("ks")?;
                Item::Path(Track::read(Some(shape), &[], corners)?, closed(shape))
            }
            "el" => Item::Ellipse(track("p", &[0.0, 0.0])?, track("s", &[0.0, 0.0])?),
            "rc" => Item::Rectangle(track("p", &[0.0, 0.0])?, track("s", &[0.0, 0.0])?, track("r", &[0.0])?),
            "fl" => paint(Ink::Plain(track("c", &[0.0, 0.0, 0.0])?), None)?,
            "st" => paint(Ink::Plain(track("c", &[0.0, 0.0, 0.0])?), Some(line()?))?,
            "gf" => paint(gradient()?, None)?,
            "gs" => paint(gradient()?, Some(line()?))?,
            "tm" => Item::Trim {
                start: track("s", &[0.0])?,
                end: track("e", &[100.0])?,
                shift: track("o", &[0.0])?,
                each: item.get("m").and_then(Value::as_i64) != Some(2),
            },
            _ => continue,
        };
        items.push(read);
    }
    Some((items, place))
}

/// Whether the lines of the first items stay as they are.
fn lines_still(items: &[Item], below: usize) -> bool {
    items.iter().enumerate().all(|(at, item)| match item {
        Item::Trim { start, end, shift, .. } => start.still() && end.still() && shift.still(),
        _ if at >= below => true,
        Item::Group(inner, place) => place.still() && lines_still(inner, inner.len()),
        Item::Path(track, _) => track.still(),
        Item::Ellipse(a, b) => a.still() && b.still(),
        Item::Rectangle(a, b, c) => a.still() && b.still() && c.still(),
        Item::Paint(_) => true,
    })
}

/// Marks what is made only once.
fn settle(items: &mut [Item], outer: bool) {
    for at in 0..items.len() {
        let still = outer && lines_still(items, at);
        let later = outer
            && items[at..].iter().all(|item| match item {
                Item::Trim { start, end, shift, .. } => start.still() && end.still() && shift.still(),
                _ => true,
            });
        match &mut items[at] {
            Item::Paint(paint) => paint.still = still && paint.line.as_ref().is_none_or(Line::still),
            Item::Group(inner, _) => settle(inner, later),
            _ => {}
        }
    }
}

fn work_of_items(items: &[Item]) -> usize {
    let work = |item: &Item| match item {
        Item::Group(inner, _) => work_of_items(inner),
        Item::Path(Track::Still(corners), _) => corners.len() / 6,
        Item::Path(Track::Moving(keys), _) => keys.iter().map(|key| key.from.len() / 6).max().unwrap_or(0),
        Item::Paint(_) => WORK_OF_PAINT,
        Item::Ellipse(..) | Item::Rectangle(..) => 4,
        Item::Trim { .. } => 1,
    };
    items.iter().map(work).fold(0, usize::saturating_add)
}

/// The work of layers with everything inside them. Each list is counted once, however often it is used.
fn work_of(layers: &[Layer], known: &mut HashMap<*const Layer, usize>) -> usize {
    let mut sum = 0_usize;
    for layer in layers {
        sum = sum.saturating_add(match &layer.content {
            Content::Nothing => 1,
            Content::Shapes(items) => work_of_items(items),
            Content::Layers(inner) => match known.get(&inner.as_ptr()) {
                Some(work) => *work,
                None => {
                    let work = work_of(inner, known);
                    known.insert(inner.as_ptr(), work);
                    work
                }
            },
        });
    }
    sum
}

struct Reader<'a> {
    assets: HashMap<&'a str, &'a Value>,
    known: HashMap<&'a str, Rc<Vec<Layer>>>,
}

impl<'a> Reader<'a> {
    fn layers(&mut self, value: &'a Value, depth: usize) -> Option<Vec<Layer>> {
        if depth > DEEPEST {
            return None;
        }
        let mut layers = Vec::new();
        for layer in value.get("layers")?.as_array()? {
            let field = |name: &str| layer.get(name).and_then(Value::as_f64);
            let hidden = layer.get("hd").and_then(Value::as_bool) == Some(true);
            let content = match layer.get("ty").and_then(Value::as_i64) {
                _ if hidden => Content::Nothing,
                Some(4) => {
                    let (mut items, _) = read_items(layer.get("shapes"), 0)?;
                    settle(&mut items, true);
                    Content::Shapes(items)
                }
                Some(0) => {
                    let name = layer.get("refId")?.as_str()?;
                    let known = match self.known.get(name) {
                        Some(known) => known.clone(),
                        None => {
                            let asset = *self.assets.get(name)?;
                            let made = Rc::new(self.layers(asset, depth + 1)?);
                            self.known.insert(name, made.clone());
                            made
                        }
                    };
                    Content::Layers(known)
                }
                _ => Content::Nothing,
            };
            layers.push(Layer {
                id: layer.get("ind").and_then(Value::as_i64),
                parent: layer.get("parent").and_then(Value::as_i64),
                first: field("ip").unwrap_or(0.0),
                last: field("op").unwrap_or(f64::MAX),
                start: field("st").unwrap_or(0.0),
                stretch: field("sr").filter(|stretch| *stretch > 0.0).unwrap_or(1.0),
                place: Place::read(layer.get("ks").unwrap_or(&Value::Null))?,
                content,
                inside: match layer.get("tt").and_then(Value::as_i64) {
                    Some(1 | 3) => Some(false),
                    Some(2 | 4) => Some(true),
                    _ => None,
                },
                limits: layer.get("td").and_then(Value::as_i64).is_some_and(|td| td != 0),
            });
        }
        Some(layers)
    }
}

/// A moving picture.
pub struct Animation {
    layers: Vec<Layer>,
    size: Size,
    first: f64,
    last: f64,
    rate: f64,
}

impl PartialEq for Animation {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Animation {
    pub fn read(text: &str) -> Option<Self> {
        let document: Value = serde_json::from_str(text).ok()?;
        let field = |name: &str| document.get(name).and_then(Value::as_f64);
        let assets = document.get("assets").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        let assets = assets.iter().filter_map(|asset| Some((asset.get("id")?.as_str()?, asset))).collect();
        let layers = Reader { assets, known: HashMap::new() }.layers(&document, 0)?;
        if work_of(&layers, &mut HashMap::new()) > MOST_WORK {
            return None;
        }
        let (width, height) = (field("w")?, field("h")?);
        let (first, last, rate) = (field("ip").unwrap_or(0.0), field("op")?, field("fr")?);
        let sound = width > 0.0 && height > 0.0 && last > first && rate >= 1.0;
        sound.then_some(Self { layers, size: Size::new(width, height), first, last, rate })
    }

    pub fn size(&self) -> Size {
        self.size
    }

    /// How many frames there are in a second.
    pub fn rate(&self) -> f64 {
        self.rate
    }

    pub fn frames(&self) -> f64 {
        self.last - self.first
    }

    /// Draws a frame, from 0, into a space of the same shape.
    pub fn draw(&self, context: &mut DrawingContext, frame: f64, space: Rect) {
        let fit = Matrix::create_scale(space.width / self.size.width, space.height / self.size.height)
            * Matrix::create_translation(space.x, space.y);
        let clip = context.push_clip(space);
        draw_layers(&self.layers, self.first + frame, fit, 1.0, context);
        context.pop(clip);
    }

    /// How many shapes a frame draws.
    #[cfg(test)]
    fn shapes(&self, frame: f64) -> usize {
        let mut lines = Vec::new();
        collect_layers(&self.layers, self.first + frame, Matrix::IDENTITY, &mut lines);
        lines.len()
    }
}

// ---- Drawing --------------------------------------------------------------------------------

/// The place of a layer together with the layers it hangs on.
fn place_of(layers: &[Layer], layer: &Layer, frame: f64) -> Matrix {
    let mut matrix = layer.place.matrix(frame);
    let mut next = layer.parent;
    for _ in 0..layers.len() {
        let Some(parent) = next.and_then(|id| layers.iter().find(|other| other.id == Some(id))) else { break };
        matrix = matrix * parent.place.matrix(frame);
        next = parent.parent;
    }
    matrix
}

fn shown(layer: &Layer, frame: f64) -> bool {
    layer.first <= frame && frame < layer.last
}

fn draw_layers(layers: &[Layer], frame: f64, matrix: Matrix, alpha: f64, context: &mut DrawingContext) {
    for (at, layer) in layers.iter().enumerate().rev() {
        let alpha = alpha * layer.place.alpha(frame);
        if layer.limits || !shown(layer, frame) || alpha < 0.002 || matches!(layer.content, Content::Nothing) {
            continue;
        }
        let mut clip = None;
        if let (Some(outside), Some(limit)) = (layer.inside, at.checked_sub(1).map(|at| &layers[at])) {
            let mut lines = Vec::new();
            if shown(limit, frame) {
                collect_layer(layers, limit, frame, matrix, &mut lines);
            }
            if outside {
                lines.push(Outline::rectangle([0.0, 0.0], [1e5, 1e5], 0.0));
            }
            match geometry(&lines, outside) {
                Some(shape) => clip = Some(context.push_geometry_clip(&shape)),
                None => continue,
            }
        }
        let place = place_of(layers, layer, frame) * matrix;
        match &layer.content {
            Content::Shapes(items) => draw_items(items, frame, place, alpha, &[], context),
            Content::Layers(inner) => draw_layers(inner, (frame - layer.start) / layer.stretch, place, alpha, context),
            Content::Nothing => {}
        }
        if let Some(clip) = clip {
            context.pop(clip);
        }
    }
}

/// The lines of everything a layer paints.
fn collect_layer(layers: &[Layer], layer: &Layer, frame: f64, matrix: Matrix, lines: &mut Vec<Outline>) {
    let place = place_of(layers, layer, frame) * matrix;
    match &layer.content {
        Content::Shapes(items) => lines.extend(collect(items, items.len(), frame, place)),
        Content::Layers(inner) => collect_layers(inner, (frame - layer.start) / layer.stretch, place, lines),
        Content::Nothing => {}
    }
}

fn collect_layers(layers: &[Layer], frame: f64, matrix: Matrix, lines: &mut Vec<Outline>) {
    for layer in layers.iter().filter(|layer| !layer.limits && shown(layer, frame)) {
        collect_layer(layers, layer, frame, matrix, lines);
    }
}

fn cut_of(item: &Item, frame: f64) -> Option<Cut> {
    let Item::Trim { start, end, shift, each } = item else { return None };
    let (start, end) = (start.one(frame) / 100.0, end.one(frame) / 100.0);
    let (low, high) = (start.min(end).clamp(0.0, 1.0), start.max(end).clamp(0.0, 1.0));
    let from = (low + shift.one(frame) / 360.0).rem_euclid(1.0);
    Some(Cut { from, to: from + (high - low), each: *each })
}

/// The lines of the items before one, as a paint at that place sees them.
fn collect(items: &[Item], below: usize, frame: f64, matrix: Matrix) -> Vec<Outline> {
    let mut lines = Vec::new();
    for (at, item) in items.iter().enumerate() {
        if let Some(cut) = cut_of(item, frame) {
            cut.apply(&mut lines);
        }
        if at >= below {
            continue;
        }
        let line = match item {
            Item::Group(inner, place) => {
                lines.extend(collect(inner, inner.len(), frame, place.matrix(frame) * matrix));
                continue;
            }
            Item::Path(track, closed) => match track {
                Track::Still(corners) => Outline::from_corners(corners, *closed),
                Track::Moving(_) => Outline::from_corners(&track.at(frame), *closed),
            },
            Item::Ellipse(center, size) => Outline::ellipse(center.two(frame), size.two(frame)),
            Item::Rectangle(center, size, radius) => {
                Outline::rectangle(center.two(frame), size.two(frame), radius.one(frame))
            }
            Item::Paint(_) | Item::Trim { .. } => continue,
        };
        lines.push(line.moved(&matrix));
    }
    lines
}

fn draw_items(items: &[Item], frame: f64, matrix: Matrix, alpha: f64, cuts: &[Cut], context: &mut DrawingContext) {
    for (at, item) in items.iter().enumerate().rev() {
        match item {
            Item::Group(inner, place) => {
                let alpha = alpha * place.alpha(frame);
                if alpha < 0.002 {
                    continue;
                }
                let mut all: Vec<Cut> = items[at..].iter().filter_map(|item| cut_of(item, frame)).collect();
                all.extend(cuts);
                draw_items(inner, frame, place.matrix(frame) * matrix, alpha, &all, context);
            }
            Item::Paint(paint) => {
                let alpha = alpha * (paint.opacity.one(frame) / 100.0).clamp(0.0, 1.0);
                if alpha < 0.002 {
                    continue;
                }
                let make = || {
                    let mut lines = collect(items, at, frame, Matrix::IDENTITY);
                    cuts.iter().for_each(|cut| cut.apply(&mut lines));
                    match &paint.line {
                        Some(line) if line.dashes.is_empty() => geometry(&line.widen(&lines, frame), false),
                        _ => geometry(&lines, paint.even_odd),
                    }
                };
                let shape = match paint.still {
                    true => paint.made.borrow_mut().get_or_insert_with(make).clone(),
                    false => make(),
                };
                let Some(shape) = shape else { continue };
                let state = context.push_transform(matrix);
                let brush = paint.ink.brush(frame, alpha);
                match paint.line.as_ref().filter(|line| !line.dashes.is_empty()) {
                    Some(line) => {
                        if let Some(pen) = line.pen(brush, frame) {
                            context.draw_geometry(None, Some(&pen), &shape);
                        }
                    }
                    None => context.draw_geometry(Some(&brush), None, &shape),
                }
                context.pop(state);
            }
            _ => {}
        }
    }
}

fn color(rgb: &[f64], alpha: f64) -> Color {
    let byte = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    // Some old files count from 0 to 255.
    let most = if rgb.iter().take(3).any(|part| *part > 1.0) { 255.0 } else { 1.0 };
    let part = |at: usize| byte(rgb.get(at).copied().unwrap_or(0.0) / most);
    Color::from_argb(byte(alpha), part(0), part(1), part(2))
}

/// The colours of a gradient: places with three parts each, then places with an opacity each.
fn gradient_stops(values: &[f64], count: usize) -> Vec<ImmutableGradientStop> {
    let (colors, clear) = values.split_at(count.saturating_mul(4).min(values.len()));
    let colors: Vec<&[f64]> = colors.chunks_exact(4).collect();
    let clear: Vec<&[f64]> = clear.chunks_exact(2).collect();
    let read = |list: &[&[f64]], at: f64, part: usize| {
        let after = list.partition_point(|stop| stop[0] <= at);
        match (after.checked_sub(1).map(|at| list[at]), list.get(after)) {
            (Some(a), Some(b)) => a[part] + (b[part] - a[part]) * ((at - a[0]) / (b[0] - a[0]).max(1e-9)),
            (Some(only), None) => only[part],
            (None, Some(only)) => only[part],
            (None, None) => 1.0,
        }
    };
    let mut places: Vec<f64> = colors.iter().chain(&clear).map(|stop| stop[0]).collect();
    places.sort_by(f64::total_cmp);
    places.dedup();
    places
        .into_iter()
        .map(|at| {
            let rgb = [1, 2, 3].map(|part| read(&colors, at, part));
            ImmutableGradientStop::new(at.clamp(0.0, 1.0), color(&rgb, read(&clear, at, 1)))
        })
        .collect()
}

impl Ink {
    fn brush(&self, frame: f64, alpha: f64) -> Rc<dyn IBrush> {
        let place = |at: Spot| Some(RelativePoint::new(at[0], at[1], RelativeUnit::Absolute));
        let origin = place([0.0, 0.0]);
        match self {
            Ink::Plain(track) => Rc::new(ImmutableSolidColorBrush::with_opacity(color(&track.at(frame), 1.0), alpha)),
            Ink::Gradient { round, start, end, focus, angle, count, stops } => {
                let stops = gradient_stops(&stops.at(frame), *count);
                let (from, to) = (start.two(frame), end.two(frame));
                if !round {
                    return Rc::new(ImmutableLinearGradientBrush::new(
                        &stops,
                        alpha,
                        None,
                        origin,
                        GradientSpreadMethod::Pad,
                        place(from),
                        place(to),
                        None,
                    ));
                }
                let (wide, high) = (to[0] - from[0], to[1] - from[1]);
                let length = wide.hypot(high);
                let turn = high.atan2(wide) + angle.one(frame).to_radians();
                let out = length * (focus.one(frame) / 100.0).clamp(-0.99, 0.99);
                let radius = Some(RelativeScalar::new(length, RelativeUnit::Absolute));
                Rc::new(ImmutableRadialGradientBrush::new(
                    &stops,
                    alpha,
                    None,
                    origin,
                    GradientSpreadMethod::Pad,
                    place(from),
                    place([from[0] + turn.cos() * out, from[1] + turn.sin() * out]),
                    radius,
                    radius,
                    None,
                ))
            }
        }
    }
}

impl Line {
    fn still(&self) -> bool {
        self.width.still() && self.dashes.iter().all(Track::still) && self.shift.as_ref().is_none_or(Track::still)
    }

    /// The areas of lines without dashes. They are filled, in one piece each, and not drawn with a
    /// pen: a pen joins short pieces, and the joints can be seen.
    fn widen(&self, lines: &[Outline], frame: f64) -> Vec<Outline> {
        let half = self.width.one(frame) / 2.0;
        if half <= 0.0 {
            return Vec::new();
        }
        lines.iter().flat_map(|line| widen(line, half, self)).collect()
    }

    fn pen(&self, brush: Rc<dyn IBrush>, frame: f64) -> Option<Rc<dyn IPen>> {
        let width = self.width.one(frame);
        if width <= 0.0 {
            return None;
        }
        // The dashes of a pen count in its widths. Those too short to be seen make a whole line.
        let dashes: Vec<f64> = self.dashes.iter().map(|dash| dash.one(frame).max(0.0)).collect();
        let dashes = (dashes.iter().sum::<f64>() >= 1.0).then(|| {
            let dashes: Vec<f64> = dashes.iter().map(|dash| dash / width).collect();
            let shift = self.shift.as_ref().map_or(0.0, |shift| shift.one(frame));
            Rc::new(ImmutableDashStyle::new(Some(&dashes), shift / width))
        });
        Some(Rc::new(ImmutablePen::new(
            Some(brush.into_immutable_brush()?),
            width,
            dashes,
            self.cap,
            self.join,
            self.miter,
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferrogram_core::art::Mood;
    use ferrogram_core::robot::moving_sticker;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.02
    }

    fn track(json: &str) -> Track {
        Track::plain(Some(&serde_json::from_str(json).unwrap()), &[]).unwrap()
    }

    #[test]
    fn values_pass_through_their_keys() {
        let value = track(r#"{"a":1,"k":[{"t":0,"s":[0,10],"o":{"x":0.5,"y":0},"i":{"x":0.5,"y":1}},{"t":10,"s":[10,30],"h":1},{"t":20,"s":[50,50]}]}"#);
        assert_eq!(value.at(-3.0), [0.0, 10.0]);
        assert!(close(5.0, value.at(5.0)[0]) && close(20.0, value.at(5.0)[1]));
        assert!(value.at(2.0)[0] < 1.5, "it starts slowly");
        assert_eq!(value.at(15.0), [10.0, 30.0]);
        assert_eq!(value.at(90.0), [50.0, 50.0]);
        // The older way to write it: each key has its end, and the last has only a time.
        let value = track(r#"{"a":1,"k":[{"t":0,"s":[0],"e":[8]},{"t":4}]}"#);
        assert_eq!((4.0, 8.0), (value.one(2.0), value.one(9.0)));
    }

    #[test]
    fn a_position_can_go_around_a_corner() {
        let value = track(r#"{"a":1,"k":[{"t":0,"s":[0,0],"to":[0,55],"ti":[-55,0],"o":{"x":0.3,"y":0.3},"i":{"x":0.7,"y":0.7}},{"t":10,"s":[100,100]}]}"#);
        let [x, y] = value.two(5.0);
        assert!(close(100.0, x + y) && y > 65.0, "{x} {y}");
    }

    #[test]
    fn a_trim_leaves_a_part_of_a_line() {
        let line = Outline::from_corners(&[[0.0, 0.0, 0.0, 0.0, 0.0, 0.0], [100.0, 0.0, 0.0, 0.0, 0.0, 0.0]].concat(), false);
        let cut = |from: f64, to: f64, each: bool, count: usize| {
            let mut lines = vec![line.clone(); count];
            Cut { from, to, each }.apply(&mut lines);
            lines.iter().map(|line| line.curves.iter().map(|c| [c[0][0].round(), c[3][0].round()]).collect::<Vec<_>>()).collect::<Vec<_>>()
        };
        assert_eq!(cut(0.25, 0.75, true, 1), [[[25.0, 75.0]]]);
        assert_eq!(cut(0.75, 1.25, true, 1), [[[75.0, 100.0], [0.0, 25.0]]]);
        assert_eq!(cut(0.25, 0.75, false, 2), [[[50.0, 100.0]], [[0.0, 50.0]]]);
        assert!(cut(0.5, 0.5, true, 1).is_empty());
        assert_eq!(cut(0.3, 1.3, true, 1), [[[0.0, 100.0]]]);
    }

    #[test]
    fn a_line_has_an_area() {
        let look = |cap, join| Line { width: Track::Still(vec![10.0]), cap, join, miter: 4.0, dashes: Vec::new(), shift: None };
        // Twice the area, from the lines around it.
        let area = |lines: &[Outline]| {
            let mut sum = 0.0;
            for curve in lines.iter().flat_map(|line| &line.curves) {
                let mut last = curve[0];
                for at in 1..=32 {
                    let here = split(curve, at as f64 / 32.0).0[3];
                    sum += last[0] * here[1] - last[1] * here[0];
                    last = here;
                }
            }
            (sum / 2.0).abs()
        };
        let line = |spots: &[Spot], closed: bool| {
            let corners: Vec<f64> = spots.iter().flat_map(|[x, y]| [*x, *y, 0.0, 0.0, 0.0, 0.0]).collect();
            Outline::from_corners(&corners, closed)
        };
        let flat = look(PenLineCap::Flat, PenLineJoin::Miter);
        let pi = std::f64::consts::PI;
        let straight = line(&[[0.0, 0.0], [100.0, 0.0]], false);
        assert!((area(&widen(&straight, 5.0, &flat)) - 1000.0).abs() < 0.1);
        assert!((area(&widen(&straight, 5.0, &look(PenLineCap::Square, PenLineJoin::Miter))) - 1100.0).abs() < 0.1);
        assert!((area(&widen(&straight, 5.0, &look(PenLineCap::Round, PenLineJoin::Round))) - 1000.0 - pi * 25.0).abs() < 0.2);
        // A square of lines: 110 by 110 without 90 by 90. The inner side of a corner lies twice on itself.
        let square = line(&[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]], true);
        let areas = widen(&square, 5.0, &flat);
        assert_eq!(2, areas.len());
        let outer = areas.iter().map(|one| area(std::slice::from_ref(one))).fold(0.0, f64::max);
        assert!((outer - 12100.0).abs() < 0.5, "{outer}");
        // A ring.
        let ring = Outline::ellipse([50.0, 50.0], [100.0, 100.0]);
        let ring = area(&widen(&ring, 5.0, &flat));
        assert!((ring - pi * (55.0 * 55.0 - 45.0 * 45.0)).abs() < 4.0, "{ring}");
        // All ends meet.
        for line in widen(&square, 5.0, &look(PenLineCap::Round, PenLineJoin::Round)).iter().chain(&widen(&straight, 5.0, &flat)) {
            let next = line.curves.iter().cycle().skip(1);
            assert!(line.curves.iter().zip(next).all(|(a, b)| close(a[3][0], b[0][0]) && close(a[3][1], b[0][1])));
        }
    }

    #[test]
    fn a_gradient_joins_colours_and_opacities() {
        let stops = gradient_stops(&[0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.5, 0.5, 1.0, 0.0], 2);
        assert_eq!(3, stops.len());
        assert_eq!(2, gradient_stops(&[0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0], 2).len());
    }

    #[test]
    fn layers_hang_on_others_and_lie_in_others() {
        let square = r#"{"ty":"gr","it":[{"ty":"rc","p":{"k":[0,0]},"s":{"k":[10,10]},"r":{"k":0}},{"ty":"fl","c":{"k":[1,0,0,1]},"o":{"k":100}},{"ty":"tr","p":{"k":[5,0]}}]}"#;
        let text = format!(
            r#"{{"w":512,"h":512,"fr":60,"ip":0,"op":60,"assets":[{{"id":"in","layers":[
                {{"ty":4,"ind":1,"parent":2,"ip":0,"op":60,"ks":{{"p":{{"k":[20,0]}}}},"shapes":[{square}]}},
                {{"ty":3,"ind":2,"ip":0,"op":60,"ks":{{"p":{{"k":[0,100]}},"s":{{"k":[200,200]}}}}}},
                {{"ty":4,"ind":3,"ip":30,"op":60,"ks":{{}},"shapes":[{square}]}}]}}],
               "layers":[{{"ty":0,"refId":"in","ind":1,"ip":0,"op":60,"st":10,"ks":{{"p":{{"k":[1,2]}}}}}}]}}"#
        );
        let animation = Animation::read(&text).expect("a document");
        let mut lines = Vec::new();
        collect_layers(&animation.layers, 15.0, Matrix::IDENTITY, &mut lines);
        assert_eq!(1, lines.len());
        // (5 + 5) * 2 + 20 * 2 + 1 and -5 * 2 + 100 + 2
        assert_eq!([61.0, 92.0], lines[0].curves[0][0]);
        assert_eq!(2, animation.shapes(45.0));
    }

    #[test]
    fn what_never_changes_is_made_once() {
        let animation = Animation::read(std::str::from_utf8(&moving_sticker(Mood::Happy)).unwrap()).unwrap();
        let Content::Shapes(items) = &animation.layers[0].content else { panic!() };
        fn paints<'a>(items: &'a [Item], into: &mut Vec<&'a Paint>) {
            for item in items {
                match item {
                    Item::Group(inner, _) => paints(inner, into),
                    Item::Paint(paint) => into.push(paint),
                    _ => {}
                }
            }
        }
        let mut all = Vec::new();
        paints(items, &mut all);
        assert!(all.len() > 9 && all.iter().all(|paint| paint.still));
    }

    #[test]
    fn what_is_no_animation_is_refused() {
        assert!(Animation::read("{}").is_none());
        assert!(Animation::read(r#"{"w":1,"h":1,"fr":60,"ip":0,"op":0,"layers":[]}"#).is_none());
        // A layer that contains itself.
        let round = r#"{"w":1,"h":1,"fr":60,"ip":0,"op":9,"assets":[{"id":"a","layers":[{"ty":0,"refId":"a"}]}],"layers":[{"ty":0,"refId":"a"}]}"#;
        assert!(Animation::read(round).is_none());
        // Ten layers of ten layers of ten layers: a small file, and a million shapes.
        let list = |name: &str| vec![format!(r#"{{"ty":0,"refId":"{name}"}}"#); 10].join(",");
        let shape = r#"{"ty":4,"shapes":[{"ty":"el","s":{"k":[9,9]}},{"ty":"fl"}]}"#;
        let document = |depth: usize| {
            let mut assets = vec![format!(r#"{{"id":"0","layers":[{shape}]}}"#)];
            assets.extend((1..depth).map(|at| format!(r#"{{"id":"{at}","layers":[{}]}}"#, list(&(at - 1).to_string()))));
            format!(r#"{{"w":1,"h":1,"fr":60,"ip":0,"op":9,"assets":[{}],"layers":[{}]}}"#, assets.join(","), list(&(depth - 1).to_string()))
        };
        assert!(Animation::read(&document(2)).is_some());
        assert!(Animation::read(&document(6)).is_none());
        assert!(Animation::read(&document(20)).is_none());
    }
}
