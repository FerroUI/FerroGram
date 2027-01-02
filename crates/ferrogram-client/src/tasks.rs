//! Checklists, and who has voted in a poll.

use crate::convert::{self, objects, peer_of};
use crate::{Client, Part, SendOptions};
use ferrogram_core::*;
use ferrogram_mtproto::{call, tl, Tl, TlObject};

/// The voters that are loaded at a time.
const VOTERS: i32 = 30;
/// What Telegram takes: the tasks of a list, and the characters of its name and of a task.
pub const MOST_TASKS: usize = 30;
pub const TASK_LENGTH: usize = 100;

fn words(text: &str) -> Tl {
    tl("textWithEntities").arg("text", text).arg("entities", Vec::<Tl>::new())
}

fn task_tl(task: &Task) -> Tl {
    tl("todoItem").arg("id", task.id).arg("title", words(&task.text))
}

impl Client {
    /// Whether the user may tick off the tasks of a list, or add to it.
    pub fn can_change_tasks(&self, message: &Message, add: bool) -> bool {
        let Some(Media::Checklist(list)) = &message.media else { return false };
        // A list that was forwarded is a copy, which stays as it is.
        let free = message.outgoing || if add { list.others_add } else { list.others_finish };
        free && message.forward.is_none()
            && message.id.server_id().is_some()
            && self.store.borrow().chats.get(&message.peer).is_some_and(|chat| chat.can_send_in(message.key()))
    }

    pub fn send_checklist(&self, key: ThreadKey, list: Checklist, options: SendOptions) {
        let value = tl("todoList")
            .flag("others_can_append", list.others_add)
            .flag("others_can_complete", list.others_finish)
            .arg("title", words(&list.title))
            .arg("list", list.tasks.iter().map(task_tl).collect::<Vec<Tl>>());
        let input = tl("inputMediaTodo").arg("todo", value);
        self.send_media(key, Media::Checklist(list), input, options);
    }

    /// Ticks a task off, or opens it again.
    pub fn mark_task(&self, peer: PeerId, id: MessageId, task: i32, done: bool) {
        let me = PeerId::user(self.me());
        let before = self.mark_tasks(peer, id, &[task], done.then_some(me));
        if !self.is_live() {
            return;
        }
        let (finished, opened) = if done { (vec![task], Vec::new()) } else { (Vec::new(), vec![task]) };
        let query = call("messages.toggleTodoCompleted")
            .arg("peer", self.input_peer(peer))
            .arg("msg_id", id.server_id().unwrap_or(0))
            .arg("completed", finished)
            .arg("incompleted", opened);
        self.try_ask(query, move |client, answer| match answer {
            Ok(value) => client.apply_updates(&value),
            Err(error) => {
                client.change(Part::MESSAGES, |store| {
                    store.update_message(peer, id, |message| message.media.clone_from(&before));
                });
                client.complain(crate::explain(&error));
            }
        });
    }

    fn mark_tasks(&self, peer: PeerId, id: MessageId, tasks: &[i32], who: Option<PeerId>) -> Option<Media> {
        let before = self.message(peer, id).and_then(|message| message.media.clone());
        let now = time::now();
        self.change(Part::MESSAGES, |store| {
            store.update_message(peer, id, |message| {
                if let Some(Media::Checklist(list)) = &mut message.media {
                    tasks.iter().for_each(|&task| list.mark(task, who, now));
                }
            })
        });
        before
    }

    /// Adds tasks to the end of a list.
    pub fn add_tasks(&self, peer: PeerId, id: MessageId, texts: &[String]) {
        let Some(message) = self.message(peer, id) else { return };
        let Some(Media::Checklist(list)) = &message.media else { return };
        let first = list.tasks.iter().map(|task| task.id).max().unwrap_or(0) + 1;
        let tasks: Vec<Task> = texts
            .iter()
            .map(|text| text.trim())
            .filter(|text| !text.is_empty())
            .zip(first..)
            .map(|(text, id)| Task { id, text: text.to_string(), ..Task::default() })
            .collect();
        if tasks.is_empty() {
            return;
        }
        if self.is_live() {
            let query = call("messages.appendTodoList")
                .arg("peer", self.input_peer(peer))
                .arg("msg_id", id.server_id().unwrap_or(0))
                .arg("list", tasks.iter().map(task_tl).collect::<Vec<Tl>>());
            return self.act(query);
        }
        self.append(peer, id, &tasks);
    }

    fn append(&self, peer: PeerId, id: MessageId, tasks: &[Task]) {
        self.change(Part::MESSAGES, |store| {
            store.update_message(peer, id, |message| {
                let Some(Media::Checklist(list)) = &mut message.media else { return };
                for task in tasks {
                    if list.tasks.iter().all(|known| known.id != task.id) {
                        list.tasks.push(task.clone());
                    }
                }
            })
        });
    }

    /// A message of a chat can tell that a list has changed.
    pub(crate) fn tasks_changed(&self, object: &TlObject) {
        let Some(action) = object.obj("action") else { return };
        let list = || {
            let id = object.obj("reply_to")?.int("reply_to_msg_id")?;
            Some((peer_of(object, "peer_id")?, MessageId::server(id)))
        };
        match action.name {
            "messageActionTodoCompletions" => {
                let Some((peer, id)) = list() else { return };
                let who = match object.flag("out") {
                    true => Some(PeerId::user(self.me())),
                    false => peer_of(object, "from_id").or(Some(peer)),
                };
                let ids = |field| action.vec(field).iter().filter_map(|id| id.as_int()).collect::<Vec<i32>>();
                self.mark_tasks(peer, id, &ids("completed"), who);
                self.mark_tasks(peer, id, &ids("incompleted"), None);
            }
            "messageActionTodoAppendTasks" => {
                let Some((peer, id)) = list() else { return };
                self.append(peer, id, &objects(action, "list").map(convert::task).collect::<Vec<Task>>());
            }
            _ => {}
        }
    }

    /// Who has chosen an answer of a poll, a page at a time: the page after the one that ended
    /// with `after`.
    pub fn voters_of(
        &self,
        peer: PeerId,
        id: MessageId,
        option: &[u8],
        after: Option<String>,
        done: impl FnOnce(Vec<PeerId>, Option<String>) + 'static,
    ) {
        if !self.is_live() {
            return done(self.demo_voters(peer, id, option), None);
        }
        let query = call("messages.getPollVotes")
            .arg("peer", self.input_peer(peer))
            .arg("id", id.server_id().unwrap_or(0))
            .arg("option", option.to_vec())
            .arg("offset", after)
            .arg("limit", VOTERS);
        self.try_ask(query, move |client, answer| {
            let Ok(value) = answer else { return done(Vec::new(), None) };
            let Some(object) = value.as_obj() else { return done(Vec::new(), None) };
            client.take_people(object);
            let voters = objects(object, "votes").filter_map(|vote| peer_of(vote, "peer")).collect();
            done(voters, object.str("next_offset").filter(|next| !next.is_empty()).map(str::to_string));
        });
    }

    /// Invented voters, as many as the poll counts.
    fn demo_voters(&self, peer: PeerId, id: MessageId, option: &[u8]) -> Vec<PeerId> {
        let store = self.store.borrow();
        let Some(message) = store.message(peer, id) else { return Vec::new() };
        let (Some(Media::Poll(poll)), Some(chat)) = (&message.media, store.chats.get(&peer)) else { return Vec::new() };
        let me = PeerId::user(store.me);
        let mut people = chat.members.iter().map(|member| PeerId::user(member.user)).filter(|&who| who != me);
        for answer in &poll.options {
            let others = (answer.voters - i32::from(answer.chosen)).max(0) as usize;
            let voters: Vec<PeerId> = answer.chosen.then_some(me).into_iter().chain(people.by_ref().take(others)).collect();
            if answer.data == option {
                return voters;
            }
        }
        Vec::new()
    }
}
