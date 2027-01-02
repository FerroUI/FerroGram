//! Writes a whole chat down: its messages page by page, then the files that were asked for.

use crate::files::FileState;
use crate::host::after;
use crate::{explain, Client};
use ferrogram_core::export::{piece, Archive, Exported, ExportWishes, Piece};
use ferrogram_core::*;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::time::Duration;

const PAGE: i32 = 100;
const FILES_AT_ONCE: usize = 4;
/// The time between two pages, so that the server has nothing against it.
const PAUSE: Duration = Duration::from_millis(250);

#[derive(Clone, Debug, PartialEq)]
pub enum ExportStep {
    Messages { done: usize, of: usize },
    Files { done: usize, of: usize },
    Ready { name: String, archive: Blob, messages: usize, files: usize, missing: usize },
    Failed(String),
}

/// The export of a chat that is under way, or done.
#[derive(Clone, Debug, PartialEq)]
pub struct Export {
    pub peer: PeerId,
    pub step: ExportStep,
}

pub(crate) struct Job {
    peer: PeerId,
    wishes: ExportWishes,
    /// The newest first.
    messages: RefCell<Vec<Message>>,
    waiting: RefCell<VecDeque<(MessageId, Piece)>>,
    /// The files that are fetched now, and how often that was tried.
    open: RefCell<Vec<(MessageId, Piece, u32)>>,
    archive: RefCell<Archive>,
    there: RefCell<HashMap<MessageId, String>>,
    pieces: Cell<usize>,
    missing: Cell<usize>,
    done: Rc<dyn Fn()>,
}

impl Client {
    /// Whether a chat can be written down: not when its messages must not be copied.
    pub fn can_export(&self, peer: PeerId) -> bool {
        self.store.borrow().chats.get(&peer).is_some_and(|chat| !chat.protected)
    }

    /// Starts to write a chat down. `done` runs when that is over, however it went.
    pub fn start_export(&self, peer: PeerId, wishes: ExportWishes, done: Rc<dyn Fn()>) {
        let job = Rc::new(Job {
            peer,
            wishes,
            messages: RefCell::default(),
            waiting: RefCell::default(),
            open: RefCell::default(),
            archive: RefCell::new(Archive::new(time::now())),
            there: RefCell::default(),
            pieces: Cell::new(0),
            missing: Cell::new(0),
            done,
        });
        *self.export_job.borrow_mut() = Some(job.clone());
        self.export_at(&job, ExportStep::Messages { done: 0, of: 0 });
        if self.is_live() {
            return self.export_page(job);
        }
        let known = {
            let store = self.store.borrow();
            let thread = store.thread(ThreadKey::chat(peer));
            thread.map(|thread| thread.messages.values().rev().map(|message| (**message).clone()).collect()).unwrap_or_default()
        };
        self.take_export_page(&job, known);
        self.export_files(job);
    }

    /// Stops an export, or lets go of one that is done.
    pub fn stop_export(&self) {
        let job = self.export_job.borrow_mut().take();
        for (_, piece, _) in job.iter().flat_map(|job| job.open.take()) {
            self.cancel_file(&piece.file);
        }
        self.export.set(None);
    }

    fn is_exporting(&self, job: &Rc<Job>) -> bool {
        self.export_job.borrow().as_ref().is_some_and(|now| Rc::ptr_eq(now, job))
    }

    fn export_at(&self, job: &Job, step: ExportStep) {
        self.export.set_if_changed(Some(Export { peer: job.peer, step }));
    }

    /// Takes messages, the newest first. It tells whether older ones are wanted as well.
    fn take_export_page(&self, job: &Job, page: Vec<Message>) -> bool {
        let wanted = |message: &Message| message.id.server_id().is_some() && job.wishes.since.is_none_or(|since| message.date >= since);
        let all = page.len();
        let page: Vec<Message> = page.into_iter().filter(wanted).collect();
        let more = all == page.len();
        job.messages.borrow_mut().extend(page);
        more
    }

    fn export_page(&self, job: Rc<Job>) {
        let oldest = job.messages.borrow().last().and_then(|message| message.id.server_id()).unwrap_or(0);
        let query = self.history_query(ThreadKey::chat(job.peer));
        let query = query.arg("offset_id", oldest).arg("offset_date", 0).arg("add_offset", 0).arg("limit", PAGE);
        self.try_ask(query.arg("max_id", 0).arg("min_id", 0).arg("hash", 0i64), move |client, answer| {
            if !client.is_exporting(&job) {
                return;
            }
            let value = match answer {
                Ok(value) => value,
                Err(error) => return client.end_export(&job, ExportStep::Failed(explain(&error))),
            };
            let Some(object) = value.as_obj() else { return };
            let page = client.take_messages(object);
            let (last, all) = (page.is_empty(), object.int("count").unwrap_or(0) as usize);
            let more = client.take_export_page(&job, page);
            let done = job.messages.borrow().len();
            client.export_at(&job, ExportStep::Messages { done, of: all.max(done) });
            if last || !more || object.name == "messages.messages" {
                return client.export_files(job);
            }
            let client = client.rc();
            after(PAUSE, move || {
                if client.is_exporting(&job) {
                    client.export_page(job);
                }
            });
        });
    }

    fn export_files(&self, job: Rc<Job>) {
        let mut missing = 0;
        let mut wanted = |message: &Message| {
            let piece = piece(message)?;
            let taken = job.wishes.wants(&piece);
            missing += usize::from(!taken && ExportWishes { largest: i64::MAX, ..job.wishes }.wants(&piece));
            taken.then_some((message.id, piece))
        };
        let pieces: VecDeque<(MessageId, Piece)> = job.messages.borrow().iter().filter_map(&mut wanted).collect();
        job.missing.set(missing);
        job.pieces.set(pieces.len());
        job.waiting.replace(pieces);
        self.export_more(job);
    }

    /// Takes the files that have come, and asks for the next ones.
    fn export_more(&self, job: Rc<Job>) {
        if !self.is_exporting(&job) {
            return;
        }
        let miss = || job.missing.set(job.missing.get() + 1);
        let mut open = job.open.take();
        open.retain_mut(|(id, piece, tries)| match self.file(&piece.file).with_untracked(Clone::clone) {
            FileState::Ready(blob) => {
                let mut archive = job.archive.borrow_mut();
                match archive.has_room(blob.0.len()) {
                    true => {
                        archive.add(&piece.path, &blob.0);
                        job.there.borrow_mut().insert(*id, piece.path.clone());
                    }
                    false => miss(),
                }
                false
            }
            FileState::Loading { .. } => true,
            // It was let go of before it could be taken.
            FileState::Away if *tries < 3 => {
                *tries += 1;
                self.load_file(&piece.file, Some((job.peer, *id)));
                true
            }
            FileState::Away | FileState::Failed(_) => {
                miss();
                false
            }
        });
        while open.len() < FILES_AT_ONCE {
            let Some((id, piece)) = job.waiting.borrow_mut().pop_front() else { break };
            if !job.archive.borrow().has_room(piece.file.size.max(0) as usize) {
                miss();
                continue;
            }
            self.load_file(&piece.file, Some((job.peer, id)));
            open.push((id, piece, 0));
        }
        if open.is_empty() {
            return self.write_export(&job);
        }
        let left = open.len() + job.waiting.borrow().len();
        job.open.replace(open);
        self.export_at(&job, ExportStep::Files { done: job.pieces.get() - left, of: job.pieces.get() });
        let client = self.rc();
        after(Duration::from_millis(80), move || client.export_more(job));
    }

    fn write_export(&self, job: &Rc<Job>) {
        let mut messages = job.messages.take();
        messages.sort_by_key(|message| message.id);
        messages.dedup_by_key(|message| message.id);
        let there = job.there.take();
        let (title, texts) = {
            let store = self.store.borrow();
            let title = store.title(job.peer);
            let exported = Exported {
                title: &title,
                peer: job.peer,
                kind: store.chats.get(&job.peer).map_or(ChatKind::Private, |chat| chat.kind),
                messages: &messages,
                names: messages.iter().map(|message| store.sender_name(message)).collect(),
                there: &there,
            };
            let texts = exported.write(job.wishes.pages);
            (title, texts)
        };
        let mut archive = job.archive.replace(Archive::new(0));
        for (name, text) in texts {
            archive.add(&name, text.as_bytes());
        }
        let name = export::archive_name(&title, time::now());
        let step = ExportStep::Ready {
            name,
            archive: Blob(archive.finish().into()),
            messages: messages.len(),
            files: there.len(),
            missing: job.missing.get(),
        };
        self.end_export(job, step);
    }

    fn end_export(&self, job: &Rc<Job>, step: ExportStep) {
        self.export_job.borrow_mut().take();
        self.export_at(job, step);
        (job.done)();
    }

    /// Hands the archive over to be kept, and lets go of it.
    pub fn save_export(&self) {
        if let Some(Export { step: ExportStep::Ready { name, archive, .. }, .. }) = self.export.get_untracked() {
            crate::host::host().save_file(&name, "application/zip", archive.0);
        }
        self.stop_export();
    }
}
