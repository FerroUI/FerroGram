//! The switches of privacy that hold for all chats.

use crate::{explain, Client, Part};
use ferrogram_core::GlobalPrivacy;
use ferrogram_mtproto::{call, tl, Tl, TlObject};

fn read(object: &TlObject) -> GlobalPrivacy {
    GlobalPrivacy {
        archive_new: object.flag("archive_and_mute_new_noncontact_peers"),
        keep_unmuted: object.flag("keep_archived_unmuted"),
        keep_in_folders: object.flag("keep_archived_folders"),
        hide_read: object.flag("hide_read_marks"),
    }
}

/// The settings with the four switches as they are wanted, and everything else as it was.
fn write(now: GlobalPrivacy, before: &TlObject) -> Tl {
    tl("globalPrivacySettings")
        .flag("archive_and_mute_new_noncontact_peers", now.archive_new)
        .flag("keep_archived_unmuted", now.keep_unmuted)
        .flag("keep_archived_folders", now.keep_in_folders)
        .flag("hide_read_marks", now.hide_read)
        .flag("new_noncontact_peers_require_premium", before.flag("new_noncontact_peers_require_premium"))
        .flag("display_gifts_button", before.flag("display_gifts_button"))
        .arg("noncontact_peers_paid_stars", before.long("noncontact_peers_paid_stars"))
        .arg("disallowed_gifts", before.obj("disallowed_gifts").cloned())
}

impl Client {
    pub fn load_global_privacy(&self) {
        if !self.is_live() || !self.first_time("global privacy") {
            return;
        }
        self.try_ask(call("account.getGlobalPrivacySettings"), |client, answer| {
            client.forget_asked("global privacy");
            if let Some(known) = answer.ok().as_ref().and_then(|value| value.as_obj()).map(read) {
                client.change(Part::ACCOUNT, |store| store.global_privacy = known);
            }
        });
    }

    /// Changes the switches. The others of the account are read first, so that they stay as they are.
    pub fn set_global_privacy(&self, now: GlobalPrivacy) {
        let before = self.change(Part::ACCOUNT, |store| std::mem::replace(&mut store.global_privacy, now));
        if !self.is_live() {
            return;
        }
        let undo = move |client: &Client, error| {
            client.change(Part::ACCOUNT, |store| store.global_privacy = before);
            client.complain(explain(&error));
        };
        self.try_ask(call("account.getGlobalPrivacySettings"), move |client, answer| {
            let value = match answer {
                Ok(value) => value,
                Err(error) => return undo(client, error),
            };
            let Some(object) = value.as_obj() else { return };
            let query = call("account.setGlobalPrivacySettings").arg("settings", write(now, object));
            client.try_ask(query, move |client, answer| {
                if let Err(error) = answer {
                    undo(client, error);
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{ok, refused, Bench};

    #[test]
    fn a_switch_leaves_the_other_settings_alone() {
        let bench = Bench::live();
        let now = GlobalPrivacy { hide_read: true, ..GlobalPrivacy::default() };
        bench.client.set_global_privacy(now);
        let gifts = tl("disallowedGiftsSettings").flag("disallow_premium_gifts", true);
        let account = tl("globalPrivacySettings").flag("display_gifts_button", true).arg("noncontact_peers_paid_stars", 50_i64).arg("disallowed_gifts", gifts);
        bench.answer("account.getGlobalPrivacySettings", ok(account));
        let sent = bench.asked("account.setGlobalPrivacySettings");
        let settings = sent.obj("settings").unwrap();
        assert!(settings.flag("hide_read_marks") && settings.flag("display_gifts_button"));
        assert_eq!(settings.long("noncontact_peers_paid_stars"), Some(50));
        assert!(settings.obj("disallowed_gifts").unwrap().flag("disallow_premium_gifts"));
        bench.answer("account.setGlobalPrivacySettings", refused(400, "PREMIUM_ACCOUNT_REQUIRED"));
        assert!(!bench.client.store.borrow().global_privacy.hide_read, "what was refused goes back");
    }
}
