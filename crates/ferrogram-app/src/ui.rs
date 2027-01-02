//! What the interface shows: the open chat, the pages of the panels, the dialogs.

use crate::mini_app::MiniApp;
use ferrogram_client::host::{after, host, PickedFile, PlayState};
use ferrogram_client::{client, Contrast, Invite, LinkTarget, MediaKind, Mode, PanelPlace, Part, ThemeChoice, Within};
use ferrogram_controls::motion;
use ferrogram_core::stats::StatsOf;
use ferrogram_core::*;
use ferrogram_dock::{Documents, MAIN};
use ferrogram_theme::Theme;
use ferroui_base::ferro_thread_local;
use ferroui_view::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::time::Duration;

/// Below this width one page fills the window.
pub const PHONE: f64 = 720.0;
/// Below this width the information opens over the chat.
pub const NARROW: f64 = 1080.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeftPage {
    Chats,
    Archive,
    Contacts,
    NewGroup,
    NewChannel { broadcast: bool },
    Settings(Section),
    Folder(i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Main,
    Profile,
    Notifications,
    Privacy,
    Blocked,
    Password,
    Passcode,
    Language,
    Data,
    Appearance,
    Folders,
    Stories,
    Sessions,
    Sites,
    Stickers,
    Keyboard,
    Shortcuts,
    About,
    /// The notifications of all chats of a kind, of stories and of reactions.
    NoticeScope(NotifyScope),
    StoryNotices,
    ReactionNotices,
    AddException(NotifyScope),
    /// Those of one chat or topic.
    NoticesOf(NotifyPlace),
}

/// What a sound is chosen for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToneOf {
    Place(NotifyPlace),
    Stories(NotifyPlace),
    Reactions,
}

/// The story that is shown: whose it is, where it is looked at, and which one there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoryAt {
    pub peer: PeerId,
    pub shelf: Shelf,
    pub at: usize,
}

impl StoryAt {
    /// What the story goes back to when it is closed.
    fn home(self) -> String {
        if self.shelf == Shelf::News {
            return format!("ring:{}", self.peer.0);
        }
        let id = client().store.borrow().stories_on(self.peer, self.shelf).get(self.at).map_or(0, |story| story.id);
        format!("kept:{}:{id}", self.peer.0)
    }

    /// What flies between the two: a face to the face above the story, a picture to the whole of it.
    /// Both sides have the same shape, so nothing is pulled out of its own on the way.
    fn flight(self) -> &'static str {
        if self.shelf == Shelf::News { "story-face" } else { "story" }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RightPage {
    Info(PeerId),
    Shared(PeerId, MediaKind),
    Members(PeerId),
    AddMembers(PeerId),
    Edit(PeerId),
    Permissions(PeerId),
    Reactions(PeerId),
    Member(PeerId, i64),
    /// The links to join a chat, and those who ask to.
    Links(PeerId),
    Requests(PeerId),
    /// Channels or bots that are like this one.
    Similar(PeerId),
    Statistics(StatsOf),
    /// The stories on a profile, or those of one album.
    Stories(PeerId),
    Album(PeerId, i32),
    /// The notifications of a chat or of one of its topics.
    Notify(PeerId, Option<i32>),
}

impl RightPage {
    pub fn peer(self) -> PeerId {
        match self {
            Self::Info(peer)
            | Self::Shared(peer, _)
            | Self::Members(peer)
            | Self::AddMembers(peer)
            | Self::Edit(peer)
            | Self::Permissions(peer)
            | Self::Reactions(peer)
            | Self::Links(peer)
            | Self::Requests(peer)
            | Self::Similar(peer)
            | Self::Stories(peer)
            | Self::Album(peer, _)
            | Self::Notify(peer, _)
            | Self::Member(peer, _) => peer,
            Self::Statistics(of) => of.peer(),
        }
    }
}

/// A question with one action.
#[derive(Clone)]
pub struct Question {
    pub title: String,
    pub text: String,
    pub yes: String,
    pub danger: bool,
    /// An option with a check box, such as deleting for everybody.
    pub option: Option<String>,
    pub run: Rc<dyn Fn(bool)>,
}

#[derive(Clone)]
pub enum Dialog {
    Ask(Question),
    /// Messages of a chat to send to other chats.
    Forward { from: PeerId, messages: Vec<MessageId> },
    /// A text or a link to send to a chat that is chosen.
    Share(String),
    Files { key: ThreadKey, files: Vec<PickedFile>, as_files: bool },
    Poll(ThreadKey),
    Checklist(ThreadKey),
    /// More tasks for a checklist.
    Tasks { peer: PeerId, id: MessageId },
    /// Who has voted for what.
    Voters { peer: PeerId, id: MessageId },
    /// The group that discusses a channel.
    Discussion(PeerId),
    Contact(ThreadKey),
    Location(ThreadKey),
    NewContact,
    EditContact(i64),
    /// Until a date.
    Mute(NotifyPlace),
    Tone(ToneOf),
    AutoDelete(PeerId),
    /// The background and the colour of a chat.
    Background(PeerId),
    /// Sends a text with an effect.
    Effect { key: ThreadKey, text: String },
    Report(PeerId),
    Block(PeerId),
    Schedule { key: ThreadKey, text: String },
    Invite(Invite),
    Stickers { id: i64, access_hash: i64 },
    Reactions { peer: PeerId, id: MessageId },
    Topic(PeerId),
    /// The name of a tag of Saved Messages.
    Tag(ReactionKind),
    /// A link to a folder, new when it has no address yet.
    FolderLink { folder: i32, url: String },
    FolderInvite(ferrogram_client::FolderInvite),
    LeaveFolder(i32),
    /// A new link to join a chat, or one to change.
    Link { peer: PeerId, link: Option<String> },
    /// An address to scan.
    Code(String),
    JumpToDate(ThreadKey),
    /// The pinned messages of a chat, and the ones that are sent later.
    Pinned(ThreadKey),
    Scheduled(ThreadKey),
    /// Who has read a message.
    Readers { peer: PeerId, id: MessageId },
    /// What the administrators of a chat did.
    Actions(PeerId),
    /// A picture or a video to post as a story.
    Story(PickedFile),
    StoryViewers(i32),
    /// A chat to choose for something.
    Choose(crate::choose::Choice),
    /// The name of an album of stories, or of a new one and the story that goes into it.
    Album { album: Option<i32>, story: Option<i32> },
    /// Writes a chat down.
    Export(PeerId),
    /// Who pays for a sponsored message.
    Sponsor(SponsorInfo),
    ReportSponsored(SponsoredId),
}

/// What the viewer over the whole window shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Viewing {
    /// The pictures and videos to step through, oldest first.
    pub items: Vec<MessageRef>,
    pub at: usize,
    /// The photos that belong to no message, such as the ones of a profile.
    pub photos: Vec<LoosePhoto>,
    /// How long the only item is there, when it passes.
    pub lasts: Option<Lasts>,
    /// The sponsored message whose video this is.
    pub sponsored: Option<Rc<Sponsored>>,
}

/// Where the picture of a message is, for what opens from it.
pub fn home_of(message: &Message) -> String {
    format!("photo:{}:{}", message.peer.0, message.id.0)
}

impl Viewing {
    /// Where the picture that is shown belongs.
    fn current_home(&self) -> String {
        match self.items.get(self.at) {
            Some(message) => home_of(message),
            None => self.photos.get(self.at).map(|photo| photo.home.clone()).unwrap_or_default(),
        }
    }

    pub fn count(&self) -> usize {
        self.items.len().max(self.photos.len())
    }

    /// The message that is shown, when it passes.
    pub fn passes(&self) -> Option<(PeerId, MessageId)> {
        self.lasts.and(self.items.first()).map(|message| (message.peer, message.id))
    }
}

/// A photo with its name, and the time when it is known.
#[derive(Clone, Debug, PartialEq)]
pub struct LoosePhoto {
    pub file: FileRef,
    /// A smaller one, to be seen until the file is here.
    pub small: Option<FileRef>,
    pub title: String,
    pub date: i64,
    /// Where it is to be seen outside the viewer.
    pub home: String,
}

/// What is being written to a chat.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Writing {
    pub text: String,
    pub reply: Option<MessageRef>,
    pub quote: String,
    pub edit: Option<MessageRef>,
    /// The link of the text goes without its preview.
    pub no_link_preview: bool,
    /// Grows when something other than the input changed the text.
    pub version: u32,
}

/// The voice message or the music that plays.
#[derive(Clone, Debug, PartialEq)]
pub struct Playing {
    pub message: MessageRef,
    pub state: PlayState,
}

pub struct Ui {
    owner: Owner,
    pub size: Signal<(f64, f64)>,
    pub theme: Memo<Theme>,
    pub system_dark: Signal<bool>,
    pub system_contrast: Signal<bool>,
    pub folder: Signal<i32>,
    pub query: Signal<String>,
    /// Grows when the search of the chats is asked for.
    pub searches: Signal<u32>,
    pub left: Signal<Vec<LeftPage>>,
    pub right: Signal<Vec<RightPage>>,
    pub left_open: Signal<bool>,
    pub right_open: Signal<bool>,
    pub menu: Signal<bool>,
    /// The chat of the main document.
    pub chat: Signal<Option<ThreadKey>>,
    /// A photo that is worked on.
    pub editing: Signal<Option<crate::photo_editor::Editing>>,
    pub dialog: Signal<Option<Dialog>>,
    /// More files for the dialog that sends them.
    pub adding: Signal<Vec<PickedFile>>,
    /// Files of another application are held over a chat.
    pub held: Signal<Option<crate::taking::Held>>,
    pub viewing: Signal<Option<Viewing>>,
    /// How much its picture is enlarged.
    pub zoomed: Cell<f64>,
    /// The stories that play: whose, and the place in them.
    pub story: Signal<Option<StoryAt>>,
    /// The page of a bot that is open.
    pub app: Signal<Option<Rc<MiniApp>>>,
    /// The bots that a link leads to, with what it tells them when the user starts them.
    pub starts: Signal<HashMap<PeerId, String>>,
    /// The file shown over everything on a phone.
    pub file: Signal<Option<String>>,
    /// A message to go to, with a number that makes two requests different.
    pub jump: Signal<Option<(ThreadKey, MessageId, u32)>>,
    pub selected: Signal<Option<(ThreadKey, BTreeSet<MessageId>)>>,
    pub searching: Signal<Option<ThreadKey>>,
    /// The tag that is looked for in Saved Messages.
    pub tagged: Signal<Option<ReactionKind>>,
    /// The words that are marked in the messages.
    pub found: Signal<String>,
    /// A message that stands out for a moment.
    pub lit: Signal<Option<(ThreadKey, MessageId)>>,
    pub playing: Signal<Option<Playing>>,
    /// The video message that plays in its chat with sound.
    pub sounding: Signal<Option<(PeerId, MessageId)>>,
    /// The video message that is being made.
    pub filming: Signal<Option<crate::round::Filming>>,
    /// The button that records makes a video message.
    pub films: Signal<bool>,
    /// The forums that are shown as one chat.
    pub flat: Signal<BTreeSet<PeerId>>,
    /// The newest pinned message of the chats whose bar the user closed.
    pub unpinned: Signal<HashMap<PeerId, MessageId>>,
    /// How many people asked to join a chat when their bar was hidden.
    pub unasked: Signal<HashMap<PeerId, i32>>,
    /// A menu is open, which has to lie above what the system draws over the window.
    pub covered: Signal<u32>,
    /// Grows when the user comes back to the window.
    pub seen: Signal<u32>,
    /// The on-screen keyboard is open. The number changes with how it is set.
    pub keys_open: Signal<bool>,
    pub keys_look: Signal<u32>,
    writing: RefCell<HashMap<ThreadKey, Signal<Writing>>>,
    files: RefCell<HashMap<String, (Document, Option<(PeerId, MessageId)>)>>,
    pub documents: RefCell<Option<Rc<Documents>>>,
    /// The articles on a phone that led to the one that is open.
    trail: RefCell<Vec<String>>,
    jumps: Cell<u32>,
    /// Where the lists of messages were left.
    pub places: RefCell<HashMap<ThreadKey, (MessageId, f64)>>,
}

ferro_thread_local! {
    static UI: RefCell<Option<Rc<Ui>>> = const { RefCell::new(None) };
}

pub fn ui() -> Rc<Ui> {
    if let Some(ui) = UI.with(|slot| slot.borrow().clone()) {
        return ui;
    }
    let ui = Ui::new();
    UI.with(|slot| *slot.borrow_mut() = Some(ui.clone()));
    ui
}

impl Ui {
    fn new() -> Rc<Self> {
        let owner = Owner::new_root();
        let inner = owner.clone();
        owner.with(move || {
            let settings = client().settings;
            let (system_dark, system_contrast) = (signal(false), signal(false));
            Rc::new(Self {
                owner: inner,
                size: signal((1280.0, 800.0)),
                theme: memo(move |_| {
                    settings.with(|settings| Theme {
                        dark: match settings.theme {
                            ThemeChoice::System => system_dark.get(),
                            ThemeChoice::Light => false,
                            ThemeChoice::Dark => true,
                        },
                        strong: match settings.contrast {
                            Contrast::System => system_contrast.get(),
                            Contrast::Usual => false,
                            Contrast::More => true,
                        },
                        accent: settings.accent as u8,
                        wallpaper: settings.wallpaper as u8,
                        own: 0,
                    })
                }),
                system_dark,
                system_contrast,
                folder: signal(FOLDER_ALL),
                query: signal(String::new()),
                searches: signal(0),
                left: signal(vec![LeftPage::Chats]),
                right: signal(Vec::new()),
                left_open: signal(false),
                right_open: signal(false),
                menu: signal(false),
                chat: signal(None),
                editing: signal(None),
            dialog: signal(None),
                adding: signal(Vec::new()),
                held: signal(None),
                viewing: signal(None),
                zoomed: Cell::new(1.0),
                story: signal(None),
                app: signal(None),
                starts: signal(HashMap::new()),
                file: signal(None),
                jump: signal(None),
                selected: signal(None),
                searching: signal(None),
                tagged: signal(None),
                found: signal(String::new()),
                lit: signal(None),
                playing: signal(None),
                sounding: signal(None),
                filming: signal(None),
                films: signal(false),
                flat: signal(BTreeSet::new()),
                unpinned: signal(HashMap::new()),
                unasked: signal(HashMap::new()),
                covered: signal(0),
                seen: signal(0),
                keys_open: signal(false),
                keys_look: signal(0),
                writing: RefCell::default(),
                files: RefCell::default(),
                documents: RefCell::new(None),
                trail: RefCell::default(),
                jumps: Cell::new(0),
                places: RefCell::default(),
            })
        })
    }

    pub fn is_phone(&self) -> bool {
        self.size.with(|size| size.0 < PHONE)
    }

    /// Forgets what was open, when the account changes.
    pub fn reset(&self) {
        batch(|| {
            self.stop_playing();
            self.filming.set_if_changed(None);
            if let Some(documents) = self.documents.borrow().clone() {
                for id in documents.open.get_untracked() {
                    documents.close(&id);
                }
            }
            self.writing.borrow_mut().clear();
            self.files.borrow_mut().clear();
            self.places.borrow_mut().clear();
            self.chat.set(None);
            self.folder.set(FOLDER_ALL);
            self.query.set(String::new());
            self.left.set(vec![LeftPage::Chats]);
            self.right.set(Vec::new());
            self.right_open.set(false);
            self.left_open.set(false);
            self.menu.set(false);
            self.dialog.set(None);
            self.viewing.set(None);
            self.story.set(None);
            self.app.set(None);
            self.starts.set(HashMap::new());
            self.file.set(None);
            self.trail.borrow_mut().clear();
            self.selected.set(None);
            self.searching.set(None);
            self.found.set(String::new());
            self.lit.set(None);
        });
    }

    // ---- Chats ------------------------------------------------------------------------------

    /// The chat that is in front, in the main document or in one of its own.
    pub fn current(&self) -> Option<ThreadKey> {
        let documents = self.documents.borrow().clone();
        match documents.map(|documents| documents.active.get()) {
            Some(id) if id != MAIN && !self.is_phone() => parse_chat_id(&id),
            _ => self.chat.get(),
        }
    }

    pub fn open_chat(&self, key: ThreadKey) {
        batch(|| {
            let before = self.chat.get_untracked();
            if self.selected.with_untracked(|selected| selected.as_ref().is_some_and(|(at, _)| *at != key)) {
                self.selected.set(None);
            }
            self.left_open.set_if_changed(false);
            self.chat.set_if_changed(Some(key));
            self.file.set(None);
            self.trail.borrow_mut().clear();
            if let Some(documents) = self.documents.borrow().clone() {
                let id = chat_id(key);
                // A chat that has a document of its own comes to the front there.
                match documents.find(&id) {
                    Some(_) => {
                        documents.show(&id, &title_of(key));
                        self.chat.set_if_changed(before);
                    }
                    None => documents.show(MAIN, &title_of(key)),
                }
            }
            client().open(key);
            self.follow_info(key.peer);
        });
    }

    /// The information stays with the chat in front.
    fn follow_info(&self, peer: PeerId) {
        let shows_info = self.right.with_untracked(|pages| pages.first().is_some_and(|page| page.peer() != peer));
        if shows_info {
            if self.is_phone() {
                self.right.set(Vec::new());
            } else {
                self.right.set(vec![RightPage::Info(peer)]);
                client().load_profile(peer);
            }
        }
        if self.info_place() == PanelPlace::Pinned && self.right.with_untracked(Vec::is_empty) && !self.is_phone() {
            self.right.set(vec![RightPage::Info(peer)]);
            client().load_profile(peer);
        }
    }

    pub fn open_peer(&self, peer: PeerId) {
        if peer.is_user() {
            client().change(Part::CHATS, |store| store.ensure_private_chat(peer.bare()));
        }
        self.open_chat(ThreadKey::chat(peer));
    }

    /// Opens a chat as a document of its own.
    pub fn open_in_tab(&self, key: ThreadKey) {
        let Some(documents) = self.documents.borrow().clone() else { return self.open_chat(key) };
        documents.show(&chat_id(key), &title_of(key));
        client().open(key);
        self.follow_info(key.peer);
    }

    /// Goes from a topic to its forum, from comments to their channel, and from a chat to the list.
    pub fn leave_chat(&self) {
        let parent = self.chat.get_untracked().and_then(|key| client().store.borrow().parent(key));
        match parent {
            Some(key) => self.open_chat(key),
            None => self.close_chat(),
        }
    }

    pub fn close_chat(&self) {
        if let Some(key) = self.chat.get_untracked().filter(|_| self.size.with_untracked(|size| size.0 < PHONE)) {
            motion::departs(&format!("chat:{}", key.peer.0), &format!("head:{}", key.peer.0));
        }
        batch(|| {
            self.chat.set(None);
            self.selected.set(None);
            self.searching.set(None);
            if self.is_phone() {
                self.right.set(Vec::new());
            }
        });
        client().set_active(None);
    }

    /// Goes to a message, wherever it is.
    pub fn open_message(&self, key: ThreadKey, id: MessageId) {
        if self.current() != Some(key) {
            self.open_chat(key);
        }
        client().load_around(key, id);
        self.jumps.set(self.jumps.get() + 1);
        self.jump.set(Some((key, id, self.jumps.get())));
    }

    pub fn writing(&self, key: ThreadKey) -> Signal<Writing> {
        if let Some(writing) = self.writing.borrow().get(&key) {
            return *writing;
        }
        let draft = client().read(Part::CHATS, |store| {
            let chat = store.chats.get(&key.peer)?;
            let draft = match key.topic {
                Some(topic) => chat.topics.iter().find(|known| known.id == topic)?.draft.clone(),
                None => chat.draft.clone(),
            }?;
            let reply = draft.reply_to.and_then(|id| store.message(key.peer, id));
            Some(Writing { text: text::to_markup(&draft.body), reply, ..Writing::default() })
        });
        let writing = self.owner.with(|| signal(draft.unwrap_or_default()));
        self.writing.borrow_mut().insert(key, writing);
        writing
    }

    pub fn reply_to(&self, key: ThreadKey, message: &MessageRef, quote: String) {
        self.writing(key).update(|writing| {
            writing.edit = None;
            writing.reply = Some(message.clone());
            writing.quote = quote;
            writing.version += 1;
        });
    }

    pub fn edit(&self, key: ThreadKey, message: &MessageRef) {
        self.writing(key).update(|writing| {
            writing.reply = None;
            writing.quote.clear();
            writing.text = text::to_markup(&message.body);
            writing.edit = Some(message.clone());
            writing.version += 1;
        });
    }

    pub fn toggle_selected(&self, key: ThreadKey, id: MessageId) {
        let mut selected = match self.selected.get_untracked() {
            Some((at, selected)) if at == key => selected,
            _ => BTreeSet::new(),
        };
        if !selected.remove(&id) {
            selected.insert(id);
        }
        crate::system::feel(ferroui_controls::HapticFeedbackType::SelectionChanged);
        self.selected.set((!selected.is_empty()).then_some((key, selected)));
    }

    // ---- Panels -----------------------------------------------------------------------------

    pub fn chats_place(&self) -> PanelPlace {
        client().settings.with(|settings| settings.chats_panel)
    }

    /// Where the information is. A narrow window has no room to keep it beside the chat.
    pub fn info_place(&self) -> PanelPlace {
        let place = client().settings.with(|settings| settings.info_panel);
        match place {
            PanelPlace::Pinned if self.size.with(|size| size.0 < NARROW) => PanelPlace::Hidden,
            place => place,
        }
    }

    /// Whether there is a chat the information could be about. Without one its panel takes no room.
    pub fn has_info(&self) -> bool {
        self.chat.with(Option::is_some) || self.current().is_some() || !self.right.with(Vec::is_empty)
    }

    pub fn place_chats(&self, place: PanelPlace) {
        self.left_open.set(false);
        client().set(|settings| settings.chats_panel = place);
    }

    pub fn place_info(&self, place: PanelPlace) {
        self.right_open.set(false);
        client().set(|settings| settings.info_panel = place);
        if place == PanelPlace::Pinned {
            self.fill_info();
        }
    }

    /// Shows the information of the chat in front when the panel has nothing to show.
    pub fn fill_info(&self) {
        if self.right.with_untracked(Vec::is_empty) {
            if let Some(key) = untrack(|| self.current()) {
                self.right.set(vec![RightPage::Info(key.peer)]);
                client().load_profile(key.peer);
            }
        }
    }

    /// Opens the chats, or closes them when they are open over the chat.
    pub fn toggle_chats(&self) {
        if untrack(|| self.chats_place()) != PanelPlace::Pinned {
            self.left_open.update(|open| *open = !*open);
        }
    }

    /// Shows who somebody is, without leaving the chat.
    pub fn show_person(&self, peer: PeerId) {
        self.show_right(vec![RightPage::Info(peer)]);
    }

    pub fn toggle_info(&self, peer: PeerId) {
        let shown = untrack(|| match self.info_place() {
            _ if self.is_phone() => !self.right.with(Vec::is_empty),
            PanelPlace::Pinned => true,
            _ => self.right_open.get(),
        });
        let same = self.right.with_untracked(|pages| pages.last() == Some(&RightPage::Info(peer)));
        if shown && same {
            self.close_info();
        } else {
            self.show_right(vec![RightPage::Info(peer)]);
        }
    }

    /// The button of the panel: it opens beside the chat where there is room, and over it otherwise.
    pub fn toggle_info_panel(&self, peer: PeerId) {
        let wide = self.size.with_untracked(|size| size.0 >= NARROW);
        let hidden = untrack(|| self.info_place()) == PanelPlace::Hidden;
        if wide && hidden && !self.right_open.get_untracked() {
            self.show_right(vec![RightPage::Info(peer)]);
            self.place_info(PanelPlace::Pinned);
        } else {
            self.toggle_info(peer);
        }
    }

    pub fn show_right(&self, pages: Vec<RightPage>) {
        if let Some(page) = pages.last() {
            let peer = page.peer().0;
            // Only the page of a profile has the large picture.
            if matches!(page, RightPage::Info(_)) {
                motion::departs(&format!("profile:{peer}"), &format!("head:{peer}"));
            }
            client().load_profile(page.peer());
        }
        self.right.set(pages);
        if untrack(|| self.info_place()) != PanelPlace::Pinned {
            self.right_open.set_if_changed(true);
        }
    }

    pub fn close_info(&self) {
        if self.size.with_untracked(|size| size.0 < PHONE) {
            if let Some(peer) = self.right.with_untracked(|pages| pages.last().map(|page| page.peer().0)) {
                motion::departs(&format!("profile:{peer}"), &format!("info:{peer}"));
            }
            self.right.set(Vec::new());
        } else if untrack(|| self.info_place()) == PanelPlace::Pinned {
            client().set(|settings| settings.info_panel = PanelPlace::Hidden);
        }
        self.right_open.set_if_changed(false);
    }

    pub fn push_right(&self, page: RightPage) {
        self.right.update(|pages| pages.push(page));
    }

    pub fn pop_right(&self) {
        if self.right.with_untracked(|pages| pages.len() > 1) {
            self.right.update(|pages| {
                pages.pop();
            });
        } else {
            self.close_info();
        }
    }

    pub fn push_left(&self, page: LeftPage) {
        batch(|| {
            self.menu.set_if_changed(false);
            self.left.update(|pages| {
                pages.retain(|known| *known != page);
                pages.push(page);
            });
            if untrack(|| self.chats_place()) != PanelPlace::Pinned {
                self.left_open.set_if_changed(true);
            }
        });
    }

    pub fn pop_left(&self) {
        if self.left.with_untracked(|pages| pages.len() > 1) {
            self.left.update(|pages| {
                pages.pop();
            });
        }
    }

    /// Whether a phone shows something above its first page.
    pub fn can_go_back(&self) -> bool {
        self.is_phone()
            && (self.file.with(Option::is_some)
                || self.chat.with(Option::is_some)
                || !self.right.with(Vec::is_empty)
                || self.left.with(|pages| pages.len() > 1))
    }

    /// Closes what was opened last. It tells whether there was something.
    pub fn back(&self) -> bool {
        if client().is_locked_now() {
            return false;
        }
        let phone = self.size.with_untracked(|size| size.0 < PHONE);
        if self.editing.with_untracked(Option::is_some) {
            self.editing.set(None);
        } else if self.story.with_untracked(Option::is_some) {
            self.close_story();
        } else if self.viewing.with_untracked(Option::is_some) {
            self.close_viewer();
        } else if self.dialog.with_untracked(Option::is_some) {
            self.dialog.set(None);
        } else if self.app.get_untracked().is_some_and(|app| app.go_back()) {
            // The page took it.
        } else if self.file.with_untracked(Option::is_some) {
            self.close_file();
        } else if self.menu.get_untracked() {
            self.menu.set(false);
        } else if self.selected.with_untracked(Option::is_some) {
            self.selected.set(None);
        } else if self.searching.with_untracked(Option::is_some) {
            self.searching.set(None);
        } else if self.right_open.get_untracked() || (phone && !self.right.with_untracked(Vec::is_empty)) {
            self.pop_right();
        } else if self.left_open.get_untracked() && !phone {
            self.left_open.set(false);
        } else if phone && self.chat.with_untracked(Option::is_some) {
            self.leave_chat();
        } else if !self.query.with_untracked(String::is_empty) {
            self.query.set(String::new());
        } else if self.left.with_untracked(|pages| pages.len() > 1) {
            self.pop_left();
        } else {
            return false;
        }
        true
    }

    // ---- Dialogs ----------------------------------------------------------------------------

    pub fn show(&self, dialog: Dialog) {
        self.menu.set_if_changed(false);
        self.dialog.set(Some(dialog));
    }

    fn question(&self, question: Question) {
        if !crate::system::asks(&question) {
            self.show(Dialog::Ask(question));
        }
    }

    pub fn ask(&self, title: &str, text: &str, yes: &str, danger: bool, run: impl Fn() + 'static) {
        self.question(Question {
            title: title.into(),
            text: text.into(),
            yes: yes.into(),
            danger,
            option: None,
            run: Rc::new(move |_| run()),
        });
    }

    pub fn ask_with(&self, title: &str, text: &str, yes: &str, option: Option<String>, run: impl Fn(bool) + 'static) {
        self.question(Question {
            title: title.into(),
            text: text.into(),
            yes: yes.into(),
            danger: true,
            option,
            run: Rc::new(run),
        });
    }

    /// Asks before something that takes nothing away.
    pub fn ask_first(&self, title: &str, text: &str, yes: &str, option: Option<String>, run: impl Fn(bool) + 'static) {
        self.question(Question {
            title: title.into(),
            text: text.into(),
            yes: yes.into(),
            danger: false,
            option,
            run: Rc::new(run),
        });
    }

    /// Runs `make` so that the signals it makes live as long as this.
    pub fn in_owner<R>(&self, make: impl FnOnce() -> R) -> R {
        self.owner.with(make)
    }

    /// Follows a link: inside the application when it leads to a chat, outside otherwise.
    pub fn follow(&self, link: &str) {
        client().follow(&text::with_scheme(link), |target| {
            let ui = ui();
            match target {
                LinkTarget::Chat { peer, within } => ui.open_within(peer, within),
                LinkTarget::Page { bot, name, start } => crate::mini_app::open_link(bot, name, start),
                LinkTarget::MenuApp { bot, chat, start, choose } => crate::menu_apps::open_link(bot, chat, start, choose),
                LinkTarget::AddBot(guest) => crate::choose::add_bot(guest),
                LinkTarget::Game { bot, name } => crate::choose::send_game(bot, name),
                LinkTarget::Share(words) => crate::choose::share(words),
                LinkTarget::App(page) => crate::links::open_page(page),
                LinkTarget::Invite(invite) => ui.show(Dialog::Invite(invite)),
                LinkTarget::Folder(invite) => ui.show(Dialog::FolderInvite(invite)),
                LinkTarget::Outside(url) => host().open_url(&url),
            }
        });
    }

    /// Opens a chat where a link leads: at a message, a comment, a topic or a story, or with words
    /// to send.
    fn open_within(&self, peer: PeerId, within: Within) {
        if let Some(id) = within.story {
            return self.open_shared_story(peer, id);
        }
        if let Some(album) = within.album {
            self.open_peer(peer);
            return self.show_right(vec![RightPage::Info(peer), RightPage::Album(peer, album)]);
        }
        if let (Some(post), Some(comment)) = (within.message, within.comment) {
            self.open_peer(peer);
            return client().open_comments(peer, MessageId::server(post), move |key| ui().open_message(key, MessageId::server(comment)));
        }
        client().find_part(peer, &within.clone(), move |key, message| {
            let ui = ui();
            if peer.is_user() {
                ui.open_peer(peer);
            }
            match message {
                Some(id) => ui.open_message(key, id),
                None => ui.open_chat(key),
            }
            if within.profile {
                ui.show_right(vec![RightPage::Info(peer)]);
            }
            if !within.text.is_empty() {
                ui.put_words(key, &within.text);
            }
            // Nothing is sent before the user starts the bot.
            if !within.start.is_empty() && peer.is_user() {
                ui.starts.update(|starts| {
                    starts.insert(peer, within.start);
                });
            }
        });
    }

    /// Puts words where the user writes. What is there already is not replaced without a question.
    pub fn put_words(&self, key: ThreadKey, words: &str) {
        let (writing, words) = (self.writing(key), words.to_string());
        let put = move || {
            writing.update(|writing| {
                writing.text = words.clone();
                writing.version += 1;
            });
        };
        match writing.with_untracked(|writing| writing.text.trim().is_empty()) {
            true => put(),
            false => self.ask_first("Replace your text?", "You have written something in this chat that is not sent yet.", "Replace", None, move |_| put()),
        }
    }

    // ---- Files ------------------------------------------------------------------------------

    /// Opens a picture or a video with the others of its chat around it.
    pub fn view(&self, message: &MessageRef) {
        let client = client();
        if let Some((inside, lasts)) = message.looked_into() {
            return self.view_passing(message, inside, lasts);
        }
        let items: Vec<MessageRef> = {
            let store = client.store.borrow();
            store
                .thread(message.key())
                .map(|thread| thread.messages.values().filter(|known| is_visual(known)).cloned().collect())
                .unwrap_or_default()
        };
        let at = items.iter().position(|known| known.id == message.id);
        let (items, at) = match at {
            Some(at) => (items, at),
            None => (vec![message.clone()], 0),
        };
        self.stop_playing();
        if message.is_voice() {
            client.heard(message.peer, &[message.id]);
        }
        motion::departs("photo", &home_of(message));
        self.viewing.set(Some(Viewing { items, at, ..Viewing::default() }));
    }

    /// Opens what is there for a short time. It stands alone, and its time starts when it is here.
    fn view_passing(&self, message: &MessageRef, inside: Message, lasts: Lasts) {
        if message.outgoing {
            return client().say("Only the person it was sent to can open it.");
        }
        if inside.document().is_some() && !crate::player::can_play() {
            return client().complain("Videos cannot be played here, and this one cannot be saved.");
        }
        self.stop_playing();
        motion::departs("photo", &home_of(message));
        self.viewing.set(Some(Viewing { items: vec![MessageRef::new(inside)], lasts: Some(lasts), ..Viewing::default() }));
    }

    /// Opens the video of a sponsored message.
    pub fn view_sponsored(&self, sponsored: Rc<Sponsored>, message: MessageRef) {
        self.stop_playing();
        motion::departs("photo", &home_of(&message));
        self.viewing.set(Some(Viewing { items: vec![message], sponsored: Some(sponsored), ..Viewing::default() }));
    }

    pub fn view_photo(&self, file: FileRef, title: String, home: String) {
        self.view_photos(vec![LoosePhoto { file, small: None, title, date: 0, home }], 0);
    }

    /// Opens one of several pictures that belong to no message.
    pub fn view_photos(&self, photos: Vec<LoosePhoto>, at: usize) {
        let Some(photo) = photos.get(at) else { return };
        motion::departs("photo", &photo.home);
        self.viewing.set(Some(Viewing { photos, at, ..Viewing::default() }));
    }

    /// The picture goes back to where it was opened, or to the message it belongs to.
    pub fn close_viewer(&self) {
        let home = self.viewing.with_untracked(|viewing| viewing.as_ref().map(Viewing::current_home));
        if let Some(home) = home {
            motion::returns("photo", "viewer", &home);
            let passes = self.viewing.with_untracked(|viewing| viewing.as_ref().and_then(Viewing::passes));
            self.viewing.set(None);
            if let Some((peer, id)) = passes {
                // When the picture is back in its place.
                after(Duration::from_millis(420), move || client().closed(peer, id));
            }
        }
    }

    /// Plays the stories of somebody, out of the ring that was pressed.
    pub fn open_story(&self, peer: PeerId, home: &str) {
        // It starts with the first one that was not seen yet.
        let at = client().store.borrow().stories_on(peer, Shelf::News).iter().position(|story| !story.seen).unwrap_or(0);
        self.open_story_at(StoryAt { peer, shelf: Shelf::News, at }, home);
    }

    pub fn open_story_at(&self, story: StoryAt, home: &str) {
        motion::departs(story.flight(), home);
        self.story.set(Some(story));
    }

    /// Opens the story a message is about, if it is still there.
    pub fn open_shared_story(&self, peer: PeerId, id: i32) {
        let news = client().store.borrow().stories_on(peer, Shelf::News).iter().position(|story| story.id == id);
        if let Some(at) = news {
            return self.open_story_at(StoryAt { peer, shelf: Shelf::News, at }, "");
        }
        client().load_shared_story(peer, id, move |there| match there {
            true => ui().open_story_at(StoryAt { peer, shelf: Shelf::Shared, at: 0 }, ""),
            false => client().say("This story is no longer available."),
        });
    }

    pub fn close_story(&self) {
        if let Some(story) = self.story.get_untracked() {
            motion::returns(story.flight(), story.flight(), &story.home());
            self.story.set(None);
        }
    }

    /// Shows the photo of a profile, and the ones before it as soon as they are known.
    pub fn view_profile(&self, peer: PeerId) {
        let client = client();
        let photo = client.store.borrow().peer_photo(peer);
        let Some(photo) = photo else { return };
        let title = client.chat_title(peer);
        self.view_photo(photo.big.clone(), title.clone(), format!("info:{}", peer.0));
        if !peer.is_user() {
            return;
        }
        let viewing = self.viewing;
        client.profile_photos(peer.bare(), move |found| {
            viewing.update(|viewing| {
                let Some(viewing) = viewing.as_mut().filter(|viewing| viewing.photos.first().is_some_and(|first| first.file == photo.big)) else { return };
                if let Some((_, date)) = found.first() {
                    viewing.photos[0].date = *date;
                }
                let older = found.into_iter().skip(1);
                viewing.photos.extend(older.map(|(photo, date)| LoosePhoto { file: photo.full.file, small: None, title: title.clone(), date, home: String::new() }));
            });
        });
    }

    /// Opens a document: a preview in a tab, or in the viewer when it is a picture.
    pub fn open_document(&self, document: &Document, origin: Option<&MessageRef>) {
        let place = origin.map(|message| (message.peer, message.id));
        if document.preview_kind() == PreviewKind::Image {
            return self.view_photo(document.file.clone(), document.name.clone(), origin.map(|message| home_of(message)).unwrap_or_default());
        }
        if document.preview_kind() == PreviewKind::None {
            return crate::media::save_document(document, place);
        }
        client().load_file(&document.file, place);
        let id = format!("file:{}", document.file.key);
        self.files.borrow_mut().insert(id.clone(), (document.clone(), place));
        let documents = self.documents.borrow().clone();
        match documents {
            Some(documents) if !self.size.with_untracked(|size| size.0 < PHONE) => documents.show(&id, &document.name),
            _ => self.file.set(Some(id)),
        }
    }

    /// Opens an article of the web to read it here.
    pub fn open_article(&self, url: &str, title: &str) {
        let id = crate::article::tab_of(url);
        let documents = self.documents.borrow().clone();
        match documents {
            Some(documents) if !self.size.with_untracked(|size| size.0 < PHONE) => {
                documents.show(&id, if title.is_empty() { "Article" } else { title });
            }
            _ => {
                // The way back goes through the articles that led here.
                let before = self.file.get_untracked().filter(|before| *before != id && crate::article::address_of(before).is_some());
                self.trail.borrow_mut().extend(before);
                self.file.set(Some(id));
            }
        }
    }

    /// Gives an open document its name, once that is known.
    pub fn name_document(&self, id: &str, title: &str) {
        if let Some(documents) = self.documents.borrow().clone() {
            documents.set_title(id, title);
        }
    }

    pub fn document(&self, id: &str) -> Option<(Document, Option<(PeerId, MessageId)>)> {
        self.files.borrow().get(id).cloned()
    }

    /// Closes what a phone shows over everything, or goes back to the article before it.
    fn close_file(&self) {
        let before = if self.file.with_untracked(Option::is_some) { self.trail.borrow_mut().pop() } else { None };
        self.file.set_if_changed(before);
    }

    pub fn close_document(&self, id: &str) {
        self.close_file();
        if let Some(documents) = self.documents.borrow().clone() {
            documents.close(id);
        }
    }

    // ---- Sound ------------------------------------------------------------------------------

    /// Plays a voice message or music, or pauses it when it plays.
    pub fn play(&self, message: &MessageRef) {
        let Some(document) = message.document() else { return };
        // What can be heard once counts as heard when it is here.
        if !client().is_passing(Some((message.peer, message.id))) {
            client().heard(message.peer, &[message.id]);
        }
        self.sounding.set_if_changed(None);
        if let Some(playing) = self.playing.get_untracked() {
            if playing.message.is_same(message) && !playing.state.ended {
                host().audio_pause(playing.state.playing);
                return;
            }
        }
        if !host().has_audio() {
            return client().complain("Playback is not available here. Save the file to play it.");
        }
        self.end_playing();
        let client = client();
        let file = client.file(&document.file);
        client.load_file(&document.file, Some((message.peer, message.id)));
        let state = PlayState { playing: false, position: 0.0, duration: document.duration, ended: false };
        self.playing.set(Some(Playing { message: message.clone(), state }));
        self.play_when_ready(message.clone(), file, 0);
    }

    fn play_when_ready(&self, message: MessageRef, file: Signal<ferrogram_client::FileState>, turn: u32) {
        let wanted = self.playing.with_untracked(|playing| playing.as_ref().is_some_and(|p| p.message.is_same(&message)));
        if !wanted {
            return;
        }
        let Some(document) = message.document() else { return };
        match file.get_untracked() {
            ferrogram_client::FileState::Ready(blob) => {
                client().opened(message.peer, message.id);
                let rate = client().settings.with_untracked(|settings| settings.voice_rate);
                let rate = if matches!(document.kind, DocumentKind::Voice { .. }) { rate } else { 1.0 };
                let mine = message.clone();
                host().audio_play(
                    blob.0,
                    &document.mime,
                    rate,
                    Box::new(move |state| {
                        let ui = ui();
                        let same = ui.playing.with_untracked(|p| p.as_ref().is_some_and(|p| p.message.is_same(&mine)));
                        if !same {
                            return;
                        }
                        if state.ended {
                            ui.played(&mine);
                        } else {
                            ui.playing.set(Some(Playing { message: mine.clone(), state }));
                        }
                    }),
                );
            }
            ferrogram_client::FileState::Failed(_) => self.playing.set(None),
            _ if turn < 1200 => {
                after(Duration::from_millis(100), move || ui().play_when_ready(message, file, turn + 1));
            }
            _ => self.playing.set(None),
        }
    }

    /// A voice message is followed by the next one of the chat.
    fn played(&self, message: &MessageRef) {
        self.end_playing();
        let next = {
            let client = client();
            let store = client.store.borrow();
            store.thread(message.key()).and_then(|thread| {
                let mut later = thread.messages.range(message.id..).map(|(_, message)| message).skip(1);
                later.next().filter(|next| is_sound(next)).cloned()
            })
        };
        if let Some(next) = next {
            self.play(&next);
        }
    }

    /// Gives a video message in its chat a sound, or takes it away.
    pub fn sound(&self, message: &MessageRef) {
        let at = (message.peer, message.id);
        if self.sounding.get_untracked() == Some(at) {
            return self.sounding.set(None);
        }
        client().heard(message.peer, &[message.id]);
        self.stop_playing();
        self.sounding.set(Some(at));
    }

    pub fn stop_playing(&self) {
        if self.playing.with_untracked(Option::is_some) {
            host().audio_stop();
            self.end_playing();
        }
    }

    /// Nothing plays any more. What could be heard once is gone.
    fn end_playing(&self) {
        if let Some(Playing { message, .. }) = self.playing.get_untracked() {
            self.playing.set(None);
            client().closed(message.peer, message.id);
        }
    }

    /// Runs when the mode of the client changes.
    pub fn follow_client(&self) {
        let (mode, accounts) = (client().mode, client().accounts);
        self.owner.with(|| {
            // Nothing of an account stays open after it is left, for the sign-in or for another one.
            let now = move || (mode.get() == Mode::Login, accounts.with(|accounts| accounts.active));
            let before = Cell::new(untrack(now));
            effect(move || {
                let now = now();
                let (login, account) = before.replace(now);
                if now.0 && !login || now.1 != account {
                    untrack(|| ui().reset());
                }
            });
            // A group that became a larger one goes on under its new address.
            effect(move || {
                let Some(key) = ui().current() else { return };
                let moved = client().read(Part::CHATS, |store| store.chats.get(&key.peer).and_then(|chat| chat.moved_to));
                if let Some(moved) = moved {
                    untrack(|| ui().open_peer(moved));
                }
            });
            effect(move || {
                let ui = ui();
                let key = ui.current();
                if mode.get() != Mode::Login {
                    client().set_active(key);
                }
            });
        });
    }
}

/// Whether the viewer shows a message.
pub fn is_visual(message: &Message) -> bool {
    match &message.media {
        Some(Media::Photo(_)) => true,
        Some(Media::Document(document)) => matches!(document.kind, DocumentKind::Video { .. }),
        _ => false,
    }
}

pub fn is_sound(message: &Message) -> bool {
    message
        .document()
        .is_some_and(|document| matches!(document.kind, DocumentKind::Voice { .. } | DocumentKind::Audio { .. }))
}

pub fn title_of(key: ThreadKey) -> String {
    client().read(Part::CHATS, |store| {
        let topic = key.topic.and_then(|id| {
            store.chats.get(&key.peer)?.topics.iter().find(|topic| topic.id == id).map(|topic| topic.title.clone())
        });
        match key.from {
            Some(from) => store.saved_title(from),
            None => topic.unwrap_or_else(|| store.title(key.peer)),
        }
    })
}

pub fn chat_id(key: ThreadKey) -> String {
    match key.from {
        Some(from) => format!("chat:{}:from:{}", key.peer.0, from.0),
        None => format!("chat:{}:{}", key.peer.0, key.topic.unwrap_or(0)),
    }
}

pub fn parse_chat_id(id: &str) -> Option<ThreadKey> {
    let (peer, topic) = id.strip_prefix("chat:")?.split_once(':')?;
    let peer = PeerId(peer.parse().ok()?);
    if let Some(from) = topic.strip_prefix("from:") {
        return Some(ThreadKey::saved(peer, PeerId(from.parse().ok()?)));
    }
    let topic: i32 = topic.parse().ok()?;
    Some(ThreadKey::part(peer, (topic != 0).then_some(topic)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_has_an_identifier_for_its_tab() {
        let key = ThreadKey::part(PeerId::channel(42), Some(7));
        assert_eq!(parse_chat_id(&chat_id(key)), Some(key));
        let key = ThreadKey::saved(PeerId::user(5), PeerId::channel(42));
        assert_eq!(parse_chat_id(&chat_id(key)), Some(key));
        let key = ThreadKey::chat(PeerId::user(5));
        assert_eq!(parse_chat_id(&chat_id(key)), Some(key));
        assert_eq!(parse_chat_id("main"), None);
        assert_eq!(parse_chat_id("file:abc"), None);
    }
}
