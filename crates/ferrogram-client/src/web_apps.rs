//! The pages of bots, which Telegram calls mini apps: how one is asked for, and what it may do with
//! the account it is opened for.

use crate::convert;
use crate::host::host;
use crate::{explain, Client};
use ferrogram_core::demo::DEMO_BOT;
use ferrogram_core::*;
use ferrogram_mtproto::{call, random_i64, tl, RpcError, TlObject, TlValue};

/// How the page of a bot was opened.
#[derive(Clone, Debug, PartialEq)]
pub enum WebAppDoor {
    /// A button below a message.
    Message { url: String },
    /// A button of the keyboard of the bot: the page may send it data. The text is the one of the button.
    Keyboard { url: String, text: String },
    /// The button beside the input.
    Menu { url: String },
    /// The main page of the bot, with the parameter of the link.
    Main { start: String },
    /// A page of the bot that has a name of its own.
    Named { name: String, start: String },
    /// The menu beside the input, in the chat that is open.
    Attach { start: String },
    /// The main menu.
    Side,
    /// The game of a message. It is no mini app: it only gets the address the bot answers with.
    Game { message: MessageId, title: String },
}

/// A page to show.
#[derive(Clone, Debug, PartialEq)]
pub enum WebAppPage {
    Address(String),
    /// A page of the demo.
    Text(&'static str),
}

/// An open page of a bot.
#[derive(Clone, Debug, PartialEq)]
pub struct WebApp {
    pub bot: i64,
    /// The chat it was opened in.
    pub peer: PeerId,
    pub title: String,
    pub door: WebAppDoor,
    pub page: WebAppPage,
    /// The server keeps the page signed in as long as it hears of this.
    query: Option<i64>,
    /// It wants the whole height at once, or the whole screen.
    pub tall: bool,
    pub full: bool,
}

/// A page that is opened for the first time and what it asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct FirstLook {
    pub wants_to_write: bool,
}

/// The longest data a page may keep on this device, in characters.
const MOST_KEPT: usize = 200_000;

const DEMO_PAGE: &str = include_str!("demo_app.html");
const DEMO_GAME: &str = include_str!("demo_game.html");

impl Client {
    /// Asks for the page of a bot, signed in with this account. `colors` is the palette as JSON.
    pub fn open_web_app(
        &self,
        peer: PeerId,
        bot: i64,
        door: WebAppDoor,
        colors: &str,
        may_write: bool,
        done: impl FnOnce(WebApp) + 'static,
    ) {
        let title = self.store.borrow().users.get(&bot).map(User::name).unwrap_or_else(|| "Mini app".into());
        let mut app =
            WebApp { bot, peer, title, door, page: WebAppPage::Text(DEMO_PAGE), query: None, tall: false, full: false };
        if let WebAppDoor::Game { message, title } = &app.door {
            app.title = title.clone();
            if !self.is_live() {
                app.page = WebAppPage::Text(DEMO_GAME);
                return done(app);
            }
            let query = call("messages.getBotCallbackAnswer").flag("game", true).arg("peer", self.input_peer(peer)).arg("msg_id", message.server_id().unwrap_or(0));
            return self.ask(query, move |client, value| {
                let url = value.as_obj().and_then(|object| object.str("url")).filter(|url| url.starts_with("https://"));
                let Some(url) = url else { return client.complain("The game did not start.") };
                app.page = WebAppPage::Address(url.to_string());
                done(app);
            });
        }
        if !self.is_live() {
            return match bot == DEMO_BOT {
                true => done(app),
                false => self.say("This bot has no page in the demo."),
            };
        }
        let user = self.input_user(bot);
        let query = match &app.door {
            WebAppDoor::Message { url } => {
                call("messages.requestWebView").arg("peer", self.input_peer(peer)).arg("bot", user).arg("url", url)
            }
            WebAppDoor::Menu { url } => call("messages.requestWebView")
                .flag("from_bot_menu", true)
                .arg("peer", self.input_peer(peer))
                .arg("bot", user)
                .arg("url", url),
            WebAppDoor::Attach { start } => {
                let query = call("messages.requestWebView").arg("peer", self.input_peer(peer)).arg("bot", user);
                query.arg("start_param", Some(start).filter(|start| !start.is_empty()))
            }
            WebAppDoor::Side => call("messages.requestSimpleWebView").flag("from_side_menu", true).arg("bot", user),
            WebAppDoor::Keyboard { url, .. } => call("messages.requestSimpleWebView").arg("bot", user).arg("url", url),
            WebAppDoor::Main { start } => {
                let query = call("messages.requestMainWebView").arg("peer", self.input_peer(peer)).arg("bot", user);
                query.arg("start_param", Some(start).filter(|start| !start.is_empty()))
            }
            WebAppDoor::Game { .. } => return,
            WebAppDoor::Named { name, start } => {
                let named = tl("inputBotAppShortName").arg("bot_id", user).arg("short_name", name);
                call("messages.requestAppWebView")
                    .flag("write_allowed", may_write)
                    .arg("peer", self.input_peer(peer))
                    .arg("app", named)
                    .arg("start_param", Some(start).filter(|start| !start.is_empty()))
            }
        };
        let query = query.arg("theme_params", tl("dataJSON").arg("data", colors)).arg("platform", "web");
        self.ask(query, move |client, value| {
            let object = value.as_obj();
            let url = object.and_then(|object| object.str("url")).filter(|url| url.starts_with("https://"));
            let (Some(object), Some(url)) = (object, url) else { return client.complain("The mini app did not open.") };
            app.page = WebAppPage::Address(url.to_string());
            app.query = object.long("query_id");
            (app.tall, app.full) = (object.flag("fullsize"), object.flag("fullscreen"));
            done(app);
        });
    }

    /// What a page with a name of its own asks for before it is opened the first time.
    pub fn look_at_web_app(&self, bot: i64, name: &str, done: impl FnOnce(FirstLook) + 'static) {
        if !self.is_live() {
            return done(FirstLook { wants_to_write: false });
        }
        let named = tl("inputBotAppShortName").arg("bot_id", self.input_user(bot)).arg("short_name", name);
        self.try_ask(call("messages.getBotApp").arg("app", named).arg("hash", 0i64), move |client, answer| match answer {
            Ok(value) => {
                let wants = value.as_obj().is_some_and(|object| object.flag("request_write_access"));
                done(FirstLook { wants_to_write: wants });
            }
            Err(error) if error.message == "BOT_APP_INVALID" => client.complain("This mini app does not exist."),
            Err(error) => client.complain(explain(&error)),
        });
    }

    /// Tells the server that the page is still open. `done` runs when the server has closed it.
    pub fn keep_web_app(&self, app: &WebApp, closed: impl FnOnce() + 'static) {
        let Some(query) = app.query.filter(|_| self.is_live()) else { return };
        let call = call("messages.prolongWebView")
            .arg("peer", self.input_peer(app.peer))
            .arg("bot", self.input_user(app.bot))
            .arg("query_id", query);
        self.try_ask(call, move |_, answer| {
            if answer.is_err_and(|error| error.message == "QUERY_ID_INVALID") {
                closed();
            }
        });
    }

    /// Sends the bot what its page made, and closes the page with it.
    pub fn send_web_app_data(&self, app: &WebApp, data: &str) -> bool {
        let WebAppDoor::Keyboard { text, .. } = &app.door else { return false };
        if data.is_empty() || data.len() > 4096 {
            return false;
        }
        if self.is_live() {
            let query = call("messages.sendWebViewData")
                .arg("bot", self.input_user(app.bot))
                .arg("random_id", random_i64())
                .arg("button_text", text)
                .arg("data", data);
            self.act(query);
        } else {
            self.say("The demo bot got the data.");
        }
        true
    }

    /// Whether a bot may write to this account.
    pub fn bot_can_write(&self, bot: i64, done: impl FnOnce(bool) + 'static) {
        if !self.is_live() {
            return done(false);
        }
        self.try_ask(call("bots.canSendMessage").arg("bot", self.input_user(bot)), |_, answer| {
            done(is_true(&answer));
        });
    }

    pub fn let_bot_write(&self, bot: i64, done: impl FnOnce(bool) + 'static) {
        if !self.is_live() {
            return done(true);
        }
        self.try_ask(call("bots.allowSendMessage").arg("bot", self.input_user(bot)), |client, answer| {
            if let Ok(value) = &answer {
                client.apply_updates(value);
            }
            done(answer.is_ok());
        });
    }

    /// Runs a method of the bot for its page, such as its storage in the cloud.
    pub fn web_app_method(
        &self,
        bot: i64,
        method: &str,
        parameters: &str,
        done: impl FnOnce(Result<String, String>) + 'static,
    ) {
        if !self.is_live() {
            return done(Err("METHOD_INVALID".into()));
        }
        let query = call("bots.invokeWebViewCustomMethod")
            .arg("bot", self.input_user(bot))
            .arg("custom_method", method)
            .arg("params", tl("dataJSON").arg("data", parameters));
        self.try_ask(query, |_, answer| {
            done(match answer {
                Ok(value) => Ok(value.as_obj().map(|object| convert::text(object, "data")).unwrap_or_default()),
                Err(error) => Err(error.message),
            });
        });
    }

    /// Whether a page may offer a file of an address.
    pub fn may_offer_file(&self, bot: i64, name: &str, url: &str, done: impl FnOnce(bool) + 'static) {
        if !self.is_live() {
            return done(false);
        }
        let query = call("bots.checkDownloadFileParams")
            .arg("bot", self.input_user(bot))
            .arg("file_name", name)
            .arg("url", url);
        self.try_ask(query, |_, answer| done(is_true(&answer)));
    }

    // ---- What a page keeps on this device ---------------------------------------------------

    fn kept_by(&self, bot: i64) -> String {
        format!("app-{}-{bot}", self.me())
    }

    /// Where the bots are listed whose pages keep something for this account.
    fn keepers(&self) -> String {
        format!("apps-{}", self.me())
    }

    /// Removes what the pages of all bots kept for this account.
    pub(crate) fn forget_web_apps(&self) {
        let list = self.keepers();
        for bot in kept(&list).keys().filter_map(|bot| bot.parse().ok()) {
            self.forget_web_app_values(bot);
        }
        host().remove(&list);
    }

    pub fn web_app_value(&self, bot: i64, key: &str) -> Option<String> {
        kept(&self.kept_by(bot)).get(key).and_then(|value| value.as_str()).map(str::to_string)
    }

    /// Keeps a value, or forgets it. It tells whether there was room.
    pub fn keep_web_app_value(&self, bot: i64, key: &str, value: Option<&str>) -> bool {
        let place = self.kept_by(bot);
        let mut all = kept(&place);
        match value {
            Some(value) => all.insert(key.to_string(), value.into()),
            None => all.remove(key),
        };
        let text = serde_json::Value::Object(all).to_string();
        let fits = text.len() <= MOST_KEPT;
        if fits {
            let list = self.keepers();
            let mut bots = kept(&list);
            if bots.insert(bot.to_string(), true.into()).is_none() {
                host().save(&list, &serde_json::Value::Object(bots).to_string());
            }
            host().save(&place, &text);
        }
        fits
    }

    pub fn forget_web_app_values(&self, bot: i64) {
        host().remove(&self.kept_by(bot));
    }

    // ---- The button beside the input --------------------------------------------------------

    pub(crate) fn take_menu_button(&self, bot: i64, button: Option<&TlObject>) {
        let menu = button.and_then(convert::bot_menu);
        self.change(crate::Part::CHATS, |store| {
            if let Some(user) = store.users.get_mut(&bot) {
                user.menu = menu;
            }
        });
    }

    /// The server took the answer of a page: it closes.
    pub(crate) fn web_app_answered(&self, query: i64) {
        self.answered.set(Some(query));
    }

    /// Whether the server took the answer of this page. It changes when that happens.
    pub fn is_web_app_answered(&self, app: &WebApp) -> bool {
        app.query.is_some() && self.answered.get() == app.query
    }
}

fn kept(place: &str) -> serde_json::Map<String, serde_json::Value> {
    let text = host().load(place).unwrap_or_default();
    match serde_json::from_str(&text) {
        Ok(serde_json::Value::Object(all)) => all,
        _ => serde_json::Map::new(),
    }
}

/// Whether the server said yes.
fn is_true(answer: &Result<TlValue, RpcError>) -> bool {
    matches!(answer, Ok(TlValue::Bool(true)))
}
