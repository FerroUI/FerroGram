//! The accounts that are signed in on this device. One of them is connected, the others wait.

use crate::host::host;
use crate::net::Net;
use crate::{Client, Mode};
use serde::{Deserialize, Serialize};

const ACCOUNTS_KEY: &str = "ferrogram_accounts_v1";
/// As many accounts as a device keeps.
pub const MOST_ACCOUNTS: usize = 6;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// Where its session is kept.
    pub slot: u32,
    pub id: i64,
    pub name: String,
    pub phone: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Accounts {
    pub active: u32,
    pub list: Vec<Account>,
}

impl Accounts {
    pub(crate) const NAME: &str = ACCOUNTS_KEY;

    pub fn load() -> Self {
        crate::passcode::kept(ACCOUNTS_KEY).and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default()
    }

    fn save(&self) {
        if let Ok(json) = serde_json::to_string(self) {
            crate::passcode::keep(ACCOUNTS_KEY, &json);
        }
    }

    /// The accounts that wait.
    pub fn others(&self) -> impl Iterator<Item = &Account> {
        self.list.iter().filter(|account| account.slot != self.active)
    }

    fn free_slot(&self) -> u32 {
        (0..).find(|slot| *slot != self.active && self.list.iter().all(|account| account.slot != *slot)).unwrap_or(0)
    }
}

impl Client {
    fn change_accounts(&self, change: impl FnOnce(&mut Accounts)) {
        let mut accounts = self.accounts.get_untracked();
        change(&mut accounts);
        accounts.save();
        self.accounts.set_if_changed(accounts);
    }

    /// Puts the account that is signed in on the list, with the name it has now.
    pub(crate) fn note_account(&self) {
        let slot = self.net.slot();
        let Some(account) = self.store.borrow().self_user().map(|user| Account {
            slot,
            id: user.id,
            name: user.name(),
            phone: user.phone.clone(),
        }) else {
            return;
        };
        // The same account may have been signed in a second time: the new session is the one that stays.
        let old: Vec<u32> = self.accounts.with_untracked(|accounts| {
            accounts.list.iter().filter(|known| known.id == account.id && known.slot != slot).map(|known| known.slot).collect()
        });
        for slot in &old {
            Net::forget_session(*slot);
        }
        self.change_accounts(|accounts| {
            accounts.active = slot;
            accounts.list.retain(|known| !old.contains(&known.slot));
            match accounts.list.iter_mut().find(|known| known.slot == slot) {
                Some(known) => *known = account,
                None => accounts.list.push(account),
            }
        });
    }

    /// Leaves the account that is open as it is, and opens another one.
    pub fn switch_account(&self, slot: u32) {
        if slot == self.net.slot() && self.mode.get_untracked() == Mode::Live {
            return;
        }
        self.net.open_session(slot);
        self.leave_account();
        self.change_accounts(|accounts| accounts.active = slot);
        if self.net.session.borrow().authorized {
            self.start_live();
        } else {
            self.begin_login();
        }
    }

    /// Goes to the sign-in, for one account more. The others stay.
    pub fn add_account(&self) {
        if self.is_demo() {
            return self.sign_out();
        }
        let slot = self.accounts.with_untracked(Accounts::free_slot);
        // A session of an earlier sign-in that was not finished is of no use.
        Net::forget_session(slot);
        self.switch_account(slot);
    }

    /// Goes back from the sign-in to an account that is there.
    pub fn cancel_sign_in(&self) {
        let back = self.accounts.with_untracked(|accounts| accounts.others().last().map(|account| account.slot));
        if let Some(slot) = back {
            self.switch_account(slot);
        }
    }

    /// Takes the account that is open off the device. Another one opens when there is one.
    pub(crate) fn drop_account(&self) {
        let slot = self.net.slot();
        self.change_accounts(|accounts| accounts.list.retain(|account| account.slot != slot));
        match self.accounts.with_untracked(|accounts| accounts.others().last().map(|account| account.slot)) {
            Some(other) => {
                self.switch_account(other);
                Net::forget_session(slot);
            }
            None => {
                host().cache_clear();
                // There is nothing left to hide.
                self.remove_passcode();
                self.begin_login();
            }
        }
    }
}
