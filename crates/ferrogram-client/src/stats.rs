//! Statistics of channels, groups, posts and stories. They come from a data centre of their own.

use crate::convert::{self, objects};
use crate::{explain, Client, Part};
use ferrogram_core::stats::*;
use ferrogram_core::*;
use ferrogram_mtproto::{call, RpcError, Tl, TlObject, TlValue};
use std::rc::Rc;

const OF_CHANNEL: [(&str, &str); 12] = [
    ("growth_graph", "Growth"),
    ("followers_graph", "Joined and left"),
    ("interactions_graph", "Interactions"),
    ("views_by_source_graph", "Views by source"),
    ("new_followers_by_source_graph", "New subscribers by source"),
    ("top_hours_graph", "Views by hour (UTC)"),
    ("mute_graph", "Notifications"),
    ("languages_graph", "Languages"),
    ("reactions_by_emotion_graph", "Reactions"),
    ("iv_interactions_graph", "Instant View"),
    ("story_interactions_graph", "Stories"),
    ("story_reactions_by_emotion_graph", "Reactions to stories"),
];
const OF_GROUP: [(&str, &str); 8] = [
    ("growth_graph", "Growth"),
    ("members_graph", "Joined and left"),
    ("messages_graph", "Messages"),
    ("new_members_by_source_graph", "New members by source"),
    ("actions_graph", "Actions"),
    ("top_hours_graph", "Activity by hour (UTC)"),
    ("weekdays_graph", "Activity by day of the week"),
    ("languages_graph", "Languages"),
];
const OF_POST: [(&str, &str); 2] = [("views_graph", "Views and shares"), ("reactions_by_emotion_graph", "Reactions")];

fn graph_state(object: &TlObject) -> GraphState {
    match object.name {
        "statsGraphAsync" => GraphState::Waits(convert::text(object, "token")),
        "statsGraph" => match object.obj("json").and_then(|json| Graph::parse(json.str("data")?)) {
            Some(graph) => GraphState::Ready(Rc::new(graph)),
            None => GraphState::Missing,
        },
        _ => GraphState::Missing,
    }
}

fn graphs(object: &TlObject, known: &[(&str, &'static str)]) -> Vec<StatGraph> {
    let one = |&(field, title): &(&str, &'static str)| {
        let graph = object.obj(field)?;
        Some(StatGraph { title, state: graph_state(graph), zoom: convert::text(graph, "zoom_token"), closer: None })
    };
    known.iter().filter_map(one).filter(|graph| graph.state != GraphState::Missing).collect()
}

fn real(object: &TlObject, name: &str) -> f64 {
    match object.get(name) {
        Some(TlValue::Double(value)) => *value,
        _ => 0.0,
    }
}

fn numbers(object: &TlObject, known: &[(&str, &'static str)]) -> Vec<StatNumber> {
    let one = |&(field, title): &(&str, &'static str)| {
        let value = object.obj(field)?;
        Some(StatNumber { title, now: real(value, "current"), before: real(value, "previous") })
    };
    known.iter().filter_map(one).filter(|number| number.now != 0.0 || number.before != 0.0).collect()
}

/// `3 messages`, `1 message`.
fn count_of(count: i32, one: &str) -> String {
    format!("{} {one}{}", time::grouped(count), if count == 1 { "" } else { "s" })
}

fn of_chat(object: &TlObject) -> Stats {
    let period = object.obj("period");
    let day = |name: &str| period.and_then(|period| period.int(name)).unwrap_or(0) as i64;
    let mut stats = Stats { from: day("min_date"), to: day("max_date"), ..Stats::default() };
    if object.name == "stats.megagroupStats" {
        stats.numbers = numbers(object, &[("members", "Members"), ("messages", "Messages"), ("viewers", "Members who read"), ("posters", "Members who wrote")]);
        stats.graphs = graphs(object, &OF_GROUP);
        let people = |field: &str, words: &dyn Fn(&TlObject) -> Vec<String>| -> Vec<(i64, String)> {
            objects(object, field).filter_map(|entry| Some((entry.long("user_id")?, words(entry).join(", ")))).collect()
        };
        let amount = |entry: &TlObject, field: &str, one: &str| entry.int(field).filter(|&count| count > 0).map(|count| count_of(count, one));
        stats.people = vec![
            ("Most messages", people("top_posters", &|entry| {
                amount(entry, "messages", "message").into_iter().chain(amount(entry, "avg_chars", "character").map(|count| format!("{count} each"))).collect()
            })),
            ("Most active administrators", people("top_admins", &|entry| {
                let deleted = entry.int("deleted").filter(|&count| count > 0).map(|count| format!("{} deleted", time::grouped(count)));
                let left = [("kicked", "removed"), ("banned", "restricted")].map(|(field, word)| entry.int(field).filter(|&count| count > 0).map(|count| format!("{} {word}", time::grouped(count))));
                deleted.into_iter().chain(left.into_iter().flatten()).collect()
            })),
            ("Most invitations", people("top_inviters", &|entry| amount(entry, "invitations", "invitation").into_iter().collect())),
        ];
        stats.people.retain(|(_, list)| !list.is_empty());
        return stats;
    }
    stats.numbers = numbers(object, &[
        ("followers", "Subscribers"),
        ("views_per_post", "Views per post"),
        ("shares_per_post", "Shares per post"),
        ("reactions_per_post", "Reactions per post"),
        ("views_per_story", "Views per story"),
        ("shares_per_story", "Shares per story"),
        ("reactions_per_story", "Reactions per story"),
    ]);
    stats.notified = object.obj("enabled_notifications").map(|value| (real(value, "part"), real(value, "total"))).filter(|(_, total)| *total > 0.0);
    stats.graphs = graphs(object, &OF_CHANNEL);
    stats.posts = objects(object, "recent_posts_interactions")
        .filter_map(|post| {
            let (id, story) = post.int("msg_id").map(|id| (id, false)).or_else(|| Some((post.int("story_id")?, true)))?;
            Some(PostNumbers { id, story, views: post.int("views")?, shares: post.int("forwards")?, reactions: post.int("reactions")? })
        })
        .collect();
    stats
}

impl Client {
    fn ask_stats(&self, peer: PeerId, query: Tl, done: impl FnOnce(&Client, Result<TlValue, RpcError>) + 'static) {
        let dc = self.store.borrow().chats.get(&peer).map_or(0, |chat| chat.stats_dc);
        let weak = self.weak.clone();
        self.net.call_on(dc, query, move |answer| {
            if let Some(client) = weak.upgrade() {
                ferroui_view::batch(|| done(&client, answer));
            }
        });
    }

    fn put_stats(&self, of: StatsOf, stats: Stats) {
        self.change(Part::ACCOUNT, |store| store.stats.insert(of, stats));
    }

    /// Loads the statistics. Those that are known stay until the new ones are here.
    pub fn load_stats(&self, of: StatsOf) {
        if !self.is_live() {
            let stats = demo_stats::stats(of, &self.store.borrow(), time::now());
            return self.put_stats(of, stats);
        }
        if !self.first_time(format!("stats {of:?}")) {
            return;
        }
        let peer = of.peer();
        let query = match of {
            StatsOf::Post(_, id) => {
                let Some(id) = id.server_id() else { return };
                self.load_shares(of, call("stats.getMessagePublicForwards").arg("channel", self.input_channel(peer)).arg("msg_id", id));
                call("stats.getMessageStats").arg("channel", self.input_channel(peer)).arg("msg_id", id)
            }
            StatsOf::Story(_, id) => {
                self.load_shares(of, call("stats.getStoryPublicForwards").arg("peer", self.input_peer(peer)).arg("id", id));
                call("stats.getStoryStats").arg("peer", self.input_peer(peer)).arg("id", id)
            }
            StatsOf::Chat(_) => {
                let broadcast = self.store.borrow().chats.get(&peer).is_some_and(|chat| chat.kind == ChatKind::Channel);
                call(if broadcast { "stats.getBroadcastStats" } else { "stats.getMegagroupStats" }).arg("channel", self.input_channel(peer))
            }
        };
        self.ask_stats(peer, query, move |client, answer| {
            client.forget_asked(&format!("stats {of:?}"));
            let value = match answer {
                Ok(value) => value,
                Err(error) => {
                    client.change(Part::ACCOUNT, |store| {
                        store.stats.entry(of).or_default();
                    });
                    return client.complain(explain(&error));
                }
            };
            let Some(object) = value.as_obj() else { return };
            client.take_people(object);
            let stats = match of {
                StatsOf::Chat(_) => of_chat(object),
                // Who shared it may be known already.
                StatsOf::Post(..) | StatsOf::Story(..) => {
                    let known = client.store.borrow().stats.get(&of).cloned().unwrap_or_default();
                    Stats { graphs: graphs(object, &OF_POST), ..known }
                }
            };
            let posts: Vec<MessageId> = stats.posts.iter().filter(|post| !post.story).map(|post| MessageId::server(post.id)).filter(|&id| client.message(peer, id).is_none()).collect();
            client.put_stats(of, stats);
            if !posts.is_empty() {
                client.fetch_messages(peer, posts, |_| {});
            }
        });
    }

    /// The public channels something was shared in.
    fn load_shares(&self, of: StatsOf, query: Tl) {
        self.ask_stats(of.peer(), query.arg("offset", "").arg("limit", 50), move |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj() else { return };
            client.take_people(object);
            let shared = objects(object, "forwards")
                .filter_map(|entry| {
                    let message = entry.obj("message")?;
                    Some((convert::peer_of(message, "peer_id")?, MessageId::server(message.int("id")?)))
                })
                .collect();
            let stories = objects(object, "forwards")
                .filter_map(|entry| Some((convert::peer_of(entry, "peer")?, entry.obj("story")?.int("id")?)))
                .collect();
            let count = object.int("count").unwrap_or(0);
            client.change(Part::ACCOUNT, |store| {
                let stats = store.stats.entry(of).or_default();
                (stats.shared, stats.shared_stories, stats.shared_count) = (shared, stories, count);
            });
        });
    }

    fn change_graph(&self, of: StatsOf, at: usize, change: impl FnOnce(&mut StatGraph)) {
        self.change(Part::ACCOUNT, |store| {
            if let Some(graph) = store.stats.get_mut(&of).and_then(|stats| stats.graphs.get_mut(at)) {
                change(graph);
            }
        });
    }

    /// Fetches a graph that the server left out of the first answer.
    pub fn load_graph(&self, of: StatsOf, at: usize) {
        let token = match self.store.borrow().stats.get(&of).and_then(|stats| stats.graphs.get(at)).map(|graph| graph.state.clone()) {
            Some(GraphState::Waits(token)) => token,
            _ => return,
        };
        self.change_graph(of, at, |graph| graph.state = GraphState::Loading);
        self.ask_stats(of.peer(), call("stats.loadAsyncGraph").arg("token", token), move |client, answer| {
            let found = answer.ok().as_ref().and_then(|value| value.as_obj()).map(|object| (graph_state(object), convert::text(object, "zoom_token")));
            let (state, zoom) = found.unwrap_or((GraphState::Missing, String::new()));
            client.change_graph(of, at, |graph| (graph.state, graph.zoom) = (state, zoom));
        });
    }

    /// Shows one day of a graph in its place.
    pub fn zoom_graph(&self, of: StatsOf, at: usize, point: usize) {
        let Some((token, moment, name)) = ({
            let store = self.store.borrow();
            let graph = store.stats.get(&of).and_then(|stats| stats.graphs.get(at));
            graph.filter(|graph| !graph.zoom.is_empty() && graph.closer.is_none()).and_then(|graph| match &graph.state {
                GraphState::Ready(shown) => Some((graph.zoom.clone(), *shown.at.get(point)?, shown.label(point, false))),
                _ => None,
            })
        }) else {
            return;
        };
        if !self.is_live() {
            return self.change_graph(of, at, |graph| graph.closer = demo_stats::one_day(moment).map(|day| (name, Rc::new(day))));
        }
        self.ask_stats(of.peer(), call("stats.loadAsyncGraph").arg("token", token).arg("x", moment), move |client, answer| {
            let value = match answer {
                Ok(value) => value,
                Err(error) => return client.complain(explain(&error)),
            };
            match value.as_obj().map(graph_state) {
                Some(GraphState::Ready(day)) => client.change_graph(of, at, |graph| graph.closer = Some((name, day))),
                _ => client.say("There is not enough to show for this day."),
            }
        });
    }

    pub fn leave_zoom(&self, of: StatsOf, at: usize) {
        self.change_graph(of, at, |graph| graph.closer = None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{none, ok, refused, Bench, TEAM};
    use ferrogram_mtproto::tl;

    const DAYS: &str = r#"{"columns":[["x",1735689600000,1735776000000],["y0",5,7]],"types":{"y0":"line","x":"x"},"names":{"y0":"Members"}}"#;

    fn graph(json: &str) -> Tl {
        tl("statsGraph").arg("json", tl("dataJSON").arg("data", json)).arg("zoom_token", "closer")
    }

    fn of_team() -> Tl {
        let value = |now: f64, before: f64| tl("statsAbsValueAndPrev").arg("current", now).arg("previous", before);
        let waits = || tl("statsGraphAsync").arg("token", "later");
        let missing = || tl("statsGraphError").arg("error", "Not enough data");
        tl("stats.megagroupStats")
            .arg("period", tl("statsDateRangeDays").arg("min_date", 1_735_689_600).arg("max_date", 1_736_294_400))
            .arg("members", value(7.0, 5.0))
            .arg("messages", value(120.0, 90.0))
            .arg("viewers", value(0.0, 0.0))
            .arg("posters", value(3.0, 3.0))
            .arg("growth_graph", graph(DAYS))
            .arg("members_graph", waits())
            .arg("new_members_by_source_graph", missing())
            .arg("languages_graph", missing())
            .arg("messages_graph", missing())
            .arg("actions_graph", missing())
            .arg("top_hours_graph", missing())
            .arg("weekdays_graph", missing())
            .arg("top_posters", vec![tl("statsGroupTopPoster").arg("user_id", 9_i64).arg("messages", 12).arg("avg_chars", 1)])
            .arg("top_admins", none())
            .arg("top_inviters", none())
            .arg("users", none())
    }

    #[test]
    fn the_statistics_of_a_group_come_with_their_graphs() {
        let bench = Bench::live();
        let of = StatsOf::Chat(PeerId::channel(TEAM));
        bench.client.load_stats(of);
        bench.answer("stats.getMegagroupStats", ok(of_team()));
        let stats = || bench.client.store.borrow().stats[&of].clone();
        assert_eq!(stats().numbers.iter().map(|number| number.title).collect::<Vec<_>>(), ["Members", "Messages", "Members who wrote"]);
        assert_eq!(stats().people, [("Most messages", vec![(9, "12 messages, 1 character each".to_string())])]);
        assert_eq!(stats().graphs.len(), 2, "what there is not enough of is left out");
        bench.client.load_graph(of, 1);
        bench.client.load_graph(of, 1);
        bench.answer("stats.loadAsyncGraph", ok(graph(DAYS)));
        assert!(matches!(stats().graphs[1].state, GraphState::Ready(_)));
        assert!(!bench.open_calls().iter().any(|name| *name == "stats.loadAsyncGraph"), "asked once");
    }

    #[test]
    fn one_day_takes_the_place_of_a_graph() {
        let bench = Bench::live();
        let of = StatsOf::Chat(PeerId::channel(TEAM));
        bench.client.load_stats(of);
        bench.answer("stats.getMegagroupStats", ok(of_team()));
        bench.client.zoom_graph(of, 0, 1);
        assert_eq!(bench.asked("stats.loadAsyncGraph").long("x"), Some(1_735_776_000_000));
        bench.answer("stats.loadAsyncGraph", ok(graph(DAYS)));
        let closer = || bench.client.store.borrow().stats[&of].graphs[0].closer.clone();
        assert_eq!(closer().map(|(name, _)| name), Some("Thu, Jan 2, 2025".to_string()));
        bench.client.leave_zoom(of, 0);
        assert_eq!(closer(), None);
    }

    #[test]
    fn statistics_that_are_refused_say_so() {
        let bench = Bench::live();
        let of = StatsOf::Chat(PeerId::channel(TEAM));
        bench.client.load_stats(of);
        bench.answer("stats.getMegagroupStats", refused(400, "CHAT_ADMIN_REQUIRED"));
        assert_eq!(bench.client.store.borrow().stats[&of], Stats::default());
    }
}
