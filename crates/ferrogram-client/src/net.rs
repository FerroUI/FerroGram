//! Connections to the data centres and the calls on them.
//!
//! [`Net`] keeps one connection to the data centre of the account and opens others for files that
//! lie elsewhere. A call is kept until it is answered: when a connection is lost it is sent again
//! on the next one, so what calls the server does not need to know about reconnecting. Waiting
//! periods the server asks for, and moves to another data centre, are handled here too.

use crate::host::{after, host, SocketEvents};
use ferrogram_core::time;
use ferrogram_mtproto::{call, tl, MtProtoClient, MtProtoEvent, MtProtoSession, RpcError, Tl, TlValue};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::rc::{Rc, Weak};
use std::time::Duration;

const SESSION_KEY: &str = "ferrogram_mtproto_session_v1";
/// A ping every so many seconds, and how long a connection may stay silent.
const PING_SECONDS: u32 = 30;
const SILENCE_SECONDS: u32 = 75;
/// The longest wait the server may ask for before a call is given up.
const LONGEST_WAIT: u64 = 60;

pub type Answer = Result<TlValue, RpcError>;
pub type Reply = Box<dyn FnOnce(Answer)>;

/// The state of the connection to the data centre of the account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkState {
    Offline,
    Connecting,
    Online,
}

pub enum NetEvent {
    State(LinkState),
    /// The connection is usable. `new_session` holds when the server may have dropped updates.
    Ready,
    SessionCreated,
    Update(TlValue),
    /// The account moved to another data centre, or its keys changed: the session has to be saved.
    SessionChanged,
    /// The server no longer knows the sign-in.
    SignedOut,
}

struct Call {
    dc: Option<i32>,
    query: Rc<[u8]>,
    name: &'static str,
    reply: Option<Reply>,
    attempts: u8,
    /// Sent before the account is authorized on a data centre (the authorization itself).
    early: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Authorization {
    /// The data centre of the account, or nothing has been asked yet.
    Unknown,
    Importing,
    Done,
}

struct Link {
    connection: u64,
    client: Option<MtProtoClient>,
    authorization: Authorization,
    /// The calls that were sent, by the number of the request.
    sent: BTreeMap<u64, u64>,
    waiting: Vec<u64>,
    failures: u32,
    silent: u32,
    idle: u32,
    retrying: bool,
}

impl Link {
    fn new() -> Self {
        Self {
            connection: 0,
            client: None,
            authorization: Authorization::Unknown,
            sent: BTreeMap::new(),
            waiting: Vec::new(),
            failures: 0,
            silent: 0,
            idle: 0,
            retrying: false,
        }
    }
}

pub struct Net {
    weak: Weak<Net>,
    pub session: RefCell<MtProtoSession>,
    links: RefCell<HashMap<i32, Link>>,
    calls: RefCell<HashMap<u64, Call>>,
    /// What was asked, for the tests.
    #[cfg(test)]
    asked: RefCell<Vec<ferrogram_mtproto::TlObject>>,
    next: Cell<u64>,
    listener: RefCell<Option<Rc<dyn Fn(NetEvent)>>>,
    state: Cell<LinkState>,
    seconds: Cell<u32>,
    stopped: Cell<bool>,
    /// Where the session of the account is kept.
    slot: Cell<u32>,
}

fn session_key(slot: u32) -> String {
    if slot == 0 { SESSION_KEY.to_string() } else { format!("{SESSION_KEY}_{slot}") }
}

impl Net {
    pub fn new(session: MtProtoSession, slot: u32) -> Rc<Self> {
        Rc::new_cyclic(|weak| Self {
            weak: weak.clone(),
            session: RefCell::new(session),
            links: RefCell::new(HashMap::new()),
            calls: RefCell::new(HashMap::new()),
            #[cfg(test)]
            asked: RefCell::default(),
            next: Cell::new(1),
            listener: RefCell::new(None),
            state: Cell::new(LinkState::Offline),
            seconds: Cell::new(0),
            stopped: Cell::new(true),
            slot: Cell::new(slot),
        })
    }

    pub fn load_session(slot: u32) -> Option<MtProtoSession> {
        let json = crate::passcode::kept(&session_key(slot))?;
        serde_json::from_str(&json).ok().filter(|session: &MtProtoSession| (1..=5).contains(&session.active_dc))
    }

    /// Where the session of an account is kept.
    pub(crate) fn session_name(slot: u32) -> String {
        session_key(slot)
    }

    pub fn forget_session(slot: u32) {
        host().remove(&session_key(slot));
    }

    pub fn slot(&self) -> u32 {
        self.slot.get()
    }

    /// Ends the connections, and takes the session of another account. One that is not signed in yet gets
    /// the API id of the one before.
    pub fn open_session(&self, slot: u32) {
        self.shut_down();
        let session = Self::load_session(slot).unwrap_or_else(|| {
            let now = self.session.borrow();
            MtProtoSession::new(now.api_id, now.api_hash.clone())
        });
        *self.session.borrow_mut() = session;
        self.slot.set(slot);
    }

    pub fn save_session(&self) {
        if let Ok(json) = serde_json::to_string(&*self.session.borrow()) {
            crate::passcode::keep(&session_key(self.slot.get()), &json);
        }
    }

    pub fn listen(&self, listener: Rc<dyn Fn(NetEvent)>) {
        *self.listener.borrow_mut() = Some(listener);
    }

    fn emit(&self, event: NetEvent) {
        let listener = self.listener.borrow().clone();
        if let Some(listener) = listener {
            listener(event);
        }
    }

    fn next_id(&self) -> u64 {
        let id = self.next.get();
        self.next.set(id + 1);
        id
    }

    pub fn main_dc(&self) -> i32 {
        self.session.borrow().active_dc
    }

    pub fn state(&self) -> LinkState {
        self.state.get()
    }

    fn set_state(&self, state: LinkState) {
        if self.state.replace(state) != state {
            self.emit(NetEvent::State(state));
        }
    }

    pub fn has_credentials(&self) -> bool {
        let session = self.session.borrow();
        session.api_id > 0 && !session.api_hash.trim().is_empty()
    }

    // ---- Calls ------------------------------------------------------------------------------

    /// Calls a function on the data centre of the account.
    pub fn call(&self, query: Tl, reply: impl FnOnce(Answer) + 'static) {
        self.start(None, query, false, Box::new(reply));
    }

    /// Calls a function on a data centre by its number, where the account is authorized first.
    pub fn call_on(&self, dc: i32, query: Tl, reply: impl FnOnce(Answer) + 'static) {
        let dc = (dc > 0 && dc != self.main_dc()).then_some(dc);
        self.start(dc, query, false, Box::new(reply));
    }

    /// Calls a function whose answer is not of interest.
    pub fn send(&self, query: Tl) {
        self.call(query, |_| {});
    }

    fn start(&self, dc: Option<i32>, query: Tl, early: bool, reply: Reply) {
        let name = query.name();
        let bytes = match query.encode() {
            Ok(bytes) => bytes,
            Err(error) => {
                debug_assert!(false, "{name}: {error}");
                reply(Err(RpcError { code: 0, message: format!("{name}: {error}") }));
                return;
            }
        };
        #[cfg(test)]
        self.asked.borrow_mut().push(query.into_object());
        let id = self.next_id();
        self.calls
            .borrow_mut()
            .insert(id, Call { dc, query: bytes.into(), name, reply: Some(reply), attempts: 0, early });
        self.queue(id);
    }

    fn queue(&self, id: u64) {
        let Some((dc, early)) =
            self.calls.borrow().get(&id).map(|call| (call.dc.unwrap_or(self.main_dc()), call.early))
        else {
            return;
        };
        {
            let mut links = self.links.borrow_mut();
            let link = links.entry(dc).or_insert_with(Link::new);
            if early {
                link.waiting.insert(0, id);
            } else {
                link.waiting.push(id);
            }
        }
        self.pump(dc);
    }

    /// Sends what waits for a data centre, and connects to it when needed.
    fn pump(&self, dc: i32) {
        if self.stopped.get() {
            return;
        }
        let main = dc == self.main_dc();
        let mut connect = false;
        let mut import = false;
        {
            let mut links = self.links.borrow_mut();
            let link = links.entry(dc).or_insert_with(Link::new);
            let ready = link.client.as_ref().is_some_and(MtProtoClient::is_ready);
            if link.connection == 0 {
                connect = !link.waiting.is_empty() && !link.retrying;
            } else if ready && !link.waiting.is_empty() {
                let authorized = main || link.authorization == Authorization::Done;
                let waiting = std::mem::take(&mut link.waiting);
                let calls = self.calls.borrow();
                for id in waiting {
                    let Some(call) = calls.get(&id) else { continue };
                    if !authorized && !call.early {
                        link.waiting.push(id);
                        import |= link.authorization == Authorization::Unknown;
                        continue;
                    }
                    let client = link.client.as_mut().expect("the connection is ready");
                    match client.invoke_rpc(call.query.to_vec()) {
                        Ok(request) => {
                            link.sent.insert(request, id);
                        }
                        Err(_) => link.waiting.push(id),
                    }
                }
                if import {
                    link.authorization = Authorization::Importing;
                }
                link.idle = 0;
            }
        }
        if connect {
            self.connect(dc);
        } else {
            self.flush(dc);
        }
        if import {
            self.import_authorization(dc);
        }
    }

    /// Takes the sign-in of the account to another data centre.
    fn import_authorization(&self, dc: i32) {
        let weak = self.weak.clone();
        self.call(call("auth.exportAuthorization").arg("dc_id", dc), move |answer| {
            let Some(net) = weak.upgrade() else { return };
            let exported = answer.ok().and_then(|value| {
                let object = value.as_obj()?;
                Some((object.long("id")?, object.bytes("bytes")?.to_vec()))
            });
            let Some((id, bytes)) = exported else {
                net.fail_link(dc, "the account could not be taken to another data centre");
                return;
            };
            let weak = net.weak.clone();
            net.start(
                Some(dc),
                call("auth.importAuthorization").arg("id", id).arg("bytes", bytes),
                true,
                Box::new(move |answer| {
                    let Some(net) = weak.upgrade() else { return };
                    if answer.is_err() {
                        net.fail_link(dc, "the account could not be taken to another data centre");
                        return;
                    }
                    if let Some(link) = net.links.borrow_mut().get_mut(&dc) {
                        link.authorization = Authorization::Done;
                    }
                    net.pump(dc);
                }),
            );
        });
    }

    fn fail_link(&self, dc: i32, message: &str) {
        let ids: Vec<u64> = match self.links.borrow_mut().get_mut(&dc) {
            Some(link) => {
                link.authorization = Authorization::Unknown;
                link.waiting.drain(..).collect()
            }
            None => return,
        };
        for id in ids {
            self.finish(id, Err(RpcError { code: 0, message: message.to_string() }));
        }
    }

    fn finish(&self, id: u64, answer: Answer) {
        let reply = self.calls.borrow_mut().remove(&id).and_then(|mut call| call.reply.take());
        if let Some(reply) = reply {
            reply(answer);
        }
    }

    // ---- Connections ------------------------------------------------------------------------

    /// Connects to the data centre of the account and stays connected.
    pub fn start_up(&self) {
        self.stopped.set(false);
        let dc = self.main_dc();
        let missing = self.links.borrow().get(&dc).is_none_or(|link| link.connection == 0 && !link.retrying);
        if missing {
            self.connect(dc);
        } else {
            self.pump(dc);
        }
    }

    /// Closes every connection and drops every call.
    pub fn shut_down(&self) {
        self.stopped.set(true);
        let links: Vec<Link> = self.links.borrow_mut().drain().map(|(_, link)| link).collect();
        for link in links {
            if link.connection != 0 {
                host().socket_close(link.connection);
            }
        }
        self.calls.borrow_mut().clear();
        self.set_state(LinkState::Offline);
    }

    /// The network came back or the page is shown again: do not wait for the next attempt.
    pub fn wake(&self) {
        if self.stopped.get() {
            return;
        }
        let dc = self.main_dc();
        let lost = self.links.borrow().get(&dc).is_some_and(|link| link.connection == 0);
        if lost {
            self.connect(dc);
        } else {
            self.ping(dc);
        }
    }

    fn connect(&self, dc: i32) {
        let connection = self.next_id();
        {
            let mut links = self.links.borrow_mut();
            let link = links.entry(dc).or_insert_with(Link::new);
            if link.connection != 0 {
                return;
            }
            link.connection = connection;
            link.client = None;
            link.silent = 0;
            link.idle = 0;
            link.retrying = false;
        }
        if dc == self.main_dc() {
            self.set_state(LinkState::Connecting);
        }
        let (opened, received, closed) = (self.weak.clone(), self.weak.clone(), self.weak.clone());
        host().socket_open(
            connection,
            dc,
            SocketEvents {
                open: Box::new(move || {
                    if let Some(net) = opened.upgrade() {
                        net.opened(dc, connection);
                    }
                }),
                bytes: Box::new(move |bytes| {
                    if let Some(net) = received.upgrade() {
                        net.received(dc, connection, &bytes);
                    }
                }),
                closed: Box::new(move |_| {
                    if let Some(net) = closed.upgrade() {
                        net.closed(dc, connection);
                    }
                }),
            },
        );
    }

    fn opened(&self, dc: i32, connection: u64) {
        let (model, system) = host().device();
        let (key, api_id) = {
            let session = self.session.borrow();
            (session.auth_key_for(dc), session.api_id)
        };
        {
            let mut links = self.links.borrow_mut();
            let Some(link) = links.get_mut(&dc).filter(|link| link.connection == connection) else { return };
            link.client =
                Some(MtProtoClient::new(dc, api_id, model, system, env!("CARGO_PKG_VERSION"), key));
        }
        self.flush(dc);
        if key.is_some() {
            self.ready(dc);
        }
    }

    fn ready(&self, dc: i32) {
        let main = dc == self.main_dc();
        {
            let mut links = self.links.borrow_mut();
            let Some(link) = links.get_mut(&dc) else { return };
            link.failures = 0;
            if let Some(client) = &link.client {
                if main {
                    time::set_server_skew(client.time_offset() as i64);
                }
            }
        }
        if main {
            self.set_state(LinkState::Online);
            self.emit(NetEvent::Ready);
        }
        self.pump(dc);
    }

    fn flush(&self, dc: i32) {
        let (connection, frames) = {
            let mut links = self.links.borrow_mut();
            let Some(link) = links.get_mut(&dc) else { return };
            let Some(client) = &mut link.client else { return };
            (link.connection, client.drain_outbound())
        };
        let host = host();
        for frame in frames {
            host.socket_send(connection, frame);
        }
    }

    fn received(&self, dc: i32, connection: u64, bytes: &[u8]) {
        let (events, salt) = {
            let mut links = self.links.borrow_mut();
            let Some(link) = links.get_mut(&dc).filter(|link| link.connection == connection) else { return };
            let Some(client) = &mut link.client else { return };
            link.silent = 0;
            let events = client.on_transport_bytes(bytes);
            (events, client.server_salt())
        };
        self.remember_salt(dc, salt);
        for event in events {
            match event {
                MtProtoEvent::Ready { dc_id, auth_key, server_salt, time_offset } => {
                    self.session.borrow_mut().set_dc_auth(dc_id, &auth_key, server_salt, time_offset);
                    self.emit(NetEvent::SessionChanged);
                    self.ready(dc);
                }
                MtProtoEvent::SessionCreated => {
                    if dc == self.main_dc() {
                        self.emit(NetEvent::SessionCreated);
                    }
                }
                MtProtoEvent::Update(update) => {
                    if dc == self.main_dc() {
                        self.emit(NetEvent::Update(update));
                    }
                }
                MtProtoEvent::RpcResult { req_id, result } => {
                    let id = self.links.borrow_mut().get_mut(&dc).and_then(|link| link.sent.remove(&req_id));
                    if let Some(id) = id {
                        self.answered(dc, id, result);
                    }
                }
                // What cannot be read ends the connection: the next one starts clean.
                MtProtoEvent::Error(_) => {
                    self.drop_link(dc, connection);
                    return;
                }
            }
        }
        self.flush(dc);
    }

    fn remember_salt(&self, dc: i32, salt: i64) {
        let mut session = self.session.borrow_mut();
        if let Some(entry) = session.dcs.get_mut(&dc) {
            if entry.server_salt != salt {
                entry.server_salt = salt;
                drop(session);
                self.emit(NetEvent::SessionChanged);
            }
        }
    }

    fn answered(&self, dc: i32, id: u64, answer: Answer) {
        let error = match answer {
            Ok(value) => {
                self.finish(id, Ok(value));
                return;
            }
            Err(error) => error,
        };
        let attempts = match self.calls.borrow_mut().get_mut(&id) {
            Some(call) => {
                call.attempts += 1;
                call.attempts
            }
            None => return,
        };
        let main = dc == self.main_dc();

        if let Some(wait) = flood_wait(&error) {
            if wait <= LONGEST_WAIT && attempts <= 4 {
                self.retry(id, Duration::from_secs(wait.max(1)));
                return;
            }
        } else if matches!(error.code, 500..=599 | -503) && attempts <= 4 {
            self.retry(id, Duration::from_millis(400 * attempts as u64));
            return;
        } else if let Some(target) = error.migrate_dc() {
            let files = error.message.starts_with("FILE_") || error.message.starts_with("STATS_");
            if main && !files && attempts <= 3 {
                self.move_to(target);
                self.queue(id);
                return;
            }
        } else if error.message == "CONNECTION_NOT_INITED" && attempts <= 2 {
            let connection = self.links.borrow().get(&dc).map_or(0, |link| link.connection);
            self.queue_only(dc, id);
            self.drop_link(dc, connection);
            return;
        } else if error.is_auth_key_unregistered() || error.message == "AUTH_KEY_INVALID" {
            if main {
                let authorized = self.session.borrow().authorized;
                self.finish(id, Err(error));
                if authorized {
                    self.emit(NetEvent::SignedOut);
                }
                return;
            }
            if attempts <= 2 {
                if let Some(link) = self.links.borrow_mut().get_mut(&dc) {
                    link.authorization = Authorization::Unknown;
                }
                self.queue(id);
                return;
            }
        }
        self.finish(id, Err(error));
    }

    fn queue_only(&self, dc: i32, id: u64) {
        if let Some(link) = self.links.borrow_mut().get_mut(&dc) {
            link.waiting.push(id);
        }
    }

    fn retry(&self, id: u64, delay: Duration) {
        let weak = self.weak.clone();
        after(delay, move || {
            if let Some(net) = weak.upgrade() {
                net.queue(id);
            }
        });
    }

    /// Makes another data centre the one of the account. What waits for the old one moves along.
    pub fn move_to(&self, dc: i32) {
        let old = self.main_dc();
        if old == dc {
            return;
        }
        self.session.borrow_mut().active_dc = dc;
        let (connection, calls) = match self.links.borrow_mut().remove(&old) {
            Some(link) => (link.connection, link.waiting.into_iter().chain(link.sent.into_values()).collect()),
            None => (0, Vec::new()),
        };
        if connection != 0 {
            host().socket_close(connection);
        }
        self.emit(NetEvent::SessionChanged);
        for id in calls {
            self.queue(id);
        }
        self.start_up();
    }

    fn closed(&self, dc: i32, connection: u64) {
        self.drop_link(dc, connection);
    }

    /// Ends a connection, keeps its calls and connects again after a pause that grows.
    fn drop_link(&self, dc: i32, connection: u64) {
        let main = dc == self.main_dc();
        let wait = {
            let mut links = self.links.borrow_mut();
            let Some(link) = links.get_mut(&dc).filter(|link| link.connection == connection && connection != 0)
            else {
                return;
            };
            link.connection = 0;
            link.client = None;
            link.silent = 0;
            if link.authorization == Authorization::Importing {
                link.authorization = Authorization::Unknown;
            }
            let mut again: Vec<u64> = std::mem::take(&mut link.sent).into_values().collect();
            again.append(&mut link.waiting);
            link.waiting = again;
            link.failures = (link.failures + 1).min(8);
            let needed = main || !link.waiting.is_empty();
            link.retrying = needed;
            needed.then(|| Duration::from_millis((250u64 << link.failures.min(7)).min(20_000)))
        };
        host().socket_close(connection);
        if main {
            self.set_state(if self.stopped.get() { LinkState::Offline } else { LinkState::Connecting });
        }
        let Some(wait) = wait.filter(|_| !self.stopped.get()) else { return };
        let weak = self.weak.clone();
        after(wait, move || {
            let Some(net) = weak.upgrade() else { return };
            let retry = net.links.borrow_mut().get_mut(&dc).is_some_and(|link| {
                let open = link.retrying;
                link.retrying = false;
                open && link.connection == 0
            });
            if retry && !net.stopped.get() {
                net.connect(dc);
            }
        });
    }

    fn ping(&self, dc: i32) {
        if let Some(client) = self.links.borrow_mut().get_mut(&dc).and_then(|link| link.client.as_mut()) {
            client.send_ping();
        }
        self.flush(dc);
    }

    /// Runs once a second: keeps connections alive, ends silent ones and those nobody uses.
    pub fn tick(&self) {
        let second = self.seconds.get().wrapping_add(1);
        self.seconds.set(second);
        let main = self.main_dc();
        let mut ping = Vec::new();
        let mut lost = Vec::new();
        let mut idle = Vec::new();
        for (&dc, link) in self.links.borrow_mut().iter_mut() {
            if link.connection == 0 {
                continue;
            }
            link.silent += 1;
            link.idle += 1;
            if link.silent > SILENCE_SECONDS || link.client.is_none() && link.silent > 15 {
                lost.push((dc, link.connection));
            } else if dc != main && link.idle > 90 && link.sent.is_empty() && link.waiting.is_empty() {
                idle.push(dc);
            } else if second % PING_SECONDS == 0 {
                ping.push(dc);
            }
        }
        for dc in ping {
            self.ping(dc);
        }
        for (dc, connection) in lost {
            self.drop_link(dc, connection);
        }
        for dc in idle {
            let connection = match self.links.borrow_mut().get_mut(&dc) {
                Some(link) => {
                    link.client = None;
                    std::mem::take(&mut link.connection)
                }
                None => 0,
            };
            if connection != 0 {
                host().socket_close(connection);
            }
        }
    }

    /// What is under way, for the diagnostics.
    pub fn summary(&self) -> String {
        let links = self.links.borrow();
        let mut parts: Vec<String> = links
            .iter()
            .filter(|(_, link)| link.connection != 0)
            .map(|(dc, link)| format!("DC{dc}: {} sent, {} waiting", link.sent.len(), link.waiting.len()))
            .collect();
        parts.sort();
        parts.join("; ")
    }

    /// Answers the first open call of a function, as the server would.
    #[cfg(test)]
    pub(crate) fn answer_call(&self, name: &str, answer: Answer) {
        let mut ids: Vec<u64> =
            self.calls.borrow().iter().filter(|(_, call)| call.name == name).map(|(id, _)| *id).collect();
        ids.sort_unstable();
        let id = *ids.first().unwrap_or_else(|| panic!("{name} is not among {:?}", self.open_calls()));
        for link in self.links.borrow_mut().values_mut() {
            link.waiting.retain(|&waiting| waiting != id);
            link.sent.retain(|_, sent| *sent != id);
        }
        match answer {
            Ok(value) => self.finish(id, Ok(value)),
            Err(error) => self.answered(self.main_dc(), id, Err(error)),
        }
    }

    /// The last call of a function, with its arguments.
    #[cfg(test)]
    pub(crate) fn asked(&self, name: &str) -> ferrogram_mtproto::TlObject {
        self.asked.borrow().iter().rev().find(|call| call.name == name).unwrap_or_else(|| panic!("{name} was not called")).clone()
    }

    /// The names of the calls that are not answered, for the diagnostics and tests.
    pub fn open_calls(&self) -> Vec<&'static str> {
        let calls = self.calls.borrow();
        let mut ids: Vec<&u64> = calls.keys().collect();
        ids.sort();
        ids.into_iter().map(|id| calls[id].name).collect()
    }
}

/// The seconds the server asks to wait.
pub fn flood_wait(error: &RpcError) -> Option<u64> {
    ["FLOOD_WAIT_", "SLOWMODE_WAIT_", "FLOOD_PREMIUM_WAIT_"]
        .iter()
        .find_map(|prefix| error.message.strip_prefix(prefix)?.parse().ok())
}

/// A peer that is the account itself.
pub fn input_self() -> Tl {
    tl("inputPeerSelf")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{set_host, set_timer, Host};
    use std::collections::VecDeque;

    /// A network that is driven by the test.
    #[derive(Default)]
    struct FakeHost {
        opened: RefCell<Vec<(u64, i32, SocketEvents)>>,
        sent: RefCell<Vec<u64>>,
        closed: RefCell<Vec<u64>>,
    }

    impl Host for FakeHost {
        fn socket_open(&self, connection: u64, dc: i32, events: SocketEvents) {
            self.opened.borrow_mut().push((connection, dc, events));
        }
        fn socket_send(&self, connection: u64, _bytes: Vec<u8>) {
            self.sent.borrow_mut().push(connection);
        }
        fn socket_close(&self, connection: u64) {
            self.closed.borrow_mut().push(connection);
        }
    }

    type Timers = Rc<RefCell<VecDeque<(Duration, Box<dyn FnOnce()>)>>>;

    fn setup() -> (Rc<FakeHost>, Timers, Rc<Net>) {
        let host = Rc::new(FakeHost::default());
        set_host(host.clone());
        let timers: Timers = Rc::default();
        let queue = timers.clone();
        set_timer(Some(Rc::new(move |delay, action| queue.borrow_mut().push_back((delay, action)))));
        let mut session = MtProtoSession::new(1, "hash");
        session.set_dc_auth(2, &[3; 256], 1, 0);
        session.set_dc_auth(4, &[4; 256], 1, 0);
        session.authorized = true;
        (host, timers, Net::new(session, 0))
    }

    fn open(host: &FakeHost, index: usize) {
        (host.opened.borrow()[index].2.open)();
    }

    #[test]
    fn calls_survive_a_lost_connection() {
        let (host, timers, net) = setup();
        let answers: Rc<RefCell<Vec<bool>>> = Rc::default();
        let log = answers.clone();
        net.start_up();
        net.call(call("updates.getState"), move |answer| log.borrow_mut().push(answer.is_ok()));
        assert!(host.sent.borrow().is_empty());
        open(&host, 0);
        assert_eq!(LinkState::Online, net.state());
        assert!(!host.sent.borrow().is_empty());
        let events = host.opened.borrow_mut().remove(0).2;
        (events.closed)("lost".into());
        assert_eq!(LinkState::Connecting, net.state());
        assert_eq!(vec!["updates.getState"], net.open_calls());
        let (_, again) = timers.borrow_mut().pop_front().expect("it connects again");
        again();
        assert_eq!(1, host.opened.borrow().len());
        let before = host.sent.borrow().len();
        open(&host, 0);
        assert!(host.sent.borrow().len() > before);
        let id = *net.calls.borrow().keys().next().unwrap();
        net.answered(2, id, Ok(TlValue::Bool(true)));
        assert_eq!(vec![true], *answers.borrow());
    }

    #[test]
    fn waits_the_server_asks_for_are_kept() {
        let (host, timers, net) = setup();
        net.start_up();
        open(&host, 0);
        let failed = Rc::new(Cell::new(false));
        let log = failed.clone();
        net.call(call("updates.getState"), move |answer| log.set(answer.is_err()));
        let id = *net.calls.borrow().keys().next().unwrap();
        net.answered(2, id, Err(RpcError { code: 420, message: "FLOOD_WAIT_7".into() }));
        assert!(!failed.get());
        assert_eq!(Duration::from_secs(7), timers.borrow()[0].0);
        net.answered(2, id, Err(RpcError { code: 420, message: "FLOOD_WAIT_7000".into() }));
        assert!(failed.get());
    }

    #[test]
    fn another_data_centre_gets_the_account_first() {
        let (host, _, net) = setup();
        net.start_up();
        open(&host, 0);
        net.call_on(4, call("upload.getFile").arg("location", tl("inputTakeoutFileLocation")), |_| {});
        assert_eq!(4, host.opened.borrow()[1].1);
        open(&host, 1);
        assert_eq!(vec!["upload.getFile", "auth.exportAuthorization"], net.open_calls());
        let export = *net.calls.borrow().iter().find(|(_, call)| call.name == "auth.exportAuthorization").unwrap().0;
        let exported = tl("auth.exportedAuthorization").arg("id", 5i64).arg("bytes", vec![1u8]).into_object();
        net.answered(2, export, Ok(TlValue::Object(exported)));
        assert_eq!(vec!["upload.getFile", "auth.importAuthorization"], net.open_calls());
        let import = *net.calls.borrow().iter().find(|(_, call)| call.name == "auth.importAuthorization").unwrap().0;
        net.answered(4, import, Ok(TlValue::Bool(true)));
        assert_eq!(Authorization::Done, net.links.borrow()[&4].authorization);
        assert!(net.links.borrow()[&4].waiting.is_empty());
    }

    #[test]
    fn a_move_of_the_account_takes_the_calls_along() {
        let (host, _, net) = setup();
        net.start_up();
        open(&host, 0);
        net.call(call("auth.sendCode").arg("settings", tl("codeSettings")), |_| {});
        let id = *net.calls.borrow().keys().next().unwrap();
        net.links.borrow_mut().get_mut(&2).unwrap().sent.clear();
        net.answered(2, id, Err(RpcError { code: 303, message: "PHONE_MIGRATE_4".into() }));
        assert_eq!(4, net.main_dc());
        assert_eq!(4, host.opened.borrow()[1].1);
        open(&host, 1);
        assert_eq!(1, net.links.borrow()[&4].sent.len());
    }

    #[test]
    fn a_lost_sign_in_is_reported_once_it_was_valid() {
        let (host, _, net) = setup();
        let signed_out = Rc::new(Cell::new(0));
        let log = signed_out.clone();
        net.listen(Rc::new(move |event| {
            if let NetEvent::SignedOut = event {
                log.set(log.get() + 1);
            }
        }));
        net.start_up();
        open(&host, 0);
        net.send(call("updates.getState"));
        let id = *net.calls.borrow().keys().next().unwrap();
        net.answered(2, id, Err(RpcError { code: 401, message: "AUTH_KEY_UNREGISTERED".into() }));
        assert_eq!(1, signed_out.get());
    }
}
