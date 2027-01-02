//! What the user does with chats: the list, folders, topics, groups and channels.

use crate::convert::{self, objects, peer_of};
use crate::host::PickedFile;
use crate::notify::notify_settings;
use crate::updates::pin_chat;
use crate::{explain, Client, Part, Unseen};
use ferrogram_core::*;
use ferrogram_mtproto::{call, random_i64, tl, Tl, TlObject, TlValue};

/// "Forever", as the server counts it.

impl Client {
    // ---- The list ---------------------------------------------------------------------------

    /// Pins a chat in the list or in a folder.
    pub fn pin_chat(&self, peer: PeerId, folder: i32, pinned: bool) {
        if folder > 0 {
            let Some(mut changed) = self.store.borrow().folders.iter().find(|known| known.id == folder).cloned() else {
                return;
            };
            changed.pinned.retain(|&known| known != peer);
            if pinned {
                changed.pinned.insert(0, peer);
                changed.include.retain(|&known| known != peer);
            } else if !changed.include.contains(&peer) {
                changed.include.push(peer);
            }
            return self.save_folder(changed);
        }
        self.change(Part::CHATS, |store| pin_chat(store, peer, pinned));
        if self.is_live() {
            let query = call("messages.toggleDialogPin")
                .flag("pinned", pinned)
                .arg("peer", tl("inputDialogPeer").arg("peer", self.input_peer(peer)));
            self.try_ask(query, move |client, answer| {
                if let Err(error) = answer {
                    client.complain(explain(&error));
                    client.refresh_chat(peer);
                }
            });
        }
    }

    /// Moves a pinned chat to another place among the pinned ones.
    pub fn move_pinned(&self, peer: PeerId, to: usize) {
        let order = {
            let store = self.store.borrow();
            let Some(archived) = store.chats.get(&peer).map(|chat| chat.archived) else { return };
            let mut pinned: Vec<(i32, PeerId)> = store
                .chats
                .values()
                .filter(|chat| chat.pinned && chat.archived == archived && chat.id != peer)
                .map(|chat| (chat.pin_order, chat.id))
                .collect();
            pinned.sort_unstable();
            let mut order: Vec<PeerId> = pinned.into_iter().map(|(_, id)| id).collect();
            order.insert(to.min(order.len()), peer);
            order
        };
        self.change(Part::CHATS, |store| {
            for (place, peer) in order.iter().enumerate() {
                if let Some(chat) = store.chats.get_mut(peer) {
                    chat.pin_order = place as i32;
                }
            }
        });
        if self.is_live() {
            let order: Vec<Tl> =
                order.iter().map(|&peer| tl("inputDialogPeer").arg("peer", self.input_peer(peer))).collect();
            let query =
                call("messages.reorderPinnedDialogs").flag("force", true).arg("folder_id", 0).arg("order", order);
            self.ask(query, |_, _| {});
        }
    }

    pub fn archive(&self, peer: PeerId, archived: bool) {
        self.change(Part::CHATS, |store| {
            if let Some(chat) = store.chats.get_mut(&peer) {
                chat.archived = archived;
                chat.pinned = false;
            }
        });
        self.say(if archived { "The chat was archived." } else { "The chat was unarchived." });
        if self.is_live() {
            let entry =
                tl("inputFolderPeer").arg("peer", self.input_peer(peer)).arg("folder_id", i32::from(archived));
            self.act(call("folders.editPeerFolders").arg("folder_peers", vec![entry]));
        }
    }

    /// Marks a chat as read, or as unread to come back to it.
    pub fn mark_unread(&self, peer: PeerId, unread: bool) {
        let top = self.store.borrow().chats.get(&peer).and_then(|chat| chat.top_message.as_ref().map(|top| top.id));
        if !unread {
            if let Some(top) = top {
                self.read_up_to(ThreadKey::chat(peer), top);
            }
            let waits = self.store.borrow().chats.get(&peer).map(|chat| (chat.unread_mentions > 0, chat.unread_reactions > 0));
            if let Some((mentions, reactions)) = waits {
                for what in [mentions.then_some(Unseen::Mentions), reactions.then_some(Unseen::Reactions)].into_iter().flatten() {
                    self.see_all(ThreadKey::chat(peer), what);
                }
            }
        }
        self.change(Part::CHATS, |store| {
            if let Some(chat) = store.chats.get_mut(&peer) {
                chat.unread_mark = unread;
                if !unread {
                    chat.unread = 0;
                    chat.topics.iter_mut().for_each(|topic| topic.unread = 0);
                }
            }
        });
        self.publish_unread();
        if self.is_live() {
            let query = call("messages.markDialogUnread")
                .flag("unread", unread)
                .arg("peer", tl("inputDialogPeer").arg("peer", self.input_peer(peer)));
            self.try_ask(query, |_, _| {});
        }
    }

    pub fn clear_history(&self, peer: PeerId, for_all: bool) {
        self.change(Part::ALL, |store| store.clear_history(peer));
        if self.is_live() {
            self.delete_history(peer, true, for_all);
        }
    }

    fn delete_history(&self, peer: PeerId, keep_chat: bool, for_all: bool) {
        if peer.is_channel() {
            let query = call("channels.deleteHistory")
                .flag("for_everyone", for_all)
                .arg("channel", self.input_channel(peer))
                .arg("max_id", 0);
            return self.act(query);
        }
        let query = call("messages.deleteHistory")
            .flag("just_clear", keep_chat)
            .flag("revoke", for_all)
            .arg("peer", self.input_peer(peer))
            .arg("max_id", 0);
        self.ask(query, move |client, value| {
            client.used_numbers(peer, &value);
            // The server deletes long histories in steps.
            if value.as_obj().and_then(|object| object.int("offset")).unwrap_or(0) > 0 {
                client.delete_history(peer, keep_chat, for_all);
            }
        });
    }

    /// Removes a chat from the list: leaves a group or a channel, deletes a private chat.
    pub fn delete_chat(&self, peer: PeerId, for_all: bool) {
        let (title, creator) = {
            let store = self.store.borrow();
            let Some(chat) = store.chats.get(&peer) else { return };
            (chat.title.clone(), chat.creator)
        };
        self.change(Part::ALL, |store| {
            store.clear_history(peer);
            store.threads.retain(|key, _| key.peer != peer);
            if let Some(chat) = store.chats.get_mut(&peer) {
                chat.listed = false;
                chat.pinned = false;
                chat.draft = None;
                if !peer.is_user() {
                    chat.left = true;
                }
            }
        });
        self.publish_unread();
        if !self.is_live() {
            return self.say(if peer.is_user() { "The chat was deleted.".into() } else { format!("You left {title}.") });
        }
        match peer.kind() {
            PeerKind::User => self.delete_history(peer, false, for_all),
            PeerKind::Group => {
                let query =
                    call("messages.deleteChatUser").arg("chat_id", peer.bare()).arg("user_id", tl("inputUserSelf"));
                self.try_ask(query, move |client, answer| {
                    if let Ok(value) = answer {
                        client.apply_updates(&value);
                    }
                    client.delete_history(peer, false, false);
                });
            }
            PeerKind::Channel if creator && for_all => {
                self.act(call("channels.deleteChannel").arg("channel", self.input_channel(peer)));
            }
            PeerKind::Channel => self.act(call("channels.leaveChannel").arg("channel", self.input_channel(peer))),
        }
    }

    pub fn join(&self, peer: PeerId) {
        self.change(Part::CHATS, |store| {
            if let Some(chat) = store.chats.get_mut(&peer) {
                chat.left = false;
                chat.listed = true;
                chat.member_count += 1;
            }
        });
        if self.is_live() {
            let query = call("channels.joinChannel").arg("channel", self.input_channel(peer));
            self.try_ask(query, move |client, answer| match answer {
                Ok(value) => {
                    client.apply_updates(&value);
                    client.refresh_chat(peer);
                    client.joined_channel(peer);
                }
                Err(error) => {
                    client.change(Part::CHATS, |store| {
                        if let Some(chat) = store.chats.get_mut(&peer) {
                            chat.left = true;
                            chat.listed = false;
                            chat.member_count -= 1;
                        }
                    });
                    client.complain(explain(&error));
                }
            });
        } else {
            self.joined_channel(peer);
        }
    }

    pub fn set_auto_delete(&self, peer: PeerId, seconds: i32) {
        self.change(Part::CHATS, |store| {
            if let Some(chat) = store.chats.get_mut(&peer) {
                chat.auto_delete = seconds;
            }
        });
        if self.is_live() {
            self.act(call("messages.setHistoryTTL").arg("peer", self.input_peer(peer)).arg("period", seconds));
        }
    }

    // ---- Folders ----------------------------------------------------------------------------

    pub(crate) fn load_folders(&self) {
        self.try_ask(call("messages.getDialogFilters"), |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj() else { return };
            let me = client.me();
            let folders: Vec<Folder> =
                objects(object, "filters").filter_map(|filter| convert::folder(filter, me)).collect();
            client.change(Part::ACCOUNT.and(Part::CHATS), |store| store.folders = folders);
        });
    }

    /// Creates a folder or changes one. A new folder has the number zero.
    pub fn save_folder(&self, mut folder: Folder) {
        if folder.title.trim().is_empty() {
            return self.complain("The folder needs a name.");
        }
        if folder.id == 0 {
            let used: Vec<i32> = self.store.borrow().folders.iter().map(|folder| folder.id).collect();
            folder.id = (2..).find(|id| !used.contains(id)).unwrap_or(2);
        }
        let value = {
            let peers = |list: &[PeerId]| list.iter().map(|&peer| self.input_peer(peer)).collect::<Vec<Tl>>();
            let name = if folder.shared { "dialogFilterChatlist" } else { "dialogFilter" };
            let value = tl(name)
                .arg("id", folder.id)
                .arg(
                    "title",
                    tl("textWithEntities").arg("text", folder.title.trim()).arg("entities", Vec::<Tl>::new()),
                )
                .arg("emoticon", (!folder.emoji.is_empty()).then(|| folder.emoji.clone()))
                .arg("pinned_peers", peers(&folder.pinned))
                .arg("include_peers", peers(&folder.include));
            // A shared folder is a list of chats and has no rules.
            if folder.shared {
                value.flag("has_my_invites", folder.has_links)
            } else {
                value
                    .flag("contacts", folder.contacts)
                    .flag("non_contacts", folder.non_contacts)
                    .flag("groups", folder.groups)
                    .flag("broadcasts", folder.channels)
                    .flag("bots", folder.bots)
                    .flag("exclude_muted", folder.exclude_muted)
                    .flag("exclude_read", folder.exclude_read)
                    .flag("exclude_archived", folder.exclude_archived)
                    .arg("exclude_peers", peers(&folder.exclude))
            }
        };
        let id = folder.id;
        self.change(Part::ACCOUNT.and(Part::CHATS), |store| {
            match store.folders.iter_mut().find(|known| known.id == id) {
                Some(known) => *known = folder,
                None => store.folders.push(folder),
            }
        });
        if self.is_live() {
            let query = call("messages.updateDialogFilter").arg("id", id).arg("filter", value);
            self.try_ask(query, |client, answer| {
                if let Err(error) = answer {
                    client.complain(explain(&error));
                    client.load_folders();
                }
            });
        }
    }

    pub fn delete_folder(&self, id: i32) {
        self.change(Part::ACCOUNT.and(Part::CHATS), |store| store.folders.retain(|folder| folder.id != id));
        if self.is_live() {
            self.ask(call("messages.updateDialogFilter").arg("id", id), |_, _| {});
        }
    }

    /// Moves a folder to another place.
    pub fn move_folder(&self, id: i32, by: i32) {
        let order = self.change(Part::ACCOUNT.and(Part::CHATS), |store| {
            let from = store.folders.iter().position(|folder| folder.id == id)?;
            let to = (from as i32 + by).clamp(0, store.folders.len() as i32 - 1) as usize;
            let folder = store.folders.remove(from);
            store.folders.insert(to, folder);
            Some(store.folders.iter().map(|folder| folder.id).collect::<Vec<i32>>())
        });
        if let (true, Some(order)) = (self.is_live(), order) {
            let order: Vec<i32> = std::iter::once(0).chain(order).collect();
            self.ask(call("messages.updateDialogFiltersOrder").arg("order", order), |_, _| {});
        }
    }

    /// Puts a chat in a folder or takes it out.
    pub fn set_in_folder(&self, peer: PeerId, id: i32, member: bool) {
        let Some(mut folder) = self.store.borrow().folders.iter().find(|folder| folder.id == id).cloned() else {
            return;
        };
        folder.include.retain(|&known| known != peer);
        folder.exclude.retain(|&known| known != peer);
        folder.pinned.retain(|&known| known != peer);
        if member {
            folder.include.push(peer);
        } else {
            folder.exclude.push(peer);
        }
        self.save_folder(folder);
    }

    // ---- Topics -----------------------------------------------------------------------------

    pub fn load_topics(&self, peer: PeerId) {
        if !self.is_live() {
            return;
        }
        let query = call("messages.getForumTopics")
            .arg("peer", self.input_peer(peer))
            .arg("offset_date", 0)
            .arg("offset_id", 0)
            .arg("offset_topic", 0)
            .arg("limit", 100);
        self.try_ask(query, move |client, answer| {
            let value = match answer {
                Ok(value) => value,
                Err(error) => return client.complain(explain(&error)),
            };
            let Some(object) = value.as_obj() else { return };
            let messages = client.take_messages(object);
            let mut topics = Vec::new();
            for entry in objects(object, "topics") {
                if let Some(mut topic) = convert::topic(entry) {
                    let top = MessageId::server(entry.int("top_message").unwrap_or(0));
                    topic.top_message =
                        messages.iter().find(|message| message.id == top).cloned().map(MessageRef::new);
                    topics.push(topic);
                }
            }
            client.change(Part::CHATS, |store| {
                if let Some(chat) = store.chats.get_mut(&peer) {
                    chat.topics = topics;
                }
            });
        });
    }

    pub fn create_topic(&self, peer: PeerId, title: &str) {
        let title = title.trim().to_string();
        if title.is_empty() {
            return self.complain("The topic needs a name.");
        }
        if !self.is_live() {
            self.change(Part::CHATS, |store| {
                if let Some(chat) = store.chats.get_mut(&peer) {
                    let id = chat.topics.iter().map(|topic| topic.id).max().unwrap_or(1) + 1;
                    chat.topics.push(Topic {
                        id,
                        title,
                        color: 0x6FB9F0,
                        ..Topic::default()
                    });
                }
            });
            return;
        }
        let query = call("messages.createForumTopic")
            .arg("peer", self.input_peer(peer))
            .arg("title", title)
            .arg("icon_color", 0x6FB9F0)
            .arg("random_id", random_i64());
        self.ask(query, move |client, value| {
            client.apply_updates(&value);
            client.load_topics(peer);
        });
    }

    pub fn close_topic(&self, peer: PeerId, id: i32, closed: bool) {
        self.change(Part::CHATS, |store| {
            if let Some(topic) = store.chats.get_mut(&peer).and_then(|c| c.topics.iter_mut().find(|t| t.id == id)) {
                topic.closed = closed;
            }
        });
        if self.is_live() {
            let query = call("messages.editForumTopic").arg("peer", self.input_peer(peer)).arg("topic_id", id);
            self.act(query.arg("closed", closed));
        }
    }

    /// Finds the thread with the comments of a post.
    pub fn open_comments(&self, peer: PeerId, id: MessageId, done: impl FnOnce(ThreadKey) + 'static) {
        if !self.is_live() {
            let key = demo::comments_of(&self.store.borrow(), peer, id);
            return match key {
                Some(key) => done(key),
                None => self.say("The demo has no comments for this post."),
            };
        }
        let query = call("messages.getDiscussionMessage")
            .arg("peer", self.input_peer(peer))
            .arg("msg_id", id.server_id().unwrap_or(0));
        let channel = Some(peer);
        self.ask(query, move |client, value| {
            let Some(object) = value.as_obj() else { return };
            let mut messages = client.take_messages(object);
            messages.sort_by_key(|message| message.id);
            let Some((peer, topic)) = messages.first().and_then(|first| Some((first.peer, first.id.server_id()?))) else {
                return;
            };
            let key = ThreadKey::part(peer, Some(topic));
            // The group holds a copy of the post. It is shown as the post itself, above its comments.
            let posts = messages.into_iter().map(|message| MessageRef::new(Message { forward: None, ..message })).collect();
            let read = object.int("read_inbox_max_id").unwrap_or(0);
            client.store.borrow_mut().comments.insert(key, Comments { posts, read, channel });
            done(key);
        });
    }

    // ---- Groups and channels ----------------------------------------------------------------

    /// Creates a group with people, and hands over its chat.
    pub fn create_group(&self, title: &str, users: &[i64], done: impl FnOnce(PeerId) + 'static) {
        let title = title.trim().to_string();
        if title.is_empty() {
            return self.complain("The group needs a name.");
        }
        if !self.is_live() {
            let peer = self.demo_group(&title, users, ChatKind::Group, "");
            return done(peer);
        }
        let members: Vec<Tl> = users.iter().map(|&user| self.input_user(user)).collect();
        // A group needs somebody to be created with; an empty one starts as a supergroup.
        if members.is_empty() {
            return self.create_channel(&title, "", false, done);
        }
        self.ask(call("messages.createChat").arg("users", members).arg("title", title), move |client, value| {
            client.created(&value, done);
        });
    }

    pub fn create_channel(&self, title: &str, about: &str, broadcast: bool, done: impl FnOnce(PeerId) + 'static) {
        let title = title.trim().to_string();
        if title.is_empty() {
            return self.complain("The channel needs a name.");
        }
        if !self.is_live() {
            let kind = if broadcast { ChatKind::Channel } else { ChatKind::Supergroup };
            return done(self.demo_group(&title, &[], kind, about));
        }
        let query = call("channels.createChannel")
            .flag("broadcast", broadcast)
            .flag("megagroup", !broadcast)
            .arg("title", title)
            .arg("about", about.trim());
        self.ask(query, move |client, value| client.created(&value, done));
    }

    /// Takes the answer to the creation of a chat and hands over the chat.
    fn created(&self, value: &TlValue, done: impl FnOnce(PeerId) + 'static) {
        let Some(object) = value.as_obj() else { return };
        let updates = object.obj("updates").unwrap_or(object);
        let chat = objects(updates, "chats").find_map(convert::chat).map(|(chat, _)| chat.id);
        self.apply_updates(&TlValue::Object(updates.clone()));
        self.report_missing(object);
        if let Some(peer) = chat {
            self.change(Part::CHATS, |store| {
                if let Some(chat) = store.chats.get_mut(&peer) {
                    chat.listed = true;
                }
            });
            done(peer);
        }
    }

    /// Says who could not be added because of their privacy settings.
    fn report_missing(&self, object: &TlObject) {
        let names: Vec<String> = objects(object, "missing_invitees")
            .filter_map(|entry| entry.long("user_id"))
            .map(|id| self.store.borrow().peer_name(PeerId::user(id)))
            .collect();
        if !names.is_empty() {
            self.say(format!("{} can only join with an invite link.", names.join(", ")));
        }
    }

    /// Changes the name and the description of a group or a channel.
    pub fn edit_chat_info(&self, peer: PeerId, title: &str, about: &str) {
        let (title, about) = (title.trim().to_string(), about.trim().to_string());
        if title.is_empty() {
            return self.complain("The name cannot be empty.");
        }
        let (old_title, old_about) = {
            let store = self.store.borrow();
            let Some(chat) = store.chats.get(&peer) else { return };
            (chat.title.clone(), chat.about.clone())
        };
        self.change(Part::CHATS, |store| {
            if let Some(chat) = store.chats.get_mut(&peer) {
                chat.title.clone_from(&title);
                chat.about.clone_from(&about);
            }
        });
        if !self.is_live() {
            return;
        }
        if title != old_title {
            self.act(if peer.is_channel() {
                call("channels.editTitle").arg("channel", self.input_channel(peer)).arg("title", title)
            } else {
                call("messages.editChatTitle").arg("chat_id", peer.bare()).arg("title", title)
            });
        }
        if about != old_about {
            self.ask(call("messages.editChatAbout").arg("peer", self.input_peer(peer)).arg("about", about), |_, _| {});
        }
    }

    /// Gives a group or a channel a picture, or removes it.
    pub fn set_chat_photo(&self, peer: PeerId, file: Option<PickedFile>) {
        let Some(file) = file else {
            self.change(Part::CHATS, |store| {
                if let Some(chat) = store.chats.get_mut(&peer) {
                    chat.photo = None;
                }
            });
            if self.is_live() {
                self.act(self.photo_query(peer, tl("inputChatPhotoEmpty")));
            }
            return;
        };
        self.show_photo(peer, &file);
        if self.is_live() {
            let key = format!("upload/photo/{}", peer.0).into();
            self.upload(key, file.bytes, file.name, move |client, uploaded| match uploaded {
                Ok(uploaded) => {
                    let photo = tl("inputChatUploadedPhoto").arg("file", uploaded);
                    client.act(client.photo_query(peer, photo));
                }
                Err(error) => client.complain(error),
            });
        }
    }

    fn photo_query(&self, peer: PeerId, photo: Tl) -> Tl {
        if peer.is_channel() {
            call("channels.editPhoto").arg("channel", self.input_channel(peer)).arg("photo", photo)
        } else {
            call("messages.editChatPhoto").arg("chat_id", peer.bare()).arg("photo", photo)
        }
    }

    pub(crate) fn show_photo(&self, peer: PeerId, file: &PickedFile) {
        let picture = FileRef::memory(format!("sent/photo/{}", random_i64()), file.bytes.clone());
        let photo = PeerPhoto { small: picture.clone(), big: picture, tiny: None };
        self.change(Part::ALL, |store| {
            if let Some(chat) = store.chats.get_mut(&peer) {
                chat.photo = Some(photo.clone());
            }
            if let Some(user) = store.users.get_mut(&peer.bare()).filter(|_| peer.is_user()) {
                user.photo = Some(photo);
            }
        });
    }

    /// Gives a group or a channel a public name, or makes it private with an empty one.
    pub fn set_chat_username(&self, peer: PeerId, username: &str) {
        let username = username.trim().trim_start_matches('@').to_string();
        if !self.is_live() {
            self.change(Part::CHATS, |store| {
                if let Some(chat) = store.chats.get_mut(&peer) {
                    chat.username = username;
                }
            });
            return;
        }
        self.with_supergroup(peer, move |client, peer| {
            let channel = client.input_channel(peer);
            let query = call("channels.updateUsername").arg("channel", channel).arg("username", &username);
            client.ask(query, move |client, _| {
                client.change(Part::CHATS, |store| {
                    if let Some(chat) = store.chats.get_mut(&peer) {
                        chat.username = username;
                    }
                });
            });
        });
    }

    pub fn add_members(&self, peer: PeerId, users: &[i64]) {
        if !self.is_live() {
            let now = time::now();
            self.change(Part::CHATS, |store| {
                let Some(chat) = store.chats.get_mut(&peer) else { return };
                for &user in users {
                    if chat.members.iter().any(|member| member.user == user) {
                        continue;
                    }
                    chat.members.push(Member {
                        user,
                        role: MemberRole::Member,
                        title: String::new(),
                        joined: now,
                        rights: AdminRights::default(),
                    });
                    chat.member_count += 1;
                }
            });
            let names: Vec<String> =
                users.iter().map(|&user| self.store.borrow().peer_name(PeerId::user(user))).collect();
            return self.demo_service(peer, format!("You added {}", names.join(", ")));
        }
        if peer.is_channel() {
            let users: Vec<Tl> = users.iter().map(|&user| self.input_user(user)).collect();
            let query =
                call("channels.inviteToChannel").arg("channel", self.input_channel(peer)).arg("users", users);
            return self.ask(query, move |client, value| client.members_added(peer, &value));
        }
        for &user in users {
            let query = call("messages.addChatUser")
                .arg("chat_id", peer.bare())
                .arg("user_id", self.input_user(user))
                .arg("fwd_limit", 50);
            self.ask(query, move |client, value| client.members_added(peer, &value));
        }
    }

    fn members_added(&self, peer: PeerId, value: &TlValue) {
        let Some(object) = value.as_obj() else { return };
        if let Some(updates) = object.obj("updates") {
            self.apply_updates(&TlValue::Object(updates.clone()));
        }
        self.report_missing(object);
        self.reload_profile(peer);
    }

    /// Removes somebody from a group; a banned person cannot come back.
    pub fn remove_member(&self, peer: PeerId, user: i64, ban: bool) {
        self.change(Part::CHATS, |store| {
            if let Some(chat) = store.chats.get_mut(&peer) {
                let before = chat.members.len();
                chat.members.retain(|member| member.user != user);
                chat.member_count = (chat.member_count - (before - chat.members.len()) as i32).max(0);
            }
        });
        if !self.is_live() {
            let name = self.store.borrow().peer_name(PeerId::user(user));
            return self.demo_service(peer, format!("You removed {name}"));
        }
        if !peer.is_channel() {
            let query = call("messages.deleteChatUser")
                .arg("chat_id", peer.bare())
                .arg("user_id", self.input_user(user));
            return self.act(query);
        }
        let all = tl("chatBannedRights").flag("view_messages", true).arg("until_date", 0);
        let banned = move |client: &Client, rights: Tl| {
            call("channels.editBanned")
                .arg("channel", client.input_channel(peer))
                .arg("participant", client.input_peer(PeerId::user(user)))
                .arg("banned_rights", rights)
        };
        self.ask(banned(self, all), move |client, value| {
            client.apply_updates(&value);
            if !ban {
                client.act(banned(client, tl("chatBannedRights").arg("until_date", 0)));
            }
        });
    }

    /// Limits what a member may do; no limits make a member of them again.
    pub fn restrict_member(&self, peer: PeerId, user: i64, limits: Restrictions) {
        let limited = limits != Restrictions { until: limits.until, ..Restrictions::default() };
        self.change(Part::CHATS, |store| {
            if let Some(member) = member_of(store, peer, user) {
                member.role = if limited { MemberRole::Restricted } else { MemberRole::Member };
            }
        });
        if self.is_live() {
            let query = call("channels.editBanned")
                .arg("channel", self.input_channel(peer))
                .arg("participant", self.input_peer(PeerId::user(user)))
                .arg("banned_rights", convert::restrictions_tl(&limits));
            self.act(query);
        }
    }

    /// Makes an administrator of a member, changes their rights, or takes them away.
    pub fn set_admin(&self, peer: PeerId, user: i64, rights: AdminRights, title: &str) {
        let admin = rights != AdminRights::default();
        self.change(Part::CHATS, |store| {
            if let Some(member) = member_of(store, peer, user) {
                member.role = if admin { MemberRole::Admin } else { MemberRole::Member };
                member.rights = rights;
                member.title = title.trim().to_string();
            }
        });
        if !self.is_live() {
            return;
        }
        if peer.is_channel() {
            let query = call("channels.editAdmin")
                .arg("channel", self.input_channel(peer))
                .arg("user_id", self.input_user(user))
                .arg("admin_rights", convert::admin_rights_tl(&rights))
                .arg("rank", title.trim());
            self.try_ask(query, move |client, answer| match answer {
                Ok(value) => client.apply_updates(&value),
                Err(error) => {
                    client.complain(explain(&error));
                    client.reload_profile(peer);
                }
            });
        } else {
            let query = call("messages.editChatAdmin")
                .arg("chat_id", peer.bare())
                .arg("user_id", self.input_user(user))
                .arg("is_admin", admin);
            self.ask(query, |_, _| {});
        }
    }

    /// Sets what every member may do.
    pub fn set_permissions(&self, peer: PeerId, limits: Restrictions) {
        self.change(Part::CHATS, |store| {
            if let Some(chat) = store.chats.get_mut(&peer) {
                chat.default_restrictions = limits;
            }
        });
        if self.is_live() {
            let query = call("messages.editChatDefaultBannedRights")
                .arg("peer", self.input_peer(peer))
                .arg("banned_rights", convert::restrictions_tl(&limits));
            self.act(query);
        }
    }

    pub fn set_slow_mode(&self, peer: PeerId, seconds: i32) {
        self.with_supergroup(peer, move |client, peer| {
            client.change(Part::CHATS, |store| {
                if let Some(chat) = store.chats.get_mut(&peer) {
                    chat.slow_mode = seconds;
                }
            });
            if client.is_live() {
                let channel = client.input_channel(peer);
                client.act(call("channels.toggleSlowMode").arg("channel", channel).arg("seconds", seconds));
            }
        });
    }

    /// Makes a new invite link, which ends the one before.
    pub fn renew_invite_link(&self, peer: PeerId) {
        if !self.is_live() {
            let link = format!("https://t.me/+demo{:x}", random_i64().unsigned_abs() >> 20);
            self.change(Part::CHATS, |store| {
                if let Some(chat) = store.chats.get_mut(&peer) {
                    chat.invite_link = link;
                }
            });
            return;
        }
        let query = call("messages.exportChatInvite")
            .flag("legacy_revoke_permanent", true)
            .arg("peer", self.input_peer(peer));
        self.ask(query, move |client, value| {
            let link = value.as_obj().map(|invite| convert::text(invite, "link")).unwrap_or_default();
            client.change(Part::CHATS, |store| {
                if let Some(chat) = store.chats.get_mut(&peer) {
                    chat.invite_link = link;
                }
            });
        });
    }

    /// The members of a large group whose names match, or the next page of all of them.
    pub fn load_members(&self, peer: PeerId, query: &str, offset: i32) {
        if !self.is_live() || !peer.is_channel() {
            return;
        }
        let filter = match query.trim() {
            "" => tl("channelParticipantsRecent"),
            text => tl("channelParticipantsSearch").arg("q", text),
        };
        let question = call("channels.getParticipants")
            .arg("channel", self.input_channel(peer))
            .arg("filter", filter)
            .arg("offset", offset)
            .arg("limit", 100)
            .arg("hash", 0i64);
        self.try_ask(question, move |client, answer| {
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj() else { return };
            client.take_people(object);
            let members: Vec<Member> = objects(object, "participants").filter_map(convert::member).collect();
            client.change(Part::CHATS, |store| {
                let Some(chat) = store.chats.get_mut(&peer) else { return };
                for member in members {
                    match chat.members.iter_mut().find(|known| known.user == member.user) {
                        Some(known) => *known = member,
                        None => chat.members.push(member),
                    }
                }
            });
        });
    }

    /// Loads what the profile of a chat shows.
    pub fn load_profile(&self, peer: PeerId) {
        let known = self.store.borrow().chats.get(&peer).is_some_and(|chat| chat.full_loaded);
        if self.is_live() && !known && self.first_time(format!("profile {}", peer.0)) {
            self.reload_profile(peer);
        }
    }

    pub(crate) fn reload_profile(&self, peer: PeerId) {
        if !self.is_live() {
            return;
        }
        let query = match peer.kind() {
            PeerKind::User => call("users.getFullUser").arg("id", self.input_user(peer.bare())),
            PeerKind::Group => call("messages.getFullChat").arg("chat_id", peer.bare()),
            PeerKind::Channel => call("channels.getFullChannel").arg("channel", self.input_channel(peer)),
        };
        self.try_ask(query, move |client, answer| {
            client.forget_asked(&format!("profile {}", peer.0));
            let Ok(value) = answer else { return };
            let Some(object) = value.as_obj() else { return };
            client.take_people(object);
            match (object.obj("full_user"), object.obj("full_chat")) {
                (Some(full), _) => client.take_full_user(peer, full),
                (_, Some(full)) => client.take_full_chat(peer, full),
                _ => {}
            }
            let members = client.store.borrow().chats.get(&peer).is_some_and(|chat| chat.kind == ChatKind::Supergroup);
            if members {
                client.load_members(peer, "", 0);
            }
        });
        self.load_pinned(peer);
    }

    fn take_full_user(&self, peer: PeerId, full: &TlObject) {
        let commands = full.obj("bot_info").map(convert::bot_commands).unwrap_or_default();
        let about = convert::text(full, "about");
        let description = full.obj("bot_info").map(|info| convert::text(info, "description")).unwrap_or_default();
        let bar = full.obj("settings").map(crate::peer_bar::bar_of);
        let menu = full.obj("bot_info").and_then(|info| info.obj("menu_button")).and_then(convert::bot_menu);
        self.change(Part::ALL, |store| {
            crate::updates::set_blocked(store, peer, full.flag("blocked"));
            if let Some(user) = store.users.get_mut(&peer.bare()) {
                user.bio.clone_from(&about);
                user.commands.clone_from(&commands);
                user.menu = menu;
            }
            if peer.is_user() {
                store.ensure_private_chat(peer.bare());
            }
            if let Some(chat) = store.chats.get_mut(&peer) {
                chat.about = if description.is_empty() { about } else { description };
                chat.commands = commands;
                chat.common_chats = full.int("common_chats_count").unwrap_or(0);
                chat.notify = notify_settings(full.obj("notify_settings"));
                chat.auto_delete = full.int("ttl_period").unwrap_or(0);
                if let Some(bar) = bar {
                    chat.bar = bar;
                }
                chat.full_loaded = true;
                chat.kept_stories = full.flag("stories_pinned_available");
            }
            store.settle_mutes();
        });
        self.take_look(peer, full);
    }

    fn take_full_chat(&self, peer: PeerId, full: &TlObject) {
        let members: Vec<Member> = full
            .obj("participants")
            .map(|list| objects(list, "participants").filter_map(convert::member).collect())
            .unwrap_or_default();
        let commands: Vec<BotCommand> = objects(full, "bot_info").flat_map(convert::bot_commands).collect();
        self.change(Part::ALL, |store| {
            let Some(chat) = store.chats.get_mut(&peer) else { return };
            chat.about = convert::text(full, "about");
            chat.commands = commands;
            chat.invite_link = full.obj("exported_invite").map(|link| convert::text(link, "link")).unwrap_or_default();
            chat.join_requests = full.int("requests_pending").unwrap_or(0);
            chat.linked_chat = full.long("linked_chat_id").map(PeerId::channel);
            chat.slow_mode = full.int("slowmode_seconds").unwrap_or(0);
            chat.reactions = full.obj("available_reactions").map_or(AllowedReactions::None, convert::allowed_reactions);
            chat.hidden_history = full.flag("hidden_prehistory");
            chat.writes_as = peer_of(full, "default_send_as");
            chat.online_count = full.int("online_count").unwrap_or(0);
            chat.auto_delete = full.int("ttl_period").unwrap_or(0);
            chat.notify = notify_settings(full.obj("notify_settings"));
            if let Some(count) = full.int("participants_count") {
                chat.member_count = count;
            }
            if !members.is_empty() {
                chat.member_count = members.len() as i32;
                chat.members = members;
            }
            chat.full_loaded = true;
            chat.kept_stories = full.flag("stories_pinned_available");
            chat.has_stats = full.flag("can_view_stats");
            chat.stats_dc = full.int("stats_dc").unwrap_or(0);
            store.settle_mutes();
        });
        self.take_look(peer, full);
        self.load_send_as(peer);
    }

    /// The groups this account shares with somebody.
    pub fn common_chats(&self, user: i64, done: impl FnOnce(Vec<PeerId>) + 'static) {
        if !self.is_live() {
            let store = self.store.borrow();
            let chats = store
                .chats
                .values()
                .filter(|chat| chat.is_group() && chat.members.iter().any(|member| member.user == user))
                .map(|chat| chat.id)
                .collect();
            drop(store);
            return done(chats);
        }
        let query = call("messages.getCommonChats")
            .arg("user_id", self.input_user(user))
            .arg("max_id", 0i64)
            .arg("limit", 100);
        self.try_ask(query, move |client, answer| {
            let Ok(value) = answer else { return done(Vec::new()) };
            let Some(object) = value.as_obj() else { return };
            client.take_people(object);
            done(objects(object, "chats").filter_map(convert::chat).map(|(chat, _)| chat.id).collect());
        });
    }

    /// Asks Telegram to look at a chat.
    pub fn report(&self, peer: PeerId, reason: &str, comment: &str) {
        if self.is_live() {
            let reason = match reason {
                "spam" => "inputReportReasonSpam",
                "violence" => "inputReportReasonViolence",
                "fake" => "inputReportReasonFake",
                "drugs" => "inputReportReasonIllegalDrugs",
                _ => "inputReportReasonOther",
            };
            let query = call("account.reportPeer")
                .arg("peer", self.input_peer(peer))
                .arg("reason", tl(reason))
                .arg("message", comment.trim());
            return self.ask(query, |client, _| client.say("Thank you. Your report was sent."));
        }
        self.say("Nothing was reported: this is the demo.");
    }
}

fn member_of(store: &mut Store, peer: PeerId, user: i64) -> Option<&mut Member> {
    store.chats.get_mut(&peer)?.members.iter_mut().find(|member| member.user == user)
}
