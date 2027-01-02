//! Files: what is downloaded, where it is kept and what is sent.
//!
//! Every file has one signal with its state, so all places that show a picture follow the same
//! download. What was downloaded is kept in memory up to a limit and in the cache of the host.

use crate::host::host;
use crate::{explain, Client};
use ferrogram_core::{Blob, FileRef, FileSource, Media, Message, MessageId, PeerId};
use ferrogram_mtproto::{call, random_i64, tl, Tl, TlValue};
use ferroui_view::{signal, Owner, Signal};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

/// A part of a download or an upload.
const PART: i64 = 512 * 1024;
/// How many files and how many parts of one file are under way at once.
const FILES_AT_ONCE: usize = 6;
const PARTS_AT_ONCE: usize = 4;
const KEPT_IN_MEMORY: usize = 192 * 1024 * 1024;
/// The largest file that goes to the cache of the host.
const LARGEST_CACHED: usize = 32 * 1024 * 1024;
/// The largest file an account without a subscription may send.
pub(crate) const LARGEST_UPLOAD: usize = 2000 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum FileState {
    /// Not here, and nobody asked for it yet.
    Away,
    Loading { done: i64, total: i64 },
    Ready(Blob),
    Failed(Rc<str>),
}

impl FileState {
    pub fn blob(&self) -> Option<&Blob> {
        match self {
            FileState::Ready(blob) => Some(blob),
            _ => None,
        }
    }

    /// How far a download is, from 0 to 1.
    pub fn progress(&self) -> Option<f64> {
        match self {
            FileState::Loading { done, total } if *total > 0 => Some((*done as f64 / *total as f64).clamp(0.0, 1.0)),
            FileState::Loading { .. } => Some(0.0),
            _ => None,
        }
    }
}

/// The message a file belongs to, which renews its reference when that has expired.
pub type Origin = Option<(PeerId, MessageId)>;

struct Entry {
    state: Signal<FileState>,
    used: u64,
}

struct Job {
    file: FileRef,
    origin: Origin,
    parts: RefCell<HashMap<i64, Vec<u8>>>,
    next: Cell<i64>,
    open: Cell<usize>,
    /// The end of the file, once it is known.
    end: Cell<Option<i64>>,
    renewed: Cell<bool>,
    dc: Cell<i32>,
}

pub struct Files {
    pub(crate) owner: Owner,
    entries: RefCell<HashMap<Rc<str>, Entry>>,
    clock: Cell<u64>,
    waiting: RefCell<VecDeque<Rc<Job>>>,
    running: RefCell<HashMap<Rc<str>, Rc<Job>>>,
}

impl Files {
    pub(crate) fn new(owner: Owner) -> Self {
        Self {
            owner,
            entries: RefCell::default(),
            clock: Cell::new(0),
            waiting: RefCell::default(),
            running: RefCell::default(),
        }
    }

    fn state(&self, key: &Rc<str>, first: impl FnOnce() -> FileState) -> Signal<FileState> {
        self.clock.set(self.clock.get() + 1);
        let used = self.clock.get();
        if let Some(entry) = self.entries.borrow_mut().get_mut(key) {
            entry.used = used;
            return entry.state;
        }
        let state = self.owner.with(|| signal(first()));
        self.entries.borrow_mut().insert(key.clone(), Entry { state, used });
        state
    }

    /// How many bytes and how many files are in memory.
    pub fn size(&self) -> (usize, usize) {
        let entries = self.entries.borrow();
        let sizes = entries.values().filter_map(|entry| entry.state.with_untracked(|state| state.blob().map(|blob| blob.0.len())));
        sizes.fold((0, 0), |(bytes, files), size| (bytes + size, files + 1))
    }

    pub(crate) fn clear(&self) {
        self.waiting.borrow_mut().clear();
        self.running.borrow_mut().clear();
        for entry in self.entries.borrow().values() {
            entry.state.set_if_changed(FileState::Away);
        }
    }

    /// Gives a file that is here a second name.
    pub(crate) fn also_known_as(&self, key: &Rc<str>, blob: Blob) {
        self.state(key, || FileState::Ready(blob.clone())).set_if_changed(FileState::Ready(blob));
    }

    /// Lets go of what was not used for the longest time when there is too much.
    fn make_room(&self) {
        let mut ready: Vec<(u64, usize, Signal<FileState>)> = self
            .entries
            .borrow()
            .values()
            .filter_map(|entry| {
                let size = entry.state.with_untracked(|state| state.blob().map(|blob| blob.0.len()))?;
                Some((entry.used, size, entry.state))
            })
            .collect();
        let mut total: usize = ready.iter().map(|(_, size, _)| size).sum();
        if total <= KEPT_IN_MEMORY {
            return;
        }
        ready.sort_by_key(|(used, _, _)| *used);
        let last = ready.len().saturating_sub(1);
        for (_, size, state) in ready.drain(..last) {
            if total <= KEPT_IN_MEMORY {
                break;
            }
            total -= size;
            state.set(FileState::Away);
        }
    }

    pub fn memory_used(&self) -> usize {
        self.entries
            .borrow()
            .values()
            .map(|entry| entry.state.with_untracked(|state| state.blob().map_or(0, |blob| blob.0.len())))
            .sum()
    }
}

impl Client {
    /// The state of a file.
    pub fn file(&self, file: &FileRef) -> Signal<FileState> {
        self.files.state(&file.key, || match file.bytes() {
            Some(blob) => FileState::Ready(blob.clone()),
            None => FileState::Away,
        })
    }

    /// Downloads a file unless it is here or on its way.
    pub fn load_file(&self, file: &FileRef, origin: Origin) {
        let state = self.file(file);
        if state.with_untracked(|state| matches!(state, FileState::Loading { .. } | FileState::Ready(_))) {
            return;
        }
        if let FileSource::Memory(blob) = &file.source {
            state.set(FileState::Ready(blob.clone()));
            return;
        }
        state.set(FileState::Loading { done: 0, total: file.size });
        if let FileSource::Url(url) = &file.source {
            let client = self.rc();
            let file = file.clone();
            host().fetch(
                &url.clone(),
                Box::new(move |answer| match answer {
                    Ok(bytes) => client.file_ready(&file, bytes, false),
                    Err(error) => client.file(&file).set(FileState::Failed(error.into())),
                }),
            );
            return;
        }
        let client = self.rc();
        let file = file.clone();
        let key = file.key.clone();
        host().cache_get(
            &key,
            Box::new(move |found| {
                if !client.file(&file).with_untracked(|state| matches!(state, FileState::Loading { .. })) {
                    return;
                }
                match found.filter(|bytes| !bytes.is_empty()) {
                    Some(bytes) => client.file_ready(&file, bytes, false),
                    None if client.is_live() => client.queue_file(file, origin),
                    None => client.file(&file).set(FileState::Failed("The file is not available here.".into())),
                }
            }),
        );
    }

    fn file_ready(&self, file: &FileRef, bytes: Vec<u8>, keep: bool) {
        let bytes: Rc<[u8]> = bytes.into();
        if keep && bytes.len() <= LARGEST_CACHED {
            host().cache_put(&file.key, bytes.clone());
        }
        self.file(file).set(FileState::Ready(Blob(bytes)));
        self.files.make_room();
    }

    fn queue_file(&self, file: FileRef, origin: Origin) {
        let job = Rc::new(Job {
            dc: Cell::new(file.dc),
            file,
            origin,
            parts: RefCell::default(),
            next: Cell::new(0),
            open: Cell::new(0),
            end: Cell::new(None),
            renewed: Cell::new(false),
        });
        // What is asked for last is what the user looks at now.
        self.files.waiting.borrow_mut().push_front(job);
        self.next_files();
    }

    fn next_files(&self) {
        while self.files.running.borrow().len() < FILES_AT_ONCE {
            let Some(job) = self.files.waiting.borrow_mut().pop_front() else { return };
            self.files.running.borrow_mut().insert(job.file.key.clone(), job.clone());
            self.more_parts(&job);
        }
    }

    /// Stops a download.
    pub fn cancel_file(&self, file: &FileRef) {
        self.files.waiting.borrow_mut().retain(|job| job.file.key != file.key);
        self.files.running.borrow_mut().remove(&file.key);
        let state = self.file(file);
        if state.with_untracked(|state| matches!(state, FileState::Loading { .. })) {
            state.set(FileState::Away);
        }
        self.next_files();
    }

    fn is_running(&self, job: &Rc<Job>) -> bool {
        self.files.running.borrow().get(&job.file.key).is_some_and(|running| Rc::ptr_eq(running, job))
    }

    fn more_parts(&self, job: &Rc<Job>) {
        // Photos do not say their exact size in every case, so the end is the first short part.
        let known = job.file.size;
        while job.open.get() < PARTS_AT_ONCE && job.end.get().is_none_or(|end| job.next.get() < end) {
            let offset = job.next.get();
            if known > 0 && offset >= known || known <= 0 && job.open.get() > 0 {
                break;
            }
            job.next.set(offset + PART);
            job.open.set(job.open.get() + 1);
            self.load_part(job, offset);
        }
    }

    fn load_part(&self, job: &Rc<Job>, offset: i64) {
        let Some(location) = self.file_location(&job.file.source) else {
            return self.file_failed(job, "The file is not available.");
        };
        let query = call("upload.getFile").arg("location", location).arg("offset", offset).arg("limit", PART as i32);
        let client = self.rc();
        let job = job.clone();
        self.net.call_on(job.dc.get(), query, move |answer| {
            ferroui_view::batch(|| client.part_answer(&job, offset, answer));
        });
    }

    fn part_answer(&self, job: &Rc<Job>, offset: i64, answer: crate::net::Answer) {
        if !self.is_running(job) {
            return;
        }
        job.open.set(job.open.get() - 1);
        let bytes = match answer {
            Ok(value) => value.as_obj().and_then(|object| object.bytes("bytes")).map(<[u8]>::to_vec),
            Err(error) => {
                if let Some(dc) = error.migrate_dc().filter(|&dc| dc != job.dc.get()) {
                    job.dc.set(dc);
                    job.open.set(job.open.get() + 1);
                    return self.load_part(job, offset);
                }
                if error.message.starts_with("FILE_REFERENCE_") && !job.renewed.replace(true) {
                    return self.renew_reference(job);
                }
                if error.message.starts_with("FILE_REFERENCE_") {
                    return;
                }
                return self.file_failed(job, &explain(&error));
            }
        };
        let Some(bytes) = bytes else { return self.file_failed(job, "Telegram sent no data.") };
        if (bytes.len() as i64) < PART {
            let end = offset + bytes.len() as i64;
            job.end.set(Some(job.end.get().map_or(end, |known| known.min(end))));
        }
        job.parts.borrow_mut().insert(offset, bytes);
        let done: i64 = job.parts.borrow().values().map(|part| part.len() as i64).sum();
        let all = if job.file.size > 0 { done >= job.file.size } else { false };
        if (job.end.get().is_some() || all) && job.open.get() == 0 {
            let parts = std::mem::take(&mut *job.parts.borrow_mut());
            let mut offsets: Vec<i64> = parts.keys().copied().collect();
            offsets.sort_unstable();
            let mut bytes = Vec::with_capacity(done as usize);
            for offset in offsets {
                bytes.extend_from_slice(&parts[&offset]);
            }
            self.files.running.borrow_mut().remove(&job.file.key);
            if bytes.is_empty() {
                self.file(&job.file).set(FileState::Failed("The file is empty.".into()));
            } else {
                self.file_ready(&job.file, bytes, !self.is_passing(job.origin));
            }
            self.next_files();
            return;
        }
        self.file(&job.file).set(FileState::Loading { done, total: job.file.size.max(done) });
        self.more_parts(job);
    }

    fn file_failed(&self, job: &Rc<Job>, error: &str) {
        self.files.running.borrow_mut().remove(&job.file.key);
        self.file(&job.file).set(FileState::Failed(error.into()));
        self.next_files();
    }

    /// Loads the message of a file again: the server renews the reference of the file with it.
    fn renew_reference(&self, job: &Rc<Job>) {
        let (client, old) = (self.rc(), job.clone());
        let go_on = move |file: Option<FileRef>| match file {
            Some(file) if client.is_running(&old) => {
                let fresh = Rc::new(Job {
                    dc: Cell::new(file.dc),
                    file,
                    origin: old.origin,
                    parts: RefCell::default(),
                    next: Cell::new(0),
                    open: Cell::new(0),
                    end: Cell::new(None),
                    renewed: Cell::new(true),
                });
                client.files.running.borrow_mut().insert(fresh.file.key.clone(), fresh.clone());
                client.more_parts(&fresh);
            }
            _ => client.file_failed(&old, "The file is no longer available."),
        };
        let key = job.file.key.clone();
        match job.origin {
            Some((peer, message)) => self.fetch_messages(peer, vec![message], move |messages| {
                go_on(messages.iter().find_map(|message| file_of(message, &key)));
            }),
            None if self.renew_article_file(&key, go_on) => {}
            None => self.file_failed(job, "The file has expired. Open its chat again."),
        }
    }

    fn file_location(&self, source: &FileSource) -> Option<Tl> {
        Some(match source {
            FileSource::Photo { id, access_hash, reference, size } => tl("inputPhotoFileLocation")
                .arg("id", *id)
                .arg("access_hash", *access_hash)
                .arg("file_reference", reference.to_vec())
                .arg("thumb_size", size),
            FileSource::Document { id, access_hash, reference, thumb } => tl("inputDocumentFileLocation")
                .arg("id", *id)
                .arg("access_hash", *access_hash)
                .arg("file_reference", reference.to_vec())
                .arg("thumb_size", thumb),
            FileSource::PeerPhoto { peer, photo_id, big } => tl("inputPeerPhotoFileLocation")
                .flag("big", *big)
                .arg("peer", self.input_peer(*peer))
                .arg("photo_id", *photo_id),
            FileSource::Memory(_) | FileSource::Url(_) => return None,
        })
    }

    // ---- Sending ----------------------------------------------------------------------------

    /// Uploads bytes and hands over what a message names them by. The state under `key` shows how
    /// far it is; a cancelled upload never answers.
    pub(crate) fn upload(
        &self,
        key: Rc<str>,
        bytes: Rc<[u8]>,
        name: String,
        done: impl FnOnce(&Client, Result<Tl, String>) + 'static,
    ) {
        if bytes.is_empty() || bytes.len() > LARGEST_UPLOAD {
            let error = if bytes.is_empty() { "The file is empty." } else { "The file is larger than 2 GB." };
            return done(self, Err(error.into()));
        }
        let upload = Rc::new(Upload {
            key: key.clone(),
            id: random_i64(),
            parts: bytes.len().div_ceil(PART as usize) as i32,
            big: bytes.len() > 10 * 1024 * 1024,
            bytes,
            name,
            next: Cell::new(0),
            finished: Cell::new(0),
            done: RefCell::new(Some(Box::new(done))),
        });
        let total = upload.bytes.len() as i64;
        self.upload_state(&key).set(FileState::Loading { done: 0, total });
        for _ in 0..PARTS_AT_ONCE {
            self.upload_part(&upload);
        }
    }

    /// The state of an upload, by the number the message was sent with.
    pub fn upload_state(&self, key: &Rc<str>) -> Signal<FileState> {
        self.files.state(key, || FileState::Away)
    }

    fn upload_part(&self, upload: &Rc<Upload>) {
        let part = upload.next.get();
        if part >= upload.parts {
            return;
        }
        upload.next.set(part + 1);
        let start = part as usize * PART as usize;
        let bytes = upload.bytes[start..(start + PART as usize).min(upload.bytes.len())].to_vec();
        let query = if upload.big {
            call("upload.saveBigFilePart")
                .arg("file_id", upload.id)
                .arg("file_part", part)
                .arg("file_total_parts", upload.parts)
                .arg("bytes", bytes)
        } else {
            call("upload.saveFilePart").arg("file_id", upload.id).arg("file_part", part).arg("bytes", bytes)
        };
        let upload = upload.clone();
        self.try_ask(query, move |client, answer| {
            let state = client.upload_state(&upload.key);
            if !state.with_untracked(|state| matches!(state, FileState::Loading { .. })) {
                return;
            }
            match answer {
                Ok(TlValue::Bool(true)) => {
                    let finished = upload.finished.get() + 1;
                    upload.finished.set(finished);
                    let total = upload.bytes.len() as i64;
                    state.set(FileState::Loading { done: (finished as i64 * PART).min(total), total });
                    if finished == upload.parts {
                        state.set(FileState::Away);
                        upload.finish(client, Ok(upload.input()));
                    } else {
                        client.upload_part(&upload);
                    }
                }
                Ok(_) => {
                    state.set(FileState::Away);
                    upload.finish(client, Err("The file could not be uploaded.".into()));
                }
                Err(error) => {
                    state.set(FileState::Away);
                    upload.finish(client, Err(explain(&error)));
                }
            }
        });
    }
}

type UploadDone = Box<dyn FnOnce(&Client, Result<Tl, String>)>;

struct Upload {
    key: Rc<str>,
    id: i64,
    parts: i32,
    big: bool,
    bytes: Rc<[u8]>,
    name: String,
    next: Cell<i32>,
    finished: Cell<i32>,
    done: RefCell<Option<UploadDone>>,
}

impl Upload {
    fn input(&self) -> Tl {
        let file = tl(if self.big { "inputFileBig" } else { "inputFile" })
            .arg("id", self.id)
            .arg("parts", self.parts)
            .arg("name", &self.name);
        if self.big {
            file
        } else {
            file.arg("md5_checksum", "")
        }
    }

    fn finish(&self, client: &Client, result: Result<Tl, String>) {
        if let Some(done) = self.done.borrow_mut().take() {
            done(client, result);
        }
    }
}

/// The files a message shows.
pub fn files_of(message: &Message) -> Vec<FileRef> {
    fn of_document(document: &ferrogram_core::Document, files: &mut Vec<FileRef>) {
        files.push(document.file.clone());
        files.extend(document.thumb.iter().map(|thumb| thumb.file.clone()));
    }
    let mut files = Vec::new();
    let media = match &message.media {
        Some(Media::Passing { media, .. }) => Some(&**media),
        media => media.as_ref(),
    };
    match media {
        Some(Media::Photo(photo)) => files.extend([photo.preview.file.clone(), photo.full.file.clone()]),
        Some(Media::Document(document)) => of_document(document, &mut files),
        Some(Media::WebPage(page)) => {
            if let Some(photo) = &page.photo {
                files.extend([photo.preview.file.clone(), photo.full.file.clone()]);
            }
            if let Some(document) = &page.document {
                of_document(document, &mut files);
            }
        }
        Some(Media::Game { photo: Some(photo), .. }) => files.push(photo.preview.file.clone()),
        _ => {}
    }
    files
}

fn file_of(message: &Message, key: &str) -> Option<FileRef> {
    files_of(message).into_iter().find(|file| &*file.key == key)
}
