//! The background and the theme of a single chat.

use crate::convert::{self, objects};
use crate::host::PickedFile;
use crate::{Client, Part};
use ferrogram_core::{demo_styles, Backdrop, ChatStyle, MessageId, PeerId, Picture, StyleSide};
use ferrogram_mtproto::{call, tl, Tl, TlObject};
use std::rc::Rc;

/// A background as the server describes it.
pub(crate) fn backdrop_of(object: &TlObject) -> Option<Backdrop> {
    if !matches!(object.name, "wallPaper" | "wallPaperNoFile") {
        return None;
    }
    let settings = object.obj("settings");
    let number = |name| settings.and_then(|settings| settings.int(name));
    let colors = ["background_color", "second_background_color", "third_background_color", "fourth_background_color"]
        .into_iter()
        .map_while(number)
        .map(|color| color as u32 & 0xFF_FFFF)
        .collect();
    let pattern = object.flag("pattern");
    // The file of a pattern holds only its drawings: there are own ones for them.
    let picture = object.obj("document").filter(|_| !pattern).and_then(|document| convert::document(document, false)).map(|document| Picture {
        file: document.file,
        width: document.width,
        height: document.height,
        tiny: document.thumb.and_then(|thumb| thumb.tiny),
    });
    Some(Backdrop {
        id: object.long("id").unwrap_or(0),
        access_hash: object.long("access_hash").unwrap_or(0),
        colors,
        rotation: number("rotation").unwrap_or(0),
        pattern,
        intensity: number("intensity").unwrap_or(if pattern { 50 } else { 0 }),
        picture,
        blur: settings.is_some_and(|settings| settings.flag("blur")),
        dark: object.flag("dark"),
    })
}

/// A theme for chats: one look for light interfaces and one for dark ones.
fn style_of(theme: &TlObject) -> Option<ChatStyle> {
    let mut style = ChatStyle { emoji: convert::text(theme, "emoticon"), ..ChatStyle::default() };
    if style.emoji.is_empty() {
        return None;
    }
    for settings in objects(theme, "settings") {
        let dark = settings.obj("base_theme").is_some_and(|base| matches!(base.name, "baseThemeNight" | "baseThemeTinted"));
        let own = settings.int("outbox_accent_color").or_else(|| settings.int("accent_color")).unwrap_or(0) as u32 & 0xFF_FFFF;
        let backdrop = settings.obj("wallpaper").and_then(backdrop_of).map(|backdrop| Rc::new(Backdrop { dark, ..backdrop }));
        let side = StyleSide { own, backdrop };
        if dark { style.dark = side } else { style.light = side }
    }
    Some(style)
}

fn settings_of(backdrop: &Backdrop) -> Tl {
    let color = |at: usize| backdrop.colors.get(at).map(|&color| color as i32);
    tl("wallPaperSettings")
        .flag("blur", backdrop.blur)
        .arg("background_color", color(0))
        .arg("second_background_color", color(1))
        .arg("third_background_color", color(2))
        .arg("fourth_background_color", color(3))
        .arg("intensity", (backdrop.intensity != 0).then_some(backdrop.intensity))
        .arg("rotation", (backdrop.colors.len() > 1).then_some(backdrop.rotation))
}

impl Client {
    /// What the full information of a chat says about its look.
    pub(crate) fn take_look(&self, peer: PeerId, full: &TlObject) {
        let backdrop = full.obj("wallpaper").and_then(backdrop_of).map(Rc::new);
        let style = match full.obj("theme") {
            Some(theme) => convert::text(theme, "emoticon"),
            None => convert::text(full, "theme_emoticon"),
        };
        if !style.is_empty() {
            self.load_styles();
        }
        self.change(Part::CHATS, |store| {
            if let Some(chat) = store.chats.get_mut(&peer) {
                chat.backdrop = backdrop;
                chat.backdrop_theirs = full.flag("wallpaper_overridden");
                chat.style = style;
            }
        });
    }

    /// An update: somebody gave a chat another background.
    pub(crate) fn take_backdrop_change(&self, peer: PeerId, update: &TlObject) {
        let backdrop = update.obj("wallpaper").and_then(backdrop_of).map(Rc::new);
        let theirs = update.flag("wallpaper_overridden");
        self.show_backdrop(peer, backdrop, theirs);
    }

    fn show_backdrop(&self, peer: PeerId, backdrop: Option<Rc<Backdrop>>, theirs: bool) {
        self.change(Part::CHATS, |store| {
            if let Some(chat) = store.chats.get_mut(&peer) {
                chat.backdrop = backdrop;
                chat.backdrop_theirs = theirs;
            }
        });
    }

    /// Asks for the themes for chats, once.
    pub fn load_styles(&self) {
        if !self.first_time("styles") {
            return;
        }
        if !self.is_live() {
            return self.change(Part::ACCOUNT, |store| store.styles = demo_styles());
        }
        self.try_ask(call("account.getChatThemes").arg("hash", 0i64), |client, answer| {
            let Ok(value) = answer else { return client.forget_asked("styles") };
            let Some(object) = value.as_obj() else { return };
            let styles = objects(object, "themes").filter_map(style_of).map(Rc::new).collect();
            client.change(Part::ACCOUNT, |store| store.styles = styles);
        });
    }

    /// Asks for the backgrounds of the account, once.
    pub fn load_backdrops(&self) {
        if !self.is_live() || !self.first_time("backdrops") {
            return;
        }
        self.try_ask(call("account.getWallPapers").arg("hash", 0i64), |client, answer| {
            let Ok(value) = answer else { return client.forget_asked("backdrops") };
            let Some(object) = value.as_obj() else { return };
            let backdrops = objects(object, "wallpapers").filter_map(backdrop_of).map(Rc::new).collect();
            client.change(Part::ACCOUNT, |store| store.backdrops = backdrops);
        });
    }

    /// Gives a chat a background. The other one sees it, and is asked to use it too; with `for_both` it
    /// is theirs at once, which needs Telegram Premium.
    pub fn set_backdrop(&self, peer: PeerId, backdrop: &Backdrop, for_both: bool) {
        self.show_backdrop(peer, Some(Rc::new(backdrop.clone())), false);
        if !self.is_live() {
            return self.demo_backdrop(peer, backdrop.clone());
        }
        let paper = match (backdrop.picture.is_some() || backdrop.access_hash != 0, backdrop.id) {
            (true, id) => tl("inputWallPaper").arg("id", id).arg("access_hash", backdrop.access_hash),
            (false, id) => tl("inputWallPaperNoFile").arg("id", id),
        };
        let query = call("messages.setChatWallPaper")
            .flag("for_both", for_both)
            .arg("peer", self.input_peer(peer))
            .arg("wallpaper", paper)
            .arg("settings", settings_of(backdrop));
        self.change_look(peer, query);
    }

    /// Uploads a picture, a JPEG, and makes it the background of a chat.
    pub fn set_backdrop_picture(&self, peer: PeerId, file: PickedFile, blur: bool, for_both: bool) {
        if !self.is_live() {
            let (width, height) = (file.width, file.height);
            let file = ferrogram_core::FileRef::memory(format!("demo/backdrop/{}", file.name), file.bytes);
            let picture = Picture { file, width, height, tiny: None };
            return self.set_backdrop(peer, &Backdrop { picture: Some(picture), blur, ..Backdrop::default() }, for_both);
        }
        self.say("The picture is sent.");
        self.upload(format!("upload/backdrop/{}", peer.0).into(), file.bytes, file.name, move |client, uploaded| {
            let uploaded = match uploaded {
                Ok(uploaded) => uploaded,
                Err(error) => return client.complain(error),
            };
            let query = call("account.uploadWallPaper")
                .flag("for_chat", true)
                .arg("file", uploaded)
                .arg("mime_type", "image/jpeg")
                .arg("settings", tl("wallPaperSettings").flag("blur", blur));
            client.ask(query, move |client, value| {
                if let Some(backdrop) = value.as_obj().and_then(backdrop_of) {
                    client.set_backdrop(peer, &Backdrop { blur, ..backdrop }, for_both);
                }
            });
        });
    }

    /// Uses the background of a message that says somebody chose it.
    pub fn take_backdrop(&self, peer: PeerId, id: MessageId) {
        let Some(backdrop) = self.store.borrow().message(peer, id).and_then(|message| message.backdrop.clone()) else { return };
        let Some(server) = id.server_id() else { return };
        self.show_backdrop(peer, Some(backdrop.clone()), false);
        if self.is_live() {
            let query = call("messages.setChatWallPaper").arg("peer", self.input_peer(peer)).arg("settings", settings_of(&backdrop)).arg("id", server);
            self.change_look(peer, query);
        } else {
            self.demo_service(peer, "You use the same background".into());
        }
    }

    /// Takes the background of a chat away: the own one, or the one the other side chose for both.
    pub fn remove_backdrop(&self, peer: PeerId) {
        let theirs = self.store.borrow().chats.get(&peer).is_some_and(|chat| chat.backdrop_theirs);
        self.show_backdrop(peer, None, false);
        if self.is_live() {
            self.change_look(peer, call("messages.setChatWallPaper").flag("revert", theirs).arg("peer", self.input_peer(peer)));
        }
    }

    /// Gives a chat a theme, or the usual look when `emoji` is empty. Both sides see it.
    pub fn set_style(&self, peer: PeerId, emoji: &str) {
        let before = self.change(Part::CHATS, |store| store.chats.get_mut(&peer).map(|chat| std::mem::replace(&mut chat.style, emoji.into())));
        if before.as_deref() == Some(emoji) {
            return;
        }
        if !self.is_live() {
            return self.demo_service(peer, if emoji.is_empty() { "You took the theme of the chat away".into() } else { format!("You changed the theme of the chat to {emoji}") });
        }
        let theme = if emoji.is_empty() { tl("inputChatThemeEmpty") } else { tl("inputChatTheme").arg("emoticon", emoji) };
        self.change_look(peer, call("messages.setChatTheme").arg("peer", self.input_peer(peer)).arg("theme", theme));
    }

    /// Asks for a change, and shows what the server has when it refuses.
    fn change_look(&self, peer: PeerId, query: Tl) {
        self.try_ask(query, move |client, answer| match answer {
            Ok(value) => client.apply_updates(&value),
            Err(error) => {
                client.complain(crate::explain(&error));
                client.reload_profile(peer);
            }
        });
    }

    fn demo_backdrop(&self, peer: PeerId, backdrop: Backdrop) {
        self.demo_service(peer, "You changed the background of the chat".into());
        self.change(Part::MESSAGES, |store| {
            let backdrop = Rc::new(backdrop);
            let last = store.chats.get(&peer).and_then(|chat| chat.top_message.as_ref().map(|message| message.id));
            if let Some(id) = last {
                store.update_message(peer, id, |message| message.backdrop = Some(backdrop.clone()));
            }
        });
    }
}
