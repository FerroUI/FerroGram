//! The bar at the top of a chat: what Telegram suggests about somebody unknown, a new group or a request to join.

use crate::convert::{peer_of, text};
use crate::{Client, Part};
use ferrogram_core::bar::{AnsweredRequest, HelperBot, PeerBar, Stranger};
use ferrogram_core::{ChatKind, PeerId};
use ferrogram_mtproto::{call, tl, Tl, TlObject};

pub(crate) fn bar_of(settings: &TlObject) -> PeerBar {
    let about = Stranger {
        joined: Stranger::month(&text(settings, "registration_month")),
        country: text(settings, "phone_country"),
        name_changed: settings.int("name_change_date").unwrap_or(0) as i64,
        photo_changed: settings.int("photo_change_date").unwrap_or(0) as i64,
    };
    let request = settings.str("request_chat_title").map(|title| AnsweredRequest {
        title: title.to_string(),
        date: settings.int("request_chat_date").unwrap_or(0) as i64,
        channel: settings.flag("request_chat_broadcast"),
    });
    let helper = settings.long("business_bot_id").map(|bot| HelperBot {
        bot,
        manage: text(settings, "business_bot_manage_url"),
        paused: settings.flag("business_bot_paused"),
        answers: settings.flag("business_bot_can_reply"),
    });
    PeerBar {
        helper,
        report: settings.flag("report_spam"),
        add: settings.flag("add_contact"),
        block: settings.flag("block_contact"),
        share_number: settings.flag("share_contact"),
        add_shares_number: settings.flag("need_contacts_exception"),
        wrong_place: settings.flag("report_geo"),
        auto_archived: settings.flag("autoarchived"),
        invite: settings.flag("invite_members"),
        request,
        distance: settings.int("geo_distance"),
        about: Some(about).filter(|about| !about.is_empty()),
    }
}

impl Client {
    /// Asks what to suggest about a chat, when it is opened for the first time.
    pub(crate) fn load_bar(&self, peer: PeerId) {
        let wanted = {
            let store = self.store.borrow();
            store.chats.get(&peer).is_some_and(|chat| chat.kind != ChatKind::Saved && !chat.left)
        };
        if !self.is_live() || !wanted || !self.first_time(format!("bar {}", peer.0)) {
            return;
        }
        self.try_ask(call("messages.getPeerSettings").arg("peer", self.input_peer(peer)), move |client, answer| {
            let Ok(answer) = answer else { return client.forget_asked(&format!("bar {}", peer.0)) };
            let Some(object) = answer.as_obj() else { return };
            client.take_people(object);
            if let Some(settings) = object.obj("settings") {
                client.set_bar(peer, bar_of(settings));
            }
        });
    }

    pub(crate) fn take_bar(&self, update: &TlObject) {
        if let (Some(peer), Some(settings)) = (peer_of(update, "peer"), update.obj("settings")) {
            self.set_bar(peer, bar_of(settings));
        }
    }

    pub(crate) fn set_bar(&self, peer: PeerId, bar: PeerBar) {
        if self.store.borrow().chats.get(&peer).is_some_and(|chat| chat.bar != bar) {
            self.change(Part::CHATS.and(Part::MESSAGES), |store| {
                if let Some(chat) = store.chats.get_mut(&peer) {
                    chat.bar = bar;
                }
            });
        }
    }

    fn drop_bar(&self, peer: PeerId) {
        let Some(mut bar) = self.store.borrow().chats.get(&peer).map(|chat| chat.bar.clone()) else { return };
        bar.hide();
        self.set_bar(peer, bar);
    }

    /// Hides the bar on all devices.
    pub fn hide_bar(&self, peer: PeerId) {
        self.drop_bar(peer);
        if self.is_live() {
            self.ask(call("messages.hidePeerSettingsBar").arg("peer", self.input_peer(peer)), |_, _| {});
        }
    }

    /// Tells Telegram that a chat is spam, and leaves or deletes it when that is wished.
    pub fn report_spam(&self, peer: PeerId, and_leave: bool) {
        if self.is_live() {
            // The chat is known to the server only as long as it is there: its removal waits for the answer.
            return self.try_ask(call("messages.reportSpam").arg("peer", self.input_peer(peer)), move |client, answer| match answer {
                Ok(_) => client.spam_was_reported(peer, and_leave),
                Err(error) => client.complain(crate::explain(&error)),
            });
        }
        self.spam_was_reported(peer, and_leave);
    }

    fn spam_was_reported(&self, peer: PeerId, and_leave: bool) {
        self.hide_bar(peer);
        self.say(if self.is_live() { "Thank you. Your report was sent." } else { "Nothing was reported: this is the demo." });
        if and_leave {
            self.delete_chat(peer, false);
        }
    }

    /// Blocks somebody unknown.
    pub fn block_stranger(&self, peer: PeerId, report: bool, delete: bool) {
        self.block(peer, true);
        if report {
            self.report_spam(peer, delete);
        } else {
            self.hide_bar(peer);
            if delete {
                self.delete_chat(peer, false);
            }
        }
    }

    /// Lets somebody who added the user see the number.
    pub fn share_number(&self, user: i64) {
        let peer = PeerId::user(user);
        let name = self.store.borrow().peer_name(peer);
        self.drop_bar(peer);
        self.say(format!("{name} can see your phone number now."));
        if self.is_live() {
            self.act(call("contacts.acceptContact").arg("id", self.input_user(user)));
        }
    }

    /// The group of a place is not about that place.
    pub fn report_place(&self, peer: PeerId) {
        self.hide_bar(peer);
        if !self.is_live() {
            return self.say("Nothing was reported: this is the demo.");
        }
        let query = call("account.reportPeer")
            .arg("peer", self.input_peer(peer))
            .arg("reason", tl("inputReportReasonGeoIrrelevant"))
            .arg("message", "");
        self.ask(query, |client, _| client.say("Thank you. Your report was sent."));
    }

    /// Stops the bot that answers for the user in a chat, or lets it go on.
    pub fn pause_helper(&self, peer: PeerId, paused: bool) {
        self.change_helper(peer, call("account.toggleConnectedBotPaused").arg("paused", paused), |helper| {
            if let Some(helper) = helper {
                helper.paused = paused;
            }
        });
    }

    /// Takes a chat away from the bot that answers for the user.
    pub fn dismiss_helper(&self, peer: PeerId) {
        self.change_helper(peer, call("account.disablePeerConnectedBot"), |helper| *helper = None);
    }

    fn change_helper(&self, peer: PeerId, query: Tl, change: impl FnOnce(&mut Option<HelperBot>)) {
        let Some(before) = self.store.borrow().chats.get(&peer).map(|chat| chat.bar.clone()) else { return };
        let mut bar = before.clone();
        change(&mut bar.helper);
        self.set_bar(peer, bar);
        if self.is_live() {
            self.try_ask(query.arg("peer", self.input_peer(peer)), move |client, answer| {
                if let Err(error) = answer {
                    client.set_bar(peer, before);
                    client.complain(crate::explain(&error));
                }
            });
        }
    }

    /// Takes a chat out of the archive that Telegram put there by itself.
    pub fn keep_stranger(&self, peer: PeerId) {
        self.hide_bar(peer);
        self.archive(peer, false);
    }
}

#[cfg(test)]
mod tests {
    use crate::tests::{none, ok, refused, Bench, ADA, TEAM};
    use ferrogram_core::bar::BarKind;
    use ferrogram_core::{PeerId, ThreadKey};
    use ferrogram_mtproto::{tl, Tl, TlValue};

    const PEER: PeerId = PeerId::user(ADA);

    fn settings() -> Tl {
        tl("peerSettings")
            .flag("report_spam", true)
            .flag("add_contact", true)
            .flag("block_contact", true)
            .flag("need_contacts_exception", true)
            .arg("registration_month", "06.2024")
            .arg("phone_country", "PT")
    }

    /// Ada is unknown, and her chat is open.
    fn opened(settings: Tl) -> Bench {
        let bench = Bench::live();
        bench.client.open(ThreadKey::chat(PEER));
        let answer = tl("messages.peerSettings").arg("settings", settings).arg("chats", none()).arg("users", none());
        bench.answer("messages.getPeerSettings", ok(answer));
        bench
    }

    fn kind(bench: &Bench, peer: PeerId) -> Option<BarKind> {
        bench.client.store.borrow().chats.get(&peer).and_then(|chat| chat.bar.kind())
    }

    #[test]
    fn the_server_is_asked_once_when_a_chat_is_opened() {
        let bench = opened(settings());
        assert_eq!(kind(&bench, PEER), Some(BarKind::Stranger));
        let about = bench.client.store.borrow().chats[&PEER].bar.about.clone().unwrap();
        assert_eq!((about.joined, about.country.as_str()), (Some((6, 2024)), "PT"));
        bench.client.open(ThreadKey::chat(PEER));
        assert!(!bench.open_calls().iter().any(|name| *name == "messages.getPeerSettings"));
    }

    #[test]
    fn a_hidden_bar_is_hidden_on_the_server_as_well() {
        let bench = opened(settings());
        bench.client.hide_bar(PEER);
        assert_eq!(kind(&bench, PEER), None);
        assert!(bench.client.store.borrow().chats[&PEER].bar.about.is_some());
        bench.answer("messages.hidePeerSettingsBar", ok(tl("boolTrue")));
    }

    #[test]
    fn a_blocked_stranger_is_reported_and_then_deleted() {
        let bench = opened(settings());
        bench.client.block_stranger(PEER, true, true);
        bench.answer("contacts.block", ok(tl("boolTrue")));
        // The chat stays until the report has arrived.
        assert!(!bench.open_calls().iter().any(|name| *name == "messages.deleteHistory"));
        bench.answer("messages.reportSpam", ok(tl("boolTrue")));
        assert!(bench.open_calls().iter().any(|name| *name == "messages.deleteHistory"));
    }

    #[test]
    fn a_report_that_fails_keeps_the_chat_and_the_bar() {
        let bench = opened(tl("peerSettings").flag("report_spam", true));
        bench.client.report_spam(PEER, true);
        bench.answer("messages.reportSpam", refused(400, "PEER_ID_INVALID"));
        assert_eq!(kind(&bench, PEER), Some(BarKind::Report));
        assert!(bench.client.store.borrow().chats.contains_key(&PEER));
    }

    #[test]
    fn a_bot_of_the_business_is_paused_and_sent_away() {
        let bench = opened(settings().arg("business_bot_id", 77i64).arg("business_bot_manage_url", "https://t.me/helper").flag("business_bot_can_reply", true));
        let helper = || bench.client.store.borrow().chats[&PEER].bar.helper.clone();
        assert_eq!(kind(&bench, PEER), Some(BarKind::Helper));
        assert!(helper().is_some_and(|helper| helper.answers && !helper.paused && helper.manage == "https://t.me/helper"));
        bench.client.pause_helper(PEER, true);
        assert!(helper().is_some_and(|helper| helper.paused));
        bench.answer("account.toggleConnectedBotPaused", refused(400, "PEER_ID_INVALID"));
        assert!(helper().is_some_and(|helper| !helper.paused));
        bench.client.dismiss_helper(PEER);
        bench.answer("account.disablePeerConnectedBot", ok(tl("boolTrue")));
        // What Telegram suggests about the person is there again.
        assert_eq!(kind(&bench, PEER), Some(BarKind::Stranger));
    }

    #[test]
    fn a_new_contact_needs_no_bar() {
        let bench = opened(settings());
        bench.client.add_contact(ADA, "Ada", "L", true);
        assert_eq!(kind(&bench, PEER), None);
        assert!(bench.open_calls().iter().any(|name| *name == "contacts.addContact"));
    }

    #[test]
    fn the_number_is_shared_only_when_that_is_pressed() {
        let bench = opened(tl("peerSettings").flag("share_contact", true));
        assert_eq!(kind(&bench, PEER), Some(BarKind::ShareNumber));
        assert!(!bench.open_calls().iter().any(|name| *name == "contacts.acceptContact"));
        bench.client.share_number(ADA);
        assert_eq!(kind(&bench, PEER), None);
        assert!(bench.open_calls().iter().any(|name| *name == "contacts.acceptContact"));
    }

    #[test]
    fn an_update_changes_the_bar() {
        let bench = opened(settings());
        let team = PeerId::channel(TEAM);
        let update = |peer: Tl, settings: Tl| {
            let update = tl("updatePeerSettings").arg("peer", peer).arg("settings", settings);
            bench.client.apply_updates(&TlValue::Object(tl("updateShort").arg("update", update).arg("date", 1).into_object()));
        };
        update(tl("peerChannel").arg("channel_id", TEAM), tl("peerSettings").flag("invite_members", true));
        assert_eq!(kind(&bench, team), Some(BarKind::Invite));
        update(tl("peerUser").arg("user_id", ADA), tl("peerSettings"));
        assert_eq!(kind(&bench, PEER), None);
    }
}
