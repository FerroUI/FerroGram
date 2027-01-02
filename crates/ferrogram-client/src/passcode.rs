//! The passcode of the application. What keeps the accounts signed in on this device is written
//! down only so that the passcode can read it. Without one it is written down as it is.
//!
//! The key that it is written with is made by chance. The passcode opens that key and nothing else,
//! so another passcode changes one entry and not every account.

use crate::host::host;
use crate::net::Net;
use crate::{Accounts, Client, Mode};
use ferrogram_core::time;
use ferrogram_mtproto::crypto::{aes256_ige_decrypt, aes256_ige_encrypt, pbkdf2_hmac_sha512, sha256_slices};
use ferrogram_mtproto::{base64url_decode, base64url_encode, random_array};
use ferroui_base::ferro_thread_local;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;

const KEY: &str = "ferrogram_lock_v1";
/// What a text that only the passcode can read begins with.
const SEALED: &str = "sealed1:";
/// How much work a try costs. The tests have no secrets.
const ROUNDS: u32 = if cfg!(test) { 20 } else { 100_000 };
/// The shortest passcode.
pub const SHORTEST_PASSCODE: usize = 4;
/// So many wrong ones are let go before each further one has to wait.
const FREE_TRIES: u32 = 4;
/// After how many minutes without a touch the application locks itself. 0 is never.
pub const LOCK_AFTER: [u32; 5] = [1, 5, 60, 300, 0];
const MINUTES: u32 = 60;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Lock {
    salt: String,
    rounds: u32,
    /// The key of the accounts, which the passcode opens.
    key: String,
    minutes: u32,
}

impl Lock {
    fn new(secret: &Secret, passcode: &str, minutes: u32) -> Self {
        let salt: [u8; 32] = random_array();
        let key = [secret.cipher, secret.seal].concat();
        Self {
            salt: base64url_encode(&salt),
            rounds: ROUNDS,
            key: Secret::of_passcode(passcode, &salt, ROUNDS).close(&key),
            minutes,
        }
    }

    /// The key of the accounts, when that is the passcode.
    fn opened(&self, passcode: &str) -> Option<Secret> {
        let salt = base64url_decode(&self.salt).ok()?;
        let key = Secret::of_passcode(passcode, &salt, self.rounds).open(&self.key)?;
        Some(Secret::of(&key.try_into().ok()?))
    }
}

#[derive(Clone, Copy)]
struct Secret {
    cipher: [u8; 32],
    seal: [u8; 32],
}

impl Secret {
    fn of(bytes: &[u8; 64]) -> Self {
        let (mut cipher, mut seal) = ([0; 32], [0; 32]);
        cipher.copy_from_slice(&bytes[..32]);
        seal.copy_from_slice(&bytes[32..]);
        Self { cipher, seal }
    }

    fn of_passcode(passcode: &str, salt: &[u8], rounds: u32) -> Self {
        Self::of(&pbkdf2_hmac_sha512(passcode.as_bytes(), salt, rounds))
    }

    /// HMAC-SHA256 of what is written down, so that a changed or wrongly opened text is noticed.
    fn tag(&self, start: &[u8], data: &[u8]) -> [u8; 32] {
        let pad = |with: u8| {
            let mut block = [with; 64];
            block.iter_mut().zip(self.seal).for_each(|(byte, key)| *byte ^= key);
            block
        };
        let inner = sha256_slices(&[&pad(0x36), start, data]);
        sha256_slices(&[&pad(0x5C), &inner])
    }

    fn close(&self, text: &[u8]) -> String {
        let start: [u8; 32] = random_array();
        let mut data = (text.len() as u32).to_le_bytes().to_vec();
        data.extend_from_slice(text);
        data.resize(data.len().next_multiple_of(16), 0);
        aes256_ige_encrypt(&mut data, &self.cipher, &start);
        let whole = [&start[..], &self.tag(&start, &data), &data].concat();
        format!("{SEALED}{}", base64url_encode(&whole))
    }

    fn open(&self, sealed: &str) -> Option<Vec<u8>> {
        let whole = base64url_decode(sealed.strip_prefix(SEALED)?).ok()?;
        let (start, rest) = whole.split_first_chunk::<32>()?;
        let (tag, data) = rest.split_first_chunk::<32>()?;
        if self.tag(start, data) != *tag || data.is_empty() || data.len() % 16 != 0 {
            return None;
        }
        let mut data = data.to_vec();
        aes256_ige_decrypt(&mut data, &self.cipher, start);
        let length = u32::from_le_bytes(data.first_chunk::<4>().copied()?) as usize;
        data.get(4..4 + length).map(<[u8]>::to_vec)
    }
}

#[derive(Default)]
struct Safe {
    /// The key of the accounts, from the first unlocking on.
    secret: Option<Secret>,
    /// The demo has a lock of its own, which ends with it.
    demo: Option<Lock>,
}

ferro_thread_local! {
    static SAFE: RefCell<Safe> = RefCell::default();
}

/// The lock of this device. It is read each time: another window of the application may have set it.
fn on_device() -> Option<Lock> {
    host().load(KEY).and_then(|json| serde_json::from_str(&json).ok())
}

fn secret() -> Option<Secret> {
    SAFE.with(|safe| safe.borrow().secret)
}

fn set_secret(secret: Option<Secret>) {
    SAFE.with(|safe| safe.borrow_mut().secret = secret);
}

/// Nothing can be read before the passcode is known: the application was just started, or another
/// window has set a passcode.
pub(crate) fn is_sealed() -> bool {
    secret().is_none() && on_device().is_some()
}

/// Writes down what belongs to the accounts. While they are sealed nothing is: it would take the place
/// of what cannot be read yet.
pub(crate) fn keep(name: &str, text: &str) {
    match (on_device(), secret()) {
        (None, _) => host().save(name, text),
        (Some(_), Some(secret)) => host().save(name, &secret.close(text.as_bytes())),
        (Some(_), None) => {}
    }
}

/// Reads what belongs to the accounts, when that is possible.
pub(crate) fn kept(name: &str) -> Option<String> {
    let text = host().load(name)?;
    if !text.starts_with(SEALED) {
        return Some(text);
    }
    String::from_utf8(secret()?.open(&text)?).ok()
}

/// What may be written down about the accounts.
fn places() -> Vec<String> {
    (0..=crate::MOST_ACCOUNTS as u32 + 1).map(Net::session_name).chain([Accounts::NAME.to_string()]).collect()
}

impl Client {
    /// Whether the application has a passcode, for the views.
    pub fn has_passcode(&self) -> bool {
        self.passcode.get().is_some()
    }

    /// Whether the chats are hidden until the passcode is entered, for the views.
    pub fn is_locked(&self) -> bool {
        self.locked.get()
    }

    /// The same, where nothing is drawn.
    pub fn is_locked_now(&self) -> bool {
        self.locked.get_untracked()
    }

    /// The minutes without a touch after which the application locks itself. 0 is never.
    pub fn lock_after(&self) -> u32 {
        self.passcode.get().unwrap_or(MINUTES)
    }

    fn lock_now(&self) -> Option<Lock> {
        if self.is_demo() { SAFE.with(|safe| safe.borrow().demo.clone()) } else { on_device() }
    }

    fn set_lock_now(&self, lock: Option<Lock>) {
        match (self.is_demo(), &lock) {
            (true, _) => SAFE.with(|safe| safe.borrow_mut().demo.clone_from(&lock)),
            (false, Some(lock)) => host().save(KEY, &serde_json::to_string(lock).unwrap_or_default()),
            (false, None) => host().remove(KEY),
        }
        self.passcode.set_if_changed(lock.map(|lock| lock.minutes));
    }

    /// Another account or the demo is open now.
    pub(crate) fn refresh_lock(&self) {
        if !self.is_demo() {
            SAFE.with(|safe| safe.borrow_mut().demo = None);
        }
        self.passcode.set_if_changed(self.lock_now().map(|lock| lock.minutes));
    }

    /// Sets the first passcode, or another one.
    pub fn set_passcode(&self, passcode: &str) {
        let minutes = self.lock_after();
        if self.is_demo() {
            self.set_lock_now(Some(Lock::new(&Secret::of(&random_array()), passcode, minutes)));
        } else {
            // What is there is read first, and written again when the lock is on the device.
            let known = secret().filter(|_| on_device().is_some());
            let all: Vec<_> = places().into_iter().filter_map(|name| kept(&name).map(|text| (name, text))).collect();
            let secret = known.unwrap_or_else(|| Secret::of(&random_array()));
            self.set_lock_now(Some(Lock::new(&secret, passcode, minutes)));
            set_secret(Some(secret));
            if known.is_none() {
                all.iter().for_each(|(name, text)| keep(name, text));
            }
        }
        self.touched();
    }

    /// Takes the passcode away.
    pub fn remove_passcode(&self) {
        if !self.is_demo() {
            for name in places() {
                if let Some(text) = kept(&name) {
                    host().save(&name, &text);
                }
            }
        }
        self.set_lock_now(None);
        if !self.is_demo() {
            set_secret(None);
        }
        self.locked.set_if_changed(false);
    }

    pub fn is_passcode(&self, passcode: &str) -> bool {
        self.lock_now().is_some_and(|lock| lock.opened(passcode).is_some())
    }

    pub fn set_lock_after(&self, minutes: u32) {
        if let Some(lock) = self.lock_now() {
            self.set_lock_now(Some(Lock { minutes, ..lock }));
        }
    }

    /// Somebody uses the application.
    pub fn touched(&self) {
        self.touched_at.set(time::now());
    }

    /// Whether there is something to hide. An account more may be signed in just now.
    fn has_accounts(&self) -> bool {
        self.mode.get_untracked() != Mode::Login || self.accounts.with_untracked(|accounts| !accounts.list.is_empty())
    }

    /// Hides the chats, when there is a passcode to show them again.
    pub fn lock(&self) {
        if self.passcode.with_untracked(Option::is_some) && !self.locked.get_untracked() && self.has_accounts() {
            self.hide_notifications();
            self.locked.set(true);
        }
    }

    /// Locks when nobody was here for long enough, or when another window has set a passcode. The clock
    /// also runs while the device sleeps.
    pub(crate) fn lock_when_left(&self, now: i64) {
        if self.locked.get_untracked() {
            return;
        }
        if !self.is_demo() && is_sealed() {
            self.refresh_lock();
            return self.lock();
        }
        let minutes = i64::from(self.passcode.get_untracked().unwrap_or(0));
        if minutes > 0 && now - self.touched_at.get() >= minutes * 60 {
            self.lock();
        }
    }

    /// How many seconds the next try has to wait.
    pub fn try_later(&self) -> i64 {
        (self.try_at.get() - time::now()).max(0)
    }

    /// Shows the chats again. It tells whether that was the passcode.
    pub fn unlock(&self, passcode: &str) -> bool {
        if self.try_later() > 0 {
            return false;
        }
        let Some(secret) = self.lock_now().and_then(|lock| lock.opened(passcode)) else {
            let tries = self.tries.get() + 1;
            self.tries.set(tries);
            if tries > FREE_TRIES {
                // 5 seconds, then twice as long each time, up to five minutes.
                let wait = 5_i64 << (tries - FREE_TRIES - 1).min(6);
                self.try_at.set(time::now() + wait.min(300));
            }
            return false;
        };
        self.tries.set(0);
        self.try_at.set(0);
        self.touched();
        if !self.is_demo() && is_sealed() {
            set_secret(Some(secret));
            if self.mode.get_untracked() == Mode::Login {
                let accounts = Accounts::load();
                self.net.open_session(accounts.active);
                self.accounts.set(accounts);
                self.open_account();
            } else {
                // What changed while another window had sealed it.
                self.net.save_session();
            }
        }
        self.locked.set(false);
        self.use_chosen();
        true
    }

    /// For somebody who does not know the passcode any more: the accounts leave this device.
    pub fn forget_all(&self) {
        if self.is_demo() {
            self.set_lock_now(None);
            self.sign_out();
        } else {
            places().iter().for_each(|name| host().remove(name));
            self.set_lock_now(None);
            set_secret(None);
            self.accounts.set(Accounts::default());
            self.forget_account();
        }
        self.locked.set(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Bench;

    #[test]
    fn a_sealed_text_is_read_only_with_its_key() {
        let (one, other) = (Secret::of(&random_array()), Secret::of(&random_array()));
        for text in ["", "a", "exactly twelve", &"long ".repeat(100)] {
            let sealed = one.close(text.as_bytes());
            assert!(!sealed.contains("long"));
            assert_eq!(one.open(&sealed).as_deref(), Some(text.as_bytes()));
            assert_eq!(other.open(&sealed), None);
        }
        let sealed = one.close(b"text");
        let changed = format!("{}{}", &sealed[..sealed.len() - 2], if sealed.ends_with("AA") { "BB" } else { "AA" });
        assert_eq!(one.open(&changed), None);
        assert_eq!(one.open("sealed1:"), None);
    }

    #[test]
    fn the_accounts_are_behind_the_passcode() {
        let bench = Bench::live();
        let client = &bench.client;
        client.net.save_session();
        let plain = bench.kept(&Net::session_name(0)).expect("the session is kept");
        assert!(plain.starts_with('{'));
        client.set_passcode("1234");
        let sealed = bench.kept(&Net::session_name(0)).expect("it still is");
        assert!(sealed.starts_with(SEALED));
        // It is read as before, and another passcode changes nothing about it.
        assert_eq!(kept(&Net::session_name(0)).as_deref(), Some(plain.as_str()));
        client.set_passcode("another");
        assert!(client.is_passcode("another") && !client.is_passcode("1234"));
        assert_eq!(bench.kept(&Net::session_name(0)).as_deref(), Some(sealed.as_str()));
        client.remove_passcode();
        assert_eq!(bench.kept(&Net::session_name(0)).as_deref(), Some(plain.as_str()));
        assert!(bench.kept(KEY).is_none());
    }

    #[test]
    fn after_a_start_nothing_is_read_or_written_before_the_passcode() {
        let bench = Bench::live();
        bench.client.note_account();
        bench.client.net.save_session();
        bench.client.set_passcode("1234");
        let sealed = bench.kept(&Net::session_name(0));
        // The next start.
        set_secret(None);
        let client = Client::new();
        client.start();
        assert!(client.is_locked() && !client.net.session.borrow().authorized);
        client.net.save_session();
        assert_eq!(bench.kept(&Net::session_name(0)), sealed, "the account is not overwritten");
        assert!(!client.unlock("0000") && client.is_locked());
        assert!(client.unlock("1234") && !client.is_locked());
        assert!(client.net.session.borrow().authorized && client.is_live());
        assert_eq!(client.accounts.get_untracked().list.len(), 1);
    }

    #[test]
    fn wrong_tries_have_to_wait() {
        let bench = Bench::live();
        bench.client.set_passcode("1234");
        bench.client.lock();
        for _ in 0..FREE_TRIES {
            assert!(!bench.client.unlock("no"));
            assert_eq!(bench.client.try_later(), 0);
        }
        assert!(!bench.client.unlock("no"));
        assert!(bench.client.try_later() > 0);
        assert!(!bench.client.unlock("1234"), "also the right one waits");
    }

    #[test]
    fn it_locks_when_nobody_is_there() {
        let bench = Bench::live();
        bench.client.set_passcode("1234");
        bench.client.set_lock_after(5);
        bench.client.lock_when_left(time::now() + 299);
        assert!(!bench.client.is_locked());
        bench.client.lock_when_left(time::now() + 301);
        assert!(bench.client.is_locked());
        assert!(bench.client.unlock("1234"));
        bench.client.set_lock_after(0);
        bench.client.lock_when_left(time::now() + 100_000);
        assert!(!bench.client.is_locked());
    }

    #[test]
    fn another_window_sets_a_passcode() {
        let bench = Bench::live();
        bench.client.net.save_session();
        bench.client.set_passcode("1234");
        let sealed = bench.kept(&Net::session_name(0));
        // This window does not know it.
        set_secret(None);
        bench.client.lock_when_left(time::now());
        assert!(bench.client.is_locked());
        bench.client.net.save_session();
        assert_eq!(bench.kept(&Net::session_name(0)), sealed);
        assert!(bench.client.unlock("1234") && bench.client.is_live());
    }

    #[test]
    fn the_passcode_of_the_demo_stays_in_the_demo() {
        let bench = Bench::new(false);
        bench.client.open_demo();
        bench.client.set_passcode("1234");
        assert!(bench.kept(KEY).is_none() && bench.client.has_passcode());
        bench.client.lock();
        assert!(bench.client.is_locked() && bench.client.unlock("1234"));
        bench.client.sign_out();
        assert!(!bench.client.has_passcode());
    }

    #[test]
    fn a_locked_application_tells_no_names() {
        let bench = Bench::live();
        bench.client.set_passcode("1234");
        assert_eq!(bench.client.may_name(), (true, true));
        bench.client.lock();
        assert_eq!(bench.client.may_name(), (false, false));
        assert!(!bench.client.is_seen(), "no banner inside of the window either");
    }

    #[test]
    fn a_forgotten_passcode_costs_the_accounts() {
        let bench = Bench::live();
        bench.client.note_account();
        bench.client.net.save_session();
        bench.client.set_passcode("1234");
        bench.client.lock();
        bench.client.forget_all();
        assert!(!bench.client.is_locked() && !bench.client.has_passcode());
        assert!(!bench.client.is_live());
        assert!(bench.kept(KEY).is_none());
        assert!(bench.client.accounts.get_untracked().list.is_empty());
    }
}
