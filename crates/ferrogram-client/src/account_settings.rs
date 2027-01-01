//! Smaller settings of the account: the websites it is signed in to, when it ends by itself, the
//! timer of new chats, favourite stickers and the photos of a profile.

use crate::convert::{self, objects, text};
use crate::{explain, Client, Part};
use ferrogram_core::*;
use ferrogram_mtproto::{call, tl, Tl, TlObject, TlValue};

/// The photos of a profile that are loaded.
const PHOTOS: i32 = 80;

fn site(object: &TlObject, bots: &TlObject) -> Option<Site> {
    let bot = object.long("bot_id");
    let name = objects(bots, "users").find(|user| user.long("id") == bot).map(|user| text(user, "first_name"));
    Some(Site {
        hash: object.long("hash")?,
        domain: text(object, "domain"),
        bot: name.unwrap_or_default(),
        browser: [text(object, "browser"), text(object, "platform")].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", "),
        location: text(object, "region"),
        active: object.int("date_active").unwrap_or(0).into(),
    })
}

impl Client {
    // ---- Websites ---------------------------------------------------------------------------

    /// Loads the websites where this account was used to sign in.
    pub fn load_sites(&self) {
        if !self.is_live() {
            return;
        }
        self.try_ask(call("account.getWebAuthorizations"), |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj() else { return };
            let sites: Vec<Site> = objects(object, "authorizations").filter_map(|one| site(one, object)).collect();
            client.change(Part::ACCOUNT, |store| store.sites = sites);
        });
    }

    /// Signs out of a website, or of all of them.
    pub fn leave_site(&self, hash: Option<i64>) {
        self.change(Part::ACCOUNT, |store| store.sites.retain(|site| hash.is_some_and(|hash| site.hash != hash)));
        if self.is_live() {
            let query = match hash {
                Some(hash) => call("account.resetWebAuthorization").arg("hash", hash),
                None => call("account.resetWebAuthorizations"),
            };
            self.try_ask(query, |client, answer| {
                if let Err(error) = answer {
                    client.complain(explain(&error));
                    client.load_sites();
                }
            });
        }
    }

    // ---- Timers -----------------------------------------------------------------------------

    /// Loads after how many days without a sign of life the account ends, and the timer of the
    /// messages in new chats.
    pub fn load_timers(&self) {
        if !self.is_live() || !self.first_time("timers") {
            return;
        }
        self.try_ask(call("account.getAccountTTL"), |client, answer| {
            let Ok(value) = answer else { return client.forget_asked("timers") };
            let days = value.as_obj().and_then(|object| object.int("days")).unwrap_or(0);
            client.change(Part::ACCOUNT, |store| store.account_days = days);
        });
        self.try_ask(call("messages.getDefaultHistoryTTL"), |client, answer| {
            let Ok(value) = answer else { return client.forget_asked("timers") };
            let period = value.as_obj().and_then(|object| object.int("period")).unwrap_or(0);
            client.change(Part::ACCOUNT, |store| store.new_chats_delete = period);
        });
    }

    pub fn set_account_days(&self, days: i32) {
        let before = self.change(Part::ACCOUNT, |store| std::mem::replace(&mut store.account_days, days));
        let query = call("account.setAccountTTL").arg("ttl", tl("accountDaysTTL").arg("days", days));
        self.set_or_undo(query, move |store| store.account_days = before);
    }

    /// Sets the timer of the messages in chats that are started from now on.
    pub fn set_new_chats_delete(&self, period: i32) {
        let before = self.change(Part::ACCOUNT, |store| std::mem::replace(&mut store.new_chats_delete, period));
        let query = call("messages.setDefaultHistoryTTL").arg("period", period);
        self.set_or_undo(query, move |store| store.new_chats_delete = before);
    }

    pub(crate) fn set_or_undo(&self, query: Tl, undo: impl FnOnce(&mut Store) + 'static) {
        if self.is_live() {
            self.try_ask(query, move |client, answer| {
                if let Err(error) = answer {
                    client.change(Part::ACCOUNT, undo);
                    client.complain(explain(&error));
                }
            });
        }
    }

    // ---- Favourite stickers -----------------------------------------------------------------

    pub(crate) fn load_favorite_stickers(&self) {
        self.try_ask(call("messages.getFavedStickers").arg("hash", 0i64), |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj().filter(|object| object.name == "messages.favedStickers") else { return };
            let found: Vec<Document> = objects(object, "stickers").filter_map(|sticker| convert::document(sticker, false)).collect();
            client.change(Part::ACCOUNT, |store| store.favorite_stickers = found);
        });
    }

    pub fn is_favorite_sticker(&self, id: i64) -> bool {
        self.store.borrow().favorite_stickers.iter().any(|known| known.id == id)
    }

    pub fn favor_sticker(&self, document: &Document, favorite: bool) {
        self.change(Part::ACCOUNT, |store| {
            store.favorite_stickers.retain(|known| known.id != document.id);
            if favorite {
                store.favorite_stickers.insert(0, document.clone());
            }
        });
        if let (true, FileSource::Document { id, access_hash, reference, .. }) = (self.is_live(), &document.file.source) {
            let sticker = crate::actions::input_document(*id, *access_hash, reference);
            self.try_ask(call("messages.faveSticker").arg("id", sticker).arg("unfave", !favorite), |client, answer| {
                if let Err(error) = answer {
                    client.complain(explain(&error));
                }
                // An account keeps only so many: the oldest one may have gone.
                client.load_favorite_stickers();
            });
        }
    }

    // ---- Photos of a profile ----------------------------------------------------------------

    /// The photos somebody has had, the newest first, with the time of each.
    pub fn profile_photos(&self, user: i64, done: impl FnOnce(Vec<(Photo, i64)>) + 'static) {
        if !self.is_live() {
            return done(Vec::new());
        }
        let query = call("photos.getUserPhotos")
            .arg("user_id", self.input_user(user))
            .arg("offset", 0)
            .arg("max_id", 0i64)
            .arg("limit", PHOTOS);
        self.try_ask(query, move |_, answer| {
            let Ok(TlValue::Object(object)) = answer else { return };
            let photos = objects(&object, "photos");
            done(photos.filter_map(|one| Some((convert::photo(one, false)?, one.int("date").unwrap_or(0).into()))).collect());
        });
    }
}
