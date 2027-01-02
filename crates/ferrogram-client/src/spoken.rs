//! Voice and video messages that are shown as text.

use crate::{convert, explain, Client, Part};
use ferrogram_core::{demo, Message, MessageId, PeerId, Spoken};
use ferrogram_mtproto::{call, tl, TlObject};

impl Client {
    /// A voice or video message that lies on the server. One that passes is only heard.
    pub fn can_write_out(&self, message: &Message) -> bool {
        message.id.server_id().is_some() && !message.scheduled && self.message(message.peer, message.id).is_some_and(|message| message.is_voice())
    }

    /// Shows what is said in a message, or hides it again.
    pub fn write_out(&self, peer: PeerId, id: MessageId, show: bool) {
        let known = self.store.borrow().spoken.contains_key(&(peer, id));
        if known || !show {
            return self.change(Part::TRANSLATIONS, |store| {
                if let Some(spoken) = store.spoken.get_mut(&(peer, id)) {
                    spoken.shown = show;
                }
            });
        }
        let Some(message) = self.message(peer, id).filter(|message| self.can_write_out(message)) else { return };
        let asked = Spoken { pending: true, shown: true, ..Spoken::default() };
        self.change(Part::TRANSLATIONS, |store| store.spoken.insert((peer, id), asked));
        if !self.is_live() {
            return self.demo_write_out(peer, id, message.document().map_or(0, |document| document.id));
        }
        let query = call("messages.transcribeAudio").arg("peer", self.input_peer(peer)).arg("msg_id", id.server_id().unwrap_or(0));
        self.try_ask(query, move |client, answer| {
            let value = match answer {
                Ok(value) => value,
                Err(error) => {
                    client.change(Part::TRANSLATIONS, |store| store.spoken.remove(&(peer, id)));
                    return client.complain(explain(&error));
                }
            };
            let Some(object) = value.as_obj() else { return };
            client.take_text(peer, id, object);
            // Accounts without Premium have a few for every week.
            match object.int("trial_remains_num") {
                Some(0) => client.say("This was the last voice message that is written out for free this week."),
                Some(1) => client.say("One more voice message is written out for free this week."),
                Some(left) => client.say(format!("{left} more voice messages are written out for free this week.")),
                None => {}
            }
        });
    }

    /// The text comes in parts, and a part may come before the answer to the question.
    pub(crate) fn take_spoken(&self, update: &TlObject) {
        let (Some(peer), Some(id)) = (update.obj("peer").and_then(convert::peer), update.int("msg_id")) else { return };
        self.take_text(peer, MessageId::server(id), update);
    }

    fn take_text(&self, peer: PeerId, id: MessageId, object: &TlObject) {
        let number = object.long("transcription_id").unwrap_or(0);
        let (text, pending) = (object.str("text").unwrap_or_default().trim().to_string(), object.flag("pending"));
        self.change(Part::TRANSLATIONS, |store| {
            let Some(spoken) = store.spoken.get_mut(&(peer, id)) else { return };
            let finished = spoken.id == number && !spoken.pending;
            if (spoken.id == 0 || spoken.id == number) && !finished {
                spoken.id = number;
                spoken.pending = pending;
                spoken.text = text;
            }
        });
    }

    /// Tells whether the text was right. It helps to make the next ones better.
    pub fn rate_spoken(&self, peer: PeerId, id: MessageId, good: bool) {
        let number = self.change(Part::TRANSLATIONS, |store| {
            store.spoken.get_mut(&(peer, id)).filter(|spoken| !spoken.rated).map(|spoken| {
                spoken.rated = true;
                spoken.id
            })
        });
        let Some(number) = number else { return };
        self.say("Thank you. This helps to make the texts better.");
        if self.is_live() {
            let query = call("messages.rateTranscribedAudio")
                .arg("peer", self.input_peer(peer))
                .arg("msg_id", id.server_id().unwrap_or(0))
                .arg("transcription_id", number)
                .arg("good", good);
            self.try_ask(query, |_, _| {});
        }
    }

    /// The demo writes its texts in two parts, as the server does.
    fn demo_write_out(&self, peer: PeerId, id: MessageId, document: i64) {
        let text = demo::spoken(document);
        let first: String = text.split_inclusive(' ').take(text.split(' ').count() / 2).collect();
        let parts = [(600, first, true), (1400, text.to_string(), false)];
        for (wait, text, pending) in parts {
            self.later(wait, move |client| {
                let answer = tl("messages.transcribedAudio").flag("pending", pending).arg("transcription_id", 1_i64).arg("text", text);
                client.take_text(peer, id, &answer.into_object());
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{message, ok, refused, with_ada, Bench, ADA};
    use ferrogram_mtproto::{Tl, TlValue};

    fn heard(id: i32) -> Tl {
        let voice = tl("documentAttributeAudio").flag("voice", true).arg("duration", 4);
        let document = tl("document")
            .arg("id", 77_i64)
            .arg("access_hash", 1_i64)
            .arg("file_reference", TlValue::Bytes(Vec::new().into()))
            .arg("date", 1)
            .arg("mime_type", "audio/ogg")
            .arg("size", 900_i64)
            .arg("dc_id", 2)
            .arg("attributes", vec![voice]);
        message(id, with_ada(), ADA, "").arg("media", tl("messageMediaDocument").flag("voice", true).arg("document", document))
    }

    fn answer(number: i64, text: &str, pending: bool) -> Tl {
        tl("messages.transcribedAudio").flag("pending", pending).arg("transcription_id", number).arg("text", text)
    }

    fn told(bench: &Bench, number: i64, text: &str, pending: bool) {
        let update = tl("updateTranscribedAudio").flag("pending", pending).arg("peer", with_ada()).arg("msg_id", 5).arg("transcription_id", number).arg("text", text);
        bench.client.apply_updates(&TlValue::Object(tl("updateShort").arg("update", update).arg("date", 1).into_object()));
    }

    fn start() -> (Bench, PeerId, MessageId) {
        let bench = Bench::live();
        let ada = PeerId::user(ADA);
        bench.open(ada, vec![heard(5), message(6, with_ada(), ADA, "Hello")]);
        (bench, ada, MessageId::server(5))
    }

    fn shown(bench: &Bench) -> Option<(String, bool, bool)> {
        bench.client.store.borrow().spoken.values().next().map(|spoken| (spoken.text.clone(), spoken.pending, spoken.shown))
    }

    #[test]
    fn what_was_said_comes_in_parts_and_is_asked_for_once() {
        let (bench, ada, id) = start();
        bench.client.write_out(ada, id, true);
        assert_eq!(Some((String::new(), true, true)), shown(&bench));
        bench.answer("messages.transcribeAudio", ok(answer(9, "See you", true)));
        assert_eq!(Some(("See you".into(), true, true)), shown(&bench));
        told(&bench, 8, "Something else", false);
        told(&bench, 9, "See you at the station", false);
        assert_eq!(Some(("See you at the station".into(), false, true)), shown(&bench));
        bench.client.write_out(ada, id, false);
        assert_eq!(Some(("See you at the station".into(), false, false)), shown(&bench));
        bench.client.write_out(ada, id, true);
        assert!(!bench.open_calls().iter().any(|name| *name == "messages.transcribeAudio"));
    }

    #[test]
    fn the_end_may_come_before_the_answer() {
        let (bench, ada, id) = start();
        bench.client.write_out(ada, id, true);
        told(&bench, 9, "All of it", false);
        bench.answer("messages.transcribeAudio", ok(answer(9, "", true)));
        assert_eq!(Some(("All of it".into(), false, true)), shown(&bench));
    }

    #[test]
    fn nothing_stays_when_it_is_refused_and_a_text_is_not_written_out() {
        let (bench, ada, id) = start();
        bench.client.write_out(ada, MessageId::server(6), true);
        assert_eq!(None, shown(&bench));
        bench.client.write_out(ada, id, true);
        bench.answer("messages.transcribeAudio", refused(403, "PREMIUM_ACCOUNT_REQUIRED"));
        assert_eq!(None, shown(&bench));
    }

    #[test]
    fn a_text_is_rated_once() {
        let (bench, ada, id) = start();
        bench.client.write_out(ada, id, true);
        bench.answer("messages.transcribeAudio", ok(answer(9, "See you", false)));
        bench.client.rate_spoken(ada, id, false);
        bench.client.rate_spoken(ada, id, true);
        let count = bench.open_calls().iter().filter(|name| **name == "messages.rateTranscribedAudio").count();
        assert_eq!(1, count);
    }
}
