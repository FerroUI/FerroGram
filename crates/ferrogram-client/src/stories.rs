//! Stories: reading them, and sending and deleting those of the user.

use crate::actions::{media_of, uploaded_media, upload_key};
use crate::convert::{self, objects, peer_of};
use crate::host::PickedFile;
use crate::{explain, Client, Part};
use ferrogram_core::*;
use ferrogram_mtproto::{call, random_i64, tl};

/// Who has seen a story, when, and with which reaction.
#[derive(Clone, Debug, PartialEq)]
pub struct StoryViewer {
    pub user: i64,
    pub date: i64,
    pub reaction: Option<ReactionKind>,
}

impl Client {
    pub(crate) fn load_stories(&self) {
        self.try_ask(call("stories.getAllStories"), |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj().filter(|object| object.name == "stories.allStories") else { return };
            client.take_people(object);
            let stories: Vec<PeerStories> = objects(object, "peer_stories")
                .filter_map(|entry| {
                    let read = entry.int("max_read_id").unwrap_or(0);
                    let peer = peer_of(entry, "peer")?;
                    let stories: Vec<Story> =
                        objects(entry, "stories").filter_map(|story| convert::story(story, read)).collect();
                    (!stories.is_empty()).then_some(PeerStories { peer, stories })
                })
                .collect();
            client.change(Part::ACCOUNT, |store| store.stories = stories);
            client.use_chosen();
        });
    }

    /// Marks the stories of somebody as seen up to one.
    pub fn saw_story(&self, peer: PeerId, id: i32) {
        let news = self.change(Part::ACCOUNT, |store| {
            let mut news = false;
            for entry in store.stories.iter_mut().filter(|entry| entry.peer == peer) {
                for story in entry.stories.iter_mut().filter(|story| story.id <= id && !story.seen) {
                    story.seen = true;
                    news = true;
                }
            }
            news
        });
        if self.is_live() && news {
            self.try_ask(call("stories.readStories").arg("peer", self.input_peer(peer)).arg("max_id", id), |_, _| {});
        }
    }

    /// Counts a view of a story that is on a profile after its time.
    pub fn saw_kept_story(&self, peer: PeerId, id: i32) {
        if self.is_live() && peer.bare() != self.me() {
            self.try_ask(call("stories.incrementStoryViews").arg("peer", self.input_peer(peer)).arg("id", vec![id]), |_, _| {});
        }
    }

    pub fn react_to_story(&self, peer: PeerId, id: i32, emoji: &str) {
        if self.is_live() {
            let query = call("stories.sendReaction")
                .arg("peer", self.input_peer(peer))
                .arg("story_id", id)
                .arg("reaction", tl("reactionEmoji").arg("emoticon", emoji));
            self.act(query);
        }
    }

    /// Loads the stories of somebody the list names only by their numbers.
    pub fn complete_stories(&self, peer: PeerId) {
        let missing: Vec<i32> = {
            let store = self.store.borrow();
            let shelves = [Shelf::News, Shelf::Profile, Shelf::Archive].into_iter().flat_map(|shelf| store.stories_on(peer, shelf));
            shelves.filter(|story| !story.loaded).map(|story| story.id).collect::<std::collections::BTreeSet<i32>>().into_iter().collect()
        };
        if missing.is_empty() || !self.is_live() || !self.first_time(format!("stories {peer:?} {missing:?}")) {
            return;
        }
        let query = call("stories.getStoriesByID").arg("peer", self.input_peer(peer)).arg("id", missing);
        self.try_ask(query, move |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj() else { return };
            client.take_people(object);
            client.change(Part::ACCOUNT, |store| {
                for loaded in objects(object, "stories").filter_map(|story| convert::story(story, 0)) {
                    store.update_story(peer, loaded.id, |known| *known = Story { seen: known.seen, ..loaded.clone() });
                }
            });
        });
    }

    /// Posts a picture or a video as a story for some hours.
    pub fn post_story(&self, file: PickedFile, caption: &str, audience: Audience, hours: i32, keep: bool) {
        let random = random_i64();
        let caption = text::parse_markup(caption);
        let media = media_of(&file, false, random);
        if !matches!(&media, Media::Photo(_)) && !file.mime.starts_with("video/") {
            return self.complain("A story is a picture or a video.");
        }
        let now = time::now();
        let me = PeerId::user(self.me());
        if !self.is_live() {
            self.change(Part::ACCOUNT, |store| {
                let story = |id| Story {
                    id,
                    date: now,
                    expires: now + hours as i64 * 3600,
                    caption: caption.clone(),
                    media: Some(media.clone()),
                    seen: false,
                    loaded: true,
                    kept: keep,
                    views: 0,
                    reactions: 0,
                    shares: 0,
                    albums: Vec::new(),
                };
                let id = store.stories_on(me, Shelf::Archive).iter().map(|story| story.id).max().unwrap_or(0).max(0) + 1;
                let posted = story(id);
                for shelf in [Some(Shelf::Archive), Some(Shelf::Profile).filter(|_| keep)].into_iter().flatten() {
                    let shelf = store.shelves.entry((me, shelf)).or_default();
                    shelf.stories.insert(0, posted.clone());
                    shelf.count += 1;
                }
                match store.stories.iter_mut().find(|entry| entry.peer == me) {
                    Some(entry) => entry.stories.push(posted),
                    None => store.stories.insert(0, PeerStories { peer: me, stories: vec![posted] }),
                }
            });
            return self.say("Your story was posted.");
        }
        self.say("Your story is being sent.");
        let mut message = Message::new(MessageId(0), me, now);
        message.media = Some(media);
        self.upload(upload_key(random), file.bytes.clone(), file.name.clone(), move |client, uploaded| {
            let uploaded = match uploaded {
                Ok(uploaded) => uploaded,
                Err(error) => return client.complain(error),
            };
            let rule = match audience {
                Audience::Everyone => "inputPrivacyValueAllowAll",
                Audience::Contacts => "inputPrivacyValueAllowContacts",
                Audience::CloseFriends => "inputPrivacyValueAllowCloseFriends",
            };
            let text = (!caption.text.is_empty()).then(|| caption.text.clone());
            let query = call("stories.sendStory")
                .arg("peer", tl("inputPeerSelf"))
                .flag("pinned", keep)
                .arg("media", uploaded_media(&message, &file, uploaded))
                .arg("caption", text)
                .arg("entities", client.entities(&caption))
                .arg("privacy_rules", vec![tl(rule)])
                .arg("random_id", random)
                .arg("period", hours * 3600);
            client.try_ask(query, |client, answer| match answer {
                Ok(value) => {
                    client.apply_updates(&value);
                    client.say("Your story was posted.");
                    client.load_stories();
                }
                Err(error) => client.complain(explain(&error)),
            });
        });
    }

    pub fn delete_story(&self, id: i32) {
        let me = PeerId::user(self.me());
        self.change(Part::ACCOUNT, |store| {
            store.remove_story(me, id);
        });
        if self.is_live() {
            let query = call("stories.deleteStories").arg("peer", tl("inputPeerSelf")).arg("id", vec![id]);
            self.ask(query, |_, _| {});
        }
    }

    /// Who has seen a story of the user.
    pub fn story_viewers(&self, id: i32, done: impl FnOnce(Vec<StoryViewer>) + 'static) {
        if !self.is_live() {
            let store = self.store.borrow();
            let me = PeerId::user(store.me);
            let known = [Shelf::News, Shelf::Archive].into_iter().find_map(|shelf| store.stories_on(me, shelf).iter().find(|story| story.id == id));
            let views = known.map_or((0, 0), |story| (story.views, story.date));
            let hearts = ["\u{2764}", "", "\u{1F44D}", "", "", "\u{1F525}"];
            let viewers = store.contacts.iter().take(views.0.max(0) as usize).enumerate().map(|(at, &user)| StoryViewer {
                user,
                date: views.1 + 600 * (at as i64 + 1),
                reaction: hearts.get(at).filter(|heart| !heart.is_empty()).map(|heart| ReactionKind::emoji(heart)),
            });
            let viewers = viewers.collect();
            drop(store);
            return done(viewers);
        }
        let query = call("stories.getStoryViewsList")
            .arg("peer", tl("inputPeerSelf"))
            .arg("id", id)
            .arg("offset", "")
            .arg("limit", 50);
        self.try_ask(query, move |client, answer| {
            let value = match answer {
                Ok(value) => value,
                Err(error) => {
                    client.complain(explain(&error));
                    return done(Vec::new());
                }
            };
            let Some(object) = value.as_obj() else { return done(Vec::new()) };
            client.take_people(object);
            let viewers = objects(object, "views").filter_map(|view| {
                Some(StoryViewer {
                    user: view.long("user_id")?,
                    date: view.int("date").unwrap_or(0) as i64,
                    reaction: view.obj("reaction").and_then(convert::reaction_kind),
                })
            });
            done(viewers.collect());
        });
    }
}
