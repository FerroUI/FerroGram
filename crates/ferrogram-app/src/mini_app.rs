//! The pages of bots, which Telegram calls mini apps, in a window of their own over the chats.
//!
//! The page is shown by the web engine of the system and talks to the application with the messages
//! that the script of Telegram for these pages sends. What it asks for is drawn by the application:
//! the buttons below it, its questions and its menu lie above the page.

use crate::common::*;
use crate::web::{PageSource, WebPlace};
use ferrogram_client::{WebApp, WebAppDoor, WebAppPage};
use ferrogram_controls::reading::room;
use ferrogram_core::BotMenu;
use ferroui_base::input::platform::ClipboardExtensions;
use ferroui_base::threading::Dispatcher;
use ferroui_controls::{HapticFeedback, HapticFeedbackType, TopLevel};
use ferroui_controls_webview::{NewWindowRequestedEventArgs, WebMessageReceivedEventArgs, WebView2, WebViewFrameAccess};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

/// Gives a page the two things that Telegram's script for these pages looks for: where to send its
/// events, and the events of the application.
const SCRIPT: &str = r#"(function () {
  var view = window.chrome && window.chrome.webview;
  if (!view || window.TelegramWebviewProxy || FRAMED) return;
  window.TelegramWebviewProxy = {
    postEvent: function (type, data) {
      var value = null;
      try { value = JSON.parse(data); } catch (error) { /* an event without data */ }
      view.postMessage(JSON.stringify({ eventType: type, eventData: value }));
    }
  };
  view.addEventListener("message", function (event) {
    var message = event.data;
    try { if (typeof message === "string") message = JSON.parse(message); } catch (error) { return; }
    var telegram = window.Telegram && window.Telegram.WebView;
    if (message && message.eventType && telegram) telegram.receiveEvent(message.eventType, message.eventData);
  });
})();"#;

/// In the browser every page is in a frame; elsewhere the script is for the page itself only.
fn script() -> String {
    SCRIPT.replace("FRAMED", if cfg!(target_family = "wasm") { "false" } else { "window !== window.top" })
}

/// A button below the page.
#[derive(Clone, Debug, Default, PartialEq)]
struct FootButton {
    shown: bool,
    active: bool,
    busy: bool,
    text: String,
    fill: Option<u32>,
    ink: Option<u32>,
    /// Where the second button is, beside or around the first.
    place: FootPlace,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum FootPlace {
    #[default]
    Left,
    Right,
    Top,
    Bottom,
}

/// The first moment of a question about what a page may have. A page chooses when it asks, and a
/// second click that was meant for the page would answer.
const UNREAD: Duration = Duration::from_millis(600);

/// A question over the page, of the page or about it.
struct Asked {
    title: String,
    text: String,
    buttons: Vec<Answer>,
    /// It was closed without an answer.
    closed: Rc<dyn Fn()>,
    /// Buttons answer from here on.
    from: Instant,
}

struct Answer {
    text: String,
    look: &'static str,
    run: Act,
}

/// A colour of a bar: one of the theme, or one the page chose.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ground {
    Theme { second: bool },
    Own(u32),
}

impl Ground {
    fn color(self, p: Palette) -> u32 {
        match self {
            Self::Theme { second: false } => p.surface_bg,
            Self::Theme { second: true } => p.card_bg,
            Self::Own(color) => color,
        }
    }

    /// The text that is readable on it.
    fn ink(self, p: Palette) -> u32 {
        match self {
            Self::Theme { .. } => p.text_primary,
            Self::Own(color) => readable(color),
        }
    }
}

fn readable(color: u32) -> u32 {
    let part = |shift: u32, weight: f64| f64::from((color >> shift) & 0xFF) * weight;
    if part(16, 0.299) + part(8, 0.587) + part(0, 0.114) > 150.0 { 0xFF11_1111 } else { 0xFFFF_FFFF }
}

/// An open page and what it has asked for.
pub struct MiniApp {
    pub app: WebApp,
    number: u64,
    view: RefCell<Option<Ref<WebView2>>>,
    subscriptions: RefCell<Vec<Box<dyn std::any::Any>>>,
    main: Signal<FootButton>,
    second: Signal<FootButton>,
    /// The page wants the arrow back, and the settings in the menu.
    back: Signal<bool>,
    settings: Signal<bool>,
    /// The page can be seen, or is taken to be there.
    ready: Signal<bool>,
    /// It has said nothing for a while: it may refuse to be shown in a frame.
    silent: Signal<bool>,
    full: Signal<bool>,
    tall: Signal<bool>,
    /// It waits at the edge of the window.
    pub small: Signal<bool>,
    header: Signal<Ground>,
    ground: Signal<Ground>,
    foot: Signal<Ground>,
    asked: Signal<Option<Rc<Asked>>>,
    asks_to_close: Cell<bool>,
    heard: Cell<bool>,
    size: Cell<(f64, f64)>,
}

ferroui_base::ferro_thread_local! {
    static NUMBER: Cell<u64> = const { Cell::new(0) };
}

/// Opens the page of a bot. Another page that is open gives way to it.
pub fn open(peer: PeerId, bot: i64, door: WebAppDoor) {
    open_page(peer, bot, door, false);
}

fn open_page(peer: PeerId, bot: i64, door: WebAppDoor, may_write: bool) {
    let colors = untrack(|| theme_colors(theme().palette())).to_string();
    client().open_web_app(peer, bot, door, &colors, may_write, |app| {
        let ui = ui();
        let number = NUMBER.with(|number| {
            number.set(number.get() + 1);
            number.get()
        });
        // A game says nothing until it is over.
        let game = matches!(app.door, WebAppDoor::Game { .. });
        let app = ui.in_owner(|| {
            let plain = Ground::Theme { second: false };
            Rc::new(MiniApp {
                number,
                view: RefCell::new(None),
                subscriptions: RefCell::default(),
                main: signal(FootButton::default()),
                second: signal(FootButton::default()),
                back: signal(false),
                settings: signal(false),
                ready: signal(game),
                silent: signal(false),
                full: signal(app.full),
                tall: signal(app.tall),
                small: signal(false),
                header: signal(plain),
                ground: signal(plain),
                foot: signal(plain),
                asked: signal(None),
                asks_to_close: Cell::new(false),
                heard: Cell::new(game),
                size: Cell::new((0.0, 0.0)),
                app,
            })
        });
        ui.dialog.set(None);
        ui.app.set(Some(app.clone()));
        keep_alive(Rc::downgrade(&app));
        if cfg!(target_family = "wasm") {
            let app = Rc::downgrade(&app);
            ferrogram_client::host::after(Duration::from_secs(9), move || {
                if let Some(app) = app.upgrade().filter(|app| !app.heard.get()) {
                    app.ready.set(true);
                    app.silent.set(true);
                }
            });
        }
    });
}

/// Opens a page of a bot that a link leads to, after a question the first time.
pub fn open_link(bot: PeerId, name: Option<String>, start: String) {
    let peer = untrack(|| ui().current()).map_or(bot, |key| key.peer);
    let known = client().settings.with_untracked(|settings| settings.known_apps.contains(&bot.bare()));
    let door = match &name {
        Some(name) => WebAppDoor::Named { name: name.clone(), start },
        None => WebAppDoor::Main { start },
    };
    let ask = move |wants_to_write: bool| {
        let title = client().chat_title(bot);
        let door = door.clone();
        let go = move |may_write: bool| {
            remember(bot.bare());
            open_page(peer, bot.bare(), door.clone(), may_write);
        };
        if known {
            return go(false);
        }
        let text = format!("{title} opens a page of its own. It sees your name, your username and your profile photo.");
        match wants_to_write {
            true => ui().ask_first(&format!("Open {title}?"), &text, "Open", Some("Let it send me messages".into()), go),
            false => ui().ask_first(&format!("Open {title}?"), &text, "Open", None, go),
        }
    };
    match name {
        Some(name) => client().look_at_web_app(bot.bare(), &name, move |look| ask(look.wants_to_write)),
        None => ask(false),
    }
}

/// Starts the game of a message in a page of its own.
pub fn play(message: &MessageRef) {
    let Some(Media::Game { title, .. }) = &message.media else { return };
    let named = (!message.via_bot.is_empty()).then(|| {
        let client = client();
        let store = client.store.borrow();
        store.users.values().find(|user| user.username.eq_ignore_ascii_case(&message.via_bot)).map(|user| user.id)
    });
    let bot = named.flatten().or(message.sender.filter(|sender| sender.is_user()).map(PeerId::bare)).unwrap_or(message.peer.bare());
    open_button(message.peer, bot, WebAppDoor::Game { message: message.id, title: title.clone() });
}

/// Opens the page of a button, after a question when the bot has shown none before.
pub fn open_button(peer: PeerId, bot: i64, door: WebAppDoor) {
    if client().settings.with_untracked(|settings| settings.known_apps.contains(&bot)) {
        return open(peer, bot, door);
    }
    let title = client().chat_title(PeerId::user(bot));
    let text = format!("{title} opens a page of its own. It sees your name, your username and your profile photo.");
    ui().ask_first(&format!("Open {title}?"), &text, "Open", None, move |_| {
        remember(bot);
        open(peer, bot, door.clone());
    });
}

pub fn remember(bot: i64) {
    client().set(|settings| {
        if !settings.known_apps.contains(&bot) {
            settings.known_apps.push(bot);
        }
    });
}

/// Tells the server every minute that the page is still open.
fn keep_alive(app: std::rc::Weak<MiniApp>) {
    ferrogram_client::host::after(Duration::from_secs(60), move || {
        let Some(open) = app.upgrade().filter(|app| app.is_open()) else { return };
        client().keep_web_app(&open.app, {
            let app = app.clone();
            move || {
                if let Some(app) = app.upgrade() {
                    app.close();
                }
            }
        });
        keep_alive(app);
    });
}

// ---- What a page may say --------------------------------------------------------------------

fn words_of<'a>(data: &'a Value, name: &str) -> &'a str {
    data.get(name).and_then(Value::as_str).unwrap_or("")
}

fn is_set(data: &Value, name: &str) -> Option<bool> {
    data.get(name).and_then(Value::as_bool)
}

/// A colour such as `#1a2b3c`.
fn parse_color(text: &str) -> Option<u32> {
    let digits = text.strip_prefix('#')?;
    match digits.len() {
        6 => u32::from_str_radix(digits, 16).ok().map(|color| 0xFF00_0000 | color),
        3 => {
            let short = u32::from_str_radix(digits, 16).ok()?;
            let wide = |shift: u32| ((short >> shift) & 0xF) * 0x11;
            Some(0xFF00_0000 | wide(8) << 16 | wide(4) << 8 | wide(0))
        }
        _ => None,
    }
}

fn ground_of(data: &Value) -> Ground {
    match (parse_color(words_of(data, "color")), words_of(data, "color_key")) {
        (Some(color), _) => Ground::Own(color),
        (None, key) => Ground::Theme { second: key == "secondary_bg_color" },
    }
}

/// What a page says about a button below it. What it does not name stays.
fn foot_button(before: &FootButton, data: &Value) -> FootButton {
    let text = words_of(data, "text");
    FootButton {
        shown: is_set(data, "is_visible").unwrap_or(before.shown),
        active: is_set(data, "is_active").unwrap_or(before.active),
        busy: is_set(data, "is_progress_visible").unwrap_or(before.busy),
        text: if text.is_empty() { before.text.clone() } else { text.to_string() },
        fill: parse_color(words_of(data, "color")).or(before.fill),
        ink: parse_color(words_of(data, "text_color")).or(before.ink),
        place: match words_of(data, "position") {
            "right" => FootPlace::Right,
            "top" => FootPlace::Top,
            "bottom" => FootPlace::Bottom,
            "left" => FootPlace::Left,
            _ => before.place,
        },
    }
}

fn haptic(data: &Value) -> Option<HapticFeedbackType> {
    Some(match (words_of(data, "type"), words_of(data, "impact_style"), words_of(data, "notification_type")) {
        ("selection_change", ..) => HapticFeedbackType::SelectionChanged,
        ("impact", "heavy" | "rigid", _) => HapticFeedbackType::LongPress,
        ("impact", ..) => HapticFeedbackType::Click,
        ("notification", _, "success") => HapticFeedbackType::Confirm,
        ("notification", ..) => HapticFeedbackType::Reject,
        _ => return None,
    })
}

/// The colours of the theme under the names these pages know.
fn theme_colors(p: Palette) -> Value {
    let hex = |color: u32| format!("#{:06x}", color & 0xFF_FFFF);
    json!({
        "bg_color": hex(p.surface_bg),
        "secondary_bg_color": hex(p.card_bg),
        "section_bg_color": hex(p.card_bg),
        "header_bg_color": hex(p.surface_bg),
        "bottom_bar_bg_color": hex(p.surface_bg),
        "text_color": hex(p.text_primary),
        "subtitle_text_color": hex(p.text_secondary),
        "hint_color": hex(p.text_secondary),
        "link_color": hex(p.accent_light),
        "accent_text_color": hex(p.accent_light),
        "section_header_text_color": hex(p.accent_light),
        "section_separator_color": hex(p.border_subtle),
        "button_color": hex(p.accent_fill),
        "button_text_color": hex(p.text_on_accent),
        "destructive_text_color": hex(p.danger),
    })
}

/// The site of an address.
fn site_of(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    Some(rest.split(['/', '?', '#']).next().unwrap_or(rest)).filter(|site| !site.is_empty())
}

impl MiniApp {
    fn is_open(&self) -> bool {
        ui().app.with_untracked(|open| open.as_ref().is_some_and(|open| open.number == self.number))
    }

    /// Tells the page something.
    fn send(&self, kind: &str, data: Value) {
        if let Some(view) = self.view.borrow().as_ref() {
            view.post_web_message_as_string(&json!({ "eventType": kind, "eventData": data }).to_string());
        }
    }

    fn refuse(&self, kind: &str) {
        self.send(kind, json!({ "error": "UNSUPPORTED" }));
    }

    pub fn close(&self) {
        if self.is_open() {
            ui().app.set(None);
        }
    }

    /// Closes the page, after a question when it has something to lose.
    pub fn ask_to_close(self: &Rc<Self>) {
        if !self.asks_to_close.get() {
            return self.close();
        }
        let app = self.clone();
        let answers = vec![
            Answer { text: "Close".into(), look: "danger", run: act(move || app.close()) },
            Answer { text: "Cancel".into(), look: "soft", run: act(|| {}) },
        ];
        self.ask(&self.app.title, "What you changed here may be lost.", answers, act(|| {}));
    }

    /// The arrow of the window and the key for it. It tells whether it was used.
    pub fn go_back(self: &Rc<Self>) -> bool {
        if self.small.get_untracked() {
            return false;
        }
        if self.asked.with_untracked(Option::is_some) {
            self.answer(None);
        } else if self.back.get_untracked() {
            self.send("back_button_pressed", json!({}));
        } else {
            self.ask_to_close();
        }
        true
    }

    fn shrink(&self, small: bool) {
        self.small.set(small);
        self.send("visibility_changed", json!({ "is_visible": !small }));
    }

    fn ask(&self, title: &str, text: &str, buttons: Vec<Answer>, closed: Act) {
        self.ask_from(Instant::now(), title, text, buttons, closed);
    }

    fn ask_from(&self, from: Instant, title: &str, text: &str, buttons: Vec<Answer>, closed: Act) {
        if self.asked.with_untracked(Option::is_some) {
            self.answer(None);
        }
        let asked = Asked { title: title.into(), text: text.into(), buttons, closed, from };
        self.asked.set(Some(Rc::new(asked)));
    }

    /// Takes the question away and runs what was chosen.
    fn answer(&self, chosen: Option<usize>) {
        let Some(asked) = self.asked.get_untracked() else { return };
        if chosen.is_some() && Instant::now() < asked.from {
            return;
        }
        self.asked.set(None);
        match chosen.and_then(|at| asked.buttons.get(at)) {
            Some(answer) => (answer.run)(),
            None => (asked.closed)(),
        }
    }

    /// Asks the user whether the page may have something.
    fn ask_for(self: &Rc<Self>, title: &str, text: &str, yes: &str, done: impl Fn(&Rc<Self>, bool) + 'static) {
        let done = Rc::new(done);
        let run = |given: bool| {
            let (app, done) = (self.clone(), done.clone());
            act(move || done(&app, given))
        };
        let answers = vec![
            Answer { text: yes.into(), look: "main", run: run(true) },
            Answer { text: "Cancel".into(), look: "soft", run: run(false) },
        ];
        self.ask_from(Instant::now() + UNREAD, title, text, answers, run(false));
    }

    fn open_address(self: &Rc<Self>, url: &str) {
        let Some(site) = site_of(url) else { return };
        let address = url.to_string();
        if ["t.me", "telegram.me", "telegram.dog"].contains(&site) {
            self.shrink(true);
            return ui().follow(url);
        }
        self.ask_for("Open this link?", url, "Open", move |_, yes| {
            if yes {
                host().open_url(&address);
            }
        });
    }

    fn bot(&self) -> i64 {
        self.app.bot
    }

    /// Takes an event of the page.
    fn take(self: &Rc<Self>, kind: &str, data: &Value) {
        self.heard.set(true);
        self.silent.set_if_changed(false);
        let request = data.get("req_id").cloned().unwrap_or(Value::Null);
        match kind {
            "web_app_ready" => self.ready.set_if_changed(true),
            "iframe_will_reload" => self.ready.set_if_changed(false),
            "web_app_close" => self.close(),
            "web_app_expand" => self.tall.set_if_changed(true),
            "web_app_request_theme" => self.send_theme(),
            "web_app_request_viewport" => self.send_size(),
            "web_app_request_safe_area" => self.send("safe_area_changed", no_edges()),
            "web_app_request_content_safe_area" => self.send("content_safe_area_changed", no_edges()),
            "web_app_request_fullscreen" | "web_app_exit_fullscreen" => {
                let full = kind == "web_app_request_fullscreen";
                match full && self.full.get_untracked() {
                    true => self.send("fullscreen_failed", json!({ "error": "ALREADY_FULLSCREEN" })),
                    false => {
                        self.full.set(full);
                        self.send("fullscreen_changed", json!({ "is_fullscreen": full }));
                    }
                }
            }
            "web_app_setup_main_button" => self.main.update(|button| *button = foot_button(button, data)),
            "web_app_setup_secondary_button" => self.second.update(|button| *button = foot_button(button, data)),
            "web_app_setup_back_button" => self.back.set_if_changed(is_set(data, "is_visible").unwrap_or(false)),
            "web_app_setup_settings_button" => self.settings.set_if_changed(is_set(data, "is_visible").unwrap_or(false)),
            "web_app_setup_closing_behavior" => self.asks_to_close.set(is_set(data, "need_confirmation").unwrap_or(false)),
            "web_app_set_header_color" => self.header.set_if_changed(ground_of(data)),
            "web_app_set_background_color" => self.ground.set_if_changed(ground_of(data)),
            "web_app_set_bottom_bar_color" => self.foot.set_if_changed(ground_of(data)),
            "web_app_trigger_haptic_feedback" => {
                if let (Some(view), Some(feedback)) = (self.view.borrow().as_ref(), haptic(data)) {
                    HapticFeedback::perform(view, feedback);
                }
            }
            "web_app_open_popup" => self.open_popup(data),
            "web_app_open_link" => self.open_address(words_of(data, "url")),
            "web_app_open_tg_link" => {
                let path = words_of(data, "path_full").trim_start_matches('/').to_string();
                if !path.is_empty() {
                    self.shrink(true);
                    ui().follow(&format!("https://t.me/{path}"));
                }
            }
            "web_app_data_send" => {
                if client().send_web_app_data(&self.app, words_of(data, "data")) {
                    self.close();
                }
            }
            "web_app_switch_inline_query" => self.switch_to_inline(data),
            "web_app_request_phone" => {
                let text = format!("{} gets your name and your phone number.", self.app.title);
                self.ask_for("Share your phone number?", &text, "Share", |app, yes| {
                    if yes {
                        client().send_contact(ThreadKey::chat(PeerId::user(app.bot())), client().me(), SendOptions::default());
                    }
                    app.send("phone_requested", json!({ "status": if yes { "sent" } else { "cancelled" } }));
                });
            }
            "web_app_request_write_access" => self.ask_to_write(),
            "web_app_invoke_custom_method" => {
                let parameters = data.get("params").map(Value::to_string).unwrap_or_else(|| "{}".into());
                let app = Rc::downgrade(self);
                client().web_app_method(self.bot(), words_of(data, "method"), &parameters, move |answer| {
                    let Some(app) = app.upgrade() else { return };
                    app.send("custom_method_invoked", match answer {
                        Ok(result) => {
                            let result: Value = serde_json::from_str(&result).unwrap_or(Value::String(result));
                            json!({ "req_id": request, "result": result })
                        }
                        Err(error) => json!({ "req_id": request, "error": error }),
                    });
                });
            }
            "web_app_read_text_from_clipboard" => self.ask_for(
                "Paste from the clipboard?",
                &format!("{} gets the text that was copied last.", self.app.title),
                "Paste",
                move |app, yes| match yes {
                    true => app.read_clipboard(request.clone()),
                    false => app.send("clipboard_text_received", json!({ "req_id": request, "data": null })),
                },
            ),
            "web_app_request_file_download" => self.offer_file(words_of(data, "url"), words_of(data, "file_name")),
            "web_app_device_storage_save_key" => {
                let fits = client().keep_web_app_value(
                    self.bot(),
                    words_of(data, "key"),
                    data.get("value").and_then(Value::as_str),
                );
                match fits {
                    true => self.send("device_storage_key_saved", json!({ "req_id": request })),
                    false => self.send("device_storage_failed", json!({ "req_id": request, "error": "QUOTA_EXCEEDED" })),
                }
            }
            "web_app_device_storage_get_key" => {
                let value = client().web_app_value(self.bot(), words_of(data, "key"));
                self.send("device_storage_key_received", json!({ "req_id": request, "value": value }));
            }
            "web_app_device_storage_clear" => {
                client().forget_web_app_values(self.bot());
                self.send("device_storage_cleared", json!({ "req_id": request }));
            }
            "web_app_secure_storage_save_key" | "web_app_secure_storage_get_key" | "web_app_secure_storage_restore_key"
            | "web_app_secure_storage_clear" => {
                self.send("secure_storage_failed", json!({ "req_id": request, "error": "UNSUPPORTED" }));
            }
            "web_app_open_invoice" => {
                client().complain("Payments are not supported in this app.");
                self.send("invoice_closed", json!({ "slug": words_of(data, "slug"), "status": "failed" }));
            }
            "web_app_open_scan_qr_popup" => {
                client().complain("Codes cannot be scanned in this app.");
                self.send("scan_qr_popup_closed", json!({}));
            }
            "web_app_biometry_get_info" => self.send("biometry_info_received", json!({ "available": false })),
            "web_app_check_location" => self.send("location_checked", json!({ "available": false })),
            "web_app_request_location" => self.send("location_requested", json!({ "available": false })),
            "web_app_check_home_screen" => self.send("home_screen_checked", json!({ "status": "unsupported" })),
            "web_app_add_to_home_screen" => self.refuse("home_screen_failed"),
            "web_app_start_accelerometer" => self.refuse("accelerometer_failed"),
            "web_app_start_gyroscope" => self.refuse("gyroscope_failed"),
            "web_app_start_device_orientation" => self.refuse("device_orientation_failed"),
            "web_app_set_emoji_status" => self.refuse("emoji_status_failed"),
            "web_app_request_emoji_status_access" => {
                self.send("emoji_status_access_requested", json!({ "status": "cancelled" }));
            }
            "web_app_send_prepared_message" => self.refuse("prepared_message_failed"),
            "share_game" | "share_score" => {
                if let WebAppDoor::Game { message, .. } = &self.app.door {
                    self.shrink(true);
                    ui().show(Dialog::Forward { from: self.app.peer, messages: vec![*message] });
                }
            }
            "web_app_share_to_story" => client().complain("Stories of mini apps are not supported in this app."),
            _ => {}
        }
    }

    fn send_theme(&self) {
        let colors = untrack(|| theme_colors(theme().palette()));
        self.send("theme_changed", json!({ "theme_params": colors }));
    }

    fn send_size(&self) {
        let (width, height) = self.size.get();
        let data = json!({ "width": width.round(), "height": height.round(), "is_expanded": true, "is_state_stable": true });
        self.send("viewport_changed", data);
    }

    fn open_popup(self: &Rc<Self>, data: &Value) {
        let buttons = data.get("buttons").and_then(Value::as_array).cloned().unwrap_or_default();
        let answers = buttons.iter().take(3).map(|button| {
            let (kind, id) = (words_of(button, "type"), words_of(button, "id").to_string());
            let text = match kind {
                "ok" => "OK",
                "close" => "Close",
                "cancel" => "Cancel",
                _ => words_of(button, "text"),
            };
            let look = match kind {
                "destructive" => "danger",
                "close" | "cancel" => "soft",
                _ => "main",
            };
            let app = self.clone();
            Answer { text: text.into(), look, run: act(move || app.send("popup_closed", json!({ "button_id": id }))) }
        });
        let answers: Vec<Answer> = answers.collect();
        if answers.is_empty() {
            return self.send("popup_closed", json!({}));
        }
        let app = self.clone();
        self.ask(words_of(data, "title"), words_of(data, "message"), answers, act(move || app.send("popup_closed", json!({}))));
    }

    fn ask_to_write(self: &Rc<Self>) {
        let app = Rc::downgrade(self);
        client().bot_can_write(self.bot(), move |may| {
            let Some(app) = app.upgrade() else { return };
            if may {
                return app.send("write_access_requested", json!({ "status": "allowed" }));
            }
            let text = format!("{} wants to send you messages.", app.app.title);
            app.ask_for("Allow messages?", &text, "Allow", |app, yes| {
                if !yes {
                    return app.send("write_access_requested", json!({ "status": "cancelled" }));
                }
                let app = Rc::downgrade(app);
                client().let_bot_write(app.upgrade().map_or(0, |app| app.bot()), move |done| {
                    if let Some(app) = app.upgrade() {
                        let status = if done { "allowed" } else { "cancelled" };
                        app.send("write_access_requested", json!({ "status": status }));
                    }
                });
            });
        });
    }

    fn offer_file(self: &Rc<Self>, url: &str, name: &str) {
        let (url, name) = (url.to_string(), name.to_string());
        let app = Rc::downgrade(self);
        client().may_offer_file(self.bot(), &name.clone(), &url.clone(), move |may| {
            let Some(app) = app.upgrade() else { return };
            if !may || !url.starts_with("https://") {
                return app.send("file_download_requested", json!({ "status": "cancelled" }));
            }
            let site = site_of(&url).unwrap_or("").to_string();
            app.ask_for("Download this file?", &format!("{name}\nfrom {site}"), "Download", move |app, yes| {
                if yes {
                    host().open_url(&url);
                }
                app.send("file_download_requested", json!({ "status": if yes { "downloading" } else { "cancelled" } }));
            });
        });
    }

    fn switch_to_inline(&self, data: &Value) {
        let name = client().store.borrow().users.get(&self.bot()).map(|user| user.username.clone()).unwrap_or_default();
        if name.is_empty() {
            return;
        }
        let text = format!("@{name} {}", words_of(data, "query"));
        let asks = data.get("chat_types").and_then(Value::as_array).is_some_and(|types| !types.is_empty());
        self.close();
        match untrack(|| ui().current()).filter(|_| !asks) {
            Some(key) => ui().writing(key).update(|writing| {
                writing.text = text;
                writing.version += 1;
            }),
            None => ui().show(Dialog::Share(text)),
        }
    }

    fn read_clipboard(self: &Rc<Self>, request: Value) {
        let view = self.view.borrow().clone();
        let clipboard = view.and_then(|view| TopLevel::get_top_level(Some(&view.upcast()))).and_then(|window| window.clipboard());
        let app = Rc::downgrade(self);
        drop(Dispatcher::ui_thread().start_local(async move {
            let text = match clipboard {
                Some(clipboard) => clipboard.try_get_text_async().await.ok().flatten(),
                None => None,
            };
            if let Some(app) = app.upgrade() {
                app.send("clipboard_text_received", json!({ "req_id": request, "data": text }));
            }
        }));
    }

    /// Listens to the page that the view shows.
    fn watch(self: &Rc<Self>, view: &Ref<WebView2>) {
        let app = Rc::downgrade(self);
        let messages = view.web_message_received().add(Rc::new(move |e: &WebMessageReceivedEventArgs| {
            let Some(app) = app.upgrade() else { return };
            let Some(event) = e.try_get_web_message_as_string().and_then(|text| serde_json::from_str::<Value>(&text).ok()) else {
                return;
            };
            if let Some(kind) = event.get("eventType").and_then(Value::as_str) {
                ferroui_view::batch(|| app.take(kind, event.get("eventData").unwrap_or(&Value::Null)));
            }
        }));
        let app = Rc::downgrade(self);
        let windows = view.new_window_requested().add(Rc::new(move |e: &NewWindowRequestedEventArgs| {
            e.set_handled(true);
            if let Some(app) = app.upgrade() {
                app.open_address(&e.uri);
            }
        }));
        *self.subscriptions.borrow_mut() = vec![Box::new(messages), Box::new(windows)];
        *self.view.borrow_mut() = Some(view.clone());
    }

    fn menu(self: &Rc<Self>) -> Vec<Entry> {
        let app = self.clone();
        let run = move |what: fn(&Rc<Self>)| {
            let app = app.clone();
            move || what(&app)
        };
        let mut entries = Vec::new();
        if self.settings.get_untracked() {
            entries.push(entry(icons::SETTINGS, "Settings", run(|app| app.send("settings_button_pressed", json!({})))));
        }
        entries.push(entry(icons::REFRESH, "Load again", run(|app| {
            app.ready.set(false);
            app.main.set(FootButton::default());
            app.second.set(FootButton::default());
            app.back.set(false);
            app.asks_to_close.set(false);
            if let Some(view) = app.view.borrow().as_ref() {
                view.reload();
            }
        })));
        entries.push(entry(icons::CHAT, "Open the chat", run(|app| {
            app.shrink(true);
            ui().open_peer(PeerId::user(app.bot()));
        })));
        if let WebAppPage::Address(_) = &self.app.page {
            entries.push(entry(icons::OPEN, "Open in the browser", run(MiniApp::leave)));
        }
        entries.extend(crate::menu_apps::take_out(self.app.bot));
        entries
    }

    /// Goes on in the browser of the system.
    fn leave(self: &Rc<Self>) {
        if let WebAppPage::Address(url) = &self.app.page {
            host().open_url(url);
            self.close();
        }
    }
}

fn no_edges() -> Value {
    json!({ "top": 0, "bottom": 0, "left": 0, "right": 0 })
}

// ---- The window -----------------------------------------------------------------------------

/// The page that is open, over everything but the dialogs.
#[component(rerender)]
pub fn MiniApps() -> Element {
    match ui().app.get() {
        Some(app) => rsx! { MiniAppView { key: app.number as i64, app } },
        None => border().is_visible(false).into_element(),
    }
}

impl PartialEq for MiniApp {
    fn eq(&self, other: &Self) -> bool {
        self.number == other.number
    }
}

#[component]
fn MiniAppView(app: Rc<MiniApp>) -> Element {
    // The server closed it because it took its answer.
    let open = app.clone();
    effect(move || {
        if client().is_web_app_answered(&open.app) {
            open.close();
        }
    });
    let open = app.clone();
    effect(move || {
        ui().theme.get();
        untrack(|| open.send_theme());
    });
    let (small, full, tall) = (app.small, app.full, app.tall);
    let place = memo(move |_| {
        let (width, height) = ui().size.get();
        match ui().is_phone() || full.get() {
            true => (width, height, 0.0),
            false => (420.0, (height - 48.0).clamp(300.0, if tall.get() { 760.0 } else { 640.0 }), Radius::DIALOG),
        }
    });
    let (pill, body) = (app.clone(), app.clone());
    let card = app.clone();
    rsx! {
        Grid {
            Border {
                with(|card| motion::comes_and_goes(card, Way::Rise)),
                is_visible: move || !small.get(),
                background: move || color(theme().palette().scrim),
                on_pointer_pressed: move |e| {
                    e.set_handled(true);
                    card.ask_to_close();
                },
            }
            Border {
                is_visible: move || !small.get(),
                width: move || place.get().0,
                height: move || place.get().1,
                horizontal_alignment: HorizontalAlignment::Center,
                vertical_alignment: VerticalAlignment::Center,
                background: move || color(theme().palette().surface_bg),
                corner_radius: move || CornerRadius::uniform(place.get().2),
                clip_to_bounds: true,
                on_pointer_pressed: |e| e.set_handled(true),
                Grid {
                    row_definitions: "Auto,*,Auto",
                    HeaderBar { app: app.clone() }
                    Decorator { Grid.row: 1, PagePlace { app: app.clone() } }
                    Decorator { Grid.row: 2, FootBar { app: body.clone() } }
                    Decorator { Grid.row_span: 3, Question { app: body } }
                }
            }
            { dynamic(move || match small.get() {
                true => rsx! { Pill { app: pill.clone() } },
                false => border().is_visible(false).into_element(),
            }) }
        }
    }
}

#[component(rerender)]
fn HeaderBar(app: Rc<MiniApp>) -> Element {
    let p = theme().palette();
    let ground = app.header.get();
    let (ink, back) = (ground.ink(p), app.back.get());
    let bot = PeerId::user(app.app.bot);
    let game = matches!(app.app.door, WebAppDoor::Game { .. });
    let (first, second, third) = (app.clone(), app.clone(), app.clone());
    rsx! {
        Border {
            background: color(ground.color(p)),
            Grid {
                column_definitions: "Auto,Auto,*,Auto,Auto",
                height: room(52.0, &[Font::BODY, Font::CAPTION]),
                margin: (6.0, 0.0),
                IconButton {
                    icon: if back { icons::BACK } else { icons::CLOSE },
                    tip: if back { "Back" } else { "Close" },
                    tint: ink,
                    press: act(move || { first.go_back(); }),
                }
                Decorator { Grid.column: 1, margin: (4.0, 0.0, 10.0, 0.0), vertical_alignment: VerticalAlignment::Center, PeerFace { peer: bot, size: 30.0 } }
                StackPanel {
                    Grid.column: 2,
                    vertical_alignment: VerticalAlignment::Center,
                    { strong(app.app.title.clone(), Font::BODY, ink) }
                    { line(if game { "game" } else { "mini app" }, Font::CAPTION, with_alpha(ink, 0x99)) }
                }
                Decorator {
                    Grid.column: 3,
                    vertical_alignment: VerticalAlignment::Center,
                    MenuButton { entries: Rc::new(move || second.menu()) as Rc<dyn Fn() -> Vec<Entry>> }
                }
                Decorator {
                    Grid.column: 4,
                    vertical_alignment: VerticalAlignment::Center,
                    IconButton { icon: icons::DOWN, tip: "Keep for later", tint: ink, press: act(move || third.shrink(true)) }
                }
            }
        }
    }
}

/// The page itself, and what stands there until it has come.
#[component]
fn PagePlace(app: Rc<MiniApp>) -> Element {
    let (sized, made, left) = (app.clone(), app.clone(), app.clone());
    let (ready, silent, ground) = (app.ready, app.silent, app.ground);
    let bot = PeerId::user(app.app.bot);
    let (source, access) = match &app.app.page {
        WebAppPage::Address(url) => (PageSource::Address(url.clone()), WebViewFrameAccess::OwnOrigin),
        WebAppPage::Text(text) => (PageSource::Text(text), WebViewFrameAccess::Isolated),
    };
    rsx! {
        Grid {
            background: move || color(ground.get().color(theme().palette())),
            on_size_changed: move |e| {
                sized.size.set((e.new_size().width, e.new_size().height));
                sized.send_size();
            },
            WebPlace { source, access, script: script(), made: Some(Rc::new(move |view: &Ref<WebView2>| made.watch(view)) as Rc<dyn Fn(&Ref<WebView2>)>) }
            { show(move || !ready.get(), move || rsx! {
                Border {
                    background: move || color(ground.get().color(theme().palette())),
                    StackPanel {
                        vertical_alignment: VerticalAlignment::Center,
                        horizontal_alignment: HorizontalAlignment::Center,
                        spacing: 18.0,
                        PeerFace { peer: bot, size: 84.0 }
                        ProgressBar { is_indeterminate: true, width: 120.0, height: 3.0 }
                    }
                }
            }) }
            { show(move || silent.get(), move || {
                let (left, p) = (left.clone(), theme().palette());
                rsx! {
                    Border {
                        vertical_alignment: VerticalAlignment::Bottom,
                        margin: 12.0,
                        padding: (14.0, 10.0),
                        corner_radius: Radius::SURFACE,
                        background: color(p.surface_elevated),
                        border_brush: color(p.border_subtle),
                        border_thickness: 1.0,
                        Grid {
                            column_definitions: "*,Auto",
                            { words("Nothing to see? Some bots show their page only in a tab.", Font::CAPTION + 0.5, p.text_secondary) }
                            Decorator {
                                Grid.column: 1,
                                margin: (10.0, 0.0, 0.0, 0.0),
                                vertical_alignment: VerticalAlignment::Center,
                                WordButton { text: "Open a tab", look: "soft", press: act(move || left.leave()) }
                            }
                        }
                    }
                }
            }) }
        }
    }
}

/// The buttons that the page puts below itself.
#[component(rerender)]
fn FootBar(app: Rc<MiniApp>) -> Element {
    let p = theme().palette();
    let (main, second) = (app.main.get(), app.second.get());
    if !(main.shown || second.shown) || app.silent.get() {
        return border().is_visible(false).into_element();
    }
    let button = |look: FootButton, event: &'static str, first: bool| {
        let app = app.clone();
        rsx! { FootPress { key: event, look, first, press: act(move || app.send(event, json!({}))) } }
    };
    let across = matches!(second.place, FootPlace::Left | FootPlace::Right) && main.shown && second.shown;
    let second_first = matches!(second.place, FootPlace::Left | FootPlace::Top);
    let mut buttons = Vec::new();
    if main.shown {
        buttons.push(button(main, "main_button_pressed", true));
    }
    if second.shown {
        let button = button(second, "secondary_button_pressed", false);
        buttons.insert(if second_first { 0 } else { buttons.len() }, button);
    }
    let (rows, columns) = if across { (1, buttons.len() as i32) } else { (buttons.len() as i32, 1) };
    rsx! {
        Border {
            background: color(app.foot.get().color(p)),
            padding: (8.0, 6.0),
            UniformGrid { rows, columns, { in_order(buttons) } }
        }
    }
}

#[component(rerender)]
fn FootPress(look: FootButton, first: bool, press: Act) -> Element {
    let p = theme().palette();
    let fill = look.fill.unwrap_or(if first { p.accent_fill } else { p.card_bg });
    let ink = look.ink.unwrap_or(if first { p.text_on_accent } else { p.accent_light });
    let active = look.active && !look.busy;
    rsx! {
        Button {
            // The page chooses the surface, so the pointer only darkens it.
            class: "veil",
            height: room(46.0, &[Font::BODY]),
            margin: 4.0,
            corner_radius: Radius::CONTROL + 2.0,
            horizontal_alignment: HorizontalAlignment::Stretch,
            horizontal_content_alignment: HorizontalAlignment::Stretch,
            vertical_content_alignment: VerticalAlignment::Stretch,
            opacity: if active { 1.0 } else { 0.6 },
            is_enabled: active,
            on_click: move |_| press(),
            Border {
                background: color(fill),
                corner_radius: Radius::CONTROL + 2.0,
                StackPanel {
                    orientation: Orientation::Horizontal,
                    horizontal_alignment: HorizontalAlignment::Center,
                    spacing: 10.0,
                    if look.busy {
                        ProgressRing { width: 18.0, height: 18.0, foreground: color(ink) }
                    }
                    { strong(look.text, Font::BODY + 0.5, ink) }
                }
            }
        }
    }
}

/// A question over the page.
#[component(rerender)]
fn Question(app: Rc<MiniApp>) -> Element {
    let p = theme().palette();
    let Some(asked) = app.asked.get() else { return border().is_visible(false).into_element() };
    let buttons: Vec<Element> = asked
        .buttons
        .iter()
        .enumerate()
        .map(|(at, answer)| {
            let app = app.clone();
            rsx! {
                WordButton { key: at as i64, text: answer.text.clone(), look: answer.look, press: act(move || app.answer(Some(at))) }
            }
        })
        .collect();
    let veil = app.clone();
    rsx! {
        Grid {
            Border {
                background: color(p.scrim),
                on_pointer_pressed: move |e| {
                    e.set_handled(true);
                    veil.answer(None);
                },
            }
            Border {
                horizontal_alignment: HorizontalAlignment::Center,
                vertical_alignment: VerticalAlignment::Center,
                margin: 20.0,
                min_width: 260.0,
                max_width: 360.0,
                padding: (20.0, 18.0, 20.0, 14.0),
                corner_radius: Radius::DIALOG,
                background: color(p.surface_elevated),
                border_brush: color(p.border_subtle),
                border_thickness: 1.0,
                on_pointer_pressed: |e| e.set_handled(true),
                StackPanel {
                    spacing: 10.0,
                    if !asked.title.is_empty() {
                        { words(asked.title.clone(), Font::TITLE, p.text_primary).font_weight(FontWeight::SemiBold) }
                    }
                    if !asked.text.is_empty() {
                        { words(asked.text.clone(), Font::BODY, p.text_primary) }
                    }
                    WrapPanel {
                        horizontal_alignment: HorizontalAlignment::Right,
                        margin: (0.0, 6.0, 0.0, 0.0),
                        item_spacing: 8.0,
                        line_spacing: 8.0,
                        { in_order(buttons) }
                    }
                }
            }
        }
    }
}

/// A page that waits: its name at the edge of the window.
#[component(rerender)]
fn Pill(app: Rc<MiniApp>) -> Element {
    let p = theme().palette();
    let bot = PeerId::user(app.app.bot);
    let phone = ui().is_phone();
    let (open, close) = (app.clone(), app.clone());
    rsx! {
        Border {
            horizontal_alignment: if phone { HorizontalAlignment::Center } else { HorizontalAlignment::Right },
            vertical_alignment: VerticalAlignment::Bottom,
            margin: if phone { (0.0, 0.0, 0.0, 74.0) } else { (0.0, 0.0, 18.0, 74.0) },
            corner_radius: 22.0,
            background: color(p.surface_elevated),
            border_brush: color(p.border_strong),
            border_thickness: 1.0,
            box_shadow: shadow(0.0, 6.0, 20.0, color(0x40000000)),
            StackPanel {
                orientation: Orientation::Horizontal,
                Button {
                    class: "plain",
                    corner_radius: 22.0,
                    padding: (7.0, 5.0, 8.0, 5.0),
                    ToolTip.tip: "Open again",
                    AutomationProperties.name: "Open again",
                    on_click: move |_| open.shrink(false),
                    StackPanel {
                        orientation: Orientation::Horizontal,
                        spacing: 8.0,
                        PeerFace { peer: bot, size: 30.0 }
                        { strong(app.app.title.clone(), Font::BODY, p.text_primary).max_width(180.0) }
                    }
                }
                IconButton { icon: icons::CLOSE, tip: "Close", size: 40.0, glyph_size: 17.0, press: act(move || { close.shrink(false); close.ask_to_close(); }) }
            }
        }
    }
}

/// The button of a bot beside the input.
#[component(rerender)]
pub fn MenuPageButton(peer: PeerId, menu: BotMenu, #[prop(default = false)] narrow: bool) -> Element {
    let p = theme().palette();
    let url = menu.url.clone();
    rsx! {
        Button {
            class: "main",
            min_height: 0.0,
            height: room(32.0, &[Font::CAPTION]),
            padding: (10.0, 0.0),
            corner_radius: 16.0,
            vertical_alignment: VerticalAlignment::Center,
            ToolTip.tip: menu.text.clone(),
            AutomationProperties.name: menu.text.clone(),
            on_click: move |_| open_button(peer, peer.bare(), WebAppDoor::Menu { url: url.clone() }),
            StackPanel {
                orientation: Orientation::Horizontal,
                spacing: 6.0,
                Icon { path: icons::MENU, size: 16.0, color: p.text_on_accent }
                if !narrow {
                    { strong(menu.text.clone(), Font::CAPTION + 1.0, p.text_on_accent).max_width(120.0) }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_of_a_page_are_read() {
        assert_eq!(Some(0xFF1A_2B3C), parse_color("#1a2b3c"));
        assert_eq!(Some(0xFFFF_AA00), parse_color("#fa0"));
        assert_eq!(None, parse_color("red"));
        assert_eq!(None, parse_color("#12345"));
        assert_eq!(Ground::Theme { second: true }, ground_of(&json!({ "color_key": "secondary_bg_color" })));
        assert_eq!(Ground::Own(0xFF00_0000), ground_of(&json!({ "color": "#000000", "color_key": "bg_color" })));
        assert_eq!((0xFF11_1111, 0xFFFF_FFFF), (readable(0xFFFF_FFFF), readable(0xFF17_212B)));
    }

    #[test]
    fn a_button_keeps_what_the_page_does_not_name() {
        let shown = foot_button(&FootButton::default(), &json!({ "is_visible": true, "is_active": true, "text": "Pay", "color": "#ff0000" }));
        assert!(shown.shown && shown.active && !shown.busy);
        let busy = foot_button(&shown, &json!({ "is_active": false, "is_progress_visible": true, "position": "top" }));
        assert!(busy.shown && !busy.active && busy.busy);
        assert_eq!(("Pay", Some(0xFFFF_0000), FootPlace::Top), (busy.text.as_str(), busy.fill, busy.place));
    }

    #[test]
    fn the_site_of_an_address_is_known() {
        assert_eq!(Some("t.me"), site_of("https://t.me/durov?start=1"));
        assert_eq!(Some("example.com"), site_of("http://example.com"));
        assert_eq!(None, site_of("javascript:alert(1)"));
        assert_eq!(None, site_of("https:///x"));
    }

    #[test]
    fn feedback_is_understood() {
        assert_eq!(Some(HapticFeedbackType::SelectionChanged), haptic(&json!({ "type": "selection_change" })));
        assert_eq!(Some(HapticFeedbackType::Reject), haptic(&json!({ "type": "notification", "notification_type": "error" })));
        assert_eq!(None, haptic(&json!({})));
    }
}
