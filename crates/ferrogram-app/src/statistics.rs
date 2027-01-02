//! The statistics of a channel, a group, a post or a story.

use crate::common::*;
use crate::info::back;
use crate::people::{PeerAction, PeerRow};
use ferrogram_controls::chart::{last_points, Chart, ChartLook, PointPress};
use ferrogram_controls::reading::room;
use ferrogram_core::stats::*;

const SPANS: [(&str, usize); 3] = [("Month", 30), ("3 months", 90), ("All", 0)];
/// What is shown at first, in days.
const FIRST_SPAN: usize = 30;

fn known(of: StatsOf) -> Option<Stats> {
    client().read(Part::ACCOUNT, |store| store.stats.get(&of).cloned())
}

#[component(rerender)]
pub fn StatisticsPage(of: StatsOf) -> Element {
    use_hook(move || client().load_stats(of));
    let span = use_signal(|| FIRST_SPAN);
    let peer = of.peer();
    let post = match of {
        StatsOf::Post(_, id) => client().read(Part::MESSAGES, |store| store.message(peer, id)),
        StatsOf::Chat(_) | StatsOf::Story(..) => None,
    };
    let story = match of {
        StatsOf::Story(_, id) => client().read(Part::ACCOUNT, |store| store.story(peer, id).cloned()),
        StatsOf::Chat(_) | StatsOf::Post(..) => None,
    };
    let title = match of {
        StatsOf::Chat(_) => "Statistics",
        StatsOf::Post(..) => "Statistics of the post",
        StatsOf::Story(..) => "Statistics of the story",
    };
    let Some(stats) = known(of) else {
        return rsx! { Page { title, back: back(), Border { padding: 48.0, Spinner {} } } };
    };
    if stats.graphs.is_empty() && stats.numbers.is_empty() {
        return rsx! {
            Page { title, back: back(), Empty { icon: icons::POLL, title: "Not enough to count yet", text: "Statistics appear here when there is more to count." } }
        };
    }
    let counted = match (&post, &story) {
        (Some(post), _) => Some((post.views, post.forwards, post.reactions.iter().map(|reaction| reaction.count).sum())),
        (_, Some(story)) => Some((story.views, story.shares, story.reactions)),
        _ => None,
    };
    let numbers = match counted {
        Some((views, shares, reactions)) => [("Views", views), ("Shares", shares), ("Reactions", reactions)]
            .into_iter()
            .filter(|(_, count)| *count > 0)
            .map(|(title, count): (_, i32)| StatNumber { title, now: count as f64, before: count as f64 })
            .collect(),
        None => stats.numbers.clone(),
    };
    let period = match stats.from > 0 {
        true => format!("{} \u{2013} {}, and the change from the time before.", time::day_name(stats.from), time::day_name(stats.to)),
        false => String::new(),
    };
    let long = stats.graphs.iter().any(|graph| matches!(&graph.state, GraphState::Ready(graph) if graph.axis == Axis::Days && graph.len() > FIRST_SPAN) || graph.state != GraphState::Missing && matches!(of, StatsOf::Chat(_)));
    let graphs: Vec<Element> = (0..stats.graphs.len()).map(|at| rsx! { GraphCard { key: format!("g{at}"), of, at, span: span.get() } }).collect();
    let posts: Vec<Element> = stats.posts.iter().map(|&post| rsx! { PostRow { key: format!("{}{}", post.story, post.id), peer, post } }).collect();
    let people: Vec<Element> = stats
        .people
        .iter()
        .map(|(title, list)| {
            let rows: Vec<Element> = list
                .iter()
                .map(|(user, did)| {
                    let press = PeerAction(Rc::new(|who| ui().push_right(RightPage::Info(who))));
                    rsx! { PeerRow { key: *user, peer: PeerId::user(*user), below: did.clone(), press } }
                })
                .collect();
            rsx! { Card { key: title.to_string(), title: title.to_string(), StackPanel { { rows } } } }
        })
        .collect();
    let posted = stats.shared.iter().map(|&(channel, id)| {
        let press = PeerAction(Rc::new(move |channel| ui().open_message(ThreadKey::chat(channel), id)));
        rsx! { PeerRow { key: format!("{}:{}", channel.0, id.0), peer: channel, press } }
    });
    let told = stats.shared_stories.iter().map(|&(who, id)| {
        let press = PeerAction(Rc::new(move |who| ui().open_shared_story(who, id)));
        rsx! { PeerRow { key: format!("story {}:{id}", who.0), peer: who, below: "In a story".to_string(), press } }
    });
    let shared: Vec<Element> = posted.chain(told).collect();
    let many_shares = stats.shared_count.max(shared.len() as i32);
    rsx! {
        Page {
            title,
            back: back(),
            StackPanel {
                if let Some(post) = post {
                    Head { text: post.summary(), date: post.date, tip: "Show in the channel", press: act(move || ui().open_message(ThreadKey::chat(peer), post.id)) }
                }
                if let Some(story) = story {
                    Head { text: story_text(&story), date: story.date, tip: "Show the story", press: act(move || ui().open_shared_story(peer, story.id)) }
                }
                if !numbers.is_empty() {
                    Numbers { numbers, notified: stats.notified, note: period }
                }
                if long {
                    Spans { span }
                }
                { graphs }
                if !posts.is_empty() {
                    Card { title: if stats.posts.iter().any(|post| post.story) { "Recent posts and stories" } else { "Recent posts" }, StackPanel { { posts } } }
                }
                { people }
                if !shared.is_empty() {
                    Card {
                        title: if many_shares == 1 { "Shared in a public channel".to_string() } else { format!("Shared in {} public channels", time::grouped(many_shares)) },
                        StackPanel { { shared } }
                    }
                }
            }
        }
    }
}

/// What a story is called in a list.
fn story_text(story: &ferrogram_core::Story) -> String {
    match story.caption.text.trim() {
        "" => "Story".to_string(),
        text => text.to_string(),
    }
}

/// The post or the story the numbers are about. A press shows it.
#[component(rerender, always)]
fn Head(text: String, date: i64, tip: &'static str, press: Act) -> Element {
    let p = theme().palette();
    rsx! {
        Card {
            Button {
                class: "row",
                padding: (14.0, 10.0),
                horizontal_content_alignment: HorizontalAlignment::Stretch,
                ToolTip.tip: tip,
                on_click: move |_| press(),
                StackPanel {
                    spacing: 3.0,
                    { words(text.clone(), Font::BODY, p.text_primary).max_lines(3).text_trimming(<dyn TextTrimming>::word_ellipsis()) }
                    { line(time::full(date), Font::CAPTION, p.text_secondary) }
                }
            }
        }
    }
}

/// The numbers, two in a row, each with how it changed.
#[component(rerender)]
fn Numbers(numbers: Vec<StatNumber>, notified: Option<(f64, f64)>, note: String) -> Element {
    let p = theme().palette();
    let mut tiles: Vec<(String, String, Option<(String, bool)>)> = numbers
        .iter()
        .map(|entry| (entry.title.to_string(), number(entry.now), change(entry.now, entry.before)))
        .collect();
    if let Some((part, total)) = notified {
        tiles.push(("With notifications on".into(), format!("{:.1} %", part / total * 100.0), None));
    }
    let rows = tiles.len().div_ceil(2);
    let tiles: Vec<Element> = tiles
        .into_iter()
        .enumerate()
        .map(|(at, (title, value, change))| {
            let (change, grew) = change.unwrap_or_default();
            rsx! {
                StackPanel {
                    key: title.clone(),
                    Grid.row: (at / 2) as i32,
                    Grid.column: (at % 2) as i32,
                    margin: (14.0, 9.0, 8.0, 9.0),
                    { strong(value, Font::HEADING, p.text_primary).horizontal_alignment(HorizontalAlignment::Left) }
                    { words(title, Font::CAPTION, p.text_secondary) }
                    { words(change.clone(), Font::CAPTION, if grew { p.online_green } else { p.danger }).is_visible(!change.is_empty()) }
                }
            }
        })
        .collect();
    rsx! {
        Card {
            title: "Overview",
            note,
            Grid {
                column_definitions: "*,*",
                row_definitions: vec!["Auto"; rows.max(1)].join(","),
                margin: (0.0, 4.0),
                { tiles }
            }
        }
    }
}

/// How many days the graphs are over.
#[component(rerender)]
fn Spans(span: Signal<usize>) -> Element {
    let p = theme().palette();
    let now = span.get();
    let height = room(30.0, &[Font::CAPTION]);
    let chips: Vec<Element> = SPANS
        .into_iter()
        .map(|(text, days)| {
            let on = now == days;
            let (surface, ink) = if on { (p.accent_fill, p.text_on_accent) } else { (p.input_bg, p.text_primary) };
            rsx! {
                Button {
                    key: text.to_string(),
                    class: "veil",
                    corner_radius: height / 2.0,
                    AutomationProperties.name: text,
                    on_click: move |_| span.set(days),
                    Border {
                        background: color(surface),
                        corner_radius: height / 2.0,
                        height: height,
                        padding: (14.0, 0.0),
                        { strong(text, Font::CAPTION, ink) }
                    }
                }
            }
        })
        .collect();
    rsx! { StackPanel { orientation: Orientation::Horizontal, spacing: 6.0, margin: (4.0, 0.0, 0.0, 12.0), { chips } } }
}

/// What a graph says, for who does not see it.
fn in_words(graph: &Graph, from: usize, to: usize) -> String {
    let parts: Vec<String> = graph
        .lines
        .iter()
        .map(|line| {
            let values = &line.values[from..to];
            let most = values.iter().copied().fold(f64::MIN, f64::max);
            let least = values.iter().copied().fold(f64::MAX, f64::min);
            format!("{} between {} and {}, {} at the end", line.name, number(least), number(most), number(values.last().copied().unwrap_or(0.0)))
        })
        .collect();
    format!("{} to {}: {}", graph.label(from, false), graph.label(to - 1, false), parts.join("; "))
}

/// A graph with its title, and its numbers to copy.
#[component(rerender)]
fn GraphCard(of: StatsOf, at: usize, span: usize) -> Element {
    use_hook(move || client().load_graph(of, at));
    // The names of the lines that are left out.
    let hidden = use_signal(Vec::<String>::new);
    let p = theme().palette();
    let none = || border().is_visible(false).into_element();
    let Some(shown) = client().read(Part::ACCOUNT, |store| store.stats.get(&of).and_then(|stats| stats.graphs.get(at)).cloned()) else { return none() };
    let (graph, day) = match (shown.closer, shown.state) {
        (Some((day, graph)), _) => (graph, day),
        (None, GraphState::Ready(graph)) => (graph, String::new()),
        (None, GraphState::Missing) => return none(),
        _ => {
            return rsx! {
                Card { Border { height: 200.0, Spinner {} } }
            }
        }
    };
    let (from, to) = if day.is_empty() { last_points(&graph, span) } else { (0, graph.len()) };
    let can_look = !shown.zoom.is_empty() && day.is_empty();
    let press = can_look.then(|| PointPress(Rc::new(move |point| client().zoom_graph(of, at, point))));
    let note = match graph.axis {
        _ if can_look => "Press a day to see its hours.",
        Axis::Times => "The hours are UTC.",
        _ => "",
    };
    let copied = graph.clone();
    let title = shown.title;
    // Two lines that have nothing to do with each other do not share an axis: each has its own graph.
    let parts: Vec<(String, Rc<Graph>)> = match graph.apart {
        true => (0..graph.lines.len()).map(|line| (graph.lines[line].name.clone(), Rc::new(graph.only(line)))).collect(),
        false => vec![(String::new(), graph.clone())],
    };
    let plots: Vec<Element> = parts
        .into_iter()
        .map(|(name, graph)| {
            let off: Vec<bool> = graph.lines.iter().map(|line| hidden.get().contains(&line.name) && graph.lines.len() > 1).collect();
            let said = format!("{title}, {}", in_words(&graph, from, to));
            let look = ChartLook { graph, off, from, to, theme: theme() };
            rsx! {
                StackPanel {
                    key: format!("{name}:{day}:{from}"),
                    margin: (14.0, 2.0, 14.0, 8.0),
                    with(|plot| motion::arrives(plot, Way::Fade)),
                    { line(name.clone(), Font::CAPTION, p.text_secondary).is_visible(!name.is_empty()) }
                    Border {
                        AutomationProperties.name: said,
                        Chart { look, height: if name.is_empty() { 190.0 } else { 130.0 }, press: press.clone() }
                    }
                }
            }
        })
        .collect();
    let names: Vec<Element> = match graph.apart || graph.lines.len() < 2 {
        true => Vec::new(),
        false => graph.lines.iter().map(|line| rsx! { LineChip { key: line.name.clone(), name: line.name.clone(), tint: line.tint, count: graph.lines.len(), hidden } }).collect(),
    };
    let has_names = !names.is_empty();
    rsx! {
        Card {
            note,
            StackPanel {
                Grid {
                    column_definitions: "*,Auto,Auto",
                    margin: (14.0, 6.0, 6.0, 0.0),
                    StackPanel {
                        vertical_alignment: VerticalAlignment::Center,
                        { strong(title, Font::BODY, p.text_primary).horizontal_alignment(HorizontalAlignment::Left) }
                        { line(day.clone(), Font::CAPTION, p.text_secondary).is_visible(!day.is_empty()) }
                    }
                    Decorator {
                        Grid.column: 1,
                        is_visible: !day.is_empty(),
                        WordButton { text: "All days", look: "link", press: act(move || client().leave_zoom(of, at)) }
                    }
                    Decorator {
                        Grid.column: 2,
                        IconButton { icon: icons::COPY, tip: "Copy the numbers", size: 32.0, glyph_size: 15.0, press: act(move || client().copy(&copied.table(), "The numbers")) }
                    }
                }
                { plots }
                WrapPanel { margin: (10.0, 0.0, 10.0, 10.0), is_visible: has_names, { names } }
            }
        }
    }
}

/// The name of a line beside its colour. A press leaves the line out, or brings it back.
#[component(rerender)]
fn LineChip(name: String, tint: Tint, count: usize, hidden: Signal<Vec<String>>) -> Element {
    let look = theme();
    let p = look.palette();
    let off = hidden.get().contains(&name);
    let ink = tint.color(look.dark);
    let height = room(28.0, &[Font::CAPTION]);
    let own = name.clone();
    rsx! {
        Button {
            class: "veil",
            corner_radius: height / 2.0,
            margin: 3.0,
            AutomationProperties.name: format!("{} {name}", if off { "Show" } else { "Hide" }),
            on_click: move |_| hidden.update(|hidden| {
                match hidden.iter().position(|name| *name == own) {
                    Some(at) => {
                        hidden.remove(at);
                    }
                    // One of them stays.
                    None if hidden.len() + 1 < count => hidden.push(own.clone()),
                    None => {}
                }
            }),
            Border {
                background: color(p.input_bg),
                corner_radius: height / 2.0,
                height: height,
                padding: (9.0, 0.0, 11.0, 0.0),
                StackPanel {
                    orientation: Orientation::Horizontal,
                    spacing: 6.0,
                    Border {
                        width: 10.0,
                        height: 10.0,
                        corner_radius: 5.0,
                        vertical_alignment: VerticalAlignment::Center,
                        background: color(if off { 0 } else { ink }),
                        border_brush: color(ink),
                        border_thickness: 2.0,
                    }
                    { line(name.clone(), Font::CAPTION, if off { p.text_secondary } else { p.text_primary }) }
                }
            }
        }
    }
}

/// A post or a story with what it reached. A press shows its own statistics.
#[component(rerender)]
fn PostRow(peer: PeerId, post: PostNumbers) -> Element {
    let p = theme().palette();
    let id = MessageId::server(post.id);
    let (of, otherwise) = if post.story { (StatsOf::Story(peer, post.id), "Story") } else { (StatsOf::Post(peer, id), "Post") };
    let known = match post.story {
        true => client().read(Part::ACCOUNT, |store| store.story(peer, post.id).map(|story| (story_text(story), story.date))),
        false => client().read(Part::MESSAGES, |store| store.message(peer, id).map(|message| (message.summary(), message.date))),
    };
    let (text, date) = known.map_or((otherwise.to_string(), String::new()), |(text, date)| (text, time::day_name(date)));
    let date = if post.story && text != otherwise { format!("Story  \u{00B7}  {date}") } else { date };
    let counted = |count: i32, one: &str| (count > 0).then(|| format!("{} {one}{}", time::grouped(count), if count == 1 { "" } else { "s" }));
    let below: Vec<String> = [Some(date).filter(|date| !date.is_empty()), counted(post.reactions, "reaction"), counted(post.shares, "share")].into_iter().flatten().collect();
    rsx! {
        Button {
            class: "row",
            padding: (14.0, 8.0),
            horizontal_content_alignment: HorizontalAlignment::Stretch,
            on_click: move |_| ui().push_right(RightPage::Statistics(of)),
            Grid {
                column_definitions: "*,Auto",
                StackPanel {
                    spacing: 2.0,
                    { line(text.clone(), Font::BODY, p.text_primary).horizontal_alignment(HorizontalAlignment::Left) }
                    { line(below.join("  \u{00B7}  "), Font::CAPTION, p.text_secondary).horizontal_alignment(HorizontalAlignment::Left) }
                }
                StackPanel {
                    Grid.column: 1,
                    margin: (12.0, 0.0, 0.0, 0.0),
                    { strong(time::compact_count(post.views), Font::BODY, p.text_primary).horizontal_alignment(HorizontalAlignment::Right) }
                    { line("views", Font::CAPTION, p.text_secondary).horizontal_alignment(HorizontalAlignment::Right) }
                }
            }
        }
    }
}
