//! The apps of bots in the menus: how they get there, and how they are opened.

use crate::common::*;
use crate::dialogs::{close, Sheet};
use crate::mini_app;
use crate::people::{PeerAction, PeerRow};
use ferrogram_client::WebAppDoor;
use ferrogram_controls::reading::room;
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
pub fn open_link(bot: PeerId, chat: Option<PeerId>, start: String, choose: Option<AppPlaces>) {
    client().look_at_menu_app(bot.bare(), move |app| {
        let (added, title) = (app.added, client().chat_title(bot));
        let known = app.clone();
        let go = act(move || {
            if let Some(choose) = choose {
                return ui().show(Dialog::AppPlace { app: known.clone(), start: start.clone(), choose });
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

/// The chats an app can be opened in.
#[component(rerender)]
pub fn AppPlaceDialog(app: MenuApp, start: String, choose: AppPlaces) -> Element {
    let query = use_signal(String::new);
    let now = client().minute.get();
    let found = query.get();
    let list: Vec<PeerId> = client().read(Part::CHATS, |store| {
        let may = |peer: &PeerId| {
            let open = store.chats.get(peer).is_none_or(|chat| chat.can_send() && !chat.left);
            open && app.fits(store, *peer) && choose.hold(store, *peer, app.bot)
        };
        match found.trim().is_empty() {
            true => store.chat_list(0, now).into_iter().filter(may).collect(),
            false => store.search_peers(&found).into_iter().filter(may).take(60).collect(),
        }
    });
    let (count, empty) = (list.len(), list.is_empty());
    let title = format!("Open {} in", app.name);
    let row = RowMaker(Rc::new(move |index| {
        let (app, start) = (app.clone(), start.clone());
        let press = PeerAction(Rc::new(move |peer| {
            let (app, start) = (app.clone(), start.clone());
            close();
            ui().open_peer(peer);
            open(peer, &app, start);
        }));
        (Key::from(list[index].0), rsx! { Border { padding: (10.0, 1.0), PeerRow { peer: list[index], press } } })
    }));
    rsx! {
        Sheet {
            title,
            full: true,
            Grid {
                row_definitions: "Auto,*",
                height: 430.0,
                Decorator { margin: (16.0, 0.0, 16.0, 8.0), SearchField { value: query, hint: "Search chats", focus: !ui().is_phone() } }
                Decorator {
                    Grid.row: 1,
                    if empty {
                        Empty { icon: icons::SEARCH, title: "No chat for this app" }
                    } else {
                        Rows { count, row_height: room(56.0, &[Font::BODY, Font::CAPTION]), row }
                    }
                }
            }
        }
    }
}
