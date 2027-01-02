//! Folders that are shared by a link.

use crate::convert::{self, objects};
use crate::{explain, Client, Part};
use ferrogram_core::*;
use ferrogram_mtproto::{call, tl, Tl, TlObject};

/// How often a folder is asked for new chats, in seconds.
const NEWS_PERIOD: i64 = 3600;

/// A folder behind a link.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FolderInvite {
    pub slug: String,
    pub title: String,
    /// The folder that came from this link, when it was added already.
    pub known: Option<i32>,
    /// The chats it would bring.
    pub fresh: Vec<PeerId>,
    /// Those that are there already.
    pub there: Vec<PeerId>,
}

fn of(folder: i32) -> Tl {
    tl("inputChatlistDialogFilter").arg("filter_id", folder)
}

fn peers(object: &TlObject, field: &str) -> Vec<PeerId> {
    objects(object, field).filter_map(convert::peer).collect()
}

fn link(object: &TlObject) -> Option<FolderLink> {
    Some(FolderLink { title: convert::text(object, "title"), url: object.str("url")?.to_string(), peers: peers(object, "peers") })
}

/// The last part of the address, which names the link.
fn slug(url: &str) -> String {
    url.trim_end_matches('/').rsplit('/').next().unwrap_or_default().to_string()
}

impl Client {
    pub fn load_folder_links(&self, folder: i32) {
        if !self.is_live() || !self.first_time(format!("folder links {folder}")) {
            return;
        }
        self.try_ask(call("chatlists.getExportedInvites").arg("chatlist", of(folder)), move |client, answer| {
            client.forget_asked(&format!("folder links {folder}"));
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj() else { return };
            client.take_people(object);
            let links = objects(object, "invites").filter_map(link).collect();
            client.change(Part::ACCOUNT, |store| store.folder_links.insert(folder, links));
        });
    }

    /// Makes a link to some chats of a folder, or changes the one with the address `url`.
    pub fn save_folder_link(&self, folder: i32, url: &str, title: &str, chats: Vec<PeerId>, done: impl FnOnce(String) + 'static) {
        if chats.is_empty() {
            return self.complain("Choose at least one chat.");
        }
        let take = move |client: &Client, made: FolderLink| {
            let url = made.url.clone();
            client.change(Part::ACCOUNT.and(Part::CHATS), |store| {
                if let Some(folder) = store.folders.iter_mut().find(|known| known.id == folder) {
                    (folder.shared, folder.has_links) = (true, true);
                }
                let links = store.folder_links.entry(folder).or_default();
                match links.iter_mut().find(|known| known.url == made.url) {
                    Some(known) => *known = made,
                    None => links.push(made),
                }
            });
            done(url);
        };
        if !self.is_live() {
            let count = self.store.borrow().folder_links.get(&folder).map_or(0, Vec::len) + 1;
            let url = if url.is_empty() { format!("https://t.me/addlist/Demo{folder}{count}") } else { url.to_string() };
            return take(self, FolderLink { title: title.trim().to_string(), url, peers: chats });
        }
        let list: Vec<Tl> = chats.iter().map(|&peer| self.input_peer(peer)).collect();
        let query = match url.is_empty() {
            true => call("chatlists.exportChatlistInvite").arg("chatlist", of(folder)).arg("title", title.trim()).arg("peers", list),
            false => call("chatlists.editExportedInvite").arg("chatlist", of(folder)).arg("slug", slug(url)).arg("title", title.trim()).arg("peers", list),
        };
        self.ask(query, move |client, value| {
            let Some(object) = value.as_obj() else { return };
            if let Some(made) = link(object.obj("invite").unwrap_or(object)) {
                take(client, made);
            }
        });
    }

    pub fn delete_folder_link(&self, folder: i32, url: &str) {
        self.change(Part::ACCOUNT, |store| {
            let left = store.folder_links.get_mut(&folder).map_or(0, |links| {
                links.retain(|link| link.url != url);
                links.len()
            });
            if let Some(folder) = store.folders.iter_mut().find(|known| known.id == folder) {
                folder.has_links = left > 0;
            }
        });
        if self.is_live() {
            self.ask(call("chatlists.deleteExportedInvite").arg("chatlist", of(folder)).arg("slug", slug(url)), |_, _| {});
        }
    }

    /// Looks up the folder behind a link.
    pub(crate) fn find_folder_link(&self, slug: String, done: impl FnOnce(FolderInvite) + 'static) {
        if !self.is_live() {
            let store = self.store.borrow();
            let address = format!("/{slug}");
            let known = store.folder_links.iter().find_map(|(&folder, links)| links.iter().find(|link| link.url.ends_with(&address)).map(|link| (folder, link.clone())));
            let invite = match known {
                Some((folder, link)) => FolderInvite { slug, title: link.title, known: Some(folder), there: link.peers, ..FolderInvite::default() },
                None => {
                    let (title, fresh) = demo::shared_folder();
                    FolderInvite { slug, title: title.to_string(), fresh, ..FolderInvite::default() }
                }
            };
            drop(store);
            return done(invite);
        }
        self.ask(call("chatlists.checkChatlistInvite").arg("slug", slug.clone()), move |client, value| {
            let Some(object) = value.as_obj() else { return };
            client.take_people(object);
            let invite = match object.int("filter_id") {
                Some(id) => {
                    let title = client.store.borrow().folders.iter().find(|folder| folder.id == id).map(|folder| folder.title.clone());
                    FolderInvite { slug, title: title.unwrap_or_default(), known: Some(id), fresh: peers(object, "missing_peers"), there: peers(object, "already_peers") }
                }
                None => {
                    let store = client.store.borrow();
                    let (there, fresh) = peers(object, "peers").into_iter().partition(|peer| store.chats.get(peer).is_some_and(|chat| !chat.left));
                    FolderInvite { slug, title: convert::text_with_entities(object.obj("title")).text, known: None, fresh, there }
                }
            };
            done(invite);
        });
    }

    /// Adds the folder behind a link and joins the chosen chats.
    pub fn join_folder(&self, invite: &FolderInvite, chosen: Vec<PeerId>) {
        let title = invite.title.clone();
        if !self.is_live() {
            self.change(Part::ALL, |store| {
                for peer in &chosen {
                    if let Some(chat) = store.chats.get_mut(peer) {
                        (chat.left, chat.listed) = (false, true);
                    }
                }
                let include: Vec<PeerId> = chosen.iter().chain(&invite.there).copied().collect();
                match invite.known.and_then(|id| store.folders.iter_mut().find(|folder| folder.id == id)) {
                    Some(folder) => folder.include = include,
                    None => {
                        let id = (2..).find(|id| store.folders.iter().all(|folder| folder.id != *id)).unwrap_or(2);
                        store.folders.push(Folder { id, title: title.clone(), shared: true, include, ..Folder::default() });
                    }
                }
            });
            self.later(6000, |client| {
                client.change(Part::ACCOUNT, |store| {
                    if let Some(folder) = store.folders.iter().find(|folder| folder.shared && !folder.has_links && !folder.include.contains(&demo::SHARED_LATER)).map(|folder| folder.id) {
                        store.folder_news.insert(folder, vec![demo::SHARED_LATER]);
                    }
                });
            });
            return self.say(format!("The folder \u{201c}{title}\u{201d} was added."));
        }
        // The server wants the chats the user is in already as well.
        let list: Vec<Tl> = chosen.iter().chain(&invite.there).map(|&peer| self.input_peer(peer)).collect();
        let known = invite.known.is_some();
        self.ask(call("chatlists.joinChatlistInvite").arg("slug", invite.slug.clone()).arg("peers", list), move |client, value| {
            client.apply_updates(&value);
            client.load_folders();
            client.say(if known { "The folder is up to date.".to_string() } else { format!("The folder \u{201c}{title}\u{201d} was added.") });
        });
    }

    /// Asks whether the one who shared a folder put new chats into it.
    pub fn look_for_folder_news(&self, folder: i32) {
        let shared = self.store.borrow().folders.iter().any(|known| known.id == folder && known.shared && !known.has_links);
        if !self.is_live() || !shared || !self.first_time(format!("folder news {folder} {}", time::now() / NEWS_PERIOD)) {
            return;
        }
        self.try_ask(call("chatlists.getChatlistUpdates").arg("chatlist", of(folder)), move |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj() else { return };
            client.take_people(object);
            let missing = peers(object, "missing_peers");
            client.change(Part::ACCOUNT, |store| store.folder_news.insert(folder, missing));
        });
    }

    /// Joins the new chats of a shared folder, or leaves them out.
    pub fn take_folder_news(&self, folder: i32, join: bool) {
        let Some(news) = self.change(Part::ACCOUNT, |store| store.folder_news.remove(&folder)) else { return };
        if !self.is_live() {
            if join {
                self.change(Part::ALL, |store| {
                    for peer in &news {
                        if let Some(chat) = store.chats.get_mut(peer) {
                            (chat.left, chat.listed) = (false, true);
                        }
                    }
                    if let Some(folder) = store.folders.iter_mut().find(|known| known.id == folder) {
                        folder.include.extend(news);
                    }
                });
            }
            return;
        }
        if !join {
            return self.try_ask(call("chatlists.hideChatlistUpdates").arg("chatlist", of(folder)), |_, _| {});
        }
        let list: Vec<Tl> = news.iter().map(|&peer| self.input_peer(peer)).collect();
        self.ask(call("chatlists.joinChatlistUpdates").arg("chatlist", of(folder)).arg("peers", list), |client, value| {
            client.apply_updates(&value);
            client.load_folders();
        });
    }

    /// Removes a folder that came by a link, and leaves some of its chats.
    pub fn leave_folder(&self, folder: i32, chats: Vec<PeerId>) {
        self.change(Part::ALL, |store| {
            store.folders.retain(|known| known.id != folder);
            store.folder_links.remove(&folder);
            store.folder_news.remove(&folder);
            for peer in &chats {
                if let Some(chat) = store.chats.get_mut(peer) {
                    (chat.left, chat.listed) = (true, false);
                }
            }
        });
        if self.is_live() {
            let list: Vec<Tl> = chats.iter().map(|&peer| self.input_peer(peer)).collect();
            self.try_ask(call("chatlists.leaveChatlist").arg("chatlist", of(folder)).arg("peers", list), |client, answer| match answer {
                Ok(value) => client.apply_updates(&value),
                Err(error) => {
                    client.complain(explain(&error));
                    client.load_folders();
                }
            });
        }
    }

    /// The chats of a shared folder that the server thinks the user wants to leave with it.
    pub fn folder_leftovers(&self, folder: i32, done: impl FnOnce(Vec<PeerId>) + 'static) {
        if !self.is_live() {
            return done(Vec::new());
        }
        self.try_ask(call("chatlists.getLeaveChatlistSuggestions").arg("chatlist", of(folder)), move |_, answer| {
            let list = answer.ok().and_then(|value| Some(value.as_vec()?.iter().filter_map(|peer| convert::peer(peer.as_obj()?)).collect()));
            done(list.unwrap_or_default());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{in_team, none, ok, team, Bench, TEAM};
    use crate::LinkTarget;
    use std::cell::RefCell;
    use std::rc::Rc;

    fn shared(id: i32, mine: bool) -> Tl {
        tl("dialogFilterChatlist")
            .flag("has_my_invites", mine)
            .arg("id", id)
            .arg("title", tl("textWithEntities").arg("text", "Work").arg("entities", none()))
            .arg("pinned_peers", none())
            .arg("include_peers", none())
    }

    fn with_folder(bench: &Bench, folder: Tl) {
        bench.client.load_folders();
        bench.answer("messages.getDialogFilters", ok(tl("messages.dialogFilters").arg("filters", vec![folder])));
    }

    fn invite(url: &str) -> Tl {
        tl("exportedChatlistInvite").arg("title", "For everybody").arg("url", url).arg("peers", vec![in_team()])
    }

    #[test]
    fn a_link_to_a_folder_is_made_changed_and_deleted() {
        let bench = Bench::live();
        with_folder(&bench, shared(4, false));
        let team = PeerId::channel(TEAM);
        let made = Rc::new(RefCell::new(String::new()));
        let told = made.clone();
        bench.client.save_folder_link(4, "", "For everybody", vec![team], move |url| *told.borrow_mut() = url);
        let url = "https://t.me/addlist/AbC";
        bench.answer("chatlists.exportChatlistInvite", ok(tl("chatlists.exportedChatlistInvite").arg("filter", shared(4, true)).arg("invite", invite(url))));
        assert_eq!(*made.borrow(), url);
        assert!(bench.client.store.borrow().folders[0].has_links);
        bench.client.save_folder_link(4, url, "Friends", vec![team], |_| {});
        assert_eq!(bench.asked("chatlists.editExportedInvite").str("slug"), Some("AbC"));
        bench.answer("chatlists.editExportedInvite", ok(invite(url)));
        assert_eq!(bench.client.store.borrow().folder_links[&4].len(), 1);
        bench.client.delete_folder_link(4, url);
        assert!(!bench.client.store.borrow().folders[0].has_links);
    }

    #[test]
    fn a_folder_behind_a_link_is_added() {
        let bench = Bench::live();
        let found = Rc::new(RefCell::new(None));
        let told = found.clone();
        bench.client.follow("https://t.me/addlist/AbC", move |target| *told.borrow_mut() = Some(target));
        let answer = tl("chatlists.chatlistInvite")
            .arg("title", tl("textWithEntities").arg("text", "Work").arg("entities", none()))
            .arg("peers", vec![in_team()])
            .arg("chats", vec![team()])
            .arg("users", none());
        bench.answer("chatlists.checkChatlistInvite", ok(answer));
        let Some(LinkTarget::Folder(invite)) = found.borrow_mut().take() else { panic!("no folder") };
        assert_eq!((invite.title.as_str(), invite.fresh.len() + invite.there.len()), ("Work", 1));
        bench.client.join_folder(&invite, vec![PeerId::channel(TEAM)]);
        assert_eq!(bench.asked("chatlists.joinChatlistInvite").str("slug"), Some("AbC"));
    }

    #[test]
    fn a_shared_folder_stays_shared_when_it_is_changed() {
        let bench = Bench::live();
        with_folder(&bench, shared(4, true));
        let mut folder = bench.client.store.borrow().folders[0].clone();
        assert!(folder.shared && folder.has_links);
        folder.title = "Office".into();
        bench.client.save_folder(folder);
        let sent = bench.asked("messages.updateDialogFilter");
        let filter = sent.obj("filter").unwrap();
        assert_eq!(filter.name, "dialogFilterChatlist");
        assert!(filter.flag("has_my_invites"));
    }

    #[test]
    fn new_chats_of_a_shared_folder_are_offered_once() {
        let bench = Bench::live();
        with_folder(&bench, shared(4, false));
        bench.client.look_for_folder_news(4);
        bench.client.look_for_folder_news(4);
        let news = tl("chatlists.chatlistUpdates").arg("missing_peers", vec![in_team()]).arg("chats", vec![team()]).arg("users", none());
        bench.answer("chatlists.getChatlistUpdates", ok(news));
        assert!(!bench.open_calls().iter().any(|name| *name == "chatlists.getChatlistUpdates"));
        assert_eq!(bench.client.store.borrow().folder_news[&4].len(), 1);
        bench.client.take_folder_news(4, false);
        assert!(bench.open_calls().iter().any(|name| *name == "chatlists.hideChatlistUpdates"));
        assert!(!bench.client.store.borrow().folder_news.contains_key(&4));
    }
}
