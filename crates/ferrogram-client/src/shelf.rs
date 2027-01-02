//! Stories that stay: those on a profile, the archive of the user, and the one a message is about.

use crate::convert::{self, objects};
use crate::{explain, Client, Part};
use ferrogram_core::*;
use ferrogram_mtproto::{call, tl, Tl, TlObject, TlValue};

/// How many stories one page brings.
const PAGE: i32 = 30;

fn key(peer: PeerId, shelf: Shelf) -> String {
    format!("shelf {peer:?} {shelf:?}")
}

pub(crate) fn album_of(object: &TlObject) -> Option<StoryAlbum> {
    Some(StoryAlbum { id: object.int("album_id")?, title: convert::text(object, "title") })
}

impl Client {
    /// Loads the stories on a profile or in the archive: the first ones, or those after the known.
    pub fn load_shelf(&self, peer: PeerId, shelf: Shelf, more: bool) {
        if !self.is_live() {
            return self.change(Part::ACCOUNT, |store| {
                let shelf = store.shelves.entry((peer, shelf)).or_default();
                (shelf.count, shelf.complete) = (shelf.stories.len() as i32, true);
            });
        }
        let (known, last, count) = {
            let store = self.store.borrow();
            let shelf = store.shelves.get(&(peer, shelf));
            if more && shelf.is_none_or(|shelf| shelf.complete) {
                return;
            }
            let here = shelf.filter(|_| more);
            (shelf.is_some(), here.and_then(StoryShelf::oldest).unwrap_or(0), here.map_or(0, |shelf| shelf.stories.len() as i32))
        };
        // What is known is shown at once, and asked for again once in a while.
        if !self.first_time(key(peer, shelf)) {
            return;
        }
        let whose = self.input_peer(peer);
        let query = match shelf {
            Shelf::Archive => call("stories.getStoriesArchive").arg("peer", whose).arg("offset_id", last),
            Shelf::Album(album) => call("stories.getAlbumStories").arg("peer", whose).arg("album_id", album).arg("offset", count),
            _ => call("stories.getPinnedStories").arg("peer", whose).arg("offset_id", last),
        };
        let query = query.arg("limit", PAGE);
        self.try_ask(query, move |client, answer| {
            client.forget_asked(&key(peer, shelf));
            let value = match answer {
                Ok(value) => value,
                Err(error) => {
                    client.change(Part::ACCOUNT, |store| store.shelves.entry((peer, shelf)).or_default().complete = true);
                    return if known { () } else { client.complain(explain(&error)) };
                }
            };
            let Some(object) = value.as_obj() else { return };
            client.take_people(object);
            let page: Vec<Story> = objects(object, "stories").filter_map(|story| convert::story(story, i32::MAX)).collect();
            let complete = (object.vec("stories").len() as i32) < PAGE;
            let pins: Vec<i32> = object.vec("pinned_to_top").iter().filter_map(TlValue::as_int).collect();
            let total = object.int("count").unwrap_or(0);
            client.change(Part::ACCOUNT, |store| {
                let shelf = store.shelves.entry((peer, shelf)).or_default();
                if count == 0 {
                    shelf.stories.clear();
                    shelf.pins = pins;
                }
                shelf.extend(page, total, complete);
            });
        });
    }

    /// Keeps a story of the user on the profile after its time, or takes it off.
    pub fn keep_story(&self, id: i32, keep: bool) {
        let me = PeerId::user(self.me());
        self.change(Part::ACCOUNT, |store| store.keep_story(me, id, keep));
        let done = if keep { "The story stays on your profile." } else { "The story is only in your archive now." };
        if !self.is_live() {
            return self.say(done);
        }
        let query = call("stories.togglePinned").arg("peer", tl("inputPeerSelf")).arg("id", vec![id]).arg("pinned", keep);
        self.try_ask(query, move |client, answer| match answer {
            Ok(_) => client.say(done),
            Err(error) => {
                client.change(Part::ACCOUNT, |store| store.keep_story(me, id, !keep));
                client.complain(explain(&error));
            }
        });
    }

    /// Lets a story of the user stand first on the profile, or no longer.
    pub fn pin_story(&self, id: i32, first: bool) {
        let me = PeerId::user(self.me());
        let Some(before) = self.store.borrow().shelves.get(&(me, Shelf::Profile)).map(|shelf| shelf.pins.clone()) else { return };
        let mut pins: Vec<i32> = before.iter().copied().filter(|pin| *pin != id).collect();
        if first {
            if pins.len() >= MOST_PINS {
                return self.say(format!("Only {MOST_PINS} stories can stand first."));
            }
            pins.insert(0, id);
        }
        let put = move |client: &Client, pins: Vec<i32>| {
            client.change(Part::ACCOUNT, |store| {
                if let Some(shelf) = store.shelves.get_mut(&(me, Shelf::Profile)) {
                    shelf.pin(pins);
                }
            });
        };
        put(self, pins.clone());
        if self.is_live() {
            let query = call("stories.togglePinnedToTop").arg("peer", tl("inputPeerSelf")).arg("id", pins);
            self.try_ask(query, move |client, answer| {
                if let Err(error) = answer {
                    put(client, before);
                    client.complain(explain(&error));
                }
            });
        }
    }

    // ---- Albums -----------------------------------------------------------------------------

    /// Asks for the albums of stories on a profile.
    pub fn load_albums(&self, peer: PeerId) {
        let asked = format!("albums {peer:?}");
        if !self.is_live() || !self.first_time(asked.clone()) {
            return;
        }
        let query = call("stories.getAlbums").arg("peer", self.input_peer(peer)).arg("hash", 0i64);
        self.try_ask(query, move |client, answer| {
            client.forget_asked(&asked);
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj().filter(|object| object.name == "stories.albums") else { return };
            let albums: Vec<StoryAlbum> = objects(object, "albums").filter_map(album_of).collect();
            client.change(Part::ACCOUNT, |store| store.story_albums.insert(peer, albums));
        });
    }

    /// Makes an album on the profile of the user with these stories.
    pub fn create_album(&self, title: &str, stories: Vec<i32>, done: impl FnOnce(i32) + 'static) {
        let (me, title) = (PeerId::user(self.me()), title.trim().to_string());
        if title.is_empty() {
            return self.complain("The album needs a name.");
        }
        let add = move |client: &Client, album: StoryAlbum, stories: &[i32]| {
            let id = album.id;
            client.change(Part::ACCOUNT, |store| {
                store.story_albums.entry(me).or_default().push(album);
                store.shelves.insert((me, Shelf::Album(id)), StoryShelf { complete: true, ..StoryShelf::default() });
                stories.iter().for_each(|story| store.put_in_album(me, id, *story, true));
            });
            id
        };
        if !self.is_live() {
            let id = self.store.borrow().albums_of(me).iter().map(|album| album.id).max().unwrap_or(0) + 1;
            return done(add(self, StoryAlbum { id, title }, &stories));
        }
        let query = call("stories.createAlbum").arg("peer", tl("inputPeerSelf")).arg("title", title).arg("stories", stories.clone());
        self.ask(query, move |client, value| {
            if let Some(album) = value.as_obj().and_then(album_of) {
                done(add(client, album, &stories));
            }
        });
    }

    pub fn rename_album(&self, album: i32, title: &str) {
        let (me, title) = (PeerId::user(self.me()), title.trim().to_string());
        if title.is_empty() {
            return self.complain("The album needs a name.");
        }
        self.change(Part::ACCOUNT, |store| {
            if let Some(known) = store.story_albums.get_mut(&me).and_then(|albums| albums.iter_mut().find(|known| known.id == album)) {
                known.title = title.clone();
            }
        });
        self.change_album(call("stories.updateAlbum").arg("album_id", album).arg("title", title));
    }

    /// Puts a story of the user into an album, or takes it out.
    pub fn put_in_album(&self, album: i32, story: i32, into: bool) {
        let me = PeerId::user(self.me());
        self.change(Part::ACCOUNT, |store| store.put_in_album(me, album, story, into));
        let what = if into { "add_stories" } else { "delete_stories" };
        self.change_album(call("stories.updateAlbum").arg("album_id", album).arg(what, vec![story]));
    }

    /// Removes an album of the user. Its stories stay.
    pub fn delete_album(&self, album: i32) {
        let me = PeerId::user(self.me());
        self.change(Part::ACCOUNT, |store| store.remove_album(me, album));
        self.change_album(call("stories.deleteAlbum").arg("album_id", album));
    }

    /// Shows an album before the others.
    pub fn move_album_first(&self, album: i32) {
        let me = PeerId::user(self.me());
        let order: Vec<i32> = self.change(Part::ACCOUNT, |store| {
            let albums = store.story_albums.entry(me).or_default();
            albums.sort_by_key(|known| known.id != album);
            albums.iter().map(|album| album.id).collect()
        });
        self.change_album(call("stories.reorderAlbums").arg("order", order));
    }

    /// Sends a change of an album. What is on the server is shown again when it refuses.
    fn change_album(&self, query: Tl) {
        if !self.is_live() {
            return;
        }
        self.try_ask(query.arg("peer", tl("inputPeerSelf")), move |client, answer| {
            if let Err(error) = answer {
                client.complain(explain(&error));
                let me = PeerId::user(client.me());
                client.change(Part::ACCOUNT, |store| store.shelves.retain(|(peer, shelf), _| *peer != me || !matches!(shelf, Shelf::Album(_))));
                client.load_albums(me);
                client.load_shelf(me, Shelf::Profile, false);
            }
        });
    }

    /// Fetches the story a message is about, and says whether it is still there.
    pub fn load_shared_story(&self, peer: PeerId, id: i32, done: impl FnOnce(bool) + 'static) {
        let put = move |client: &Client, story: Option<Story>| {
            let there = story.is_some();
            client.change(Part::ACCOUNT, |store| {
                let shelf = StoryShelf { count: there as i32, stories: story.into_iter().collect(), complete: true, pins: Vec::new() };
                store.shelves.insert((peer, Shelf::Shared), shelf);
            });
            done(there);
        };
        if !self.is_live() {
            let store = self.store.borrow();
            let shelves = [Shelf::News, Shelf::Profile, Shelf::Archive];
            let known = shelves.into_iter().find_map(|shelf| store.stories_on(peer, shelf).iter().find(|story| story.id == id).cloned());
            drop(store);
            return put(self, known);
        }
        let query = call("stories.getStoriesByID").arg("peer", self.input_peer(peer)).arg("id", vec![id]);
        self.try_ask(query, move |client, answer| {
            let Ok(value) = answer else { return put(client, None) };
            let Some(object) = value.as_obj() else { return put(client, None) };
            client.take_people(object);
            put(client, objects(object, "stories").find_map(|story| convert::story(story, i32::MAX)).filter(|story| story.loaded));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{none, ok, refused, user, Bench, ADA, ME};

    fn story(id: i32) -> Tl {
        tl("storyItem").flag("pinned", true).arg("id", id).arg("date", 1_700_000_000 + id).arg("expire_date", 1_700_086_400 + id).arg("media", tl("messageMediaEmpty"))
    }

    fn page(count: i32, stories: Vec<Tl>) -> Tl {
        tl("stories.stories").arg("count", count).arg("stories", stories).arg("chats", none()).arg("users", vec![user(ADA, "Ada")])
    }

    fn album(id: i32, title: &str) -> Tl {
        tl("storyAlbum").arg("album_id", id).arg("title", title)
    }

    #[test]
    fn the_stories_of_a_profile_come_in_pages() {
        let bench = Bench::live();
        let ada = PeerId::user(ADA);
        bench.client.load_shelf(ada, Shelf::Profile, false);
        bench.client.load_shelf(ada, Shelf::Profile, false);
        assert_eq!(bench.open_calls().iter().filter(|name| **name == "stories.getPinnedStories").count(), 1);
        bench.answer("stories.getPinnedStories", ok(page(31, (2..32).rev().map(story).collect())));
        assert_eq!(bench.client.store.borrow().shelves[&(ada, Shelf::Profile)].stories.len(), 30);
        bench.client.load_shelf(ada, Shelf::Profile, true);
        bench.answer("stories.getPinnedStories", ok(page(31, vec![story(1)])));
        let store = bench.client.store.borrow();
        let shelf = &store.shelves[&(ada, Shelf::Profile)];
        assert!(shelf.complete && shelf.stories.len() == 31 && shelf.stories[0].kept);
    }

    #[test]
    fn older_stories_follow_the_last_one_that_does_not_stand_first() {
        let bench = Bench::live();
        let ada = PeerId::user(ADA);
        bench.client.load_shelf(ada, Shelf::Profile, false);
        // An old story stands first.
        let first = page(60, std::iter::once(2).chain((21..50).rev()).map(story).collect()).arg("pinned_to_top", vec![2]);
        bench.answer("stories.getPinnedStories", ok(first));
        bench.client.load_shelf(ada, Shelf::Profile, true);
        assert_eq!(Some(21), bench.asked("stories.getPinnedStories").int("offset_id"));
        bench.answer("stories.getPinnedStories", ok(page(60, vec![story(20)])));
        let store = bench.client.store.borrow();
        let ids: Vec<i32> = store.stories_on(ada, Shelf::Profile).iter().map(|story| story.id).collect();
        assert_eq!((2, 49, 20), (ids[0], ids[1], *ids.last().unwrap()));
    }

    #[test]
    fn a_story_stands_first_until_the_server_refuses() {
        let bench = Bench::live();
        let me = PeerId::user(ME);
        bench.client.load_shelf(me, Shelf::Profile, false);
        bench.answer("stories.getPinnedStories", ok(page(3, [5, 4, 3].map(story).to_vec())));
        let ids = || bench.client.store.borrow().stories_on(me, Shelf::Profile).iter().map(|story| story.id).collect::<Vec<i32>>();
        bench.client.pin_story(3, true);
        assert_eq!([3, 5, 4], ids()[..]);
        bench.answer("stories.togglePinnedToTop", refused(400, "STORY_ID_INVALID"));
        assert_eq!([5, 4, 3], ids()[..]);
    }

    #[test]
    fn albums_are_made_and_filled() {
        let bench = Bench::live();
        let me = PeerId::user(ME);
        bench.client.load_shelf(me, Shelf::Profile, false);
        bench.answer("stories.getPinnedStories", ok(page(2, [5, 4].map(story).to_vec())));
        bench.client.load_albums(me);
        bench.answer("stories.getAlbums", ok(tl("stories.albums").arg("hash", 0i64).arg("albums", vec![album(7, "Winter")])));
        bench.client.put_in_album(7, 5, true);
        assert_eq!(Some(5), bench.asked("stories.updateAlbum").vec("add_stories")[0].as_int());
        assert_eq!(vec![7], bench.client.store.borrow().story(me, 5).unwrap().albums);
        bench.answer("stories.updateAlbum", ok(album(7, "Winter")));
        bench.client.create_album(" Sea ", vec![4], |id| assert_eq!(8, id));
        bench.answer("stories.createAlbum", ok(album(8, "Sea")));
        let store = bench.client.store.borrow();
        assert_eq!(["Winter", "Sea"], [0, 1].map(|at| store.albums_of(me)[at].title.clone())[..]);
        assert_eq!(4, store.stories_on(me, Shelf::Album(8))[0].id);
    }

    #[test]
    fn a_story_that_cannot_be_kept_goes_back() {
        let bench = Bench::live();
        let me = PeerId::user(ME);
        bench.client.load_shelf(me, Shelf::Archive, false);
        let old = tl("storyItem").arg("id", 5).arg("date", 1).arg("expire_date", 2).arg("media", tl("messageMediaEmpty"));
        bench.answer("stories.getStoriesArchive", ok(page(1, vec![old])));
        bench.client.keep_story(5, true);
        assert!(bench.client.store.borrow().stories_on(me, Shelf::Archive)[0].kept);
        bench.answer("stories.togglePinned", refused(400, "STORY_ID_INVALID"));
        assert!(!bench.client.store.borrow().stories_on(me, Shelf::Archive)[0].kept);
    }

    #[test]
    fn a_story_in_a_message_may_be_gone() {
        let bench = Bench::live();
        let seen = std::rc::Rc::new(std::cell::Cell::new(None));
        let told = seen.clone();
        bench.client.load_shared_story(PeerId::user(ADA), 4, move |there| told.set(Some(there)));
        bench.answer("stories.getStoriesByID", ok(page(0, none())));
        assert_eq!(seen.get(), Some(false));
    }
}
