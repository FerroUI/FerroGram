//! Stories that stay: those on a profile, the archive of the user, and the one a message is about.

use crate::convert::{self, objects};
use crate::{explain, Client, Part};
use ferrogram_core::*;
use ferrogram_mtproto::{call, tl};

/// How many stories one page brings.
const PAGE: i32 = 30;

fn key(peer: PeerId, shelf: Shelf) -> String {
    format!("shelf {peer:?} {shelf:?}")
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
        let (known, last) = {
            let store = self.store.borrow();
            let shelf = store.shelves.get(&(peer, shelf));
            if more && shelf.is_none_or(|shelf| shelf.complete) {
                return;
            }
            (shelf.is_some(), shelf.and_then(|shelf| shelf.stories.iter().map(|story| story.id).min()).filter(|_| more).unwrap_or(0))
        };
        // What is known is shown at once, and asked for again once in a while.
        if !self.first_time(key(peer, shelf)) {
            return;
        }
        let query = match shelf {
            Shelf::Archive => call("stories.getStoriesArchive"),
            _ => call("stories.getPinnedStories"),
        };
        let query = query.arg("peer", self.input_peer(peer)).arg("offset_id", last).arg("limit", PAGE);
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
            let count = object.int("count").unwrap_or(0);
            client.change(Part::ACCOUNT, |store| {
                let shelf = store.shelves.entry((peer, shelf)).or_default();
                if last == 0 {
                    shelf.stories.clear();
                }
                shelf.extend(page, count, complete);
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

    /// Fetches the story a message is about, and says whether it is still there.
    pub fn load_shared_story(&self, peer: PeerId, id: i32, done: impl FnOnce(bool) + 'static) {
        let put = move |client: &Client, story: Option<Story>| {
            let there = story.is_some();
            client.change(Part::ACCOUNT, |store| {
                let shelf = StoryShelf { count: there as i32, stories: story.into_iter().collect(), complete: true };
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
    use ferrogram_mtproto::Tl;

    fn story(id: i32) -> Tl {
        tl("storyItem").flag("pinned", true).arg("id", id).arg("date", 1_700_000_000 + id).arg("expire_date", 1_700_086_400 + id).arg("media", tl("messageMediaEmpty"))
    }

    fn page(count: i32, stories: Vec<Tl>) -> Tl {
        tl("stories.stories").arg("count", count).arg("stories", stories).arg("chats", none()).arg("users", vec![user(ADA, "Ada")])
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
