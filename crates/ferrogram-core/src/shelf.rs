//! Stories that stay: those on a profile, and the archive of the user.

use crate::model::*;
use crate::store::Store;

/// Where stories are looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shelf {
    /// Those of the last hours.
    News,
    /// Those that stay on a profile.
    Profile,
    /// All the user ever posted.
    Archive,
    /// The one that a message is about.
    Shared,
}

/// Some stories of somebody, and how many there are in all.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StoryShelf {
    pub stories: Vec<Story>,
    pub count: i32,
    pub complete: bool,
}

impl StoryShelf {
    /// Puts a page of stories at the end. Those that are known already stay where they are.
    pub fn extend(&mut self, page: Vec<Story>, count: i32, complete: bool) {
        for story in page {
            match self.stories.iter_mut().find(|known| known.id == story.id) {
                Some(known) => *known = story,
                None => self.stories.push(story),
            }
        }
        self.count = count.max(self.stories.len() as i32);
        self.complete = complete || self.stories.len() as i32 >= count;
    }
}

impl Store {
    pub fn stories_on(&self, peer: PeerId, shelf: Shelf) -> &[Story] {
        match shelf {
            Shelf::News => self.stories.iter().find(|entry| entry.peer == peer).map_or(&[], |entry| &entry.stories),
            _ => self.shelves.get(&(peer, shelf)).map_or(&[], |shelf| &shelf.stories),
        }
    }

    /// A story, wherever it is.
    pub fn story(&self, peer: PeerId, id: i32) -> Option<&Story> {
        let shelves = [Shelf::News, Shelf::Archive, Shelf::Profile, Shelf::Shared];
        shelves.into_iter().find_map(|shelf| self.stories_on(peer, shelf).iter().find(|story| story.id == id))
    }

    /// Changes a story wherever it is.
    pub fn update_story(&mut self, peer: PeerId, id: i32, change: impl Fn(&mut Story)) {
        let news = self.stories.iter_mut().filter(|entry| entry.peer == peer).flat_map(|entry| &mut entry.stories);
        let kept = self.shelves.iter_mut().filter(|((whose, _), _)| *whose == peer).flat_map(|(_, shelf)| &mut shelf.stories);
        news.chain(kept).filter(|story| story.id == id).for_each(change);
    }

    /// Keeps a story of the user on the profile, or takes it off.
    pub fn keep_story(&mut self, peer: PeerId, id: i32, keep: bool) {
        self.update_story(peer, id, |story| story.kept = keep);
        let known = self.story(peer, id).cloned();
        let Some(shelf) = self.shelves.get_mut(&(peer, Shelf::Profile)) else { return };
        let before = shelf.stories.len();
        shelf.stories.retain(|story| story.id != id);
        if let (true, Some(story)) = (keep, known) {
            let at = shelf.stories.iter().position(|other| other.id < id).unwrap_or(shelf.stories.len());
            shelf.stories.insert(at, story);
        }
        shelf.count = (shelf.count + shelf.stories.len() as i32 - before as i32).max(0);
    }

    pub fn remove_story(&mut self, peer: PeerId, id: i32) {
        for entry in self.stories.iter_mut().filter(|entry| entry.peer == peer) {
            entry.stories.retain(|story| story.id != id);
        }
        self.stories.retain(|entry| !entry.stories.is_empty());
        for (_, shelf) in self.shelves.iter_mut().filter(|((whose, _), _)| *whose == peer) {
            let before = shelf.stories.len();
            shelf.stories.retain(|story| story.id != id);
            shelf.count -= (before - shelf.stories.len()) as i32;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo;

    #[test]
    fn a_story_is_kept_on_the_profile_and_taken_off_again() {
        let mut store = Store::default();
        demo::fill(&mut store, 1_800_000_000);
        let me = store.self_peer();
        let ids = |store: &Store, shelf| store.stories_on(me, shelf).iter().map(|story| story.id).collect::<Vec<i32>>();
        assert!(!ids(&store, Shelf::Profile).contains(&1), "the newest is only in the archive");
        store.keep_story(me, 1, true);
        assert!(ids(&store, Shelf::Profile).contains(&1));
        assert!(store.stories_on(me, Shelf::Archive).iter().any(|story| story.id == 1 && story.kept));
        store.keep_story(me, 1, false);
        assert!(!ids(&store, Shelf::Profile).contains(&1));
        store.remove_story(me, 1);
        assert!(!ids(&store, Shelf::Archive).contains(&1) && ids(&store, Shelf::News).is_empty());
    }

    #[test]
    fn a_page_does_not_bring_a_story_twice() {
        let story = |id| Story { id, loaded: true, ..Story::default() };
        let mut shelf = StoryShelf::default();
        shelf.extend(vec![story(9), story(8)], 4, false);
        assert!(!shelf.complete);
        shelf.extend(vec![story(8), story(7), story(6)], 4, false);
        assert_eq!(shelf.stories.iter().map(|story| story.id).collect::<Vec<_>>(), [9, 8, 7, 6]);
        assert!(shelf.complete);
    }
}
