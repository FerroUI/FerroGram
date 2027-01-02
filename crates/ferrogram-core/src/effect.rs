//! Effects: an animation that plays once over a message, chosen by who sends it.

use crate::robot::{circle, fill, group, heart, moving, rectangle, rgb, still, stroke, SIDE};
use crate::FileRef;
use serde_json::{json, Value};
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
pub struct Effect {
    pub id: i64,
    /// It is known by it, and the mark of a message shows it.
    pub emoji: String,
    /// Only for accounts with Telegram Premium.
    pub premium: bool,
    pub animation: FileRef,
}

/// The same numbers for every run.
struct Chance(u32);

impl Chance {
    fn next(&mut self, from: f64, to: f64) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        from + (to - from) * f64::from(self.0 >> 8) / f64::from(u32::MAX >> 8)
    }
}

/// Where all of them begin, in parts of the picture.
const START: (f64, f64) = (0.86, 0.5);

fn point(x: f64, y: f64) -> Value {
    json!([x * SIDE, y * SIDE])
}

/// One piece that flies: shapes around the middle, its way with the frames, its turn and its size.
struct Piece {
    shapes: Vec<Value>,
    way: Vec<(f64, f64, f64)>,
    turn: (f64, f64),
    size: f64,
    /// The frames in which it comes, stays and is gone.
    life: (f64, f64),
}

impl Piece {
    fn drawn(self) -> Value {
        let (from, to) = self.life;
        let way: Vec<_> = self.way.iter().map(|&(frame, x, y)| (frame, point(x, y))).collect();
        let (gone, whole) = (json!([0]), json!([100]));
        let seen = [(0.0, gone.clone()), (from, gone.clone()), (from + 4.0, whole.clone()), (to - 16.0, whole), (to, gone)];
        let grown = json!([self.size * 100.0, self.size * 100.0]);
        let sizes = [(0.0, json!([0, 0])), (from, json!([0, 0])), (from + 14.0, grown.clone()), (to, grown)];
        let turns = [(from, json!([self.turn.0])), (to, json!([self.turn.1]))];
        group(self.shapes, (0.5, 0.5), &[("p", moving(&way)), ("o", moving(&seen)), ("s", moving(&sizes)), ("r", moving(&turns))])
    }
}

fn document(pieces: Vec<Piece>, frames: f64) -> FileRef {
    let shapes: Vec<Value> = pieces.into_iter().map(Piece::drawn).collect();
    let middle = json!([0.5 * SIDE, 0.5 * SIDE, 0]);
    let document = json!({
        "tgs": 1, "v": "5.5.2", "fr": 60, "ip": 0, "op": frames, "w": SIDE, "h": SIDE, "nm": "effect", "ddd": 0, "assets": [],
        "layers": [{
            "ty": 4, "ind": 1, "ip": 0, "op": frames, "st": 0, "sr": 1, "bm": 0,
            "ks": {
                "o": still(json!(100)), "r": still(json!(0)), "p": still(middle.clone()), "a": still(middle),
                "s": still(json!([100, 100, 100]))
            },
            "shapes": shapes
        }]
    });
    FileRef::memory("", document.to_string().into_bytes())
}

/// Thrown up and falling, in all colours.
fn confetti() -> FileRef {
    let mut chance = Chance(7);
    let colors = [0xF25C54, 0xF7B32B, 0x2EC4B6, 0x3A86FF, 0xA06CD5, 0x7BC950];
    let pieces = (0..46).map(|at| {
        let (from, top) = (chance.next(0.0, 14.0), chance.next(0.06, 0.42));
        let (x, to) = (chance.next(0.12, 0.98), from + chance.next(110.0, 150.0));
        let end = (x + chance.next(-0.08, 0.08)).min(0.97);
        let shape = match at % 3 {
            0 => circle(0.5, 0.5, 0.011),
            1 => rectangle(0.5, 0.5, 0.016, 0.008, 0.002),
            _ => rectangle(0.5, 0.5, 0.01, 0.01, 0.002),
        };
        Piece {
            shapes: vec![shape, fill(rgb(colors[at % colors.len()]))],
            way: vec![(from, START.0, START.1), (from + 34.0, x, top), (to, end, top + chance.next(0.42, 0.56))],
            turn: (0.0, chance.next(-540.0, 540.0)),
            size: chance.next(0.8, 1.35),
            life: (from, to),
        }
    });
    document(pieces.collect(), 168.0)
}

/// They rise and sway.
fn hearts() -> FileRef {
    let mut chance = Chance(21);
    let pieces = (0..15).map(|at| {
        let (from, x) = (f64::from(at) * 5.0, chance.next(0.3, 0.94));
        let (to, sway) = (from + chance.next(78.0, 104.0), chance.next(0.02, 0.05));
        let way = vec![(from, START.0, START.1), ((from + to) / 2.0, x + sway, 0.34), (to, x - sway, chance.next(0.04, 0.16))];
        let color = [0xE8325F, 0xFF5D8F, 0xF2789F][at as usize % 3];
        Piece { shapes: vec![heart(0.5, 0.49, 0.055), fill(rgb(color))], way, turn: (-10.0, 12.0), size: chance.next(0.55, 1.4), life: (from, to) }
    });
    document(pieces.collect(), 180.0)
}

/// Out to all sides, in two waves.
fn stars() -> FileRef {
    let mut chance = Chance(5);
    let pieces = (0..26).map(|at| {
        let (from, angle) = (if at < 14 { 0.0 } else { 26.0 }, chance.next(-3.0, 0.1));
        let (far, to) = (chance.next(0.2, 0.56), from + chance.next(62.0, 92.0));
        let (x, y) = ((START.0 + angle.cos() * far).clamp(0.05, 0.97), (START.1 + angle.sin() * far * 0.8).clamp(0.05, 0.95));
        let shapes = vec![rectangle(0.5, 0.5, 0.034, 0.0055, 0.005), rectangle(0.5, 0.5, 0.0055, 0.034, 0.005), circle(0.5, 0.5, 0.013), fill(rgb([0xFFC83D, 0xFFE08A, 0xFFB020][at % 3]))];
        Piece { shapes, way: vec![(from, START.0, START.1), (to, x, y)], turn: (0.0, chance.next(60.0, 200.0)), size: chance.next(0.6, 1.5), life: (from, to) }
    });
    document(pieces.collect(), 126.0)
}

/// Sparks over a fire that burns out.
fn fire() -> FileRef {
    let mut chance = Chance(11);
    let pieces = (0..44).map(|at| {
        let (from, hot) = (f64::from(at) * 2.1, at % 4 == 0);
        let (x, to) = (chance.next(0.66, 0.96), from + chance.next(44.0, 76.0));
        let top = if hot { chance.next(0.08, 0.2) } else { chance.next(0.2, 0.34) };
        let radius = if hot { 0.008 } else { 0.034 };
        let color = [0xFFB020, 0xFF7A1A, 0xF2452A, 0xFFD45C][at as usize % 4];
        Piece {
            shapes: vec![circle(0.5, 0.5, radius), fill(rgb(color))],
            way: vec![(from, START.0 + chance.next(-0.07, 0.07), 0.54), (to, (x + START.0) / 2.0, top)],
            turn: (0.0, 0.0),
            size: chance.next(0.6, 1.3),
            life: (from, to),
        }
    });
    document(pieces.collect(), 174.0)
}

/// They rise on their strings.
fn balloons() -> FileRef {
    let mut chance = Chance(3);
    let pieces = (0..7).map(|at| {
        let (from, x) = (f64::from(at) * 9.0, 0.24 + f64::from(at * 3 % 7) * 0.105);
        let to = from + chance.next(104.0, 120.0);
        let color = [0xF25C54, 0x3A86FF, 0xF7B32B, 0x2EC4B6, 0xA06CD5][at as usize % 5];
        let shine = group(vec![circle(0.483, 0.47, 0.011), fill([1.0, 1.0, 1.0])], (0.5, 0.5), &[]);
        let ball = group(vec![circle(0.5, 0.49, 0.05), rectangle(0.5, 0.543, 0.008, 0.006, 0.002), fill(rgb(color))], (0.5, 0.5), &[("s", still(json!([100, 112])))]);
        let string = group(vec![rectangle(0.5, 0.62, 0.0015, 0.07, 0.001), fill(rgb(0x8A94A0)), stroke(rgb(0x8A94A0), 0.001)], (0.5, 0.5), &[]);
        Piece { shapes: vec![shine, ball, string], way: vec![(from, START.0, 0.6), (to, x, chance.next(0.1, 0.24))], turn: (8.0, -6.0), size: chance.next(0.85, 1.25), life: (from, to) }
    });
    document(pieces.collect(), 186.0)
}

/// It falls slowly over the message.
fn snow() -> FileRef {
    let mut chance = Chance(17);
    let pieces = (0..34).map(|_| {
        let (from, x) = (chance.next(0.0, 62.0), chance.next(0.06, 0.96));
        let (to, drift) = (from + chance.next(90.0, 116.0), chance.next(-0.06, 0.06));
        let bar = |turn: f64| group(vec![rectangle(0.5, 0.5, 0.022, 0.0026, 0.002), fill(rgb(0x7FC4EE))], (0.5, 0.5), &[("r", still(json!(turn)))]);
        Piece {
            shapes: vec![bar(0.0), bar(60.0), bar(120.0)],
            way: vec![(from, x, chance.next(0.04, 0.2)), (to, x + drift, chance.next(0.72, 0.94))],
            turn: (0.0, chance.next(-120.0, 120.0)),
            size: chance.next(0.5, 1.2),
            life: (from, to),
        }
    });
    document(pieces.collect(), 180.0)
}

/// The effects of the demo. The server has its own.
pub fn demo_effects() -> Vec<Rc<Effect>> {
    let all = [("\u{1F389}", confetti(), false), ("\u{2764}\u{FE0F}", hearts(), false), ("\u{1F525}", fire(), false), ("\u{2B50}", stars(), false), ("\u{1F388}", balloons(), false), ("\u{2744}\u{FE0F}", snow(), true)];
    all.into_iter()
        .enumerate()
        .map(|(at, (emoji, file, premium))| {
            Rc::new(Effect { id: at as i64 + 1, emoji: emoji.into(), premium, animation: FileRef { key: format!("demo/effect/{at}").into(), ..file } })
        })
        .collect()
}
