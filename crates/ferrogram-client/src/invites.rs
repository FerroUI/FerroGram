//! The invite links of a chat, and the people who ask to join it.

use crate::convert::{self, objects};
use crate::{Client, Part};
use ferrogram_core::*;
use ferrogram_mtproto::{call, random_i64, tl};

/// What a new link allows, or an old one from now on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InviteRules {
    pub title: String,
    /// When it ends. Never, when it is 0.
    pub expires: i64,
    /// How many may use it. Everybody, when it is 0.
    pub limit: i32,
    /// An administrator has to agree to each one.
    pub approval: bool,
}

impl Client {
    /// Loads the links this account made for a chat, the revoked ones too.
    pub fn load_invites(&self, peer: PeerId) {
        if !self.is_live() {
            return;
        }
        for revoked in [false, true] {
            let query = call("messages.getExportedChatInvites")
                .flag("revoked", revoked)
                .arg("peer", self.input_peer(peer))
                .arg("admin_id", tl("inputUserSelf"))
                .arg("limit", 100);
            self.ask(query, move |client, value| {
                let Some(object) = value.as_obj() else { return };
                client.take_people(object);
                let links: Vec<InviteLink> = objects(object, "invites").filter_map(convert::invite_link).collect();
                client.change(Part::CHATS, |store| {
                    if let Some(main) = links.iter().find(|link| link.permanent && !link.revoked) {
                        if let Some(chat) = store.chats.get_mut(&peer) {
                            chat.invite_link = main.link.clone();
                        }
                    }
                    let known = store.invites.entry(peer).or_default();
                    known.retain(|link| link.revoked != revoked);
                    known.extend(links);
                });
            });
        }
    }

    fn change_invites(&self, peer: PeerId, change: impl FnOnce(&mut Vec<InviteLink>)) {
        self.change(Part::CHATS, |store| change(store.invites.entry(peer).or_default()));
    }

    /// Makes a link, or changes one that is there.
    pub fn save_invite(&self, peer: PeerId, link: Option<String>, rules: InviteRules) {
        // The server takes no limit for a link that asks an administrator.
        let limit = if rules.approval { 0 } else { rules.limit };
        if !self.is_live() {
            let me = self.me();
            return self.change_invites(peer, |links| {
                let known = link.and_then(|link| links.iter().position(|one| one.link == link));
                let at = known.unwrap_or_else(|| {
                    let link = format!("https://t.me/+demo{:x}", random_i64().unsigned_abs() >> 20);
                    links.insert(0, InviteLink { link, creator: me, date: time::now(), ..InviteLink::default() });
                    0
                });
                let one = &mut links[at];
                (one.title, one.expires, one.limit, one.approval) = (rules.title, rules.expires, limit, rules.approval);
            });
        }
        let query = match link {
            Some(link) => call("messages.editExportedChatInvite")
                .arg("peer", self.input_peer(peer))
                .arg("link", link)
                .arg("expire_date", rules.expires as i32)
                .arg("usage_limit", limit)
                .arg("request_needed", rules.approval)
                .arg("title", rules.title),
            None => {
                let query = call("messages.exportChatInvite")
                    .flag("request_needed", rules.approval)
                    .arg("peer", self.input_peer(peer));
                let query = if rules.expires > 0 { query.arg("expire_date", rules.expires as i32) } else { query };
                let query = if limit > 0 { query.arg("usage_limit", limit) } else { query };
                if rules.title.is_empty() { query } else { query.arg("title", rules.title) }
            }
        };
        self.ask(query, move |client, _| client.load_invites(peer));
    }

    /// Ends a link. Another main link takes the place of the main one.
    pub fn revoke_invite(&self, peer: PeerId, link: &str) {
        let main = self.store.borrow().chats.get(&peer).is_some_and(|chat| chat.invite_link == link);
        if !self.is_live() {
            self.change_invites(peer, |links| {
                if let Some(one) = links.iter_mut().find(|one| one.link == link) {
                    one.revoked = true;
                }
            });
            if main {
                self.renew_invite_link(peer);
            }
            return;
        }
        let query = call("messages.editExportedChatInvite")
            .flag("revoked", true)
            .arg("peer", self.input_peer(peer))
            .arg("link", link);
        self.ask(query, move |client, _| client.load_invites(peer));
    }

    /// Takes a revoked link off the list.
    pub fn delete_invite(&self, peer: PeerId, link: &str) {
        if self.is_live() {
            self.ask(call("messages.deleteExportedChatInvite").arg("peer", self.input_peer(peer)).arg("link", link), |_, _| {});
        }
        self.change_invites(peer, |links| links.retain(|one| one.link != link));
    }

    // ---- People who ask ---------------------------------------------------------------------

    pub fn load_requests(&self, peer: PeerId) {
        if !self.is_live() {
            return;
        }
        let query = call("messages.getChatInviteImporters")
            .flag("requested", true)
            .arg("peer", self.input_peer(peer))
            .arg("offset_date", 0)
            .arg("offset_user", tl("inputUserEmpty"))
            .arg("limit", 100);
        self.ask(query, move |client, value| {
            let Some(object) = value.as_obj() else { return };
            client.take_people(object);
            let requests: Vec<JoinRequest> = objects(object, "importers").filter_map(convert::join_request).collect();
            let count = object.int("count").unwrap_or(0).max(requests.len() as i32);
            client.change(Part::CHATS, |store| {
                store.requests.insert(peer, requests);
                if let Some(chat) = store.chats.get_mut(&peer) {
                    chat.join_requests = count;
                }
            });
        });
    }

    /// Lets somebody in who asked, or not.
    pub fn answer_request(&self, peer: PeerId, user: i64, agree: bool) {
        let live = self.is_live();
        self.change(Part::CHATS, |store| {
            if let Some(requests) = store.requests.get_mut(&peer) {
                requests.retain(|request| request.user != user);
            }
            if let Some(chat) = store.chats.get_mut(&peer) {
                chat.join_requests = (chat.join_requests - 1).max(0);
                if agree && !live {
                    chat.member_count += 1;
                    chat.members.push(Member {
                        user,
                        role: MemberRole::Member,
                        title: String::new(),
                        joined: time::now(),
                        rights: AdminRights::default(),
                    });
                }
            }
        });
        if live {
            let query = call("messages.hideChatJoinRequest")
                .flag("approved", agree)
                .arg("peer", self.input_peer(peer))
                .arg("user_id", self.input_user(user));
            self.try_ask(query, move |client, answer| match answer {
                Ok(value) => client.apply_updates(&value),
                Err(error) => {
                    client.complain(crate::explain(&error));
                    client.load_requests(peer);
                }
            });
        }
    }

    /// The number of people who wait has changed.
    pub(crate) fn requests_changed(&self, peer: PeerId, count: i32) {
        let shown = self.change(Part::CHATS, |store| {
            if let Some(chat) = store.chats.get_mut(&peer) {
                chat.join_requests = count;
            }
            store.requests.contains_key(&peer)
        });
        if shown {
            self.load_requests(peer);
        }
    }
}
