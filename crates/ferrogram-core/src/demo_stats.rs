//! The statistics of the demo: made up, and the same at every start.

use crate::model::*;
use crate::stats::*;
use crate::store::Store;
use crate::time;
use std::rc::Rc;

const DAY: i64 = 86_400;
const DAYS: usize = 150;

/// A number from 0 to 1 that looks random and is not.
fn noise(seed: usize, at: usize) -> f64 {
    let mixed = (seed.wrapping_mul(7919) ^ at.wrapping_mul(104_729)).wrapping_mul(2_654_435_761) & 0xFFFF_FFFF;
    (mixed >> 12) as f64 % 1000.0 / 1000.0
}

/// Values around `middle`, higher on working days, with one better week near the end.
fn lively(seed: usize, middle: f64, first_day: i64) -> Vec<f64> {
    (0..DAYS)
        .map(|at| {
            let weekday = (first_day + at as i64 + 3).rem_euclid(7);
            let work = if weekday < 5 { 1.0 } else { 0.62 };
            let peak = 1.0 + 1.1 * (-((at as f64 - DAYS as f64 * 0.86) / 5.0).powi(2)).exp();
            (middle * work * peak * (0.72 + 0.56 * noise(seed, at))).round()
        })
        .collect()
}

fn line(name: &str, tint: Tint, values: Vec<f64>) -> GraphLine {
    GraphLine { name: name.into(), tint, values }
}

/// What the server would say about a chat or a post of the demo.
pub fn stats(of: StatsOf, store: &Store, now: i64) -> Stats {
    let chat = store.chats.get(&of.peer());
    let members = chat.map_or(0, |chat| chat.member_count) as f64;
    let people: Vec<i64> = chat.map(|chat| chat.members.iter().map(|member| member.user).collect()).unwrap_or_default();
    let counted = |message: &MessageRef| {
        let reactions = message.reactions.iter().map(|reaction| reaction.count).sum();
        Some(PostNumbers { id: message.id.server_id()?, story: false, views: message.views, shares: message.forwards, reactions })
    };
    let told = store.stories_on(of.peer(), crate::Shelf::News).iter().filter(|story| story.views > 0);
    let told = told.map(|story| PostNumbers { id: story.id, story: true, views: story.views, shares: story.shares, reactions: story.reactions });
    let posts: Vec<PostNumbers> = store
        .threads
        .get(&ThreadKey::chat(of.peer()))
        .map(|thread| thread.messages.values().rev().filter(|message| message.views > 0).filter_map(counted).take(6).chain(told).collect())
        .unwrap_or_default();
    let last = time::utc(now).days;
    let first = last - DAYS as i64;
    let days: Vec<i64> = (0..DAYS).map(|at| (first + at as i64) * DAY * 1000).collect();
    let over_days = |kind, lines: Vec<GraphLine>, apart| Graph { kind, axis: Axis::Days, at: days.clone(), lines, apart };
    let over_hours = |lines: Vec<GraphLine>| Graph { kind: GraphKind::Lines, axis: Axis::Hours, at: (0..24).collect(), lines, apart: false };
    let graph = |title, graph: Graph, zoom: &str| StatGraph { title, state: GraphState::Ready(Rc::new(graph)), zoom: zoom.into(), closer: None };
    let reactions = || {
        let of = |seed, middle| lively(seed, middle, first);
        over_days(GraphKind::Bars, vec![line("Positive", Tint::Green, of(31, 64.0)), line("Other", Tint::Golden, of(32, 18.0)), line("Negative", Tint::Red, of(33, 5.0))], false)
    };
    let views = |scale: f64| {
        over_days(GraphKind::Steps, vec![line("Views", Tint::Blue, lively(21, 5200.0 * scale, first)), line("Shares", Tint::Golden, lively(22, 74.0 * scale, first))], true)
    };
    let one = match of {
        StatsOf::Chat(_) => None,
        StatsOf::Post(peer, id) => store.message(peer, id).map(|post| {
            let reactions = post.reactions.iter().map(|reaction| reaction.count).sum();
            (post.date, post.views, post.forwards, reactions)
        }),
        StatsOf::Story(peer, id) => store.story(peer, id).map(|story| (story.date, story.views, story.shares, story.reactions)),
    };
    if !matches!(of, StatsOf::Chat(_)) {
        // From the hour it was posted until now.
        let (date, views, shares, total): (i64, i32, i32, i32) = one.unwrap_or((now - DAY, 0, 0, 0));
        let start = date / 3600;
        let count = (now / 3600 - start + 1).clamp(6, 96) as usize;
        let hours: Vec<i64> = (0..count as i64).map(|at| (start + at) * 3_600_000).collect();
        // The hours add up to what the message says.
        let falling = |seed, total: i32| {
            let parts: Vec<f64> = (0..count).map(|at| (-(at as f64) / 12.0).exp() * (0.7 + 0.6 * noise(seed, at))).collect();
            let all: f64 = parts.iter().sum();
            parts.into_iter().map(|part| (part / all * total as f64).round()).collect::<Vec<f64>>()
        };
        let over = |kind, lines: Vec<GraphLine>, apart| Graph { kind, axis: Axis::Times, at: hours.clone(), lines, apart };
        let shown = over(GraphKind::Steps, vec![line("Views", Tint::Blue, falling(5, views)), line("Shares", Tint::Golden, falling(6, shares))], true);
        let felt = over(GraphKind::Bars, vec![line("Positive", Tint::Green, falling(7, total * 4 / 5)), line("Other", Tint::Golden, falling(8, total / 5))], false);
        return Stats { graphs: vec![graph("Views and shares", shown, ""), graph("Reactions", felt, "")], ..Stats::default() };
    }
    let (joined, left) = (lively(11, members / 260.0, first), lively(12, members / 640.0, first));
    let mut count = members - joined.iter().sum::<f64>() + left.iter().sum::<f64>();
    let growth: Vec<f64> = joined
        .iter()
        .zip(&left)
        .map(|(came, went)| {
            count += came - went;
            count
        })
        .collect();
    let before = growth[DAYS - 8];
    let hours = |seed: usize| (0..24).map(|hour| (900.0 * (-((hour as f64 - 17.0) / 5.0).powi(2)).exp() + 90.0 + 80.0 * noise(seed, hour)).round()).collect::<Vec<f64>>();
    let languages = || {
        let part = |seed, middle| lively(seed, middle, first);
        over_days(GraphKind::Areas, vec![line("English", Tint::Blue, part(41, 540.0)), line("Polish", Tint::Red, part(42, 210.0)), line("German", Tint::Golden, part(43, 140.0)), line("Japanese", Tint::Indigo, part(44, 70.0)), line("Other", Tint::Cyan, part(45, 110.0))], false)
    };
    let came_and_went = over_days(GraphKind::Steps, vec![line("Joined", Tint::Green, joined), line("Left", Tint::Red, left)], false);
    let number = |title, now: f64, before: f64| StatNumber { title, now, before };
    let period = (last * DAY - 7 * DAY, last * DAY);
    if posts.is_empty() {
        let part = |at: usize| people.get(at).copied();
        let rows = |words: &[&str], from: usize| words.iter().enumerate().filter_map(|(at, words)| Some((part(from + at)?, words.to_string()))).collect::<Vec<(i64, String)>>();
        return Stats {
            from: period.0,
            to: period.1,
            numbers: vec![number("Members", members, before), number("Messages", 412.0, 368.0), number("Members who read", members - 1.0, members - 2.0), number("Members who wrote", 5.0, 6.0)],
            graphs: vec![
                graph("Growth", over_days(GraphKind::Lines, vec![line("Members", Tint::Blue, growth)], false), ""),
                graph("Messages", over_days(GraphKind::Bars, vec![line("Text", Tint::Blue, lively(51, 38.0, first)), line("Photos", Tint::Green, lively(52, 9.0, first)), line("Voice", Tint::Golden, lively(53, 4.0, first))], false), "day"),
                graph("Activity by hour (UTC)", over_hours(vec![line("Messages", Tint::Blue, hours(61))]), ""),
            ],
            people: vec![("Most messages", rows(&["96 messages, 74 characters each", "71 messages, 41 characters each", "58 messages, 120 characters each"], 0)), ("Most invitations", rows(&["2 invitations", "1 invitation"], 1))],
            ..Stats::default()
        };
    }
    Stats {
        from: period.0,
        to: period.1,
        numbers: vec![number("Subscribers", members, before), number("Views per post", 4620.0, 4310.0), number("Shares per post", 61.0, 66.0), number("Reactions per post", 142.0, 118.0)],
        notified: Some((members * 0.64, members)),
        graphs: vec![
            graph("Growth", over_days(GraphKind::Lines, vec![line("Subscribers", Tint::Blue, growth)], false), ""),
            graph("Joined and left", came_and_went, "day"),
            graph("Interactions", views(1.0), "day"),
            graph("Views by source", over_days(GraphKind::Bars, vec![line("Subscribers", Tint::Blue, lively(71, 3900.0, first)), line("Channels", Tint::Golden, lively(72, 820.0, first)), line("Search", Tint::Green, lively(73, 260.0, first)), line("Other", Tint::Indigo, lively(74, 180.0, first))], false), "day"),
            graph("Views by hour (UTC)", over_hours(vec![line("This week", Tint::Blue, hours(81)), line("The week before", Tint::LightBlue, hours(82))]), ""),
            graph("Languages", languages(), ""),
            graph("Reactions", reactions(), ""),
        ],
        posts,
        ..Stats::default()
    }
}

/// One day of a graph, in steps of an hour.
pub fn one_day(moment: i64) -> Option<Graph> {
    let values = |seed: usize, top: f64| (0..24).map(|hour| (top * (-((hour as f64 - 16.0) / 5.5).powi(2)).exp() * (0.7 + 0.5 * noise(seed, hour))).round()).collect::<Vec<f64>>();
    let at = (0..24).map(|hour| moment + hour * 3_600_000).collect();
    let seed = (moment / 86_400_000) as usize;
    Some(Graph { kind: GraphKind::Steps, axis: Axis::Times, at, lines: vec![line("This day", Tint::Blue, values(seed, 64.0))], apart: false })
}
