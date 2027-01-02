//! The stickers of the demo as animations: the robot of [`art::sticker`](crate::art::sticker), drawn
//! with curves and written as Lottie, the format of the moving stickers of Telegram.

use crate::art::Mood;
use serde_json::{json, Value};

/// The side of a sticker, and the length of its animation in frames.
pub(crate) const SIDE: f64 = 512.0;
const FRAMES: f64 = 150.0;

pub(crate) fn still(value: Value) -> Value {
    json!({ "a": 0, "k": value })
}

/// A value that passes through others at their frames, slowly at each.
pub(crate) fn moving(steps: &[(f64, Value)]) -> Value {
    let keys: Vec<Value> = steps
        .iter()
        .map(|(frame, value)| {
            json!({ "t": frame, "s": value, "i": { "x": [0.5], "y": [1.0] }, "o": { "x": [0.5], "y": [0.0] } })
        })
        .collect();
    json!({ "a": 1, "k": keys })
}

pub(crate) fn rgb(hex: u32) -> [f64; 3] {
    [16, 8, 0].map(|shift| ((hex >> shift) & 255) as f64 / 255.0)
}

fn mix(from: [f64; 3], to: [f64; 3], part: f64) -> [f64; 3] {
    [0, 1, 2].map(|at| from[at] + (to[at] - from[at]) * part)
}

pub(crate) fn fill(color: [f64; 3]) -> Value {
    json!({ "ty": "fl", "c": still(json!([color[0], color[1], color[2], 1])), "o": still(json!(100)), "r": 1 })
}

pub(crate) fn stroke(color: [f64; 3], width: f64) -> Value {
    json!({
        "ty": "st", "c": still(json!([color[0], color[1], color[2], 1])), "o": still(json!(100)),
        "w": still(json!(width * SIDE)), "lc": 2, "lj": 2
    })
}

pub(crate) fn circle(x: f64, y: f64, radius: f64) -> Value {
    json!({ "ty": "el", "p": still(json!([x * SIDE, y * SIDE])), "s": still(json!([radius * 2.0 * SIDE, radius * 2.0 * SIDE])) })
}

/// A rectangle around a point, given by half its sides.
pub(crate) fn rectangle(x: f64, y: f64, width: f64, height: f64, radius: f64) -> Value {
    json!({
        "ty": "rc", "p": still(json!([x * SIDE, y * SIDE])),
        "s": still(json!([width * 2.0 * SIDE, height * 2.0 * SIDE])), "r": still(json!(radius * SIDE))
    })
}

/// An open arc from left to right that hangs down, or stands up when `deep` is negative.
fn arc(x: f64, y: f64, half: f64, deep: f64) -> Value {
    let (x, y, half, deep) = (x * SIDE, y * SIDE, half * SIDE, deep * SIDE);
    json!({ "ty": "sh", "ks": still(json!({
        "c": false, "v": [[x - half, y], [x + half, y]],
        "o": [[half * 0.12, deep], [0, 0]], "i": [[0, 0], [-half * 0.12, deep]]
    })) })
}

pub(crate) fn heart(x: f64, y: f64, size: f64) -> Value {
    let (x, y, s) = (x * SIDE, y * SIDE, size * SIDE);
    json!({ "ty": "sh", "ks": still(json!({
        "c": true,
        "v": [[x, y - s * 0.28], [x + s * 0.62, y - s * 0.22], [x, y + s * 0.68], [x - s * 0.62, y - s * 0.22]],
        "o": [[s * 0.14, -s * 0.38], [0, s * 0.38], [-s * 0.3, -s * 0.24], [0, -s * 0.42]],
        "i": [[-s * 0.14, -s * 0.38], [0, -s * 0.42], [s * 0.3, -s * 0.24], [0, s * 0.38]]
    })) })
}

/// Shapes that are drawn together and change around a point.
pub(crate) fn group(mut shapes: Vec<Value>, around: (f64, f64), change: &[(&str, Value)]) -> Value {
    let point = json!([around.0 * SIDE, around.1 * SIDE]);
    let mut transform = json!({
        "ty": "tr", "p": still(point.clone()), "a": still(point), "s": still(json!([100, 100])),
        "r": still(json!(0)), "o": still(json!(100))
    });
    for (name, value) in change {
        transform[*name] = value.clone();
    }
    shapes.push(transform);
    json!({ "ty": "gr", "it": shapes })
}

/// The eyes close for a moment.
fn blink() -> Value {
    let (open, shut) = (json!([100, 100]), json!([100, 8]));
    moving(&[
        (0.0, open.clone()),
        (54.0, open.clone()),
        (59.0, shut.clone()),
        (64.0, open.clone()),
        (72.0, open.clone()),
        (77.0, shut),
        (82.0, open.clone()),
        (FRAMES, open),
    ])
}

/// The sticker as a Lottie document.
pub fn moving_sticker(mood: Mood) -> Vec<u8> {
    let body = rgb(mood.color());
    let (ink, white) = (rgb(0x1f2430), [1.0; 3]);
    let middle = (0.5, 0.455);
    let eyes = match mood {
        Mood::Happy | Mood::Sad => {
            let shine = group(vec![circle(0.377, 0.446, 0.012), circle(0.607, 0.446, 0.012), fill(white)], middle, &[]);
            let balls = group(vec![circle(0.385, 0.46, 0.036), circle(0.615, 0.46, 0.036), fill(ink)], middle, &[]);
            group(vec![shine, balls], (0.5, 0.46), &[("s", blink())])
        }
        Mood::Love => {
            let beat = || {
                let (rest, big) = (json!([100, 100]), json!([128, 128]));
                let times = [0.0, 12.0, 24.0, 36.0, 48.0, 75.0, 87.0, 99.0, 111.0, 123.0, FRAMES];
                moving(&times.iter().enumerate().map(|(at, time)| (*time, if at % 5 == 1 || at % 5 == 3 { big.clone() } else { rest.clone() })).collect::<Vec<_>>())
            };
            let eye = |x: f64| group(vec![heart(x, 0.455, 0.092), fill(rgb(0xe8325f))], (x, 0.46), &[("s", beat())]);
            group(vec![eye(0.38), eye(0.62)], middle, &[])
        }
        Mood::Surprised => {
            let eye = |x: f64| {
                let look = moving(&[
                    (0.0, json!([x * SIDE, 0.45 * SIDE])),
                    (40.0, json!([(x - 0.012) * SIDE, 0.45 * SIDE])),
                    (80.0, json!([(x + 0.012) * SIDE, 0.45 * SIDE])),
                    (FRAMES, json!([x * SIDE, 0.45 * SIDE])),
                ]);
                let pupil = group(vec![circle(x, 0.45, 0.014), fill(ink)], (x, 0.45), &[("p", look)]);
                let ball = group(vec![circle(x, 0.45, 0.03), fill(white)], (x, 0.45), &[]);
                group(vec![pupil, ball, group(vec![circle(x, 0.45, 0.048), fill(ink)], (x, 0.45), &[])], (x, 0.45), &[])
            };
            group(vec![eye(0.385), eye(0.615)], middle, &[])
        }
        Mood::Sleepy => group(vec![arc(0.385, 0.452, 0.045, 0.052), arc(0.615, 0.452, 0.045, 0.052), stroke(ink, 0.02)], middle, &[]),
        Mood::Cool => {
            let shine = group(
                vec![rectangle(0.38, 0.44, 0.03, 0.008, 0.008), rectangle(0.62, 0.44, 0.03, 0.008, 0.008), fill(mix(ink, white, 0.45))],
                middle,
                &[],
            );
            let glasses = group(
                vec![rectangle(0.385, 0.45, 0.085, 0.05, 0.03), rectangle(0.615, 0.45, 0.085, 0.05, 0.03), rectangle(0.5, 0.43, 0.06, 0.012, 0.01), fill(ink)],
                middle,
                &[],
            );
            let (on, low) = (json!([middle.0 * SIDE, middle.1 * SIDE]), json!([middle.0 * SIDE, (middle.1 + 0.045) * SIDE]));
            let slip = moving(&[(0.0, on.clone()), (40.0, on.clone()), (62.0, low.clone()), (88.0, low), (100.0, on.clone()), (FRAMES, on)]);
            group(vec![shine, glasses], middle, &[("p", slip)])
        }
    };
    let mouth = match mood {
        Mood::Happy | Mood::Love | Mood::Cool => {
            let (calm, wide) = (json!([100, 100]), json!([114, 122]));
            let smile = moving(&[(0.0, calm.clone()), (38.0, wide.clone()), (75.0, calm.clone()), (112.0, wide), (FRAMES, calm)]);
            group(vec![arc(0.5, 0.555, 0.068, 0.072), stroke(ink, 0.022)], (0.5, 0.57), &[("s", smile)])
        }
        Mood::Surprised => {
            let (small, large) = (json!([100, 100]), json!([125, 140]));
            let wonder = moving(&[(0.0, small.clone()), (40.0, large.clone()), (90.0, large), (FRAMES, small)]);
            group(vec![circle(0.5, 0.6, 0.03), fill(ink)], (0.5, 0.6), &[("s", wonder)])
        }
        Mood::Sleepy => {
            let (thin, round) = (json!([100, 100]), json!([70, 210]));
            let breath = moving(&[(0.0, thin.clone()), (75.0, round), (FRAMES, thin)]);
            group(vec![rectangle(0.5, 0.59, 0.035, 0.01, 0.01), fill(ink)], (0.5, 0.59), &[("s", breath)])
        }
        Mood::Sad => {
            let fall = moving(&[(0.0, json!([0.375 * SIDE, 0.52 * SIDE])), (90.0, json!([0.375 * SIDE, 0.64 * SIDE])), (FRAMES, json!([0.375 * SIDE, 0.64 * SIDE]))]);
            let fade = moving(&[(0.0, json!([0])), (12.0, json!([100])), (70.0, json!([100])), (90.0, json!([0])), (FRAMES, json!([0]))]);
            let tear = group(vec![circle(0.375, 0.52, 0.022), fill(rgb(0x66c8ff))], (0.375, 0.52), &[("p", fall), ("o", fade)]);
            group(vec![tear, group(vec![arc(0.5, 0.63, 0.056, -0.06), stroke(ink, 0.02)], (0.5, 0.62), &[])], middle, &[])
        }
    };

    let silhouette = || {
        vec![
            rectangle(0.5, 0.52, 0.34, 0.28, 0.16),
            rectangle(0.5, 0.2, 0.018, 0.08, 0.018),
            circle(0.5, 0.11, 0.05),
            rectangle(0.14, 0.52, 0.05, 0.09, 0.04),
            rectangle(0.86, 0.52, 0.05, 0.09, 0.04),
            rectangle(0.35, 0.84, 0.08, 0.05, 0.045),
            rectangle(0.65, 0.84, 0.08, 0.05, 0.045),
        ]
    };
    let part = |shapes: Vec<Value>, color| group([shapes, vec![fill(color)]].concat(), middle, &[]);
    let mut parts = silhouette();
    let feet = part(parts.split_off(5), mix(body, ink, 0.35));
    let ears = part(parts.split_off(3), mix(body, ink, 0.25));
    let bulb = part(parts.split_off(2), rgb(0xffd54a));
    let antenna = part(parts.split_off(1), mix(body, ink, 0.35));
    let head = part(parts, mix(body, white, 0.1));
    let face = part(vec![rectangle(0.5, 0.5, 0.265, 0.175, 0.11)], rgb(0xfdf6ee));
    let edge = group([silhouette(), vec![fill(white), stroke(white, 0.056)]].concat(), middle, &[]);

    // The whole robot bends from its feet.
    let ground = json!([0.5 * SIDE, 0.9 * SIDE, 0]);
    let (left, right) = if mood == Mood::Sleepy { (-5.0, 5.0) } else { (-3.0, 3.0) };
    let lean = moving(&[(0.0, json!([0])), (38.0, json!([left])), (112.0, json!([right])), (FRAMES, json!([0]))]);
    let (tall, low) = (json!([92, 92, 100]), json!([94, 89, 100]));
    let bob = moving(&[(0.0, low.clone()), (38.0, tall.clone()), (75.0, low.clone()), (112.0, tall), (FRAMES, low)]);
    let document = json!({
        "tgs": 1, "v": "5.5.2", "fr": 60, "ip": 0, "op": FRAMES, "w": SIDE, "h": SIDE, "nm": "robot", "ddd": 0, "assets": [],
        "layers": [{
            "ty": 4, "ind": 1, "ip": 0, "op": FRAMES, "st": 0, "sr": 1, "bm": 0,
            "ks": { "o": still(json!(100)), "r": lean, "p": still(ground.clone()), "a": still(ground), "s": bob },
            "shapes": [mouth, eyes, face, head, bulb, antenna, ears, feet, edge]
        }]
    });
    document.to_string().into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mood_is_a_document_of_the_size_of_a_sticker() {
        for (mood, _) in Mood::ALL {
            let document: Value = serde_json::from_slice(&moving_sticker(mood)).unwrap();
            assert_eq!((Some(512.0), Some(60)), (document["w"].as_f64(), document["fr"].as_i64()));
            assert_eq!(Some(9), document["layers"][0]["shapes"].as_array().map(Vec::len));
        }
    }
}
