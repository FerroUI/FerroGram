//! The messages of advertisers: where they come from, and what the server is told about them.
//!
//! The answers for a chat are kept for five minutes, as the server asks. It counts when somebody
//! had the whole text on the screen, and when somebody followed it; nothing else is sent.

use crate::convert::{self, objects, peer_of, text};
use crate::{explain, Client, Part};
use ferrogram_core::*;
use ferrogram_mtproto::{call, TlObject, TlValue};
use std::rc::Rc;

/// How long the messages of a chat are kept.
const KEPT: i64 = 5 * 60;

/// What comes after a report was sent.
#[derive(Clone, Debug, PartialEq)]
pub enum ReportStep {
    /// The user has to say more: a title, and the words and the code of each answer.
    Choose { title: String, options: Vec<(String, Rc<[u8]>)> },
    /// The account is shown no more of them.
    Hidden,
    Reported,
    Failed,
}

fn sponsor(object: &TlObject) -> SponsorInfo {
    SponsorInfo { who: text(object, "sponsor_info"), more: text(object, "additional_info") }
}

fn sponsored(object: &TlObject, now: i64) -> Option<Sponsored> {
    Some(Sponsored {
        id: Rc::from(object.bytes("random_id")?),
        url: text(object, "url"),
        title: text(object, "title"),
        body: convert::rich_text(object.str("message").unwrap_or_default(), object.vec("entities")),
        button: text(object, "button_text"),
        recommended: object.flag("recommended"),
        can_report: object.flag("can_report"),
        sponsor: sponsor(object),
        photo: object.obj("photo").and_then(|photo| convert::photo(photo, false)),
        media: object
            .obj("media")
            .and_then(|media| convert::media(media, now))
            .filter(|media| matches!(media, Media::Photo(_) | Media::Document(_))),
        color: object.obj("color").and_then(|color| color.int("color")),
        seconds: (object.int("min_display_duration").unwrap_or(0), object.int("max_display_duration").unwrap_or(0)),
    })
}

impl Client {
    fn take_sponsored(&self, object: &TlObject) -> SponsoredList {
        self.take_people(object);
        let now = time::now();
        SponsoredList {
            loaded: now,
            between: object.int("posts_between").unwrap_or(0).max(0) as usize,
            delays: (object.int("start_delay").unwrap_or(0), object.int("between_delay").unwrap_or(0)),
            messages: objects(object, "messages").filter_map(|one| sponsored(one, now)).map(Rc::new).collect(),
        }
    }

    /// Asks for the sponsored messages of a channel or of a bot that was opened.
    pub(crate) fn load_sponsored(&self, peer: PeerId) {
        let wanted = {
            let store = self.store.borrow();
            let kind = store.chats.get(&peer).is_some_and(|chat| chat.is_broadcast() || chat.kind == ChatKind::Bot);
            kind && store.sponsored.get(&peer).is_none_or(|list| time::now() - list.loaded >= KEPT)
        };
        if !wanted {
            return;
        }
        if self.is_demo() {
            if let Some(list) = demo::sponsored(peer, time::now()) {
                self.change(Part::MESSAGES, |store| store.sponsored.insert(peer, list));
            }
            return;
        }
        if !self.is_live() || !self.first_time(format!("sponsored {peer:?}")) {
            return;
        }
        self.try_ask(call("messages.getSponsoredMessages").arg("peer", self.input_peer(peer)), move |client, answer| {
            client.forget_asked(&format!("sponsored {peer:?}"));
            let Ok(answer) = answer else { return };
            let list = answer.as_obj().map(|object| client.take_sponsored(object)).unwrap_or_default();
            client.change(Part::MESSAGES, |store| store.sponsored.insert(peer, SponsoredList { loaded: time::now(), ..list }));
        });
    }

    /// Asks for what is shown over the videos of a channel.
    pub fn load_video_sponsored(&self, peer: PeerId, video: MessageId, done: impl FnOnce(SponsoredList) + 'static) {
        let of_channel = self.store.borrow().chats.get(&peer).is_some_and(|chat| chat.is_broadcast());
        let Some(id) = video.server_id().filter(|_| of_channel && self.is_live()) else { return };
        let query = call("messages.getSponsoredMessages").arg("peer", self.input_peer(peer)).arg("msg_id", id);
        self.try_ask(query, move |client, answer| {
            if let Some(object) = answer.ok().as_ref().and_then(TlValue::as_obj) {
                done(client.take_sponsored(object));
            }
        });
    }

    /// The whole text of one is on the screen.
    pub fn saw_sponsored(&self, id: &SponsoredId) {
        if self.is_live() && self.first_time(format!("saw {id:?}")) {
            self.try_ask(call("messages.viewSponsoredMessage").arg("random_id", id.to_vec()), |_, _| {});
        }
    }

    /// The user follows one: by its picture or its video, or from the video over the whole window.
    pub fn pressed_sponsored(&self, id: &SponsoredId, media: bool, whole: bool) {
        if self.is_live() {
            let query = call("messages.clickSponsoredMessage").flag("media", media).flag("fullscreen", whole);
            self.try_ask(query.arg("random_id", id.to_vec()), |_, _| {});
        }
    }

    /// Tells the moderators about one. The first time without an answer, then with the one that was
    /// chosen.
    pub fn report_sponsored(&self, id: &SponsoredId, chosen: &[u8], done: impl FnOnce(ReportStep) + 'static) {
        if !self.is_live() {
            self.say("Nothing was reported: this is the demo.");
            return done(ReportStep::Failed);
        }
        let query = call("messages.reportSponsoredMessage").arg("random_id", id.to_vec()).arg("option", chosen.to_vec());
        let id = id.clone();
        self.try_ask(query, move |client, answer| {
            let step = match &answer {
                Ok(value) => client.reported(&id, value.as_obj()),
                Err(error) => {
                    client.complain(match error.message.as_str() {
                        "AD_EXPIRED" => "This message is no longer shown.".to_string(),
                        "PREMIUM_ACCOUNT_REQUIRED" => "Only accounts with Telegram Premium can hide sponsored messages.".to_string(),
                        _ => explain(error),
                    });
                    ReportStep::Failed
                }
            };
            done(step);
        });
    }

    fn reported(&self, id: &SponsoredId, answer: Option<&TlObject>) -> ReportStep {
        let Some(answer) = answer else { return ReportStep::Failed };
        match answer.name {
            "channels.sponsoredMessageReportResultChooseOption" => {
                let option = |option: &TlObject| Some((text(option, "text"), Rc::from(option.bytes("option")?)));
                ReportStep::Choose { title: text(answer, "title"), options: objects(answer, "options").filter_map(option).collect() }
            }
            "channels.sponsoredMessageReportResultAdsHidden" => {
                self.change(Part::MESSAGES, |store| {
                    for list in store.sponsored.values_mut() {
                        list.messages.clear();
                    }
                });
                self.say("Sponsored messages are hidden now.");
                ReportStep::Hidden
            }
            _ => {
                self.change(Part::MESSAGES, |store| {
                    for list in store.sponsored.values_mut() {
                        list.messages.retain(|known| known.id != *id);
                    }
                });
                self.say("Thank you. The moderators will look at it.");
                ReportStep::Reported
            }
        }
    }

    /// Takes the chats that somebody pays for to be found.
    pub(crate) fn take_sponsored_peers(&self, object: &TlObject) -> Vec<SponsoredPeer> {
        self.take_people(object);
        let found = objects(object, "peers").filter_map(|one| {
            Some(SponsoredPeer { id: Rc::from(one.bytes("random_id")?), peer: peer_of(one, "peer")?, sponsor: sponsor(one) })
        });
        let found: Vec<SponsoredPeer> = found.collect();
        for one in found.iter().filter(|one| one.peer.is_user()) {
            self.store.borrow_mut().ensure_private_chat(one.peer.bare());
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{dialog, message, none, ok, refused, user, Bench, ADA, ME};
    use ferrogram_mtproto::{tl, Tl};
    use std::cell::RefCell;

    const NEWS: i64 = 400;
    const PEER: PeerId = PeerId::channel(NEWS);

    fn news() -> Tl {
        tl("channel")
            .flag("broadcast", true)
            .arg("id", NEWS)
            .arg("access_hash", 9i64)
            .arg("title", "News")
            .arg("photo", tl("chatPhotoEmpty"))
            .arg("date", 1)
    }

    /// An account that reads a channel.
    fn bench() -> Bench {
        let bench = Bench::new(true);
        bench.client.start_live();
        bench.client.catch_up();
        bench.answer("updates.getState", ok(tl("updates.state").arg("pts", 10).arg("qts", 0).arg("date", 1).arg("seq", 0).arg("unread_count", 0)));
        let place = || tl("peerChannel").arg("channel_id", NEWS);
        let list = tl("messages.dialogs")
            .arg("dialogs", vec![dialog(place(), 7, 0).arg("pts", 50)])
            .arg("messages", vec![message(7, place(), ADA, "News")])
            .arg("chats", vec![news()])
            .arg("users", vec![user(ME, "Me"), user(ADA, "Ada")]);
        bench.answer("messages.getDialogs", ok(list));
        bench
    }

    fn advert(id: u8) -> Tl {
        tl("sponsoredMessage")
            .flag("can_report", true)
            .arg("random_id", vec![id])
            .arg("url", "https://t.me/ferroui")
            .arg("title", "FerroUI")
            .arg("message", "An interface library")
            .arg("entities", vec![tl("messageEntityBold").arg("offset", 0).arg("length", 2)])
            .arg("button_text", "View channel")
            .arg("sponsor_info", "A sponsor")
            .arg("min_display_duration", 5)
            .arg("max_display_duration", 30)
    }

    fn adverts(all: Vec<Tl>) -> crate::net::Answer {
        ok(tl("messages.sponsoredMessages").arg("posts_between", 3).arg("messages", all).arg("chats", none()).arg("users", none()))
    }

    #[test]
    fn a_channel_shows_what_the_server_gives_for_five_minutes() {
        let bench = bench();
        let key = bench.open(PEER, vec![]);
        bench.answer("messages.getSponsoredMessages", adverts(vec![advert(1), advert(2)]));
        {
            let store = bench.client.store.borrow();
            let list = &store.sponsored[&PEER];
            assert_eq!((3, 2), (list.between, list.messages.len()));
            let first = &list.messages[0];
            assert_eq!(("FerroUI", "Sponsored", (5, 30), true), (first.title.as_str(), first.mark(), first.seconds, first.can_report));
            assert_eq!(1, first.body.entities.len());
            assert_eq!("A sponsor", first.sponsor.who);
        }
        // Not asked for again, until the answer is old.
        bench.client.open(key);
        assert!(!bench.open_calls().contains(&"messages.getSponsoredMessages"));
        bench.client.store.borrow_mut().sponsored.get_mut(&PEER).unwrap().loaded -= KEPT;
        bench.client.open(key);
        assert!(bench.open_calls().contains(&"messages.getSponsoredMessages"));
        bench.answer("messages.getSponsoredMessages", ok(tl("messages.sponsoredMessagesEmpty")));
        assert!(bench.client.store.borrow().sponsored[&PEER].messages.is_empty());
    }

    #[test]
    fn a_group_and_a_person_show_none() {
        let bench = Bench::live();
        bench.open(PeerId::user(ADA), vec![]);
        bench.open(PeerId::channel(crate::tests::TEAM), vec![]);
        assert!(!bench.open_calls().contains(&"messages.getSponsoredMessages"));
    }

    #[test]
    fn one_counts_once_as_seen_and_each_time_it_is_pressed() {
        let bench = bench();
        let id: SponsoredId = Rc::from([1u8]);
        bench.client.saw_sponsored(&id);
        bench.client.saw_sponsored(&id);
        bench.client.pressed_sponsored(&id, true, false);
        bench.client.pressed_sponsored(&id, false, false);
        let count = |name: &str| bench.open_calls().iter().filter(|call| **call == name).count();
        assert_eq!((1, 2), (count("messages.viewSponsoredMessage"), count("messages.clickSponsoredMessage")));
    }

    #[test]
    fn a_report_asks_until_the_server_knows_enough() {
        let bench = bench();
        bench.open(PEER, vec![]);
        bench.answer("messages.getSponsoredMessages", adverts(vec![advert(1), advert(2)]));
        let id: SponsoredId = Rc::from([1u8]);
        let steps: Rc<RefCell<Vec<ReportStep>>> = Rc::default();
        let report = |chosen: &[u8]| {
            let steps = steps.clone();
            bench.client.report_sponsored(&id, chosen, move |step| steps.borrow_mut().push(step));
        };
        report(&[]);
        let option = tl("sponsoredMessageReportOption").arg("text", "I don't like it").arg("option", vec![7u8]);
        bench.answer(
            "messages.reportSponsoredMessage",
            ok(tl("channels.sponsoredMessageReportResultChooseOption").arg("title", "Report").arg("options", vec![option])),
        );
        let expected = ReportStep::Choose { title: "Report".into(), options: vec![("I don't like it".into(), Rc::from([7u8]))] };
        assert_eq!(vec![expected], *steps.borrow());
        report(&[7]);
        bench.answer("messages.reportSponsoredMessage", ok(tl("channels.sponsoredMessageReportResultReported")));
        assert_eq!(Some(&ReportStep::Reported), steps.borrow().last());
        assert_eq!(1, bench.client.store.borrow().sponsored[&PEER].messages.len());
        report(&[8]);
        bench.answer("messages.reportSponsoredMessage", refused(400, "PREMIUM_ACCOUNT_REQUIRED"));
        assert_eq!(Some(&ReportStep::Failed), steps.borrow().last());
        assert!(bench.client.notice.get_untracked().is_some_and(|notice| notice.text.contains("Premium")));
        report(&[8]);
        bench.answer("messages.reportSponsoredMessage", ok(tl("channels.sponsoredMessageReportResultAdsHidden")));
        assert!(bench.client.store.borrow().sponsored[&PEER].messages.is_empty());
    }

    #[test]
    fn the_search_shows_who_paid_to_be_found() {
        let bench = bench();
        let found: Rc<RefCell<Option<crate::SearchResult>>> = Rc::default();
        let kept = found.clone();
        bench.client.search_everywhere("ferro", move |result| *kept.borrow_mut() = Some(result));
        let peer = tl("sponsoredPeer").arg("random_id", vec![3u8]).arg("peer", tl("peerUser").arg("user_id", ADA)).arg("sponsor_info", "A sponsor");
        bench.answer(
            "contacts.getSponsoredPeers",
            ok(tl("contacts.sponsoredPeers").arg("peers", vec![peer]).arg("chats", none()).arg("users", vec![user(ADA, "Ada")])),
        );
        bench.answer("contacts.search", refused(400, "QUERY_TOO_SHORT"));
        bench.answer("messages.searchGlobal", refused(400, "QUERY_TOO_SHORT"));
        let found = found.borrow();
        let result = found.as_ref().unwrap();
        assert!(!result.loading);
        assert_eq!(vec![PeerId::user(ADA)], result.sponsored.iter().map(|one| one.peer).collect::<Vec<_>>());
        assert_eq!("A sponsor", result.sponsored[0].sponsor.who);
    }
}
