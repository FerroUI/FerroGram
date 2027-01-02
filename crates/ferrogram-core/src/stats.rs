//! Statistics of channels, groups and posts: numbers, and graphs over time.

use crate::model::*;
use crate::time;
use serde_json::Value;
use std::rc::Rc;

const DAY: i64 = 86_400;

/// What statistics are about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StatsOf {
    Chat(PeerId),
    Post(PeerId, MessageId),
    Story(PeerId, i32),
}

impl StatsOf {
    pub fn peer(self) -> PeerId {
        match self {
            Self::Chat(peer) | Self::Post(peer, _) | Self::Story(peer, _) => peer,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphKind {
    Lines,
    Steps,
    /// Bars on top of each other.
    Bars,
    /// The part each one has of all.
    Areas,
}

/// The colours a server names. They are those of the theme then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Blue,
    LightBlue,
    Green,
    LightGreen,
    Red,
    Golden,
    Orange,
    Indigo,
    Purple,
    Cyan,
    Other(u32),
}

impl Tint {
    /// Reads `red#e05356` or `#e05356`.
    pub fn parse(text: &str) -> Self {
        let (name, value) = text.split_once('#').unwrap_or((text, ""));
        match name.to_lowercase().as_str() {
            "blue" => Self::Blue,
            "lightblue" => Self::LightBlue,
            "green" => Self::Green,
            "lightgreen" => Self::LightGreen,
            "red" => Self::Red,
            "golden" | "yellow" => Self::Golden,
            "orange" => Self::Orange,
            "indigo" => Self::Indigo,
            "purple" | "violet" => Self::Purple,
            "cyan" => Self::Cyan,
            _ => Self::Other(0xFF00_0000 | u32::from_str_radix(value, 16).unwrap_or(0x80_8080)),
        }
    }

    pub fn color(self, dark: bool) -> u32 {
        let (light, night) = match self {
            Self::Blue => (0xFF2A78D6, 0xFF3987E5),
            Self::LightBlue => (0xFF4BA6DE, 0xFF7CC4F2),
            Self::Green => (0xFF1F8A3B, 0xFF35A354),
            Self::LightGreen => (0xFF6DB33F, 0xFF9CCB5A),
            Self::Red => (0xFFE34948, 0xFFE66767),
            Self::Golden => (0xFFE0A100, 0xFFD9A520),
            Self::Orange => (0xFFEB6834, 0xFFE07B45),
            Self::Indigo => (0xFF4A3AA7, 0xFF9085E9),
            Self::Purple => (0xFF9A4FC4, 0xFFBE7FE0),
            Self::Cyan => (0xFF1BAF9A, 0xFF27B8A5),
            Self::Other(color) => (color, color),
        };
        if dark { night } else { light }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GraphLine {
    pub name: String,
    pub tint: Tint,
    pub values: Vec<f64>,
}

/// What a graph is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// The hours of a day.
    Hours,
    Days,
    /// The days of the week.
    Week,
    /// Points of time within days.
    Times,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Graph {
    pub kind: GraphKind,
    pub axis: Axis,
    /// As the server gives them: milliseconds since 1970, or hours.
    pub at: Vec<i64>,
    pub lines: Vec<GraphLine>,
    /// Two lines that have nothing to do with each other, such as views and shares.
    pub apart: bool,
}

impl Graph {
    /// Reads a graph as the server sends it. One without points is none.
    pub fn parse(json: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(json).ok()?;
        let of = |part: &str, name: &str| value.get(part)?.get(name)?.as_str().map(str::to_string);
        let on = |name: &str| value.get(name).is_some_and(|value| value.as_bool().unwrap_or(value.as_i64() == Some(1)));
        let mut at = Vec::new();
        let mut lines = Vec::new();
        let mut kind = GraphKind::Lines;
        for column in value.get("columns")?.as_array()? {
            let column = column.as_array()?;
            let name = column.first()?.as_str()?;
            let type_of = of("types", name).unwrap_or_else(|| if name == "x" { "x".into() } else { "line".into() });
            if type_of == "x" {
                at = column[1..].iter().map(|value| value.as_i64().or(value.as_f64().map(|value| value as i64)).unwrap_or(0)).collect();
                continue;
            }
            kind = match type_of.as_str() {
                "bar" => GraphKind::Bars,
                "area" => GraphKind::Areas,
                "step" => GraphKind::Steps,
                _ => GraphKind::Lines,
            };
            lines.push(GraphLine {
                name: of("names", name).unwrap_or_default(),
                tint: Tint::parse(&of("colors", name).unwrap_or_default()),
                values: column[1..].iter().map(|value| value.as_f64().unwrap_or(0.0)).collect(),
            });
        }
        let count = at.len();
        if count < 2 || lines.is_empty() || lines.iter().any(|line| line.values.len() != count) {
            return None;
        }
        let week = ["xTickFormatter", "xTooltipFormatter"].iter().any(|name| value.get(*name).and_then(Value::as_str).is_some_and(|text| text.contains("week")));
        let axis = match at[1] - at[0] {
            1 => Axis::Hours,
            _ if week => Axis::Week,
            step if step < DAY * 1000 => Axis::Times,
            _ => Axis::Days,
        };
        let apart = on("y_scaled") && lines.len() == 2;
        Some(Self { kind, axis, at, lines, apart })
    }

    pub fn len(&self) -> usize {
        self.at.len()
    }

    pub fn is_empty(&self) -> bool {
        self.at.is_empty()
    }

    /// The point `at` in words, short ones below the graph.
    pub fn label(&self, at: usize, short: bool) -> String {
        let value = self.at.get(at).copied().unwrap_or(0);
        if self.axis == Axis::Hours {
            return format!("{value:02}:00");
        }
        let day = time::utc(value / 1000);
        let month = &time::MONTHS[day.month as usize - 1][..3];
        match (self.axis, short) {
            (Axis::Week, true) => time::day_of_week(day.days)[..3].to_string(),
            (Axis::Week, false) => time::day_of_week(day.days).to_string(),
            (Axis::Times, true) if (day.hour, day.minute) != (0, 0) => format!("{:02}:{:02}", day.hour, day.minute),
            (Axis::Times, false) => format!("{month} {}, {:02}:{:02}", day.day, day.hour, day.minute),
            (_, true) => format!("{month} {}", day.day),
            (_, false) => format!("{}, {month} {}, {}", &time::day_of_week(day.days)[..3], day.day, day.year),
        }
    }

    /// One of the lines as a graph of its own.
    pub fn only(&self, line: usize) -> Self {
        Self { lines: vec![self.lines[line].clone()], apart: false, at: self.at.clone(), ..*self }
    }

    /// The numbers as a table that a spreadsheet takes.
    pub fn table(&self) -> String {
        let names: Vec<String> = self.lines.iter().map(|line| line.name.clone()).collect();
        let mut table = format!("Date\t{}\n", names.join("\t"));
        for at in 0..self.len() {
            let values: Vec<String> = self.lines.iter().map(|line| line.values[at].to_string()).collect();
            table.push_str(&format!("{}\t{}\n", self.label(at, false), values.join("\t")));
        }
        table
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum GraphState {
    /// The server sends it when it is asked for with these words.
    Waits(String),
    Loading,
    /// There is none, for example because there is not enough to count.
    Missing,
    Ready(Rc<Graph>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct StatGraph {
    pub title: &'static str,
    pub state: GraphState,
    /// What the server is asked with for one day of it.
    pub zoom: String,
    /// One day of it, which is shown in its place: what it is called, and the graph.
    pub closer: Option<(String, Rc<Graph>)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StatNumber {
    pub title: &'static str,
    pub now: f64,
    pub before: f64,
}

/// How a post or a story did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PostNumbers {
    pub id: i32,
    pub story: bool,
    pub views: i32,
    pub shares: i32,
    pub reactions: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    /// The time the numbers are about, and the one before is as long.
    pub from: i64,
    pub to: i64,
    pub numbers: Vec<StatNumber>,
    /// How many have the notifications on, and of how many.
    pub notified: Option<(f64, f64)>,
    pub graphs: Vec<StatGraph>,
    pub posts: Vec<PostNumbers>,
    /// Who wrote, invited and moderated most, with what they did.
    pub people: Vec<(&'static str, Vec<(i64, String)>)>,
    /// The public channels a post was shared in, and in how many in all.
    pub shared: Vec<(PeerId, MessageId)>,
    /// The same of those who shared it as their story.
    pub shared_stories: Vec<(PeerId, i32)>,
    pub shared_count: i32,
}

/// A number with at most one place behind the point.
pub fn number(value: f64) -> String {
    if value.fract().abs() < 0.05 || value.abs() >= 100.0 {
        return match value.abs() < i32::MAX as f64 {
            true => time::grouped(value.round() as i32),
            false => format!("{value:.0}"),
        };
    }
    format!("{value:.1}")
}

/// The change from one time to the next: `+120 (3.5 %)`. Nothing when there was none.
pub fn change(now: f64, before: f64) -> Option<(String, bool)> {
    let by = now - before;
    if by.abs() < 0.05 {
        return None;
    }
    let sign = if by > 0.0 { "+" } else { "\u{2212}" };
    let part = match before.abs() > 0.0 {
        true => format!(" ({:.1} %)", by.abs() / before.abs() * 100.0),
        false => String::new(),
    };
    Some((format!("{sign}{}{part}", number(by.abs())), by > 0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const JOINED: &str = r##"{"columns":[["x",1735689600000,1735776000000,1735862400000],["y0",5,null,7],["y1",1,2,0]],
        "types":{"y0":"step","y1":"step","x":"x"},"names":{"y0":"Joined","y1":"Left"},
        "colors":{"y0":"GREEN#61C752","y1":"#E05356"},"stacked":false,"y_scaled":1}"##;

    #[test]
    fn a_graph_is_read_as_the_server_sends_it() {
        let graph = Graph::parse(JOINED).unwrap();
        assert_eq!((graph.kind, graph.axis, graph.apart), (GraphKind::Steps, Axis::Days, true));
        assert_eq!(graph.lines[0].values, [5.0, 0.0, 7.0]);
        assert_eq!((graph.lines[0].tint, graph.lines[1].tint), (Tint::Green, Tint::Other(0xFFE05356)));
        assert_eq!(graph.label(0, false), "Wed, Jan 1, 2025");
        assert_eq!(graph.table().lines().nth(1), Some("Wed, Jan 1, 2025\t5\t1"));
        assert_eq!(graph.only(1).lines[0].name, "Left");
    }

    #[test]
    fn hours_are_hours_and_nothing_is_no_graph() {
        let hours = r#"{"columns":[["x",0,1,2],["y0",3,4,5]],"types":{"y0":"line","x":"x"}}"#;
        assert_eq!(Graph::parse(hours).unwrap().label(2, true), "02:00");
        assert!(Graph::parse(r#"{"columns":[["x",1],["y0",3]]}"#).is_none());
        assert!(Graph::parse(r#"{"columns":[["x",1,2],["y0",3]]}"#).is_none());
        assert!(Graph::parse("not a graph").is_none());
    }

    #[test]
    fn a_change_says_how_much() {
        assert_eq!(change(110.0, 100.0), Some(("+10 (10.0 %)".into(), true)));
        assert_eq!(change(1.5, 2.0), Some(("\u{2212}0.5 (25.0 %)".into(), false)));
        assert_eq!(change(4.0, 0.0), Some(("+4".into(), true)));
        assert_eq!(change(4.0, 4.0), None);
        assert_eq!(number(12480.4), time::grouped(12480));
    }
}
