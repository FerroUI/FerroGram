//! The apps of bots in the menus: how they get there, and how they are opened.

use crate::common::*;
use crate::choose::{can_write, choose};
use crate::mini_app;
use ferrogram_client::WebAppDoor;
use ferrogram_core::{AppPlaces, MenuApp};

/// Where the terms of such apps are.
const TERMS: &str = "telegram.org/tos/mini-apps";

fn apps() -> Vec<MenuApp> {
    untrack(|| client().read(Part::ACCOUNT, |store| store.menu_apps.clone()))
}

/// What the menu beside the input offers in a chat.
pub fn attach_entries(peer: PeerId) -> Vec<Entry> {
    let fitting: Vec<MenuApp> = {
        let (apps, client) = (apps(), client());
        let store = client.store.borrow();
        apps.into_iter().filter(|app| app.fits(&store, peer)).collect()
    };
    let one = |app: MenuApp| entry(icons::DEVICES, app.name.clone(), move || open(peer, &app, String::new()));
    let entries: Vec<Entry> = fitting.into_iter().map(one).collect();
    match entries.is_empty() {
        true => entries,
        false => std::iter::once(Entry::Line).chain(entries).collect(),
    }
}

/// The names of the apps in the main menu, and what opens them.
pub fn main_apps() -> Vec<(String, Act)> {
    let one = |app: MenuApp| (app.name.clone(), act(move || open_main(&app)));
    apps().into_iter().filter(|app| app.main).map(one).collect()
}

fn open_main(app: &MenuApp) {
    let bot = app.bot;
    let go = act(move || mini_app::open_button(PeerId::user(bot), bot, WebAppDoor::Side));
    match app.terms {
        true => ask(app.clone(), go),
        false => go(),
    }
}

/// Opens an app in a chat.
fn open(peer: PeerId, app: &MenuApp, start: String) {
    let bot = app.bot;
    let go = act(move || mini_app::open_button(peer, bot, WebAppDoor::Attach { start: start.clone() }));
    match app.terms {
        true => ask(app.clone(), go),
        false => go(),
    }
}

/// Puts an app into the menus once the user has said yes, and goes on.
fn ask(app: MenuApp, then: Act) {
    let title = client().chat_title(PeerId::user(app.bot));
    let place = match (app.places.is_some(), app.main) {
        (true, true) => "the attachment menu and the main menu",
        (_, true) => "the main menu",
        _ => "the attachment menu",
    };
    let mut text = match app.added {
        true => format!("The app of {title} is not made by Telegram."),
        false => format!("{title} gets an entry in {place}. Its page sees your name, your username and your profile photo."),
    };
    if app.terms && !app.added {
        text += " It is not made by Telegram.";
    }
    if app.writes && !app.added {
        text += " It may send you messages.";
    }
    let terms = app.terms.then(|| format!("I accept the terms at {TERMS}"));
    let (heading, yes) = if app.added { (format!("Open {title}?"), "Open") } else { (format!("Add {title} to the menu?"), "Add") };
    ui().ask_first(&heading, &text, yes, terms, move |accepted| {
        if app.terms && !accepted {
            return client().say("It can be used once its terms are accepted.");
        }
        mini_app::remember(app.bot);
        let then = then.clone();
        client().put_menu_app(&app, true, move || then());
    });
}

/// Follows a link to the app of a bot: into the chat in front, into another one, or into one that
/// is chosen first.
pub fn open_link(bot: PeerId, chat: Option<PeerId>, start: String, places: Option<AppPlaces>) {
    client().look_at_menu_app(bot.bare(), move |app| {
        let (added, title) = (app.added, client().chat_title(bot));
        let known = app.clone();
        let go = act(move || {
            if let Some(places) = places {
                let (app, start, bot) = (known.clone(), start.clone(), known.bot);
                let may = {
                    let app = app.clone();
                    move |store: &Store, peer: PeerId| can_write(store, peer) && app.fits(store, peer) && places.hold(store, peer, bot)
                };
                return choose(format!("Open {} in", app.name), "No chat for this app", may, move |peer| {
                    ui().open_peer(peer);
                    open(peer, &app, start.clone());
                });
            }
            let here = chat.or_else(|| untrack(|| ui().current()).map(|key| key.peer));
            let fits = |peer: &PeerId| known.fits(&client().store.borrow(), *peer);
            match here.filter(fits) {
                Some(peer) => {
                    if chat.is_some() {
                        ui().open_peer(peer);
                    }
                    mini_app::open_button(peer, known.bot, WebAppDoor::Attach { start: start.clone() });
                }
                None if added => client().say(format!("{title} cannot be used in this chat.")),
                None => client().say(format!("{title} is in the menu now.")),
            }
        });
        match app.added && !app.terms {
            true => go(),
            false => ask(app, go),
        }
    });
}

fn is_added(bot: i64) -> bool {
    client().read(Part::ACCOUNT, |store| store.menu_apps.iter().any(|app| app.bot == bot))
}

/// An entry that takes the app of a bot out of the menus, when it is there.
pub fn take_out(bot: i64) -> Option<Entry> {
    let app = apps().into_iter().find(|app| app.bot == bot)?;
    Some(entry(icons::CLOSE, "Remove from the menu", move || client().put_menu_app(&app, false, || {})))
}

/// The switch in the profile of a bot that has such an app.
#[component(rerender)]
pub fn MenuAppRow(peer: PeerId) -> Element {
    let bot = peer.bare();
    let on = is_added(bot);
    let change: Rc<dyn Fn(bool)> = Rc::new(move |on| {
        client().look_at_menu_app(bot, move |app| match on {
            true => ask(app, act(|| {})),
            false => client().put_menu_app(&app, false, || {}),
        });
    });
    rsx! {
        Card {
            SwitchRow { title: "App in the menu", icon: icons::DEVICES, on, change }
        }
    }
}
