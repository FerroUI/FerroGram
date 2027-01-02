//! A chat that is chosen for something: words to share, an app to open, a bot to add.

use crate::common::*;
use crate::dialogs::{close, Sheet};
use crate::people::{PeerAction, PeerRow};
use ferrogram_client::BotGuest;
use ferrogram_controls::reading::room;
use ferrogram_core::AdminRights;

/// What a chat is chosen for.
#[derive(Clone)]
pub struct Choice {
    title: String,
    empty: String,
    /// Which chats it can be.
    may: Rc<dyn Fn(&Store, PeerId) -> bool>,
    then: Rc<dyn Fn(PeerId)>,
}

impl PartialEq for Choice {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.then, &other.then)
    }
}

/// Lets the user choose one of the chats that `may` be it.
pub fn choose(title: impl Into<String>, empty: &str, may: impl Fn(&Store, PeerId) -> bool + 'static, then: impl Fn(PeerId) + 'static) {
    ui().show(Dialog::Choose(Choice { title: title.into(), empty: empty.into(), may: Rc::new(may), then: Rc::new(then) }));
}

/// Whether the user can write in a chat.
pub fn can_write(store: &Store, peer: PeerId) -> bool {
    store.chats.get(&peer).is_none_or(|chat| chat.can_send() && !chat.left)
}

#[component(rerender)]
pub fn ChooseDialog(choice: Choice) -> Element {
    let query = use_signal(String::new);
    let now = client().minute.get();
    let found = query.get();
    let list: Vec<PeerId> = client().read(Part::CHATS, |store| match found.trim().is_empty() {
        true => store.chat_list(0, now).into_iter().filter(|peer| (choice.may)(store, *peer)).collect(),
        false => store.search_peers(&found).into_iter().filter(|peer| (choice.may)(store, *peer)).take(60).collect(),
    });
    let (count, empty) = (list.len(), list.is_empty());
    let (title, nothing, then) = (choice.title, choice.empty, choice.then);
    let row = RowMaker(Rc::new(move |index| {
        let then = then.clone();
        let press = PeerAction(Rc::new(move |peer| {
            close();
            then(peer);
        }));
        (Key::from(list[index].0), rsx! { Border { padding: (10.0, 1.0), PeerRow { peer: list[index], press } } })
    }));
    rsx! {
        Sheet {
            title,
            full: true,
            Grid {
                row_definitions: "Auto,*",
                height: 430.0,
                Decorator { margin: (16.0, 0.0, 16.0, 8.0), SearchField { value: query, hint: "Search chats", focus: !ui().is_phone() } }
                Decorator {
                    Grid.row: 1,
                    if empty {
                        Empty { icon: icons::SEARCH, title: nothing }
                    } else {
                        Rows { count, row_height: room(56.0, &[Font::BODY, Font::CAPTION]), row }
                    }
                }
            }
        }
    }
}

/// Puts words into the input of a chat that is chosen. The user sends them.
pub fn share(words: String) {
    choose("Share with", "No chat with this name", can_write, move |peer| {
        ui().open_peer(peer);
        ui().put_words(ThreadKey::chat(peer), &words);
    });
}

pub fn send_game(bot: PeerId, name: String) {
    let title = client().chat_title(bot);
    choose("Play in", "No chat with this name", can_write, move |peer| {
        let (name, chat) = (name.clone(), client().chat_title(peer));
        ui().ask_first("Send the game", &format!("The game \u{201c}{name}\u{201d} of {title} is sent to {chat}."), "Send", None, move |_| {
            ui().open_peer(peer);
            client().send_game(ThreadKey::chat(peer), bot.bare(), &name);
        });
    });
}

/// What an administrator with these rights may do, in words.
fn abilities(rights: AdminRights, channel: bool) -> Vec<&'static str> {
    let all = [
        (rights.change_info, if channel { "change the channel info" } else { "change the group info" }),
        (rights.post_messages && channel, "post messages"),
        (rights.edit_messages && channel, "edit messages of others"),
        (rights.delete_messages, "delete messages of others"),
        (rights.ban_users && !channel, "ban members"),
        (rights.invite_users, "add members"),
        (rights.pin_messages && !channel, "pin messages"),
        (rights.manage_topics && !channel, "manage topics"),
        (rights.manage_call, "manage calls"),
        (rights.add_admins, "add new administrators"),
    ];
    all.into_iter().filter(|(on, _)| *on).map(|(_, text)| text).collect()
}

fn and_list(words: &[&str]) -> String {
    match words {
        [] => String::new(),
        [one] => one.to_string(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// Lets a bot into a group or a channel that is chosen, once the user has seen what it may do there.
pub fn add_bot(guest: BotGuest) {
    let (channel, wants) = (guest.channel, guest.rights.is_some());
    let appoints = |chat: &Chat| chat.creator || chat.admin.is_some_and(|rights| rights.add_admins);
    let may = move |store: &Store, peer: PeerId| {
        let Some(chat) = store.chats.get(&peer).filter(|chat| !chat.left) else { return false };
        match channel {
            true => chat.is_broadcast() && appoints(chat),
            false => chat.is_group() && (chat.can_invite() || wants && appoints(chat)),
        }
    };
    let title = client().chat_title(guest.bot);
    let (heading, empty) = match channel {
        true => (format!("Add {title} to a channel"), "No channel where you may do this"),
        false => (format!("Add {title} to a group"), "No group where you may do this"),
    };
    choose(heading, empty, may, move |peer| {
        let chat = client().chat_title(peer);
        let appoints = client().store.borrow().chats.get(&peer).is_some_and(appoints);
        // Without the right to appoint administrators it comes as a member.
        let guest = BotGuest { rights: guest.rights.filter(|_| appoints), ..guest.clone() };
        let text = match guest.rights.map(|rights| abilities(rights, channel)) {
            None => format!("{title} can write in {chat}, and may read what is written there."),
            Some(may) if may.is_empty() => format!("{title} becomes an administrator of {chat}, without any further rights."),
            Some(may) => format!("{title} becomes an administrator of {chat}. It may {}.", and_list(&may)),
        };
        ui().ask_first(&format!("Add {title}?"), &text, "Add", None, move |_| {
            client().bring_bot(&guest, peer);
            ui().open_peer(peer);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_bot_may_do_is_said_in_words() {
        let rights = AdminRights { post_messages: true, ban_users: true, delete_messages: true, pin_messages: true, ..AdminRights::default() };
        assert_eq!("delete messages of others, ban members and pin messages", and_list(&abilities(rights, false)));
        assert_eq!("post messages and delete messages of others", and_list(&abilities(rights, true)));
        assert!(abilities(AdminRights::default(), true).is_empty());
    }
}
