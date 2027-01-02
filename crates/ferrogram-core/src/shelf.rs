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
    /// Those of one album on a profile.
    Album(i32),
}

/// Stories on a profile that belong together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoryAlbum {
    pub id: i32,
    pub title: String,
}

/// How many stories stand first on a profile at most.
pub const MOST_PINS: usize = 3;

/// Some stories of somebody, and how many there are in all.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StoryShelf {
    pub stories: Vec<Story>,
    pub count: i32,
    pub complete: bool,
    /// The ones that stand first, whenever they were posted.
    pub pins: Vec<i32>,
}

impl StoryShelf {
    /// The oldest story that is known: older ones come after it. One that stands first says nothing
    /// about where the others begin.
    pub fn oldest(&self) -> Option<i32> {
        self.stories.iter().map(|story| story.id).filter(|id| !self.pins.contains(id)).min()
    }

    /// Puts the stories with these numbers first, in this order, and the others by their age.
    pub fn pin(&mut self, pins: Vec<i32>) {
        let place = |id: i32| (pins.iter().position(|pin| *pin == id).unwrap_or(pins.len()), std::cmp::Reverse(id));
        self.stories.sort_by_key(|story| place(story.id));
        self.pins = pins;
    }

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
        let albums = self.albums_of(peer).iter().map(|album| Shelf::Album(album.id));
        shelves.into_iter().chain(albums).find_map(|shelf| self.stories_on(peer, shelf).iter().find(|story| story.id == id))
    }

    pub fn albums_of(&self, peer: PeerId) -> &[StoryAlbum] {
        self.story_albums.get(&peer).map_or(&[], Vec::as_slice)
    }

    /// Puts a story into an album, or takes it out.
    pub fn put_in_album(&mut self, peer: PeerId, album: i32, id: i32, into: bool) {
        self.update_story(peer, id, |story| {
            story.albums.retain(|known| *known != album);
            if into {
                story.albums.push(album);
            }
        });
        let known = self.story(peer, id).cloned();
        let Some(shelf) = self.shelves.get_mut(&(peer, Shelf::Album(album))) else { return };
        let before = shelf.stories.len() as i32;
        shelf.stories.retain(|story| story.id != id);
        if let (true, Some(story)) = (into, known) {
            shelf.stories.insert(0, story);
        }
        shelf.count = (shelf.count + shelf.stories.len() as i32 - before).max(0);
    }

    /// Removes an album. Its stories stay on the profile.
    pub fn remove_album(&mut self, peer: PeerId, album: i32) {
        if let Some(albums) = self.story_albums.get_mut(&peer) {
            albums.retain(|known| known.id != album);
        }
        self.shelves.remove(&(peer, Shelf::Album(album)));
        for (_, shelf) in self.shelves.iter_mut().filter(|((whose, _), _)| *whose == peer) {
            shelf.stories.iter_mut().for_each(|story| story.albums.retain(|known| *known != album));
        }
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
            let pins = &shelf.pins;
            let after = |other: &Story| other.id < id && !pins.contains(&other.id);
            let at = shelf.stories.iter().position(after).unwrap_or(shelf.stories.len());
            shelf.stories.insert(at, story);
        } else {
            shelf.pins.retain(|pin| *pin != id);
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
    fn a_story_goes_into_an_album_and_out_of_it() {
        let mut store = Store::default();
        demo::fill(&mut store, 1_800_000_000);
        let me = store.self_peer();
        let album = store.albums_of(me)[0].id;
        let ids = |store: &Store| store.stories_on(me, Shelf::Album(album)).iter().map(|story| story.id).collect::<Vec<i32>>();
        let before = ids(&store);
        assert!(!before.contains(&-2));
        store.put_in_album(me, album, -2, true);
        assert_eq!(Some(&-2), ids(&store).first());
        assert!(store.story(me, -2).unwrap().albums.contains(&album));
        store.put_in_album(me, album, -2, false);
        assert_eq!(before, ids(&store));
        store.remove_album(me, album);
        assert!(store.albums_of(me).is_empty() && ids(&store).is_empty());
        assert!(store.stories_on(me, Shelf::Profile).iter().all(|story| story.albums.is_empty()));
    }

    #[test]
    fn a_story_that_stands_first_is_not_where_the_older_ones_begin() {
        let story = |id| Story { id, loaded: true, ..Story::default() };
        let mut shelf = StoryShelf { stories: vec![story(9), story(8), story(7)], ..StoryShelf::default() };
        shelf.stories.insert(0, story(2));
        shelf.pin(vec![2]);
        assert_eq!(Some(7), shelf.oldest());
        let order = |shelf: &StoryShelf| shelf.stories.iter().map(|story| story.id).collect::<Vec<i32>>();
        shelf.pin(vec![8, 2]);
        assert_eq!([8, 2, 9, 7], order(&shelf)[..]);
        shelf.pin(Vec::new());
        assert_eq!([9, 8, 7, 2], order(&shelf)[..]);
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
