//! The apps of bots that the user has in the menus.

use crate::convert::{self, objects};
use crate::{explain, Client, Part};
use ferrogram_core::*;
use ferrogram_mtproto::{call, TlObject};

const NONE: &str = "This bot has no app for the menus.";

fn menu_app(object: &TlObject) -> Option<MenuApp> {
    let places = object.flag("show_in_attach_menu").then(|| {
        let has = |name: &str| objects(object, "peer_types").any(|kind| kind.name == name);
        AppPlaces {
            own: has("attachMenuPeerTypeSameBotPM"),
            bots: has("attachMenuPeerTypeBotPM"),
            people: has("attachMenuPeerTypePM"),
            groups: has("attachMenuPeerTypeChat"),
            channels: has("attachMenuPeerTypeBroadcast"),
        }
    });
    Some(MenuApp {
        bot: object.long("bot_id")?,
        name: convert::text(object, "short_name"),
        places,
        main: object.flag("show_in_side_menu"),
        terms: object.flag("side_menu_disclaimer_needed"),
        writes: object.flag("request_write_access"),
        added: !object.flag("inactive"),
    })
}

impl Client {
    pub(crate) fn load_menu_apps(&self) {
        self.try_ask(call("messages.getAttachMenuBots").arg("hash", 0i64), |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj().filter(|object| object.name == "attachMenuBots") else { return };
            client.take_people(object);
            let apps: Vec<MenuApp> = objects(object, "bots").filter_map(menu_app).filter(|app| app.added).collect();
            client.change(Part::ACCOUNT, |store| store.menu_apps = apps);
        });
    }

    /// Asks what the app of a bot is for. It says so when the bot has none.
    pub fn look_at_menu_app(&self, bot: i64, done: impl FnOnce(MenuApp) + 'static) {
        if !self.is_live() {
            let known = self.store.borrow().menu_apps.iter().find(|app| app.bot == bot).cloned();
            return match known.or_else(|| Some(demo::menu_app()).filter(|app| app.bot == bot)) {
                Some(app) => done(app),
                None => self.say(NONE),
            };
        }
        self.try_ask(call("messages.getAttachMenuBot").arg("bot", self.input_user(bot)), move |client, answer| match answer {
            Ok(value) => {
                let Some(object) = value.as_obj() else { return };
                client.take_people(object);
                if let Some(app) = object.obj("bot").and_then(menu_app) {
                    done(app);
                }
            }
            Err(error) if error.message == "BOT_INVALID" => client.complain(NONE),
            Err(error) => client.complain(explain(&error)),
        });
    }

    /// Puts the app of a bot into the menus, or takes it out.
    pub fn put_menu_app(&self, app: &MenuApp, on: bool, done: impl FnOnce() + 'static) {
        let writes = on && app.writes;
        // Who adds it has accepted its terms.
        let app = MenuApp { added: on, terms: app.terms && !on, ..app.clone() };
        let bot = app.bot;
        let put = move |client: &Client| {
            client.change(Part::ACCOUNT, |store| {
                store.menu_apps.retain(|known| known.bot != bot);
                if on {
                    store.menu_apps.push(app);
                }
            });
            done();
        };
        if !self.is_live() {
            return put(self);
        }
        let query = call("messages.toggleBotInAttachMenu").flag("write_allowed", writes).arg("bot", self.input_user(bot)).arg("enabled", on);
        self.ask(query, move |client, _| put(client));
    }
}
