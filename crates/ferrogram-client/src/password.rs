//! The second password of the account.

use crate::convert;
use crate::login::password_check;
use crate::{explain, Client};
use ferrogram_mtproto::{call, is_known_prime, password_verifier, random_array, tl, Tl, TlObject};
use std::cell::RefCell;

/// What is known about the second password.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PasswordState {
    pub set: bool,
    pub hint: String,
    /// An address to recover it with is confirmed.
    pub recovery: bool,
    /// An address that waits for its code, as far as it is shown.
    pub unconfirmed: String,
}

ferroui_base::ferro_thread_local! {
    /// The password of the demo workspace with its hint.
    static DEMO: RefCell<Option<(String, String)>> = const { RefCell::new(None) };
}

type Done = Box<dyn FnOnce(Result<(), String>)>;

impl Client {
    pub fn password_state(&self, done: impl FnOnce(Result<PasswordState, String>) + 'static) {
        if !self.is_live() {
            let known = DEMO.with(|demo| demo.borrow().clone());
            let hint = known.as_ref().map(|(_, hint)| hint.clone()).unwrap_or_default();
            return done(Ok(PasswordState { set: known.is_some(), hint, ..PasswordState::default() }));
        }
        self.try_ask(call("account.getPassword"), |_, answer| {
            done(match answer {
                Ok(value) => value.as_obj().map(state).ok_or_else(|| "Telegram sent no password data.".into()),
                Err(error) => Err(explain(&error)),
            });
        });
    }

    /// Sets, changes or removes the password. An empty new one removes it.
    pub fn set_password(&self, current: &str, new: &str, hint: &str, email: &str, done: impl FnOnce(Result<(), String>) + 'static) {
        if !self.is_live() {
            let right = DEMO.with(|demo| demo.borrow().as_ref().is_none_or(|(known, _)| known == current));
            if !right {
                return done(Err("The current password is wrong.".into()));
            }
            let new = (!new.is_empty()).then(|| (new.to_string(), hint.to_string()));
            DEMO.with(|demo| *demo.borrow_mut() = new);
            return done(Ok(()));
        }
        let (current, new) = (current.to_string(), new.to_string());
        let (hint, email) = (hint.trim().to_string(), email.trim().to_string());
        let done: Done = Box::new(done);
        self.try_ask(call("account.getPassword"), move |client, answer| {
            let query = answer.map_err(|error| explain(&error)).and_then(|value| {
                let object = value.as_obj().ok_or("Telegram sent no password data.")?;
                let check = match object.flag("has_password") {
                    true => password_check(object, &current)?,
                    false => tl("inputCheckPasswordEmpty"),
                };
                let settings = new_settings(object, &new, &hint, &email)?;
                Ok(call("account.updatePasswordSettings").arg("password", check).arg("new_settings", settings))
            });
            match query {
                Ok(query) => client.try_ask(query, |_, answer| {
                    done(match answer {
                        Ok(_) => Ok(()),
                        // The password is set once the address is confirmed.
                        Err(error) if error.message.starts_with("EMAIL_UNCONFIRMED") => Ok(()),
                        Err(error) => Err(explain(&error)),
                    });
                }),
                Err(error) => done(Err(error)),
            }
        });
    }

    /// Confirms the address of the recovery with the code that was sent to it.
    pub fn confirm_password_email(&self, code: &str, done: impl FnOnce(Result<(), String>) + 'static) {
        self.try_ask(call("account.confirmPasswordEmail").arg("code", code.trim()), |_, answer| {
            done(answer.map(|_| ()).map_err(|error| explain(&error)));
        });
    }

    /// Gives the address up, and the password that waits for it.
    pub fn cancel_password_email(&self, done: impl FnOnce(Result<(), String>) + 'static) {
        self.try_ask(call("account.cancelPasswordEmail"), |_, answer| {
            done(answer.map(|_| ()).map_err(|error| explain(&error)));
        });
    }
}

fn state(object: &TlObject) -> PasswordState {
    PasswordState {
        set: object.flag("has_password"),
        hint: convert::text(object, "hint"),
        recovery: object.flag("has_recovery"),
        unconfirmed: convert::text(object, "email_unconfirmed_pattern"),
    }
}

fn new_settings(object: &TlObject, new: &str, hint: &str, email: &str) -> Result<Tl, String> {
    if new.is_empty() {
        let none = tl("passwordKdfAlgoUnknown");
        return Ok(tl("account.passwordInputSettings").arg("new_algo", none).arg("new_password_hash", Vec::<u8>::new()).arg("hint", ""));
    }
    let algorithm = object
        .obj("new_algo")
        .filter(|algorithm| algorithm.name.starts_with("passwordKdfAlgoSHA256"))
        .ok_or("This kind of password is not supported.")?;
    let prime = algorithm.bytes("p").unwrap_or_default();
    let base = algorithm.int("g").unwrap_or(0);
    if !is_known_prime(prime) || !(2..=7).contains(&base) {
        return Err("Telegram sent numbers that are not safe to use.".into());
    }
    // The server sends the first part of the salt, and the rest is chosen here.
    let mut first = algorithm.bytes("salt1").unwrap_or_default().to_vec();
    first.extend_from_slice(&random_array::<32>());
    let second = algorithm.bytes("salt2").unwrap_or_default().to_vec();
    let hash = password_verifier(&first, &second, prime, base, new.as_bytes());
    let algorithm = tl("passwordKdfAlgoSHA256SHA256PBKDF2HMACSHA512iter100000SHA256ModPow")
        .arg("salt1", first)
        .arg("salt2", second)
        .arg("g", base)
        .arg("p", prime.to_vec());
    let settings =
        tl("account.passwordInputSettings").arg("new_algo", algorithm).arg("new_password_hash", hash).arg("hint", hint);
    Ok(if email.is_empty() { settings } else { settings.arg("email", email) })
}
