//! What the user chooses in a notification: to open it, to answer, to mark it as read, to have
//! some peace. That works also when the click starts the application.

use super::show::{ANSWER, APP};
use super::Target;
use crate::{Client, Mode, SendOptions};
use ferrogram_core::*;
use ferroui_base::platform::notifications::{AppNotificationActivatedEventArgs, AppNotificationManager};

/// The demo workspace, where others have the number of their account.
pub(super) const DEMO: i64 = -1;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Choice {
    Open,
    Read,
    Mute,
    Answer(String),
}

/// What was chosen, and where.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Activation {
    account: i64,
    target: Target,
    choice: Choice,
}

/// Whether something can be done now.
#[derive(Debug, PartialEq)]
enum Ready {
    Yes,
    /// The account or its chats are not here yet.
    Later,
    Never,
}

impl Activation {
    pub fn new(account: i64, target: Target) -> Self {
        Self { account, target, choice: Choice::Open }
    }

    /// The arguments of a notification or of one of its buttons.
    pub fn arguments(&self, what: &str) -> Vec<(&'static str, String)> {
        let mut out = vec![("do", what.to_string()), ("account", self.account.to_string())];
        match self.target {
            Target::Message(key, id) => {
                out.push(("chat", key.peer.0.to_string()));
                out.extend(key.topic.map(|topic| ("topic", topic.to_string())));
                out.push(("message", id.0.to_string()));
            }
            Target::Stories(peer) => out.push(("stories", peer.0.to_string())),
        }
        out
    }

    /// Reads them again. An answer without words only opens the chat.
    pub fn read(arguments: &[(String, String)], answer: Option<&str>) -> Option<Self> {
        let word = |name: &str| arguments.iter().find(|(known, _)| known == name).map(|(_, value)| value.as_str());
        let number = |name| word(name).and_then(|value| value.parse::<i64>().ok());
        let target = match number("stories") {
            Some(peer) => Target::Stories(PeerId(peer)),
            None => {
                let topic = number("topic").and_then(|topic| i32::try_from(topic).ok());
                Target::Message(ThreadKey { peer: PeerId(number("chat")?), topic }, MessageId(number("message")?))
            }
        };
        let choice = match word("do")? {
            "open" => Choice::Open,
            "read" => Choice::Read,
            "mute" => Choice::Mute,
            "answer" => match answer.map(str::trim).filter(|text| !text.is_empty()) {
                Some(text) => Choice::Answer(text.to_string()),
                None => Choice::Open,
            },
            _ => return None,
        };
        Some(Self { account: number("account")?, target, choice })
    }
}

impl Client {
    /// Follows the clicks on notifications, also on the one that started the application.
    pub(crate) fn start_notifications(&self) {
        let weak = self.weak.clone();
        let invoked = AppNotificationManager.notification_invoked(move |args| {
            if let Some(client) = weak.upgrade() {
                ferroui_view::batch(|| client.notification_used(args));
            }
        });
        *self.notifier.invoked.borrow_mut() = Some(invoked);
        // Where there are none, nothing is registered and the settings say so.
        let _ = AppNotificationManager.register_with(APP, None);
        self.refresh_permission();
        // What was counted before had no icon to go to.
        self.notifier.badge.set(None);
        self.publish_unread();
    }

    fn notification_used(&self, args: &AppNotificationActivatedEventArgs) {
        let answer = args.user_input().get(ANSWER).map(String::as_str);
        if let Some(activation) = Activation::read(&args.arguments(), answer) {
            *self.notifier.chosen.borrow_mut() = Some(activation);
            self.use_chosen();
        }
    }

    /// The account whose notifications are shown.
    pub(super) fn account(&self) -> i64 {
        if self.is_demo() { DEMO } else { self.me() }
    }

    fn is_ready(&self, activation: &Activation) -> Ready {
        if self.notifier.opener.borrow().is_none() {
            return Ready::Later;
        }
        if activation.account != self.account() {
            let slot = self.accounts.with_untracked(|accounts| accounts.list.iter().find(|known| known.id == activation.account).map(|known| known.slot));
            match slot {
                // That account is opened first.
                Some(slot) if slot != self.net.slot() => self.switch_account(slot),
                Some(_) => {}
                None if activation.account == DEMO && self.mode.get_untracked() == Mode::Login => self.open_demo(),
                None => return Ready::Never,
            }
            if activation.account != self.account() {
                return Ready::Later;
            }
        }
        let peer = match activation.target {
            Target::Message(key, _) => key.peer,
            Target::Stories(peer) => return if self.store.borrow().stories.iter().any(|known| known.peer == peer) { Ready::Yes } else { Ready::Later },
        };
        let store = self.store.borrow();
        match store.chats.get(&peer) {
            Some(chat) if chat.listed => Ready::Yes,
            _ if store.list_complete => Ready::Never,
            _ => Ready::Later,
        }
    }

    /// Does what the user chose, as soon as it can be done.
    pub(crate) fn use_chosen(&self) {
        let Some(activation) = self.notifier.chosen.take() else { return };
        match self.is_ready(&activation) {
            Ready::Yes => self.act_on(activation),
            Ready::Later => *self.notifier.chosen.borrow_mut() = Some(activation),
            Ready::Never => {}
        }
    }

    fn act_on(&self, Activation { target, choice, .. }: Activation) {
        let Target::Message(key, id) = target else { return self.open_target(target) };
        match choice {
            Choice::Open => self.open_target(target),
            Choice::Read => self.read_up_to(key, id),
            Choice::Mute => self.mute_at(NotifyPlace::of(key), time::now() + 3600),
            Choice::Answer(text) => {
                // In a group it is clear only this way what is answered.
                let reply_to = (!key.peer.is_user()).then_some(id);
                self.read_up_to(key, id);
                self.send_text(key, &text, SendOptions { reply_to, ..SendOptions::default() });
            }
        }
        self.take_down(super::Subject::Thread(key));
    }
}
