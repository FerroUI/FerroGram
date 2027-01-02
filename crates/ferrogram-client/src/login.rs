//! The sign-in: by QR code, by phone number or as a bot, with the second password.

use crate::convert;
use crate::{explain, Client, LinkState, Mode, Part};
use ferrogram_core::time;
use ferrogram_mtproto::{
    base64url_encode, call, compute_srp_2fa, is_known_prime, random_array, tl, RpcError, Tl, TlObject, TlValue,
};

/// How the code reaches the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CodeKind {
    App,
    Sms,
    Call,
    Email(String),
    Other(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoginStep {
    /// The application has no API id yet.
    Credentials,
    Qr { link: String, expires: i64 },
    Phone,
    Code { phone: String, kind: CodeKind, length: i32, again_at: i64, can_resend: bool },
    Password { hint: String, can_recover: bool },
    Recovery { email: String },
    SignUp { phone: String },
    Bot,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginState {
    pub step: LoginStep,
    pub busy: bool,
    pub error: String,
}

impl Default for LoginState {
    fn default() -> Self {
        Self { step: LoginStep::Credentials, busy: false, error: String::new() }
    }
}

fn is_api_hash(hash: &str) -> bool {
    hash.len() == 32 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
}

impl Client {
    /// The API id and hash the application was built with.
    fn built_in_credentials() -> Option<(i32, String)> {
        let id = option_env!("FERROGRAM_API_ID")?.trim().parse().ok().filter(|&id: &i32| id > 0)?;
        let hash = option_env!("FERROGRAM_API_HASH")?.trim();
        (!hash.is_empty()).then(|| (id, hash.to_string()))
    }

    pub(crate) fn begin_login(&self) {
        self.mode.set_if_changed(Mode::Login);
        self.refresh_lock();
        if !self.net.has_credentials() {
            if let Some((id, hash)) = Self::built_in_credentials() {
                let mut session = self.net.session.borrow_mut();
                session.api_id = id;
                session.api_hash = hash;
            }
        }
        if self.net.has_credentials() {
            self.choose_login(LoginStep::Qr { link: String::new(), expires: 0 });
        } else {
            self.login.set_if_changed(LoginState::default());
        }
    }

    fn step(&self, step: LoginStep) {
        self.login.set_if_changed(LoginState { step, busy: false, error: String::new() });
    }

    fn login_busy(&self) {
        self.login.update(|login| {
            login.busy = true;
            login.error.clear();
        });
    }

    pub(crate) fn login_failed(&self, error: impl Into<String>) {
        let error = error.into();
        self.login.update(|login| {
            login.busy = false;
            login.error = error;
        });
    }

    /// Takes an API id and hash from outside, such as the address of the page. Those the user has
    /// entered stay. It comes before the client starts.
    pub fn suggest_credentials(&self, id: &str, hash: &str) {
        let id = id.trim().parse::<i32>().unwrap_or(0);
        if id > 0 && is_api_hash(hash) && !self.net.has_credentials() {
            let mut session = self.net.session.borrow_mut();
            session.api_id = id;
            session.api_hash = hash.to_string();
        }
    }

    /// Takes the API id and hash the user entered.
    pub fn use_credentials(&self, id: &str, hash: &str) {
        let (id, hash) = (id.trim().parse::<i32>().unwrap_or(0), hash.trim());
        if id <= 0 {
            return self.login_failed("The api_id must be a number.");
        }
        if !is_api_hash(hash) {
            return self.login_failed("The api_hash must have 32 characters.");
        }
        {
            let mut session = self.net.session.borrow_mut();
            session.api_id = id;
            session.api_hash = hash.to_string();
        }
        self.net.save_session();
        self.choose_login(LoginStep::Qr { link: String::new(), expires: 0 });
    }

    /// Goes back to the form for the API id.
    pub fn change_credentials(&self) {
        self.net.shut_down();
        self.step(LoginStep::Credentials);
    }

    pub fn api_id(&self) -> i32 {
        self.net.session.borrow().api_id
    }

    /// Shows another way to sign in, and connects.
    pub fn choose_login(&self, step: LoginStep) {
        let qr = matches!(step, LoginStep::Qr { .. });
        self.step(step);
        self.net.start_up();
        if qr && self.net.state() == LinkState::Online {
            self.export_token();
        }
    }

    pub(crate) fn login_connected(&self) {
        if self.login.with_untracked(|login| matches!(login.step, LoginStep::Qr { .. })) {
            self.export_token();
        }
    }

    pub(crate) fn login_tick(&self, now: i64) {
        let old = self.login.with_untracked(|login| match &login.step {
            LoginStep::Qr { link, expires } => !link.is_empty() && *expires <= now + 2 && !login.busy,
            _ => false,
        });
        if old && self.mode.get_untracked() == Mode::Login && self.net.state() == LinkState::Online {
            self.export_token();
        }
    }

    // ---- QR code ----------------------------------------------------------------------------

    pub(crate) fn export_token(&self) {
        let (id, hash) = {
            let session = self.net.session.borrow();
            (session.api_id, session.api_hash.clone())
        };
        self.login.update(|login| login.busy = true);
        let query =
            call("auth.exportLoginToken").arg("api_id", id).arg("api_hash", hash).arg("except_ids", Vec::<i64>::new());
        self.try_ask(query, Client::token_answer);
    }

    fn token_answer(&self, answer: Result<TlValue, RpcError>) {
        if !self.login.with_untracked(|login| matches!(login.step, LoginStep::Qr { .. })) {
            return;
        }
        let value = match answer {
            Ok(value) => value,
            Err(error) if error.is_session_password_needed() => return self.ask_password(),
            Err(error) if error.message == "AUTH_TOKEN_EXPIRED" => return self.export_token(),
            Err(error) => return self.login_failed(explain(&error)),
        };
        let Some(object) = value.as_obj() else { return };
        match object.name {
            "auth.loginToken" => {
                let token = object.bytes("token").unwrap_or_default();
                let link = format!("tg://login?token={}", base64url_encode(token));
                self.step(LoginStep::Qr { link, expires: object.int("expires").unwrap_or(0) as i64 });
            }
            "auth.loginTokenMigrateTo" => {
                let token = object.bytes("token").unwrap_or_default().to_vec();
                if let Some(dc) = object.int("dc_id").filter(|dc| (1..=5).contains(dc)) {
                    self.net.move_to(dc);
                    self.try_ask(call("auth.importLoginToken").arg("token", token), Client::token_answer);
                }
            }
            "auth.loginTokenSuccess" => match object.obj("authorization") {
                Some(authorization) => self.signed_in(authorization),
                None => self.login_failed("Telegram answered without an account."),
            },
            _ => {}
        }
    }

    // ---- Phone number -----------------------------------------------------------------------

    pub fn send_phone(&self, phone: &str) {
        let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
        if digits.len() < 7 {
            return self.login_failed("Enter the phone number with the country code.");
        }
        let phone = format!("+{digits}");
        self.login_busy();
        let (id, hash) = {
            let session = self.net.session.borrow();
            (session.api_id, session.api_hash.clone())
        };
        let query = call("auth.sendCode")
            .arg("phone_number", &phone)
            .arg("api_id", id)
            .arg("api_hash", hash)
            .arg("settings", tl("codeSettings"));
        self.try_ask(query, move |client, answer| client.code_sent(phone, answer));
    }

    fn code_sent(&self, phone: String, answer: Result<TlValue, RpcError>) {
        let value = match answer {
            Ok(value) => value,
            Err(error) if error.is_session_password_needed() => return self.ask_password(),
            Err(error) => return self.login_failed(explain(&error)),
        };
        let Some(object) = value.as_obj() else { return };
        match object.name {
            "auth.sentCode" => {
                *self.code_hash.borrow_mut() = convert::text(object, "phone_code_hash");
                let kind = object.obj("type");
                let name = kind.map_or("", |kind| kind.name);
                let code = match name {
                    "auth.sentCodeTypeApp" => CodeKind::App,
                    "auth.sentCodeTypeSms" | "auth.sentCodeTypeFirebaseSms" => CodeKind::Sms,
                    "auth.sentCodeTypeCall" => CodeKind::Call,
                    "auth.sentCodeTypeEmailCode" => {
                        CodeKind::Email(kind.map(|kind| convert::text(kind, "email_pattern")).unwrap_or_default())
                    }
                    "auth.sentCodeTypeSmsWord" => CodeKind::Other("Enter the word from the text message.".into()),
                    "auth.sentCodeTypeSmsPhrase" => CodeKind::Other("Enter the phrase from the text message.".into()),
                    "auth.sentCodeTypeMissedCall" => {
                        CodeKind::Other("You get a call. Enter the last digits of the number that calls.".into())
                    }
                    "auth.sentCodeTypeFragmentSms" => CodeKind::Other("The code is on fragment.com.".into()),
                    "auth.sentCodeTypeSetUpEmailRequired" => {
                        return self.login_failed(
                            "Telegram requires a login email first. Add one in an official app.",
                        )
                    }
                    _ => CodeKind::Other("Enter the code Telegram sent you.".into()),
                };
                self.step(LoginStep::Code {
                    phone,
                    length: kind.and_then(|kind| kind.int("length")).unwrap_or(0),
                    kind: code,
                    again_at: time::now() + object.int("timeout").unwrap_or(0) as i64,
                    can_resend: object.get("next_type").is_some(),
                });
            }
            "auth.sentCodeSuccess" => {
                if let Some(authorization) = object.obj("authorization") {
                    self.authorized(phone, authorization);
                }
            }
            _ => self.login_failed("Telegram asks for a payment to send a code to this number. Use the QR code."),
        }
    }

    /// Asks for the code on another way: by text message, then by a call.
    pub fn resend_code(&self) {
        let LoginStep::Code { phone, .. } = self.login.get_untracked().step else { return };
        self.login_busy();
        let query =
            call("auth.resendCode").arg("phone_number", &phone).arg("phone_code_hash", self.code_hash.borrow().clone());
        self.try_ask(query, move |client, answer| client.code_sent(phone, answer));
    }

    pub fn submit_code(&self, code: &str) {
        let LoginStep::Code { phone, kind, .. } = self.login.get_untracked().step else { return };
        let code = code.trim().to_string();
        if code.is_empty() {
            return self.login_failed("Enter the code.");
        }
        self.login_busy();
        let query =
            call("auth.signIn").arg("phone_number", &phone).arg("phone_code_hash", self.code_hash.borrow().clone());
        let query = match kind {
            CodeKind::Email(_) => query.arg("email_verification", tl("emailVerificationCode").arg("code", code)),
            _ => query.arg("phone_code", code),
        };
        self.try_ask(query, move |client, answer| client.authorization_answer(phone, answer));
    }

    fn authorization_answer(&self, phone: String, answer: Result<TlValue, RpcError>) {
        match answer {
            Ok(value) => {
                if let Some(object) = value.as_obj() {
                    self.authorized(phone, object);
                }
            }
            Err(error) if error.is_session_password_needed() => self.ask_password(),
            Err(error) if error.message == "PHONE_NUMBER_UNOCCUPIED" => self.step(LoginStep::SignUp { phone }),
            Err(error) => self.login_failed(explain(&error)),
        }
    }

    fn authorized(&self, phone: String, authorization: &TlObject) {
        if authorization.name == "auth.authorizationSignUpRequired" {
            self.step(LoginStep::SignUp { phone });
        } else {
            self.signed_in(authorization);
        }
    }

    pub fn sign_up(&self, first_name: &str, last_name: &str) {
        let LoginStep::SignUp { phone } = self.login.get_untracked().step else { return };
        if first_name.trim().is_empty() {
            return self.login_failed("Enter a first name.");
        }
        self.login_busy();
        let query = call("auth.signUp")
            .arg("phone_number", &phone)
            .arg("phone_code_hash", self.code_hash.borrow().clone())
            .arg("first_name", first_name.trim())
            .arg("last_name", last_name.trim());
        self.try_ask(query, move |client, answer| client.authorization_answer(phone, answer));
    }

    pub fn sign_in_bot(&self, token: &str) {
        let token = token.trim().to_string();
        if !token.split_once(':').is_some_and(|(id, secret)| id.parse::<i64>().is_ok() && secret.len() >= 30) {
            return self.login_failed("A bot token looks like 123456789:AA…");
        }
        self.login_busy();
        let (id, hash) = {
            let session = self.net.session.borrow();
            (session.api_id, session.api_hash.clone())
        };
        let query = call("auth.importBotAuthorization")
            .arg("flags", 0)
            .arg("api_id", id)
            .arg("api_hash", hash)
            .arg("bot_auth_token", token);
        self.try_ask(query, |client, answer| client.authorization_answer(String::new(), answer));
    }

    // ---- The second password ----------------------------------------------------------------

    fn ask_password(&self) {
        self.login_busy();
        self.try_ask(call("account.getPassword"), |client, answer| match answer {
            Ok(value) => {
                if let Some(object) = value.as_obj() {
                    client.step(LoginStep::Password {
                        hint: convert::text(object, "hint"),
                        can_recover: object.flag("has_recovery"),
                    });
                }
            }
            Err(error) => client.login_failed(explain(&error)),
        });
    }

    pub fn submit_password(&self, password: &str) {
        if password.is_empty() {
            return self.login_failed("Enter the password.");
        }
        self.login_busy();
        let password = password.to_string();
        // The numbers of the check are good for one attempt, so they are fetched for each.
        self.try_ask(call("account.getPassword"), move |client, answer| {
            let check = answer.map_err(|error| explain(&error)).and_then(|value| {
                let object = value.as_obj().ok_or("Telegram sent no password data.")?;
                password_check(object, &password)
            });
            match check {
                Ok(check) => client.try_ask(call("auth.checkPassword").arg("password", check), |client, answer| {
                    client.authorization_answer(String::new(), answer);
                }),
                Err(error) => client.login_failed(error),
            }
        });
    }

    /// Asks for a code to the e-mail address of the account, to sign in without the password.
    pub fn recover_password(&self) {
        self.login_busy();
        self.try_ask(call("auth.requestPasswordRecovery"), |client, answer| match answer {
            Ok(value) => {
                let email = value.as_obj().map(|object| convert::text(object, "email_pattern")).unwrap_or_default();
                client.step(LoginStep::Recovery { email });
            }
            Err(error) => client.login_failed(explain(&error)),
        });
    }

    pub fn submit_recovery(&self, code: &str) {
        self.login_busy();
        self.try_ask(call("auth.recoverPassword").arg("code", code.trim()), |client, answer| {
            client.authorization_answer(String::new(), answer);
        });
    }

    // ---- In and out -------------------------------------------------------------------------

    pub(crate) fn signed_in(&self, authorization: &TlObject) {
        let Some(user) = authorization.obj("user").and_then(convert::user) else {
            return self.login_failed("Telegram answered without an account.");
        };
        {
            let mut session = self.net.session.borrow_mut();
            session.authorized = true;
            session.user_id = Some(user.id);
            session.user_name = Some(user.name());
            session.user_handle = Some(user.username.clone());
            session.user_phone = Some(user.phone.clone());
        }
        self.net.save_session();
        self.change(Part::ALL, |store| store.upsert_user(user));
        self.step(LoginStep::Phone);
        self.start_live();
    }

    /// Signs the account out on the server and forgets it on this device.
    pub fn sign_out(&self) {
        if self.is_demo() {
            self.forget_notifications();
            self.forget_web_apps();
            self.reset_store();
            self.publish_unread();
            return self.begin_login();
        }
        self.try_ask(call("auth.logOut"), |client, _| {
            client.forget_account();
        });
    }
}

/// Answers the question of the server with a proof that the password is known.
pub(crate) fn password_check(object: &TlObject, password: &str) -> Result<Tl, String> {
    let algorithm = object
        .obj("current_algo")
        .filter(|algorithm| algorithm.name.starts_with("passwordKdfAlgoSHA256"))
        .ok_or("This kind of password check is not supported.")?;
    let prime = algorithm.bytes("p").unwrap_or_default();
    let base = algorithm.int("g").unwrap_or(0);
    // A prime that is not the published one could be chosen to reveal the password.
    if !is_known_prime(prime) || !(2..=7).contains(&base) {
        return Err("Telegram sent numbers that are not safe to use.".into());
    }
    let (proof, public) = compute_srp_2fa(
        algorithm.bytes("salt1").unwrap_or_default(),
        algorithm.bytes("salt2").unwrap_or_default(),
        prime,
        base,
        object.bytes("srp_B").unwrap_or_default(),
        &random_array::<256>(),
        password.as_bytes(),
    );
    Ok(tl("inputCheckPasswordSRP")
        .arg("srp_id", object.long("srp_id").unwrap_or(0))
        .arg("A", public.to_vec())
        .arg("M1", proof.to_vec()))
}
