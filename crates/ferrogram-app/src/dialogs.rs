//! The dialogs over the window: questions, what is sent, and lists of one kind.

use crate::activity::{ActionsDialog, ReadersDialog, StoryDialog, StoryViewersDialog};
use crate::bubble::{ChatLook, MessageRow, NotePart};
use crate::common::*;
use crate::invites::{CodeDialog, LinkDialog};
use crate::media::{ReactionFace, StickerPart};
use crate::notifications::{MuteDialog, ToneDialog};
use crate::passing::{can_pass, LastsChoice};
use crate::people::{PeerAction, PeerRow};
use crate::sponsored::{ReportSponsoredDialog, SponsorDialog};
use crate::ui::Question;
use ferrogram_client::host::PickedFile;
use ferrogram_client::SendOptions;
use ferrogram_controls::reading::room;
use ferrogram_core::{Lasts, Poll, PollOption, ReactionKind, StickerSet};
use ferroui_base::utilities::DateTime;

/// The dialog in front, above a veil that closes it.
#[component(rerender)]
pub fn Dialogs() -> Element {
    let p = theme().palette();
    let veil: NodeRef<Border> = use_hook(NodeRef::new);
    let card: NodeRef<Border> = use_hook(NodeRef::new);
    let dialog = ui().dialog.get();
    use_keys_while_open(dialog.is_some(), card);
    let Some(dialog) = dialog else { return border().is_visible(false).into_element() };
    let (width, height) = ui().size.get();
    let content = match dialog {
        Dialog::Ask(question) => rsx! { AskDialog { question } },
        Dialog::Forward { from, messages } => rsx! { ForwardDialog { from: Some(from), messages, text: String::new() } },
        Dialog::Share(text) => rsx! { ForwardDialog { from: None, messages: Vec::new(), text } },
        Dialog::Export(peer) => rsx! { crate::export::ExportDialog { peer } },
        Dialog::Choose(choice) => rsx! { crate::choose::ChooseDialog { choice } },
        Dialog::Album { album, story } => rsx! { crate::kept_stories::AlbumDialog { album, story } },
        Dialog::Files { key, files, as_files } => rsx! { FilesDialog { thread: key, files, as_files } },
        Dialog::Poll(thread) => rsx! { PollDialog { thread } },
        Dialog::Checklist(thread) => rsx! { ChecklistDialog { thread: Some(thread), list: None } },
        Dialog::Tasks { peer, id } => rsx! { ChecklistDialog { thread: None, list: Some((peer, id)) } },
        Dialog::Voters { peer, id } => rsx! { VotersDialog { peer, id } },
        Dialog::Discussion(peer) => rsx! { DiscussionDialog { peer } },
        Dialog::Contact(thread) => rsx! { ContactDialog { thread } },
        Dialog::Location(thread) => rsx! { LocationDialog { thread } },
        Dialog::NewContact => rsx! { NewContactDialog {} },
        Dialog::EditContact(user) => rsx! { EditContactDialog { user } },
        Dialog::Mute(place) => rsx! { MuteDialog { place } },
        Dialog::Tone(of) => rsx! { ToneDialog { of } },
        Dialog::AutoDelete(peer) => rsx! { AutoDeleteDialog { peer } },
        Dialog::Effect { key, text } => rsx! { crate::effects::EffectDialog { thread: key, text } },
        Dialog::Background(peer) => rsx! { crate::backdrop::BackgroundDialog { peer } },
        Dialog::Report(peer) => rsx! { ReportDialog { peer } },
        Dialog::Block(peer) => rsx! { crate::suggestions::BlockDialog { peer } },
        Dialog::Schedule { key, text } => rsx! { ScheduleDialog { thread: key, text } },
        Dialog::Invite(invite) => rsx! { InviteDialog { invite } },
        Dialog::Stickers { id, access_hash } => rsx! { StickersDialog { id, access_hash } },
        Dialog::Reactions { peer, id } => rsx! { ReactionsDialog { peer, id } },
        Dialog::Topic(peer) => rsx! { TopicDialog { peer } },
        Dialog::FolderLink { folder, url } => rsx! { crate::shared_folders::FolderLinkDialog { folder, url } },
        Dialog::FolderInvite(invite) => rsx! { crate::shared_folders::FolderInviteDialog { invite } },
        Dialog::LeaveFolder(folder) => rsx! { crate::shared_folders::LeaveFolderDialog { folder } },
        Dialog::Tag(kind) => rsx! { crate::saved::TagDialog { kind } },
        Dialog::Link { peer, link } => rsx! { LinkDialog { peer, link } },
        Dialog::Code(link) => rsx! { CodeDialog { link } },
        Dialog::JumpToDate(thread) => rsx! { DateDialog { thread } },
        Dialog::Pinned(thread) => rsx! { MessagesDialog { thread, pinned: true } },
        Dialog::Scheduled(thread) => rsx! { MessagesDialog { thread, pinned: false } },
        Dialog::Readers { peer, id } => rsx! { ReadersDialog { peer, id } },
        Dialog::Actions(peer) => rsx! { ActionsDialog { peer } },
        Dialog::Story(file) => rsx! { StoryDialog { file } },
        Dialog::StoryViewers(id) => rsx! { StoryViewersDialog { id } },
        Dialog::Sponsor(sponsor) => rsx! { SponsorDialog { sponsor } },
        Dialog::ReportSponsored(id) => rsx! { ReportSponsoredDialog { id } },
    };
    let most = (width - 24.0).clamp(260.0, 440.0);
    rsx! {
        Grid {
            with(|dialog| motion::leaves(dialog, Way::Fade)),
            Border {
                node_ref(veil),
                with(|veil| motion::arrives(veil, Way::Fade)),
                background: color(p.scrim),
                on_pointer_pressed: move |e| {
                    e.set_handled(true);
                    close();
                },
            }
            Border {
                node_ref(card),
                focusable: true,
                with(|card| {
                    card.set_focus_adorner(None);
                    motion::arrives(card, Way::Surface);
                }),
                width: most,
                max_height: (height - 32.0).max(200.0),
                horizontal_alignment: HorizontalAlignment::Center,
                vertical_alignment: VerticalAlignment::Center,
                background: color(p.surface_elevated),
                border_brush: color(p.border_subtle),
                border_thickness: 1.0,
                corner_radius: Radius::DIALOG,
                clip_to_bounds: true,
                box_shadow: shadow(0.0, 14.0, 44.0, color(0x55000000)),
                { content }
            }
        }
    }
}

pub fn close() {
    ui().dialog.set(None);
}

fn close_act() -> Act {
    act(close)
}

/// The frame of a dialog: a title, the content and the buttons below it. A `full` content reaches the
/// edges and scrolls by itself. Enter goes from one input to the next, and from the last one on it does
/// what the button does.
#[component(rerender, always)]
pub fn Sheet(
    title: String,
    #[prop(default = None)] yes: Option<(String, Act)>,
    #[prop(default = true)] enabled: bool,
    #[prop(default = false)] danger: bool,
    #[prop(default = "Cancel")] no: &'static str,
    #[prop(default = false)] full: bool,
    #[prop(default = None)] extra: Option<Element>,
    children: Element,
) -> Element {
    let p = theme().palette();
    let body = match full {
        true => rsx! { Decorator { min_height: 120.0, { children } } },
        false => rsx! {
            ScrollViewer {
                horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                Decorator { margin: (20.0, 2.0, 20.0, 6.0), { children } }
            }
        },
    };
    let frame: NodeRef<Grid> = use_hook(NodeRef::new);
    let confirm = yes.as_ref().filter(|_| enabled).map(|(_, press)| press.clone());
    rsx! {
        Grid {
            node_ref: frame,
            row_definitions: if full { "Auto,*,Auto" } else { "Auto,Auto,Auto" },
            on_key_down: move |e| match e.key {
                KeyName::Escape => {
                    e.set_handled(true);
                    close();
                }
                KeyName::Enter => {
                    let inputs: Vec<Ref<TextBox>> = frame.get().map_or_else(Vec::new, |frame| {
                        frame.get_visual_descendants().filter_map(|visual| visual.cast::<TextBox>()).filter(|input| input.is_effectively_visible()).collect()
                    });
                    let Some(at) = inputs.iter().position(|input| input.is_focused()) else { return };
                    e.set_handled(true);
                    if let Some(next) = inputs.get(at + 1) {
                        next.focus();
                    } else if let Some(confirm) = &confirm {
                        confirm();
                    }
                }
                _ => {}
            },
            Grid {
                column_definitions: "*,Auto",
                margin: (20.0, 14.0, 12.0, 8.0),
                { strong(title, Font::TITLE + 1.0, p.text_primary) }
                Decorator { Grid.column: 1, IconButton { icon: icons::CLOSE, tip: "Close", size: 32.0, glyph_size: 16.0, press: close_act() } }
            }
            Decorator { Grid.row: 1, max_height: (ui().size.get().1 - 170.0).max(140.0), { body } }
            Grid {
                Grid.row: 2,
                column_definitions: "*,Auto",
                margin: (20.0, 10.0, 16.0, 16.0),
                if let Some(extra) = extra {
                    Decorator { horizontal_alignment: HorizontalAlignment::Left, { extra } }
                }
                StackPanel {
                    Grid.column: 1,
                    orientation: Orientation::Horizontal,
                    spacing: 8.0,
                    WordButton { text: no, look: "plain", press: close_act() }
                    if let Some((text, press)) = yes {
                        WordButton { text, look: if danger { "danger" } else { "main" }, enabled, press }
                    }
                }
            }
        }
    }
}

// ---- Questions ------------------------------------------------------------------------------

#[component(rerender, always)]
fn AskDialog(question: Question) -> Element {
    let p = theme().palette();
    let option = use_signal(|| false);
    let run = question.run.clone();
    let yes = act(move || {
        let chosen = option.get_untracked();
        close();
        run(chosen);
    });
    rsx! {
        Sheet {
            title: question.title,
            danger: question.danger,
            yes: Some((question.yes, yes)),
            StackPanel {
                spacing: 12.0,
                { words(question.text, Font::BODY, p.text_secondary) }
                if let Some(text) = question.option {
                    CheckBox {
                        is_checked: option.get(),
                        on_is_checked_changed: move |_| option.update(|option| *option = !*option),
                        { line(text, Font::BODY, p.text_primary) }
                    }
                }
            }
        }
    }
}

// ---- Forwarding -----------------------------------------------------------------------------

#[component(rerender)]
fn ForwardDialog(from: Option<PeerId>, messages: Vec<MessageId>, text: String) -> Element {
    let p = theme().palette();
    let query = use_signal(String::new);
    let chosen = use_signal(Vec::<PeerId>::new);
    let comment = use_signal(String::new);
    let hide = use_signal(|| false);
    let now = client().minute.get();
    let found = query.get();
    let list: Vec<PeerId> = client().read(Part::CHATS, |store| {
        let may = |peer: &PeerId| store.chats.get(peer).is_none_or(|chat| chat.can_send() && !chat.left);
        if !found.trim().is_empty() {
            return store.search_peers(&found).into_iter().filter(may).take(60).collect();
        }
        let me = PeerId::user(store.me);
        let mut list = vec![me];
        list.extend(store.chat_list(0, now).into_iter().filter(|peer| *peer != me && may(peer)));
        list
    });
    let marked = chosen.get();
    let (count, empty) = (list.len(), list.is_empty());
    let row = RowMaker(Rc::new({
        let marked = marked.clone();
        move |index| {
            let peer = list[index];
            let on = marked.contains(&peer);
            let press = PeerAction(Rc::new(move |peer| {
                chosen.update(|chosen| match chosen.iter().position(|known| *known == peer) {
                    Some(at) => {
                        chosen.remove(at);
                    }
                    None => chosen.push(peer),
                });
            }));
            (Key::from(format!("{}{on}", peer.0)), rsx! { Border { padding: (10.0, 1.0), PeerRow { peer, press, chosen: Some(on) } } })
        }
    }));
    let many = messages.len();
    let send = act(move || {
        let (to, comment) = (chosen.get_untracked(), comment.get_untracked());
        if to.is_empty() {
            return;
        }
        match from {
            Some(from) => {
                client().forward(from, &messages, &to, hide.get_untracked(), comment.trim());
                ui().selected.set(None);
            }
            None => {
                for peer in &to {
                    let words = match comment.trim() {
                        "" => text.clone(),
                        comment => format!("{text}\n{comment}"),
                    };
                    client().send_text(ThreadKey::chat(*peer), &words, SendOptions::default());
                }
            }
        }
        close();
        match to.as_slice() {
            [one] => ui().open_peer(*one),
            _ => client().say("Sent."),
        }
    });
    let title = match (from, many) {
        (None, _) => "Share with".to_string(),
        (_, 1) => "Forward message".to_string(),
        _ => format!("Forward {many} messages"),
    };
    rsx! {
        Sheet {
            title,
            full: true,
            yes: Some((if marked.len() > 1 { format!("Send to {}", marked.len()) } else { "Send".to_string() }, send)),
            enabled: !marked.is_empty(),
            Grid {
                row_definitions: "Auto,*,Auto",
                height: 430.0,
                Decorator { margin: (16.0, 0.0, 16.0, 8.0), SearchField { value: query, hint: "Search chats", focus: !ui().is_phone() } }
                Decorator {
                    Grid.row: 1,
                    if empty {
                        Empty { icon: icons::SEARCH, title: "Nothing found" }
                    } else {
                        Rows { count, row_height: room(56.0, &[Font::BODY, Font::CAPTION]), row }
                    }
                }
                StackPanel {
                    Grid.row: 2,
                    margin: (16.0, 10.0, 16.0, 0.0),
                    spacing: 8.0,
                    Field { value: comment, hint: "Add a comment" }
                    if from.is_some() {
                        CheckBox {
                            is_checked: hide.get(),
                            on_is_checked_changed: move |_| hide.update(|hide| *hide = !*hide),
                            { line("Hide sender name", Font::BODY, p.text_primary) }
                        }
                    }
                }
            }
        }
    }
}

// ---- Files ----------------------------------------------------------------------------------

#[component(rerender)]
fn FilesDialog(thread: ThreadKey, files: Vec<PickedFile>, as_files: bool) -> Element {
    let p = theme().palette();
    let list = use_signal(|| files.clone());
    let caption = use_signal(|| ui().writing(thread).with_untracked(|writing| if writing.edit.is_none() { writing.text.clone() } else { String::new() }));
    let as_files = use_signal(|| as_files);
    // What is pasted or dropped while the dialog is open.
    let adding = ui().adding;
    use_effect_with(adding.with(Vec::len), move |count: &usize| {
        if *count > 0 {
            let more = adding.get_untracked();
            adding.set(Vec::new());
            list.update(|list| list.extend(more));
        }
    });
    let lasts = use_signal(|| None::<Lasts>);
    let now = list.get();
    let visual = now.iter().any(|file| file.mime.starts_with("image/") || file.mime.starts_with("video/"));
    let total: usize = now.iter().map(|file| file.bytes.len()).sum();
    let send = act(move || {
        let files = list.get_untracked();
        if files.is_empty() {
            return close();
        }
        let writing = ui().writing(thread);
        let (reply_to, quote) = writing.with_untracked(|writing| (writing.reply.as_ref().map(|message| message.id), writing.quote.clone()));
        let alone = files.len() == 1 && !as_files.get_untracked();
        let options = SendOptions { reply_to, quote, lasts: lasts.get_untracked().filter(|_| alone), ..SendOptions::default() };
        client().send_files(thread, files, caption.get_untracked().trim(), as_files.get_untracked(), options);
        writing.update(|writing| {
            writing.text.clear();
            writing.reply = None;
            writing.quote.clear();
            writing.version += 1;
        });
        close();
        crate::message_list::show_end(thread);
    });
    let plain = as_files.get();
    let to_one = can_pass(thread.peer);
    let rows: Vec<Element> = now
        .iter()
        .enumerate()
        .map(|(at, file)| {
            let edit = crate::photo_editor::can_edit(file).then(|| {
                let file = file.clone();
                act(move || {
                    let before = file.bytes.clone();
                    crate::photo_editor::edit(file.clone(), move |made| {
                        if list.is_alive() {
                            // Others may have been removed or added.
                            list.update(|list| list.iter_mut().filter(|file| Rc::ptr_eq(&file.bytes, &before)).for_each(|file| *file = made.clone()));
                        }
                    });
                })
            });
            let picture = (!plain && file.mime.starts_with("image/")).then(|| PictureKey::new(&ferrogram_core::Blob(file.bytes.clone()), 160));
            rsx! {
                Grid {
                    key: format!("{at}{}", file.name),
                    column_definitions: "Auto,*,Auto",
                    Border {
                        width: 52.0,
                        height: room(52.0, &[Font::BODY, Font::CAPTION]),
                        corner_radius: Radius::CONTROL,
                        background: color(p.accent_subtle),
                        if picture.is_some() {
                            Picture { source: picture, radius: CornerRadius::uniform(Radius::CONTROL) }
                        } else {
                            Icon { path: if file.mime.starts_with("video/") { icons::PLAY } else { icons::FILE }, size: 22.0, color: p.accent }
                        }
                    }
                    StackPanel {
                        Grid.column: 1,
                        margin: (12.0, 0.0),
                        spacing: 2.0,
                        vertical_alignment: VerticalAlignment::Center,
                        { line(file.name.clone(), Font::BODY, p.text_primary) }
                        { line(time::file_size(file.bytes.len() as i64), Font::CAPTION, p.text_secondary) }
                    }
                    StackPanel {
                        Grid.column: 2,
                        orientation: Orientation::Horizontal,
                        if let Some(edit) = edit {
                            IconButton { icon: icons::BRUSH, tip: "Edit photo", size: 32.0, glyph_size: 17.0, press: edit }
                        }
                        IconButton {
                            icon: icons::CLOSE,
                            tip: "Remove",
                            size: 32.0,
                            glyph_size: 15.0,
                            press: act(move || list.update(|list| {
                                if at < list.len() {
                                    list.remove(at);
                                }
                            })),
                        }
                    }
                }
            }
        })
        .collect();
    let more = act(move || {
        ferrogram_client::host::host().pick_files(
            ferrogram_client::host::PickKind::Any,
            true,
            Box::new(move |files| {
                if list.is_alive() {
                    list.update(|list| list.extend(files));
                }
            }),
        );
    });
    let title = match now.len() {
        1 if visual && now[0].mime.starts_with("image/") => "Send photo".to_string(),
        1 if visual => "Send video".to_string(),
        1 => "Send file".to_string(),
        count => format!("Send {count} files"),
    };
    let count = now.len();
    rsx! {
        Sheet {
            title,
            yes: Some(("Send".to_string(), send.clone())),
            enabled: count > 0,
            extra: Some(rsx! { WordButton { text: "Add", look: "plain", icon: icons::PLUS, press: more } }),
            StackPanel {
                spacing: 12.0,
                ScrollViewer {
                    max_height: 270.0,
                    horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                    StackPanel { spacing: 8.0, { in_order(rows) } }
                }
                if count > 1 {
                    { line(format!("{} total", time::file_size(total as i64)), Font::CAPTION, p.text_secondary) }
                }
                Field { value: caption, hint: "Add a caption", tall: true, focus: !ui().is_phone(), enter: Some(send) }
                if visual {
                    CheckBox {
                        is_checked: as_files.get(),
                        on_is_checked_changed: move |_| as_files.update(|plain| *plain = !*plain),
                        { line("Send without compression", Font::BODY, p.text_primary) }
                    }
                }
                if visual && count == 1 && !plain && to_one {
                    LastsChoice { chosen: lasts }
                }
            }
        }
    }
}

// ---- Polls, contacts and places -------------------------------------------------------------

#[component(rerender)]
fn PollDialog(thread: ThreadKey) -> Element {
    let p = theme().palette();
    let question = use_signal(String::new);
    let options = use_signal(Vec::<Signal<String>>::new);
    let (public, multiple, quiz) = (use_signal(|| false), use_signal(|| false), use_signal(|| false));
    let right = use_signal(|| 0_usize);
    let owner = use_hook(|| ferroui_view::reactive::Owner::current().expect("a component has an owner"));
    let add = {
        let owner = owner.clone();
        move || options.update(|options| options.push(owner.with(|| signal(String::new()))))
    };
    use_hook({
        let add = add.clone();
        move || {
            add();
            add();
        }
    });
    let inputs = options.get();
    let filled = inputs.iter().filter(|text| text.with(|text| !text.trim().is_empty())).count();
    let ready_to_send = filled >= 2 && question.with(|question| !question.trim().is_empty());
    let send = act(move || {
        let chosen = right.get_untracked();
        let quiz = quiz.get_untracked();
        let answers: Vec<PollOption> = options
            .get_untracked()
            .iter()
            .enumerate()
            .filter_map(|(at, text)| {
                let text = text.get_untracked().trim().to_string();
                (!text.is_empty()).then(|| PollOption { text, data: vec![at as u8], voters: 0, chosen: false, correct: quiz && at == chosen })
            })
            .collect();
        if quiz && !answers.iter().any(|answer| answer.correct) {
            return client().complain("Mark the correct answer.");
        }
        let poll = Poll {
            id: 0,
            question: question.get_untracked().trim().to_string(),
            options: answers,
            total_voters: 0,
            closed: false,
            quiz,
            multiple: !quiz && multiple.get_untracked(),
            public_voters: public.get_untracked(),
            solution: String::new(),
            close_date: 0,
        };
        client().send_poll(thread, poll, SendOptions::default());
        close();
        crate::message_list::show_end(thread);
    });
    let is_quiz = quiz.get();
    let count = inputs.len();
    let rows: Vec<Element> = inputs
        .into_iter()
        .enumerate()
        .map(|(at, text)| {
            rsx! {
                Grid {
                    key: at as i64,
                    column_definitions: "Auto,*,Auto",
                    if is_quiz {
                        Button {
                            class: "veil",
                            margin: (0.0, 0.0, 10.0, 0.0),
                            ToolTip.tip: "Correct answer",
                            AutomationProperties.name: "Correct answer",
                            on_click: move |_| right.set(at),
                            CheckMark { on: right.get() == at }
                        }
                    }
                    Decorator { Grid.column: 1, Field { value: text, hint: "Option", most: 100 } }
                    Decorator {
                        Grid.column: 2,
                        margin: (4.0, 0.0, 0.0, 0.0),
                        IconButton {
                            icon: icons::CLOSE,
                            tip: "Remove",
                            size: 32.0,
                            glyph_size: 15.0,
                            enabled: count > 2,
                            press: act(move || options.update(|options| {
                                if at < options.len() {
                                    options.remove(at);
                                }
                            })),
                        }
                    }
                }
            }
        })
        .collect();
    let switch = |title: &'static str, value: Signal<bool>, enabled: bool| {
        rsx! { SwitchRow { title, on: value.get(), enabled, change: Rc::new(move |on| value.set(on)) as Rc<dyn Fn(bool)> } }
    };
    let switches = vec![switch("Show who voted", public, true), switch("Allow multiple answers", multiple, !is_quiz), switch("Quiz mode", quiz, true)];
    rsx! {
        Sheet {
            title: "New poll",
            yes: Some(("Send".to_string(), send)),
            enabled: ready_to_send,
            StackPanel {
                spacing: 12.0,
                Field { value: question, label: "Question", hint: "Ask a question", tall: true, focus: true, most: 255 }
                StackPanel {
                    spacing: 8.0,
                    { line("Poll options", Font::CAPTION, p.text_secondary) }
                    { in_order(rows) }
                    if count < 10 {
                        WordButton { text: "Add an option", look: "link", icon: icons::PLUS, press: act(add) }
                    }
                }
                StackPanel { margin: (-14.0, 0.0), { in_order(switches) } }
            }
        }
    }
}

/// A new checklist, or more tasks for one that is there.
#[component(rerender)]
fn ChecklistDialog(thread: Option<ThreadKey>, list: Option<(PeerId, MessageId)>) -> Element {
    let p = theme().palette();
    let title = use_signal(String::new);
    let tasks = use_signal(Vec::<Signal<String>>::new);
    let (others_add, others_finish) = (use_signal(|| true), use_signal(|| true));
    let owner = use_hook(|| ferroui_view::reactive::Owner::current().expect("a component has an owner"));
    let add = {
        let owner = owner.clone();
        move || tasks.update(|tasks| tasks.push(owner.with(|| signal(String::new()))))
    };
    use_hook({
        let add = add.clone();
        move || (0..if thread.is_some() { 3 } else { 1 }).for_each(|_| add())
    });
    let known = list.and_then(|(peer, id)| client().message(peer, id)).and_then(|message| match &message.media {
        Some(Media::Checklist(list)) => Some(list.tasks.len()),
        _ => None,
    });
    let room = ferrogram_client::MOST_TASKS.saturating_sub(known.unwrap_or(0));
    let inputs = tasks.get();
    let count = inputs.len();
    let filled = inputs.iter().any(|text| text.with(|text| !text.trim().is_empty()));
    let ready_to_send = filled && (thread.is_none() || title.with(|title| !title.trim().is_empty()));
    let done = act(move || {
        let texts: Vec<String> = tasks.get_untracked().iter().map(|text| text.get_untracked().trim().to_string()).filter(|text| !text.is_empty()).collect();
        if let Some((peer, id)) = list {
            close();
            return client().add_tasks(peer, id, &texts);
        }
        let Some(thread) = thread else { return close() };
        let list = Checklist {
            title: title.get_untracked().trim().to_string(),
            tasks: texts.into_iter().zip(1..).map(|(text, id)| Task { id, text, ..Task::default() }).collect(),
            others_add: others_add.get_untracked(),
            others_finish: others_finish.get_untracked(),
        };
        close();
        client().send_checklist(thread, list, SendOptions::default());
        crate::message_list::show_end(thread);
    });
    let rows: Vec<Element> = inputs
        .into_iter()
        .enumerate()
        .map(|(at, text)| {
            rsx! {
                Grid {
                    key: at as i64,
                    column_definitions: "*,Auto",
                    Field { value: text, hint: "Task", most: ferrogram_client::TASK_LENGTH as i32, focus: thread.is_none() && at == 0 }
                    Decorator {
                        Grid.column: 1,
                        margin: (4.0, 0.0, 0.0, 0.0),
                        IconButton {
                            icon: icons::CLOSE,
                            tip: "Remove",
                            size: 32.0,
                            glyph_size: 15.0,
                            enabled: count > 1,
                            press: act(move || tasks.update(|tasks| {
                                if at < tasks.len() {
                                    tasks.remove(at);
                                }
                            })),
                        }
                    }
                }
            }
        })
        .collect();
    let alone = thread.is_none_or(|thread| thread.peer.is_user() && thread.peer.bare() == client().me());
    rsx! {
        Sheet {
            title: if thread.is_some() { "New checklist" } else { "Add tasks" },
            yes: Some((if thread.is_some() { "Send" } else { "Add" }.to_string(), done)),
            enabled: ready_to_send,
            StackPanel {
                spacing: 12.0,
                if thread.is_some() {
                    Field { value: title, label: "Title", hint: "What is it about?", focus: true, most: 32 }
                }
                StackPanel {
                    spacing: 8.0,
                    { line("Tasks", Font::CAPTION, p.text_secondary) }
                    { in_order(rows) }
                    if count < room {
                        WordButton { text: "Add a task", look: "link", icon: icons::PLUS, press: act(add) }
                    }
                }
                if !alone {
                    StackPanel {
                        margin: (-14.0, 0.0),
                        SwitchRow { title: "Others can add tasks", on: others_add.get(), change: Rc::new(move |on| others_add.set(on)) as Rc<dyn Fn(bool)> }
                        SwitchRow { title: "Others can mark tasks as done", on: others_finish.get(), change: Rc::new(move |on| others_finish.set(on)) as Rc<dyn Fn(bool)> }
                    }
                }
            }
        }
    }
}

/// The people behind the votes of a poll.
#[component(rerender)]
fn VotersDialog(peer: PeerId, id: MessageId) -> Element {
    let p = theme().palette();
    let poll = use_hook(move || match client().message(peer, id).and_then(|message| message.media.clone()) {
        Some(Media::Poll(poll)) => Some(poll),
        _ => None,
    });
    let Some(poll) = poll else { return border().into_element() };
    let groups: Vec<Element> = poll
        .options
        .iter()
        .filter(|option| option.voters > 0)
        .enumerate()
        .map(|(at, option)| {
            let title = option.text.clone();
            let share = format!("{}% \u{00b7} {}", poll.percent(option), if option.voters == 1 { "1 vote".to_string() } else { format!("{} votes", option.voters) });
            rsx! { VoterGroup { key: at as i64, peer, id, title, share, option: option.data.clone() } }
        })
        .collect();
    rsx! {
        Sheet {
            title: "Votes",
            no: "Close",
            StackPanel {
                spacing: 10.0,
                { words(poll.question.clone(), Font::BODY + 1.0, p.text_primary).font_weight(FontWeight::SemiBold) }
                StackPanel { margin: (-10.0, 0.0), spacing: 10.0, { in_order(groups) } }
            }
        }
    }
}

#[component(rerender)]
fn VoterGroup(peer: PeerId, id: MessageId, title: String, share: String, option: Vec<u8>) -> Element {
    let p = theme().palette();
    let people = use_signal(Vec::<PeerId>::new);
    let next = use_signal(|| None::<String>);
    let waits = use_signal(|| true);
    let load: Rc<dyn Fn(Option<String>)> = use_hook(move || {
        Rc::new(move |after: Option<String>| {
            waits.set(true);
            client().voters_of(peer, id, &option, after, move |found, more| {
                if people.is_alive() {
                    people.update(|people| people.extend(found));
                    next.set(more);
                    waits.set(false);
                }
            });
        }) as Rc<dyn Fn(Option<String>)>
    });
    use_hook({
        let load = load.clone();
        move || load(None)
    });
    let rows: Vec<Element> = people
        .get()
        .into_iter()
        .map(|who| rsx! { PeerRow { key: who.0, peer: who, own: true, press: PeerAction(Rc::new(|who| { close(); ui().show_person(who); })) } })
        .collect();
    let more = next.get().filter(|_| !waits.get());
    rsx! {
        StackPanel {
            Grid {
                column_definitions: "*,Auto",
                margin: (10.0, 4.0),
                { strong(title, Font::BODY, p.accent_light) }
                { line(share, Font::CAPTION, p.text_secondary).grid_column(1) }
            }
            { in_order(rows) }
            if waits.get() {
                Decorator { height: 48.0, Spinner {} }
            }
            if let Some(more) = more {
                WordButton { text: "Show more", look: "link", press: act(move || load(Some(more.clone()))) }
            }
        }
    }
}

/// Chooses the group that discusses the posts of a channel.
#[component(rerender)]
fn DiscussionDialog(peer: PeerId) -> Element {
    let p = theme().palette();
    let groups = use_signal(|| None::<Vec<PeerId>>);
    use_hook(move || {
        client().discussion_groups(move |found| {
            if groups.is_alive() {
                groups.set(Some(found));
            }
        });
    });
    let linked = client().read(Part::CHATS, |store| store.chats.get(&peer).and_then(|chat| chat.linked_chat));
    let Some(found) = groups.get() else {
        return rsx! { Sheet { title: "Discussion", no: "Close", Decorator { height: 160.0, Spinner {} } } };
    };
    let empty = found.is_empty();
    let rows: Vec<Element> = found
        .into_iter()
        .filter(|group| Some(*group) != linked)
        .map(|group| {
            rsx! {
                PeerRow {
                    key: group.0,
                    peer: group,
                    press: PeerAction(Rc::new(move |group| {
                        client().set_discussion(peer, Some(group));
                        close();
                    })),
                }
            }
        })
        .collect();
    rsx! {
        Sheet {
            title: "Discussion",
            no: "Close",
            StackPanel {
                spacing: 10.0,
                { words("Posts of the channel appear in the group, and people comment on them there.", Font::BODY, p.text_secondary) }
                if let Some(linked) = linked {
                    StackPanel {
                        margin: (-10.0, 0.0),
                        PeerRow { peer: linked, end: "Linked", press: PeerAction(Rc::new(|group| { close(); ui().open_peer(group); })) }
                    }
                    WordButton {
                        text: "Unlink the group",
                        look: "danger",
                        press: act(move || {
                            client().set_discussion(peer, None);
                            close();
                        }),
                    }
                }
                if empty {
                    { words("You manage no group that can be linked. Create one first.", Font::BODY, p.text_secondary) }
                } else {
                    StackPanel { margin: (-10.0, 0.0), { in_order(rows) } }
                }
            }
        }
    }
}

#[component(rerender)]
fn ContactDialog(thread: ThreadKey) -> Element {
    let query = use_signal(String::new);
    let words = query.get();
    let list = crate::people::contacts(&words);
    let (count, empty) = (list.len(), list.is_empty());
    let row = RowMaker(Rc::new(move |index| {
        let press = PeerAction(Rc::new(move |peer: PeerId| {
            client().send_contact(thread, peer.bare(), SendOptions::default());
            close();
            crate::message_list::show_end(thread);
        }));
        (Key::from(list[index].0), rsx! { Border { padding: (10.0, 1.0), PeerRow { peer: list[index], press } } })
    }));
    rsx! {
        Sheet {
            title: "Send contact",
            full: true,
            Grid {
                row_definitions: "Auto,*",
                height: 400.0,
                Decorator { margin: (16.0, 0.0, 16.0, 8.0), SearchField { value: query, hint: "Search contacts", focus: true } }
                Decorator {
                    Grid.row: 1,
                    if empty {
                        Empty { icon: icons::PERSON, title: "No contacts found" }
                    } else {
                        Rows { count, row_height: room(56.0, &[Font::BODY, Font::CAPTION]), row }
                    }
                }
            }
        }
    }
}

/// Reads "latitude, longitude".
fn place(text: &str) -> Option<(f64, f64)> {
    let (latitude, longitude) = text.split_once([',', ';', ' '])?;
    let (latitude, longitude): (f64, f64) = (latitude.trim().parse().ok()?, longitude.trim().trim_start_matches([',', ';']).trim().parse().ok()?);
    (latitude.abs() <= 90.0 && longitude.abs() <= 180.0).then_some((latitude, longitude))
}

#[component(rerender)]
fn LocationDialog(thread: ThreadKey) -> Element {
    let p = theme().palette();
    let text = use_signal(String::new);
    let found = text.with(|text| place(text));
    let send = act(move || {
        if let Some((latitude, longitude)) = text.with_untracked(|text| place(text)) {
            client().send_location(thread, latitude, longitude, SendOptions::default());
            close();
            crate::message_list::show_end(thread);
        }
    });
    rsx! {
        Sheet {
            title: "Send location",
            yes: Some(("Send".to_string(), send.clone())),
            enabled: found.is_some(),
            StackPanel {
                spacing: 10.0,
                Field { value: text, label: "Latitude and longitude", hint: "48.8584, 2.2945", focus: true, enter: Some(send) }
                { words("Copy the coordinates of a place from any map. Your device location is not used.", Font::CAPTION, p.text_secondary) }
            }
        }
    }
}

// ---- Contacts -------------------------------------------------------------------------------

#[component(rerender)]
fn NewContactDialog() -> Element {
    let (first, last, phone) = (use_signal(String::new), use_signal(String::new), use_signal(String::new));
    let complete = first.with(|name| !name.trim().is_empty()) && phone.with(|phone| phone.chars().filter(char::is_ascii_digit).count() >= 6);
    let add = act(move || {
        client().add_contact_by_phone(&phone.get_untracked(), first.get_untracked().trim(), last.get_untracked().trim(), |peer| ui().open_peer(peer));
        close();
    });
    rsx! {
        Sheet {
            title: "New contact",
            yes: Some(("Add".to_string(), add.clone())),
            enabled: complete,
            StackPanel {
                spacing: 12.0,
                Field { value: first, label: "First name", focus: true, most: 64 }
                Field { value: last, label: "Last name", most: 64 }
                Field { value: phone, label: "Phone number", hint: "+1 234 567 8900", most: 24, enter: Some(add) }
            }
        }
    }
}

#[component(rerender)]
fn EditContactDialog(user: i64) -> Element {
    let known = client().store.borrow().users.get(&user).cloned().unwrap_or_default();
    let p = theme().palette();
    let contact = known.is_contact;
    let asks = !contact && client().store.borrow().chats.get(&PeerId::user(user)).is_some_and(|chat| chat.bar.add_shares_number);
    let shares = use_signal(move || asks);
    let (first, last) = (use_signal(|| known.first_name.clone()), use_signal(|| known.last_name.clone()));
    let save = act(move || {
        client().add_contact(user, first.get_untracked().trim(), last.get_untracked().trim(), shares.get_untracked());
        close();
    });
    rsx! {
        Sheet {
            title: if contact { "Edit contact" } else { "Add to contacts" },
            yes: Some(("Save".to_string(), save.clone())),
            enabled: first.with(|name| !name.trim().is_empty()),
            StackPanel {
                spacing: 12.0,
                Field { value: first, label: "First name", focus: true, most: 64 }
                Field { value: last, label: "Last name", most: 64, enter: Some(save) }
                if asks {
                    CheckBox {
                        is_checked: shares.get(),
                        on_is_checked_changed: move |_| shares.update(|on| *on = !*on),
                        { line(format!("Let {} see my phone number", known.first_name), Font::BODY, p.text_primary) }
                    }
                }
            }
        }
    }
}

// ---- Choices --------------------------------------------------------------------------------

#[component(rerender)]
fn AutoDeleteDialog(peer: PeerId) -> Element {
    let p = theme().palette();
    const TIMES: [i32; 4] = [0, 86_400, 604_800, 2_678_400];
    let now = client().read(Part::CHATS, |store| store.chats.get(&peer).map_or(0, |chat| chat.auto_delete));
    let chosen = use_signal(move || now);
    let rows: Vec<Element> = TIMES
        .into_iter()
        .map(|seconds| {
            rsx! { ChoiceRow { key: seconds as i64, title: crate::info::period(seconds), chosen: chosen.get() == seconds, press: act(move || chosen.set(seconds)) } }
        })
        .collect();
    let save = act(move || {
        client().set_auto_delete(peer, chosen.get_untracked());
        close();
    });
    rsx! {
        Sheet {
            title: "Auto-delete messages",
            yes: Some(("Save".to_string(), save)),
            StackPanel {
                spacing: 10.0,
                StackPanel { margin: (-14.0, 0.0), { in_order(rows) } }
                { words("New messages will be deleted for everyone in this chat after this time.", Font::CAPTION, p.text_secondary) }
            }
        }
    }
}

#[component(rerender)]
fn ReportDialog(peer: PeerId) -> Element {
    const REASONS: [(&str, &str); 5] =
        [("spam", "Spam"), ("violence", "Violence"), ("fake", "Fake account"), ("drugs", "Illegal goods"), ("other", "Other")];
    let reason = use_signal(|| "spam");
    let comment = use_signal(String::new);
    let rows: Vec<Element> = REASONS
        .into_iter()
        .map(|(key, title)| rsx! { ChoiceRow { key, title, chosen: reason.get() == key, press: act(move || reason.set(key)) } })
        .collect();
    let send = act(move || {
        client().report(peer, reason.get_untracked(), &comment.get_untracked());
        close();
    });
    rsx! {
        Sheet {
            title: "Report",
            danger: true,
            yes: Some(("Report".to_string(), send)),
            StackPanel {
                spacing: 12.0,
                StackPanel { margin: (-14.0, 0.0), { in_order(rows) } }
                Field { value: comment, label: "Add details", tall: true, most: 500 }
            }
        }
    }
}

#[component(rerender)]
fn TopicDialog(peer: PeerId) -> Element {
    let title = use_signal(String::new);
    let create = act(move || {
        client().create_topic(peer, title.get_untracked().trim());
        close();
    });
    rsx! {
        Sheet {
            title: "New topic",
            yes: Some(("Create".to_string(), create.clone())),
            enabled: title.with(|title| !title.trim().is_empty()),
            Field { value: title, label: "Name", focus: true, most: 128, enter: Some(create) }
        }
    }
}

// ---- Dates ----------------------------------------------------------------------------------

pub fn date_of(unix: i64) -> DateTime {
    let day = time::local(unix);
    DateTime::new(day.year as i32, day.month as i32, day.day as i32)
}

pub fn unix_of(date: DateTime, hour: i32, minute: i32) -> i64 {
    time::from_local(date.year() as i64, date.month() as u32, date.day() as u32, hour as u32, minute as u32)
}

#[component(rerender)]
fn DateDialog(thread: ThreadKey) -> Element {
    let today = use_hook(|| date_of(time::now()));
    let day = use_signal(|| Some(today));
    let go = act(move || {
        let Some(day) = day.get_untracked() else { return };
        close();
        client().find_by_date(thread, unix_of(day, 0, 0), move |found| match found {
            Some(id) => ui().open_message(thread, id),
            None => client().say("There are no messages after this date."),
        });
    });
    rsx! {
        Sheet {
            title: "Jump to date",
            yes: Some(("Jump".to_string(), go)),
            enabled: day.with(Option::is_some),
            Calendar {
                horizontal_alignment: HorizontalAlignment::Center,
                selected_date: day.two_way(),
                display_date_end: Some(today),
            }
        }
    }
}

#[component(rerender)]
fn ScheduleDialog(thread: ThreadKey, text: String) -> Element {
    let start = use_hook(|| time::now() + 3600);
    let day = use_signal(|| Some(date_of(start)));
    let hour = use_signal(|| time::local(start).hour as i32);
    let minute = use_signal(|| (time::local(start).minute / 5) as i32);
    let when = day.get().map(|day| unix_of(day, hour.get(), minute.get() * 5));
    let later = when.is_some_and(|when| when > time::now() + 30);
    let send = act(move || {
        let Some(when) = when else { return };
        let writing = ui().writing(thread);
        let (reply_to, quote) = writing.with_untracked(|writing| (writing.reply.as_ref().map(|message| message.id), writing.quote.clone()));
        client().send_text(thread, text.trim(), SendOptions { reply_to, quote, schedule: Some(when), ..SendOptions::default() });
        writing.update(|writing| {
            writing.text.clear();
            writing.reply = None;
            writing.quote.clear();
            writing.version += 1;
        });
        client().say(&format!("Will be sent on {}.", time::full(when)));
        close();
    });
    rsx! {
        Sheet {
            title: "Schedule message",
            yes: Some(("Schedule".to_string(), send)),
            enabled: later,
            MomentPicker { day, hour, minute }
        }
    }
}

/// Chooses a day from today on and a time. The minutes come in steps of five.
#[component(rerender, always)]
pub fn MomentPicker(day: Signal<Option<DateTime>>, hour: Signal<i32>, minute: Signal<i32>) -> Element {
    let p = theme().palette();
    let today = use_hook(|| date_of(time::now()));
    let when = day.get().map(|day| unix_of(day, hour.get(), minute.get() * 5));
    let later = when.is_some_and(|when| when > time::now() + 30);
    let hours: Vec<Element> = (0..24).map(|hour| combo_box_item().content(format!("{hour:02}")).into_element()).collect();
    let minutes: Vec<Element> = (0..12).map(|minute| combo_box_item().content(format!("{:02}", minute * 5)).into_element()).collect();
    let note = match when {
        Some(when) if later => time::full(when),
        _ => "Choose a time in the future.".to_string(),
    };
    rsx! {
        StackPanel {
            spacing: 12.0,
            Calendar {
                horizontal_alignment: HorizontalAlignment::Center,
                selected_date: day.two_way(),
                display_date_start: Some(today),
            }
            StackPanel {
                orientation: Orientation::Horizontal,
                horizontal_alignment: HorizontalAlignment::Center,
                spacing: 8.0,
                ComboBox { width: 84.0, max_drop_down_height: 260.0, selected_index: hour.two_way(), { in_order(hours) } }
                { strong(":", Font::TITLE, p.text_primary) }
                ComboBox { width: 84.0, max_drop_down_height: 260.0, selected_index: minute.two_way(), { in_order(minutes) } }
            }
            { words(note, Font::CAPTION + 0.5, if later { p.text_secondary } else { p.danger }).text_alignment(TextAlignment::Center) }
        }
    }
}

// ---- Chats and stickers ---------------------------------------------------------------------

#[component(rerender)]
fn InviteDialog(invite: ferrogram_client::Invite) -> Element {
    let p = theme().palette();
    let hash = invite.hash.clone();
    let join = act(move || {
        close();
        client().accept_invite(&hash, |peer| ui().open_peer(peer));
    });
    let members = match (invite.broadcast, invite.members) {
        (true, 1) => "1 subscriber".to_string(),
        (true, count) => format!("{} subscribers", time::grouped(count)),
        (false, 1) => "1 member".to_string(),
        (false, count) => format!("{} members", time::grouped(count)),
    };
    let letters = Face { initials: ferrogram_core::initials(&invite.title), color: 4, icon: None, photo: None };
    rsx! {
        Sheet {
            title: if invite.broadcast { "Join this channel?" } else { "Join this group?" },
            yes: Some((if invite.needs_approval { "Request to join".to_string() } else { "Join".to_string() }, join)),
            StackPanel {
                spacing: 8.0,
                Decorator { horizontal_alignment: HorizontalAlignment::Center, Avatar { face: letters, size: 84.0, theme: theme() } }
                { strong(invite.title.clone(), Font::TITLE + 1.0, p.text_primary).horizontal_alignment(HorizontalAlignment::Center) }
                { line(members, Font::CAPTION, p.text_secondary).horizontal_alignment(HorizontalAlignment::Center) }
                if !invite.about.is_empty() {
                    { words(invite.about.clone(), Font::BODY, p.text_primary).text_alignment(TextAlignment::Center) }
                }
                if invite.needs_approval {
                    { words("An administrator must approve your request.", Font::CAPTION, p.text_secondary).text_alignment(TextAlignment::Center) }
                }
            }
        }
    }
}

#[component(rerender)]
fn StickersDialog(id: i64, access_hash: i64) -> Element {
    let p = theme().palette();
    let set = use_signal(|| None::<(StickerSet, bool)>);
    let target = use_hook(|| untrack(|| ui().current()));
    use_hook(move || {
        client().load_sticker_set(id, access_hash, move |loaded, installed| {
            if set.is_alive() {
                set.set(Some((loaded, installed)));
            }
        });
    });
    let Some((known, installed)) = set.get() else {
        return rsx! { Sheet { title: "Stickers", Decorator { height: 220.0, Spinner {} } } };
    };
    let columns = if ui().is_phone() { 4 } else { 5 };
    let side = 78.0;
    let cells: Vec<Element> = known
        .stickers
        .iter()
        .enumerate()
        .map(|(at, document)| {
            let sent = document.clone();
            rsx! {
                Button {
                    key: at as i64,
                    class: "veil",
                    AutomationProperties.name: document.spoken(),
                    width: side,
                    height: side,
                    corner_radius: Radius::CONTROL,
                    is_enabled: target.is_some(),
                    on_click: move |_| {
                        if let Some(thread) = target {
                            client().send_document(thread, &sent, SendOptions::default());
                            close();
                            crate::message_list::show_end(thread);
                        }
                    },
                    StickerPart { document: document.clone(), size: side - 12.0, moving: true }
                }
            }
        })
        .collect();
    let change = {
        let known = known.clone();
        act(move || {
            client().install_sticker_set(&known, !installed);
            set.update(|set| {
                if let Some(set) = set {
                    set.1 = !installed;
                }
            });
        })
    };
    let share = format!("https://t.me/addstickers/{}", known.short_name);
    let can_share = !known.short_name.is_empty();
    rsx! {
        Sheet {
            title: known.title.clone(),
            no: "Close",
            danger: installed,
            yes: Some((if installed { "Remove".to_string() } else { format!("Add {} stickers", known.stickers.len()) }, change)),
            extra: can_share.then(|| rsx! { WordButton { text: "Share", look: "plain", press: act(move || ui().show(Dialog::Share(share.clone()))) } }),
            StackPanel {
                spacing: 8.0,
                UniformGrid { columns, horizontal_alignment: HorizontalAlignment::Center, { in_order(cells) } }
                if target.is_some() {
                    { line("Press a sticker to send it.", Font::CAPTION, p.text_secondary).horizontal_alignment(HorizontalAlignment::Center) }
                }
            }
        }
    }
}

#[component(rerender)]
fn ReactionsDialog(peer: PeerId, id: MessageId) -> Element {
    let p = theme().palette();
    let list = use_signal(|| None::<Vec<(PeerId, ReactionKind)>>);
    use_hook(move || {
        client().reactions_of(peer, id, move |found| {
            if list.is_alive() {
                list.set(Some(found));
            }
        });
    });
    let Some(found) = list.get() else {
        return rsx! { Sheet { title: "Reactions", no: "Close", Decorator { height: 160.0, Spinner {} } } };
    };
    let empty = found.is_empty();
    let rows: Vec<Element> = found
        .into_iter()
        .enumerate()
        .map(|(at, (who, kind))| {
            rsx! {
                Grid {
                    key: at as i64,
                    PeerRow { peer: who, own: true, press: PeerAction(Rc::new(|who| { close(); ui().show_person(who); })) }
                    Decorator {
                        horizontal_alignment: HorizontalAlignment::Right,
                        margin: (0.0, 0.0, 14.0, 0.0),
                        is_hit_test_visible: false,
                        ReactionFace { kind, size: 20.0, ink: p.text_primary }
                    }
                }
            }
        })
        .collect();
    rsx! {
        Sheet {
            title: "Reactions",
            no: "Close",
            if empty {
                { words("The list of reactions is not available for this message.", Font::BODY, p.text_secondary) }
            } else {
                StackPanel { margin: (-10.0, 0.0), { in_order(rows) } }
            }
        }
    }
}

// ---- Lists of messages ----------------------------------------------------------------------

#[component(rerender)]
fn MessagesDialog(thread: ThreadKey, pinned: bool) -> Element {
    let p = theme().palette();
    use_hook(move || match pinned {
        true => client().load_pinned(thread.peer),
        false => client().load_scheduled(thread.peer),
    });
    let messages: Vec<MessageRef> = client().read(Part::MESSAGES.and(Part::CHATS), |store| match pinned {
        true => {
            let mut messages = store.chats.get(&thread.peer).map(|chat| chat.pinned_messages.clone()).unwrap_or_default();
            messages.sort_by_key(|message| message.id);
            messages
        }
        false => store.scheduled.get(&thread.peer).cloned().unwrap_or_default(),
    });
    let (names, broadcast, protected, may_unpin) = client().read(Part::CHATS, |store| {
        store.chats.get(&thread.peer).map_or((false, false, false, false), |chat| (chat.is_group(), chat.is_broadcast(), chat.protected, chat.can_pin()))
    });
    let look = ChatLook {
        key: thread,
        names,
        broadcast,
        can_send: false,
        can_pin: may_unpin,
        can_delete: false,
        protected,
        most: 330.0,
        phone: true,
    };
    let (count, empty) = (messages.len(), messages.is_empty());
    let rows: Vec<Element> = messages
        .into_iter()
        .map(|message| {
            let (id, date) = (message.id, message.date);
            rsx! {
                StackPanel {
                    key: id.0,
                    spacing: 2.0,
                    margin: (0.0, 0.0, 0.0, 8.0),
                    if pinned {
                        Button {
                            class: "veil",
                            corner_radius: 13.0,
                            horizontal_alignment: HorizontalAlignment::Center,
                            on_click: move |_| { close(); ui().open_message(thread, id); },
                            Border {
                                background: color(p.service_bg),
                                corner_radius: 13.0,
                                padding: (11.0, 4.0),
                                StackPanel {
                                    orientation: Orientation::Horizontal,
                                    spacing: 8.0,
                                    { line(time::full(date), Font::CAPTION, p.service_text) }
                                    { strong("Show in chat", Font::CAPTION, p.service_text) }
                                }
                            }
                        }
                    } else {
                        NotePart { text: time::full(date) }
                    }
                    MessageRow { messages: vec![message], first: true, last: true, look: look.clone() }
                }
            }
        })
        .collect();
    let all = (pinned && may_unpin && count > 0).then(|| {
        rsx! {
            WordButton {
                text: "Unpin all",
                look: "plain",
                press: act(move || ui().ask("Unpin all messages?", "The messages will stay in the chat.", "Unpin", false, move || client().unpin_all(thread.peer))),
            }
        }
    });
    rsx! {
        Sheet {
            title: if pinned { format!("Pinned messages ({count})") } else { format!("Scheduled messages ({count})") },
            no: "Close",
            full: true,
            extra: all,
            Decorator {
                height: if empty { 200.0 } else { (150.0 + count as f64 * 110.0).min(440.0) },
                if empty {
                    Empty { icon: if pinned { icons::PIN } else { icons::CLOCK }, title: if pinned { "No pinned messages" } else { "No scheduled messages" } }
                } else {
                    Grid {
                        ferrogram_controls::Wallpaper { theme: theme() }
                        ScrollViewer {
                            horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                            StackPanel { margin: (8.0, 10.0), { in_order(rows) } }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_read_from_text() {
        assert_eq!(place("48.8584, 2.2945"), Some((48.8584, 2.2945)));
        assert_eq!(place("-33.5 151.25"), Some((-33.5, 151.25)));
        assert_eq!(place("91, 0"), None);
        assert_eq!(place("here"), None);
    }

    #[test]
    fn a_day_has_its_start() {
        time::set_utc_offset(0);
        assert_eq!(unix_of(DateTime::new(2026, 1, 2), 3, 5), 1_767_322_800 + 300);
        assert_eq!(date_of(1_767_322_800), DateTime::new(2026, 1, 2));
    }
}
