//! The demo workspace: what the server would do is done here, with invented people.

use crate::host::after;
use crate::{Client, LinkState, Mode, Part, SendOptions};
use ferrogram_core::*;
use std::time::Duration;

impl Client {
    /// Opens the workspace with invented content. Nothing of it leaves the device.
    pub fn open_demo(&self) {
        self.net.shut_down();
        self.opened.borrow_mut().clear();
        self.change(Part::ALL, |store| {
            store.clear();
            demo::fill(store, time::now());
        });
        self.link.set_if_changed(LinkState::Online);
        self.mode.set_if_changed(Mode::Demo);
        self.refresh_lock();
        self.publish_unread();
    }

    pub(crate) fn later(&self, milliseconds: u64, action: impl FnOnce(&Client) + 'static) {
        let weak = std::rc::Rc::downgrade(&self.rc());
        after(Duration::from_millis(milliseconds), move || {
            // The workspace may have been left meanwhile.
            if let Some(client) = weak.upgrade().filter(|client| client.is_demo()) {
                ferroui_view::batch(|| action(&client));
            }
        });
    }

    /// Confirms a message, has it read, and answers it.
    pub(crate) fn demo_sent(&self, key: ThreadKey, message: Message, options: &SendOptions) {
        if options.schedule.is_some() {
            return;
        }
        let random = message.random_id;
        let text = message.body.text.clone();
        let quiet = options.silent;
        self.later(350, move |client| {
            let confirmed = client.change(Part::CHATS.and(Part::MESSAGES), |store| {
                let (peer, old) = store.find_pending(random)?;
                let last = old.0.div_euclid(1000) as i32;
                store.confirm_sent(random, last + 1, 0)?;
                demo::count_comment(store, key);
                Some((peer, last + 1))
            });
            let Some((peer, id)) = confirmed.filter(|_| !quiet) else { return };
            client.later(900, move |client| {
                let writes = {
                    let store = client.store.borrow();
                    let turn = client.turn.get();
                    demo::answer(&store, key, &text, turn)
                };
                client.change(Part::CHATS.and(Part::MESSAGES), |store| store.read_outbox(peer, id));
                client.later(1500, move |client| client.contents_read(None, &[id]));
                let Some((who, body, keyboard)) = writes else { return };
                client.turn.set(client.turn.get() + 1);
                client.change(Part::CHATS, |store| store.set_typing(peer, who, "typing", time::now() + 6));
                client.later(1600, move |client| client.demo_says(key, who, body, keyboard));
            });
        });
    }

    fn demo_says(&self, key: ThreadKey, who: i64, body: RichText, keyboard: Option<Keyboard>) {
        let message = {
            let store = self.store.borrow();
            let last = store.next_pending_id(key.peer).0.div_euclid(1000) as i32;
            let mut message = Message::new(MessageId::server(last + 1), key.peer, time::now());
            message.topic = key.topic;
            message.sender = Some(PeerId::user(who));
            message.sender_name = store.peer_name(PeerId::user(who));
            message.body = body;
            message.keyboard = keyboard;
            message
        };
        self.change(Part::CHATS, |store| store.set_typing(key.peer, who, "", 0));
        self.arrived(message);
        self.change(Part::MESSAGES, |store| demo::count_comment(store, key));
        self.publish_unread();
    }

    pub(crate) fn demo_button(&self, peer: PeerId, data: &[u8]) {
        let command = format!("/{}", String::from_utf8_lossy(data));
        let answer = demo::answer(&self.store.borrow(), ThreadKey::chat(peer), &command, 0);
        self.say("The bot is on it.");
        if let Some((who, body, keyboard)) = answer {
            self.later(700, move |client| client.demo_says(ThreadKey::chat(peer), who, body, keyboard));
        }
    }

    pub(crate) fn demo_service(&self, peer: PeerId, text: String) {
        let now = time::now();
        self.change(Part::CHATS.and(Part::MESSAGES), |store| {
            let last = store.next_pending_id(peer).0.div_euclid(1000) as i32;
            let mut message = Message::new(MessageId::server(last + 1), peer, now);
            message.outgoing = true;
            message.sender = Some(store.self_peer());
            message.service = Some(text);
            store.add_message(message, now);
        });
    }

    pub(crate) fn demo_group(&self, title: &str, users: &[i64], kind: ChatKind, about: &str) -> PeerId {
        let now = time::now();
        let me = self.me();
        let peer = self.change(Part::CHATS, |store| {
            let number = store.chats.keys().filter(|peer| !peer.is_user()).map(|peer| peer.bare()).max();
            let peer = PeerId::channel(number.unwrap_or(5000) + 1);
            let mut chat = Chat::new(peer, kind, title);
            chat.creator = true;
            chat.listed = true;
            chat.full_loaded = true;
            chat.about = about.trim().to_string();
            chat.members = std::iter::once((me, MemberRole::Owner))
                .chain(users.iter().map(|&user| (user, MemberRole::Member)))
                .map(|(user, role)| Member {
                    user,
                    role,
                    title: String::new(),
                    joined: now,
                    rights: if role == MemberRole::Owner { AdminRights::ALL } else { AdminRights::default() },
                })
                .collect();
            chat.member_count = chat.members.len() as i32;
            store.chats.insert(peer, chat);
            // The history of a new chat is complete, and what happens from now on belongs to it.
            store.load(ThreadKey::chat(peer), Vec::new(), LoadedPart::Latest { complete: true });
            peer
        });
        let what = if kind == ChatKind::Channel { "Channel created".into() } else { format!("You created the group “{title}”") };
        self.demo_service(peer, what);
        peer
    }
}
