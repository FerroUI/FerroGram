//! What is there for a short time only: photos, videos and voice messages that are opened once, or
//! for some seconds. And what the server says about contents that were opened elsewhere.
//!
//! Such a file never goes to the cache of the host. Once it is on the screen its sender is told, and
//! from then on its time runs; at the end it leaves the message and the memory. The server forgets
//! it by itself, also when the application is closed meanwhile.

use crate::files::{files_of, Origin};
use crate::host::after;
use crate::{Client, FileState, Part};
use ferrogram_core::*;
use std::time::Duration;

impl Client {
    /// Whether a file belongs to something that is not to be kept.
    pub fn is_passing(&self, origin: Origin) -> bool {
        let message = origin.and_then(|(peer, id)| self.store.borrow().message(peer, id));
        message.is_some_and(|message| matches!(message.media, Some(Media::Passing { .. })))
    }

    /// Something that passes is on the screen or to be heard, for the first time.
    pub fn opened(&self, peer: PeerId, id: MessageId) {
        let message = self.store.borrow().message(peer, id).filter(|message| !message.outgoing);
        let Some((inside, lasts)) = message.and_then(|message| message.looked_into()) else { return };
        if self.opened.borrow().contains_key(&(peer, id)) {
            return;
        }
        let ends = match lasts {
            Lasts::Once => i64::MAX,
            // A video is seen to its end.
            Lasts::Seconds(seconds) => {
                let length = inside.document().map_or(0, |document| document.duration.ceil() as i32 + 1);
                self.let_go_after(peer, id, seconds.max(length))
            }
        };
        self.opened.borrow_mut().insert((peer, id), ends);
        self.heard(peer, &[id]);
    }

    /// The seconds that something which passes is still there, once it was opened.
    pub fn time_left(&self, peer: PeerId, id: MessageId) -> Option<i64> {
        let ends = self.opened.borrow().get(&(peer, id)).copied().filter(|ends| *ends != i64::MAX)?;
        Some((ends - time::now()).max(0))
    }

    /// The user closed it. What can be opened once is gone now.
    pub fn closed(&self, peer: PeerId, id: MessageId) {
        if self.opened.borrow().get(&(peer, id)) == Some(&i64::MAX) {
            self.let_go(peer, id);
        }
    }

    /// Returns when that is.
    fn let_go_after(&self, peer: PeerId, id: MessageId, seconds: i32) -> i64 {
        let ends = time::now() + seconds.max(0) as i64;
        let weak = self.weak.clone();
        after(Duration::from_secs(seconds.max(0) as u64), move || {
            // Not in an account that was opened meanwhile.
            if let Some(client) = weak.upgrade().filter(|client| client.opened.borrow().get(&(peer, id)) == Some(&ends)) {
                client.let_go(peer, id);
            }
        });
        ends
    }

    /// Takes the media out of a message, and its files out of the memory.
    fn let_go(&self, peer: PeerId, id: MessageId) {
        self.opened.borrow_mut().remove(&(peer, id));
        let Some(message) = self.store.borrow().message(peer, id) else { return };
        let Some(Media::Passing { media, .. }) = &message.media else { return };
        let gone = media.gone();
        for file in files_of(&message) {
            self.cancel_file(&file);
            self.file(&file).set_if_changed(FileState::Away);
        }
        self.change(Part::MESSAGES.and(Part::CHATS), |store| {
            store.update_message(peer, id, |message| {
                message.media = Some(gone.clone());
                message.unheard = false;
            })
        });
    }

    /// Contents were opened: by the user on another device, or by the person they were sent to.
    pub(crate) fn contents_read(&self, channel: Option<PeerId>, ids: &[i32]) {
        let found: Vec<(PeerId, MessageRef)> = {
            let store = self.store.borrow();
            let place = |&id: &i32| {
                let id = MessageId::server(id);
                let peer = channel.or_else(|| store.holder_of(id))?;
                Some((peer, store.message(peer, id)?))
            };
            ids.iter().filter_map(place).collect()
        };
        self.change(Part::MESSAGES.and(Part::CHATS), |store| {
            for (peer, message) in found.iter().filter(|(_, message)| message.unheard) {
                store.update_message(*peer, message.id, |message| message.unheard = false);
                if message.mentioned && !message.outgoing {
                    if let Some(chat) = store.chats.get_mut(peer) {
                        chat.unread_mentions = (chat.unread_mentions - 1).max(0);
                    }
                }
            }
        });
        for (peer, message) in found {
            let Some(Media::Passing { lasts, .. }) = &message.media else { continue };
            // What is open here goes on as long as it lasts.
            if self.opened.borrow().contains_key(&(peer, message.id)) {
                continue;
            }
            match lasts {
                Lasts::Once => self.let_go(peer, message.id),
                Lasts::Seconds(seconds) => {
                    let ends = self.let_go_after(peer, message.id, *seconds);
                    self.opened.borrow_mut().insert((peer, message.id), ends);
                }
            }
        }
    }

    /// The server has looked at the page a link leads to.
    pub(crate) fn page_arrived(&self, id: i64, page: Option<WebPage>) {
        let waiting: Vec<(PeerId, MessageId)> = {
            let store = self.store.borrow();
            let all = store.threads.iter().flat_map(|(key, thread)| thread.messages.values().map(|message| (key.peer, message)));
            all.filter(|(_, message)| message.page_to_come == id).map(|(peer, message)| (peer, message.id)).collect()
        };
        if waiting.is_empty() || id == 0 {
            return;
        }
        self.change(Part::MESSAGES, |store| {
            for (peer, message) in waiting {
                store.update_message(peer, message, |message| {
                    message.page_to_come = 0;
                    if let (None, Some(page)) = (&message.media, &page) {
                        message.media = Some(Media::WebPage(page.clone()));
                    }
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{message, with_ada, Bench, ADA, ME};
    use crate::SendOptions;
    use ferrogram_mtproto::{tl, Tl, TlValue};

    const PEER: PeerId = PeerId::user(ADA);

    fn photo() -> Tl {
        let size = tl("photoSize").arg("type", "x").arg("w", 640).arg("h", 480).arg("size", 4);
        tl("photo").arg("id", 77i64).arg("access_hash", 1i64).arg("file_reference", vec![1u8]).arg("date", 1).arg("sizes", vec![size]).arg("dc_id", 2)
    }

    fn with_photo(id: i32, from: i64, seconds: i32) -> Tl {
        let media = tl("messageMediaPhoto").arg("photo", photo()).arg("ttl_seconds", seconds);
        message(id, with_ada(), from, "").flag("media_unread", true).arg("media", media)
    }

    fn update(update: Tl) -> TlValue {
        TlValue::Object(tl("updateShort").arg("update", update).arg("date", 1).into_object())
    }

    fn media(bench: &Bench, id: i32) -> Option<Media> {
        bench.client.store.borrow().message(PEER, MessageId::server(id)).and_then(|message| message.media.clone())
    }

    #[test]
    fn what_can_be_opened_once_is_gone_after_it_was_closed() {
        let bench = Bench::live();
        bench.open(PEER, vec![with_photo(6, ADA, i32::MAX)]);
        let id = MessageId::server(6);
        assert!(matches!(media(&bench, 6), Some(Media::Passing { lasts: Lasts::Once, .. })));
        assert!(bench.client.is_passing(Some((PEER, id))));
        // Closing what was never on the screen takes nothing away.
        bench.client.closed(PEER, id);
        assert!(bench.client.is_passing(Some((PEER, id))));
        bench.client.opened(PEER, id);
        bench.client.opened(PEER, id);
        assert_eq!(1, bench.open_calls().iter().filter(|call| **call == "messages.readMessageContents").count());
        assert_eq!(None, bench.client.time_left(PEER, id));
        bench.client.closed(PEER, id);
        assert_eq!(Some(Media::Gone("Photo has expired".into())), media(&bench, 6));
        assert!(!bench.client.is_passing(Some((PEER, id))));
    }

    #[test]
    fn what_is_there_for_some_seconds_goes_by_itself() {
        let bench = Bench::live();
        bench.open(PEER, vec![with_photo(6, ADA, 10)]);
        let id = MessageId::server(6);
        bench.run_timers();
        assert!(bench.client.is_passing(Some((PEER, id))));
        bench.client.opened(PEER, id);
        assert!(bench.client.time_left(PEER, id).is_some_and(|left| (9..=10).contains(&left)));
        bench.client.closed(PEER, id);
        assert!(bench.client.is_passing(Some((PEER, id))));
        bench.run_timers();
        assert!(matches!(media(&bench, 6), Some(Media::Gone(_))));
    }

    #[test]
    fn it_is_gone_here_when_it_was_opened_elsewhere() {
        let bench = Bench::live();
        bench.open(PEER, vec![with_photo(6, ADA, i32::MAX), with_photo(7, ME, i32::MAX), message(8, with_ada(), ADA, "Hi")]);
        // The own one cannot be opened here.
        bench.client.opened(PEER, MessageId::server(7));
        assert!(!bench.open_calls().contains(&"messages.readMessageContents"));
        let read = tl("updateReadMessagesContents").arg("messages", vec![6, 7, 8]).arg("pts", 11).arg("pts_count", 1).arg("date", 1);
        bench.client.apply_updates(&update(read));
        assert!(matches!(media(&bench, 6), Some(Media::Gone(_))));
        assert!(matches!(media(&bench, 7), Some(Media::Gone(_))));
        assert_eq!(None, media(&bench, 8));
    }

    #[test]
    fn what_the_server_has_forgotten_says_so() {
        let bench = Bench::live();
        let media_of = |seconds: i32| tl("messageMediaPhoto").arg("ttl_seconds", seconds);
        bench.open(PEER, vec![message(6, with_ada(), ADA, "").arg("media", media_of(10))]);
        assert_eq!(Some(Media::Gone("Photo has expired".into())), media(&bench, 6));
    }

    #[test]
    fn a_photo_is_sent_for_a_while_and_alone() {
        let bench = Bench::live();
        let key = bench.open(PEER, vec![]);
        let file = |name: &str| crate::host::PickedFile {
            name: name.into(),
            mime: "image/png".into(),
            bytes: vec![1u8; 10].into(),
            width: 8,
            height: 8,
            duration: 0.0,
        };
        let options = SendOptions { lasts: Some(Lasts::Seconds(10)), ..SendOptions::default() };
        bench.client.send_files(key, vec![file("a.png"), file("b.png")], "", false, options);
        let store = bench.client.store.borrow();
        let sent: Vec<MessageRef> = store.thread(key).unwrap().messages.values().cloned().collect();
        assert_eq!(2, sent.len());
        for message in &sent {
            assert!(matches!(message.media, Some(Media::Passing { lasts: Lasts::Seconds(10), .. })), "{:?}", message.media);
            assert_eq!(None, message.album);
        }
    }

    #[test]
    fn a_page_that_comes_later_is_put_below_its_link() {
        let bench = Bench::live();
        let pending = tl("messageMediaWebPage").arg("webpage", tl("webPagePending").arg("id", 5i64).arg("date", 1));
        bench.open(PEER, vec![message(6, with_ada(), ADA, "https://ferroui.com").arg("media", pending)]);
        assert_eq!(None, media(&bench, 6));
        let page = tl("webPage").arg("id", 5i64).arg("url", "https://ferroui.com").arg("display_url", "ferroui.com").arg("hash", 0).arg("title", "FerroUI");
        bench.client.apply_updates(&update(tl("updateWebPage").arg("webpage", page).arg("pts", 11).arg("pts_count", 1)));
        assert!(matches!(media(&bench, 6), Some(Media::WebPage(page)) if page.title == "FerroUI"));
    }

    #[test]
    fn a_history_that_was_cleared_elsewhere_is_shorter_here() {
        let bench = Bench::live();
        let team = PeerId::channel(crate::tests::TEAM);
        let posts = (5..=7).map(|id| message(id, crate::tests::in_team(), ADA, "post")).collect();
        let key = bench.open(team, posts);
        bench.client.apply_updates(&update(tl("updateChannelAvailableMessages").arg("channel_id", crate::tests::TEAM).arg("available_min_id", 6)));
        let store = bench.client.store.borrow();
        assert_eq!(vec![MessageId::server(7)], store.thread(key).unwrap().messages.keys().copied().collect::<Vec<_>>());
    }

    #[test]
    fn nothing_opens_in_the_time_of_another_account() {
        let bench = Bench::live();
        bench.open(PEER, vec![with_photo(6, ADA, 10)]);
        bench.client.opened(PEER, MessageId::server(6));
        bench.client.open_demo();
        assert_eq!(None, bench.client.time_left(PEER, MessageId::server(6)));
        bench.run_timers();
    }
}
