//! A chat: its head, what is pinned, the search in it, its messages and the place to write.

use crate::bubble::{ask_delete, ChatLook};
use crate::chat_list::removal_entries;
use crate::common::*;
use crate::composer::Composer;
use crate::invites::RequestsBar;
use crate::message_list::MessageList;
use crate::notifications::{mute_entry, open_beside, place_of};
use crate::similar::SimilarBar;
use crate::sponsored::SponsoredBar;
use crate::suggestions::SuggestionBar;
use crate::swipe::SwipeArea;
use ferrogram_client::SearchResult;
use ferrogram_controls::reading::room;
use ferrogram_controls::Wallpaper;
use ferrogram_core::ReactionKind;
use ferroui_controls::shapes::Ellipse;
use std::time::Duration;

/// A chat, or the topics of a forum.
#[component(rerender)]
pub fn ChatView(thread: ThreadKey) -> Element {
    let peer = thread.peer;
    crate::backdrop::provide_tint(peer);
    let width = use_signal(|| 800.0_f64);
    let chat = use_memo(move || {
        client().read(Part::CHATS, |store| {
            store.chats.get(&peer).map(|chat| {
                let look = ChatLook {
                    key: thread,
                    names: chat.is_group(),
                    broadcast: chat.is_broadcast(),
                    can_send: chat.can_send_in(thread),
                    can_pin: chat.can_pin(),
                    can_delete: chat.can_delete_of_others(),
                    protected: chat.protected,
                    most: 0.0,
                    phone: false,
                };
                (look, chat.forum && thread.topic.is_none())
            })
        })
    });
    let phone = ui().is_phone();
    let as_list = ui().flat.with(|flat| flat.contains(&peer));
    // Steps, so that not every pixel of a resize lays all messages out again.
    let pane = (width.get() / 8.0).floor() * 8.0;
    let most = ((pane.min(1100.0) - if phone { 16.0 } else { 32.0 }) * if phone { 0.86 } else { 0.78 }).clamp(180.0, 560.0);
    let p = theme().palette();
    let Some((look, forum)) = chat.get() else {
        return rsx! {
            Grid {
                Wallpaper { theme: theme() }
                Spinner {}
            }
        };
    };
    let look = ChatLook { most, phone, ..look };
    let topics = forum && !as_list;
    let own = client().read(Part::ACCOUNT, |store| store.self_peer()) == peer;
    let by_chat = own && thread.from.is_none() && client().settings.with(|settings| settings.saved_by_chat);
    rsx! {
        Grid {
            row_definitions: "Auto,Auto,Auto,*,Auto",
            background: color(p.surface_bg),
            on_size_changed: move |e| width.set_if_changed(e.new_size().width),
            with(move |view| crate::taking::takes_drops(view, thread)),
            ChatHead { thread, look }
            Decorator { Grid.row: 1, SearchBar { thread } }
            if !topics && !by_chat {
                StackPanel {
                    Grid.row: 2,
                    if !thread.is_part() {
                        SuggestionBar { peer }
                    }
                    PinnedBar { peer, thread }
                    RequestsBar { peer }
                    SponsoredBar { peer }
                    SimilarBar { peer }
                }
            }
            Grid {
                Grid.row: 3,
                clip_to_bounds: true,
                crate::backdrop::ChatGround { peer }
                if by_chat {
                    crate::saved::SavedList { me: peer }
                } else if topics {
                    TopicList { peer }
                } else {
                    Decorator {
                        // On a phone the whole page comes in.
                        with(move |list| {
                            if !phone {
                                motion::arrives(list, Way::Up);
                            }
                        }),
                        SwipeArea { thread: Some(thread), MessageList { look } }
                    }
                }
            }
            if !topics && !by_chat {
                Decorator { Grid.row: 4, Composer { thread } }
                Decorator { Grid.row: 1, Grid.row_span: 4, crate::taking::DropPlaces { thread } }
                // The bar below it ends the recording.
                Decorator { Grid.row: 1, Grid.row_span: 3, crate::round::FilmPlace { thread } }
                Decorator { Grid.row: 1, Grid.row_span: 4, is_hit_test_visible: false, ferrogram_controls::effects::EffectsLayer {} }
            }
        }
    }
}

// ---- The head -------------------------------------------------------------------------------

#[component(rerender)]
fn ChatHead(thread: ThreadKey, look: ChatLook) -> Element {
    let p = theme().palette();
    let selected = use_memo(move || {
        ui().selected.with(|selected| selected.as_ref().filter(|(key, _)| *key == thread).map(|(_, ids)| ids.iter().copied().collect::<Vec<_>>()))
    });
    let content = match selected.get() {
        Some(ids) => rsx! { Decorator { key: "selection", with(|head| motion::comes_and_goes(head, Way::Drop)), SelectionHead { thread, ids, look } } },
        None => rsx! { TitleHead { key: "title", thread } },
    };
    rsx! {
        Border {
            height: room(56.0, &[Font::TITLE, Font::CAPTION]),
            background: color(p.header_bg),
            border_brush: color(p.divider),
            border_thickness: (0.0, 0.0, 0.0, 1.0),
            { content }
        }
    }
}

#[component(rerender)]
fn TitleHead(thread: ThreadKey) -> Element {
    let p = theme().palette();
    let peer = thread.peer;
    let shown = use_memo(move || {
        let now = client().minute.get();
        client().read(Part::CHATS, |store| {
            let chat = store.chats.get(&peer)?;
            let name = store.title(peer);
            let topic = chat.topics.iter().find(|topic| Some(topic.id) == thread.topic);
            if let Some(from) = thread.from {
                return Some((store.saved_title(from), "Saved Messages".to_string(), false, None, (false, None), false, false));
            }
            let (title, (status, lively), dot) = match (topic, thread.topic) {
                (Some(topic), _) => (topic.title.clone(), (name, false), Some(topic.color)),
                (None, Some(_)) => ("Comments".to_string(), (name, false), None),
                (None, None) => (name, store.status_line(chat, now), None),
            };
            let verified = chat.verified || peer.is_user() && store.users.get(&peer.bare()).is_some_and(|user| user.is_verified);
            let beside = store.name_mark(peer).filter(|_| thread.topic.is_none());
            let muted = if topic.is_some() { store.is_muted_in(thread, now) } else { chat.is_muted(now) };
            Some((title, status, lively, dot, (verified, beside), muted, chat.scam))
        })
    });
    let phone = ui().is_phone();
    // The strip at the edge has a button of its own.
    let chats_hidden = ui().chats_place() == PanelPlace::Hidden;
    let info_shown = use_memo(move || {
        let ui = ui();
        let open = ui.info_place() == PanelPlace::Pinned || ui.right_open.get();
        open && ui.right.with(|pages| pages.first().is_some_and(|page| page.peer() == peer))
    });
    let Some((title, status, lively, dot, (verified, beside), muted, scam)) = shown.get() else { return border().into_element() };
    let back = act(|| ui().leave_chat());
    // The dots are drawn when somebody writes.
    let writes = status.ends_with('\u{2026}');
    let status = status.trim_end_matches('\u{2026}').to_string();
    rsx! {
        Grid {
            column_definitions: "Auto,*,Auto",
            margin: (8.0, 0.0),
            if phone || thread.is_part() {
                IconButton { icon: icons::BACK, tip: "Back", size: 40.0, press: back }
            } else if chats_hidden {
                IconButton { icon: icons::PANEL_LEFT, tip: "Show chats", size: 40.0, press: act(|| ui().toggle_chats()) }
            }
            Button {
                Grid.column: 1,
                class: "veil",
                horizontal_alignment: HorizontalAlignment::Left,
                on_click: move |_| ui().toggle_info(peer),
                StackPanel {
                    orientation: Orientation::Horizontal,
                    margin: (6.0, 4.0),
                    if let Some(dot) = dot {
                        TopicMark { tint: dot, size: 38.0 }
                    } else {
                        Decorator {
                            with(move |face| {
                                motion::lives(face, format!("head:{}", peer.0));
                                let key = if phone { "chat" } else { "profile" };
                                motion::lands(face, format!("{key}:{}", peer.0), None);
                            }),
                            PeerFace { peer: thread.from.unwrap_or(peer), size: 38.0 }
                        }
                    }
                    StackPanel {
                        margin: (11.0, 0.0, 0.0, 0.0),
                        spacing: 1.0,
                        vertical_alignment: VerticalAlignment::Center,
                        StackPanel {
                            orientation: Orientation::Horizontal,
                            spacing: 5.0,
                            { strong(title, Font::TITLE, p.text_primary).max_width(if phone { 170.0 } else { 360.0 }) }
                            if let Some(mark) = beside {
                                crate::media::MarkOfName { mark, size: 15.0, ink: p.accent }
                            }
                            if verified {
                                Icon { path: icons::SHIELD, size: 15.0, color: p.accent }
                            }
                            if muted {
                                Icon { path: icons::MUTED, size: 14.0, color: p.text_tertiary }
                            }
                            if scam {
                                { strong("SCAM", Font::SMALL, p.danger) }
                            }
                        }
                        StackPanel {
                            orientation: Orientation::Horizontal,
                            spacing: 6.0,
                            if writes {
                                TypingDots { ink: p.accent_light }
                            }
                            { line(status, Font::CAPTION, if lively { p.accent_light } else { p.text_secondary }).max_width(if phone { 190.0 } else { 420.0 }).horizontal_alignment(HorizontalAlignment::Left) }
                        }
                    }
                }
            }
            StackPanel {
                Grid.column: 2,
                orientation: Orientation::Horizontal,
                spacing: 2.0,
                IconButton {
                    icon: icons::SEARCH,
                    tip: "Search in this chat",
                    size: 38.0,
                    press: act(move || ui().searching.update(|at| *at = if *at == Some(thread) { None } else { Some(thread) })),
                }
                if !phone {
                    IconButton {
                        icon: icons::PANEL_RIGHT,
                        tip: if info_shown.get() { "Hide info" } else { "Show info" },
                        size: 38.0,
                        active: info_shown.get(),
                        press: act(move || ui().toggle_info_panel(peer)),
                    }
                }
                MenuButton { size: 38.0, entries: Rc::new(move || head_menu(thread)) as Rc<dyn Fn() -> Vec<Entry>> }
            }
        }
    }
}

fn head_menu(thread: ThreadKey) -> Vec<Entry> {
    let peer = thread.peer;
    let (forum, scheduled, pinned, group, own, can_info, topic_closed, manages) = {
        let client = client();
        let store = client.store.borrow();
        let Some(chat) = store.chats.get(&peer) else { return Vec::new() };
        (
            chat.forum,
            store.scheduled.get(&peer).map_or(0, Vec::len),
            chat.pinned_messages.len(),
            !peer.is_user(),
            peer == store.self_peer(),
            chat.can_change_info(),
            chat.topics.iter().find(|topic| Some(topic.id) == thread.topic).map(|topic| topic.closed),
            chat.creator || chat.admin.is_some(),
        )
    };
    if let Some(from) = thread.from {
        let pinned = client().store.borrow().saved_chats.iter().any(|chat| chat.peer == from && chat.pinned);
        return crate::saved::saved_menu(peer, from, pinned);
    }
    let mut entries = vec![entry(icons::INFO, if group { "Information" } else { "Profile" }, move || ui().show_person(peer))];
    if !own {
        let place = place_of(thread);
        entries.push(mute_entry(place, move || open_beside(place)));
    }
    if own {
        let by_chat = client().settings.with_untracked(|settings| settings.saved_by_chat);
        entries.push(entry(if by_chat { icons::CHAT } else { icons::MENU }, if by_chat { "View as messages" } else { "View as chats" }, move || {
            client().set(|settings| settings.saved_by_chat = !by_chat);
        }));
    }
    entries.push(entry(icons::CLOCK, "Jump to date", move || ui().show(Dialog::JumpToDate(thread))));
    if pinned > 0 {
        entries.push(entry(icons::PIN, format!("Pinned messages ({pinned})"), move || ui().show(Dialog::Pinned(thread))));
    }
    if scheduled > 0 {
        entries.push(entry(icons::CLOCK, format!("Scheduled messages ({scheduled})"), move || ui().show(Dialog::Scheduled(thread))));
    }
    if forum && thread.topic.is_none() {
        let flat = ui().flat.with_untracked(|flat| flat.contains(&peer));
        entries.push(entry(icons::HASH, if flat { "View as topics" } else { "View as messages" }, move || {
            ui().flat.update(|flat| {
                if !flat.remove(&peer) {
                    flat.insert(peer);
                }
            });
        }));
        entries.push(entry(icons::PLUS, "New topic", move || ui().show(Dialog::Topic(peer))));
    }
    if let (Some(closed), Some(topic), true) = (topic_closed, thread.topic, manages) {
        entries.push(entry(icons::LOCK, if closed { "Reopen topic" } else { "Close topic" }, move || {
            client().close_topic(peer, topic, !closed)
        }));
    }
    if !ui().is_phone() {
        entries.push(entry(icons::OPEN, "Open in new tab", move || ui().open_in_tab(thread)));
    }
    if peer.is_user() && !own {
        entries.push(entry(icons::PALETTE, "Background", move || ui().show(Dialog::Background(peer))));
    }
    if can_info || peer.is_user() && !own {
        entries.push(entry(icons::CLOCK, "Auto-delete messages", move || ui().show(Dialog::AutoDelete(peer))));
    }
    if client().can_export(peer) {
        entries.push(entry(icons::DOWNLOAD, "Export the chat", move || ui().show(Dialog::Export(peer))));
    }
    entries.push(Entry::Line);
    if group {
        entries.push(entry(icons::WARNING, "Report", move || ui().show(Dialog::Report(peer))));
    } else if !own {
        let blocked = client().store.borrow().users.get(&peer.bare()).is_some_and(|user| user.is_blocked);
        entries.push(danger(icons::BLOCK, if blocked { "Unblock" } else { "Block" }, move || client().block(peer, !blocked)));
    }
    entries.extend(removal_entries(peer));
    entries
}

/// What can be done with the chosen messages.
#[component(rerender)]
fn SelectionHead(thread: ThreadKey, ids: Vec<MessageId>, look: ChatLook) -> Element {
    let p = theme().palette();
    let count = ids.len();
    let peer = thread.peer;
    let messages: Vec<MessageRef> = {
        let client = client();
        let store = client.store.borrow();
        ids.iter().filter_map(|id| store.message(peer, *id)).collect()
    };
    let may_delete = look.can_delete || messages.iter().all(|message| message.outgoing);
    let protected = look.protected || messages.iter().any(|message| message.protected);
    let text: String = {
        let client = client();
        let store = client.store.borrow();
        let many = messages.len() > 1;
        let parts: Vec<String> = messages
            .iter()
            .filter(|message| !message.body.text.is_empty())
            .map(|message| match many {
                true => format!("{} [{}]\n{}", store.sender_name(message), time::full(message.date), message.body.text),
                false => message.body.text.clone(),
            })
            .collect();
        parts.join("\n\n")
    };
    let has_text = !text.is_empty();
    let (chosen, removed) = (ids.clone(), ids);
    rsx! {
        Grid {
            column_definitions: "Auto,*,Auto",
            margin: (8.0, 0.0),
            IconButton { icon: icons::CLOSE, tip: "Clear selection", size: 40.0, press: act(|| ui().selected.set(None)) }
            { strong(format!("{count} selected"), Font::TITLE, p.text_primary).grid_column(1).margin((8.0, 0.0)) }
            StackPanel {
                Grid.column: 2,
                orientation: Orientation::Horizontal,
                spacing: 2.0,
                if has_text && !protected {
                    IconButton {
                        icon: icons::COPY,
                        tip: "Copy text",
                        size: 40.0,
                        press: act(move || {
                            client().copy(&text, "The text");
                            ui().selected.set(None);
                        }),
                    }
                }
                if !protected {
                    IconButton {
                        icon: icons::FORWARD,
                        tip: "Forward",
                        size: 40.0,
                        press: act(move || ui().show(Dialog::Forward { from: peer, messages: chosen.clone() })),
                    }
                }
                if may_delete {
                    IconButton {
                        icon: icons::TRASH,
                        tip: "Delete",
                        size: 40.0,
                        tint: p.danger,
                        press: act(move || ask_delete(peer, removed.clone())),
                    }
                }
            }
        }
    }
}

// ---- Pinned messages ------------------------------------------------------------------------

#[component(rerender)]
fn PinnedBar(peer: PeerId, thread: ThreadKey) -> Element {
    let p = theme().palette();
    let pinned = use_memo(move || {
        client().read(Part::CHATS, |store| {
            let Some(chat) = store.chats.get(&peer) else { return (Vec::new(), false) };
            let list = chat.pinned_messages.iter().filter(|message| {
                (thread.topic.is_none() || message.topic == thread.topic) && (thread.from.is_none() || message.saved_from == thread.from)
            });
            (list.cloned().collect::<Vec<_>>(), chat.can_pin())
        })
    });
    // The newest comes first; each press goes on to an older one.
    let at = use_signal(|| 0_usize);
    let (list, can_pin) = pinned.get();
    let hidden = ui().unpinned.with(|hidden| hidden.get(&peer) == list.first().map(|message| &message.id));
    if list.is_empty() || hidden {
        return border().into_element();
    }
    let count = list.len();
    let now = at.get().min(count - 1);
    let message = list[now].clone();
    let id = message.id;
    let title = match (count, now) {
        (1, _) => "Pinned message".to_string(),
        (_, now) => format!("Pinned message {} of {count}", count - now),
    };
    let small = message.photo().filter(|photo| !photo.spoiler).and_then(|photo| {
        photo.preview.tiny.as_ref().or(photo.preview.file.bytes()).map(|bytes| PictureKey::new(bytes, 80))
    });
    let newest = list[0].id;
    let hide = act(move || {
        if can_pin && count == 1 {
            ui().ask("Unpin message", "It will no longer be shown at the top of the chat.", "Unpin", false, move || {
                client().pin(peer, id, false, true);
            });
        } else {
            ui().unpinned.update(|hidden| {
                hidden.insert(peer, newest);
            });
        }
    });
    rsx! {
        Border {
            background: color(p.header_bg),
            border_brush: color(p.divider),
            border_thickness: (0.0, 0.0, 0.0, 1.0),
            Grid {
                column_definitions: "*,Auto",
                height: room(48.0, &[Font::BODY, Font::CAPTION]),
                Button {
                    class: "row",
                    corner_radius: 0.0,
                    on_click: move |_| {
                        at.set((now + 1) % count);
                        ui().open_message(thread, id);
                    },
                    Grid {
                        column_definitions: "Auto,Auto,*",
                        margin: (14.0, 0.0),
                        Border { width: 2.5, height: room(34.0, &[Font::BODY, Font::CAPTION]), corner_radius: 1.25, background: color(p.accent), vertical_alignment: VerticalAlignment::Center }
                        if let Some(small) = small {
                            Decorator { Grid.column: 1, width: 34.0, height: 34.0, margin: (10.0, 0.0, 0.0, 0.0), Picture { source: Some(small), radius: CornerRadius::uniform(5.0) } }
                        }
                        StackPanel {
                            Grid.column: 2,
                            margin: (10.0, 0.0),
                            spacing: 1.0,
                            vertical_alignment: VerticalAlignment::Center,
                            { strong(title, Font::CAPTION, p.accent_light).horizontal_alignment(HorizontalAlignment::Left) }
                            { line(message.summary(), Font::BODY - 0.5, p.text_primary).horizontal_alignment(HorizontalAlignment::Left) }
                        }
                    }
                }
                StackPanel {
                    Grid.column: 1,
                    orientation: Orientation::Horizontal,
                    margin: (0.0, 0.0, 8.0, 0.0),
                    if count > 1 {
                        IconButton { icon: icons::PIN, tip: "All pinned messages", glyph_size: 17.0, press: act(move || ui().show(Dialog::Pinned(thread))) }
                    }
                    IconButton { icon: icons::CLOSE, tip: "Hide", glyph_size: 16.0, press: hide }
                }
            }
        }
    }
}

// ---- Search ---------------------------------------------------------------------------------

#[component(rerender)]
fn SearchBar(thread: ThreadKey) -> Element {
    let open = use_memo(move || ui().searching.get() == Some(thread));
    if !open.get() {
        return border().into_element();
    }
    rsx! { Decorator { with(|bar| motion::comes_and_goes(bar, Way::Drop)), OpenSearch { thread } } }
}

#[component(rerender)]
fn OpenSearch(thread: ThreadKey) -> Element {
    let p = theme().palette();
    let query = use_signal(|| ui().found.get_untracked());
    let found = use_signal(|| SearchResult { loading: true, ..SearchResult::default() });
    let at = use_signal(|| 0_usize);
    let turn = use_hook(|| {
        on_cleanup(|| {
            ui().found.set(String::new());
            ui().tagged.set(None);
        });
        Rc::new(std::cell::Cell::new(0_u32))
    });
    let go = move |index: usize| {
        let message = found.with_untracked(|found| found.messages.get(index).cloned());
        if let Some(message) = message {
            at.set(index);
            ui().open_message(thread, message.id);
        }
    };
    let turn = turn.clone();
    let own = use_hook(move || thread.peer == PeerId::user(client().me()));
    let tag = ui().tagged.get();
    let older_tag = tag.clone();
    let has_tag = tag.is_some();
    use_effect_with((query.get(), tag), move |(text, tag): &(String, Option<ReactionKind>)| {
        let tag = tag.clone();
        let text = text.trim().to_string();
        found.update(|found| found.loading = true);
        turn.set(turn.get() + 1);
        let (mine, turn) = (turn.get(), turn.clone());
        ferrogram_client::host::after(Duration::from_millis(260), move || {
            if turn.get() != mine || !found.is_alive() {
                return;
            }
            ui().found.set(if text.chars().count() > 1 { text.clone() } else { String::new() });
            if text.is_empty() && tag.is_none() {
                return found.set(SearchResult::default());
            }
            client().search_chat(thread, &text, tag.as_ref(), None, move |result| {
                if turn.get() == mine && found.is_alive() {
                    found.set(SearchResult { loading: false, ..result });
                    go(0);
                }
            });
        });
    });
    // More results come when the last known one is reached.
    let older = act(move || {
        let (next, count, total) = (at.get_untracked() + 1, found.with_untracked(|found| found.messages.len()), found.with_untracked(|found| found.total));
        if next < count {
            return go(next);
        }
        if (count as i32) < total {
            let last = found.with_untracked(|found| found.messages.last().map(|message| message.id));
            client().search_chat(thread, query.get_untracked().trim(), older_tag.as_ref(), last, move |result| {
                if found.is_alive() {
                    found.update(|found| found.messages.extend(result.messages));
                    go(next);
                }
            });
        }
    });
    let (count, total) = found.with(|found| (found.messages.len(), found.total));
    let waits = found.with(|found| found.loading) && count == 0;
    let text = match (waits || !has_tag && query.with(|query| query.trim().is_empty()), count) {
        (true, _) => String::new(),
        (false, 0) => "Nothing found".to_string(),
        (false, count) => format!("{} of {}", at.get() + 1, time::grouped(total.max(count as i32))),
    };
    rsx! {
        Border {
            background: color(p.header_bg),
            border_brush: color(p.divider),
            border_thickness: (0.0, 0.0, 0.0, 1.0),
            StackPanel {
                Grid {
                    column_definitions: "*,Auto,Auto",
                    height: room(48.0, &[Font::BODY]),
                    margin: (12.0, 0.0, 8.0, 0.0),
                    Decorator {
                        max_width: 460.0,
                        vertical_alignment: VerticalAlignment::Center,
                        SearchField { value: query, hint: "Search in this chat", focus: true, enter: Some(older.clone()) }
                    }
                    { line(text, Font::CAPTION, p.text_secondary).grid_column(1).margin((12.0, 0.0)) }
                    StackPanel {
                        Grid.column: 2,
                        orientation: Orientation::Horizontal,
                        IconButton { icon: icons::UP, tip: "Older", enabled: count > 0, press: older }
                        IconButton {
                            icon: icons::DOWN,
                            tip: "Newer",
                            enabled: at.get() > 0,
                            press: act(move || {
                                if let Some(before) = at.get_untracked().checked_sub(1) {
                                    go(before);
                                }
                            }),
                        }
                        IconButton { icon: icons::CLOCK, tip: "Jump to date", press: act(move || ui().show(Dialog::JumpToDate(thread))) }
                        IconButton { icon: icons::CLOSE, tip: "Close search", press: act(|| ui().searching.set(None)) }
                    }
                }
                if own {
                    crate::saved::TagRow {}
                }
            }
        }
    }
}

// ---- Topics ---------------------------------------------------------------------------------

#[component(rerender)]
pub fn TopicMark(tint: u32, size: f64) -> Element {
    rsx! {
        Grid {
            width: size,
            height: size,
            Ellipse { fill: color(tint | 0xFF000000) }
            Icon { path: icons::HASH, size: size * 0.5, color: 0xFFFFFFFF }
        }
    }
}

/// The topics of a forum.
#[component(rerender)]
fn TopicList(peer: PeerId) -> Element {
    use_hook(move || client().load_topics(peer));
    let p = theme().palette();
    let now = client().minute.get();
    let topics = client().read(Part::CHATS, |store| {
        let mut topics = store.chats.get(&peer).map(|chat| chat.topics.clone()).unwrap_or_default();
        topics.sort_by_key(|topic| (!topic.pinned, std::cmp::Reverse(topic.top_message.as_ref().map(|message| message.date))));
        topics
    });
    if topics.is_empty() {
        return rsx! { Spinner {} };
    }
    let rows: Vec<Element> = topics
        .into_iter()
        .map(|topic| {
            let id = topic.id;
            let (who, text, date) = match &topic.top_message {
                Some(message) => {
                    let sender = client().store.borrow().sender_name(message);
                    (sender, message.summary(), time::list_time(message.date, now))
                }
                None => (String::new(), "No messages yet".to_string(), String::new()),
            };
            let excerpt = if who.is_empty() { text } else { format!("{who}: {text}") };
            rsx! {
                Button {
                    key: id as i64,
                    class: "row",
                    height: room(64.0, &[Font::BODY, Font::CAPTION]),
                    corner_radius: Radius::SURFACE,
                    on_click: move |_| ui().open_chat(ThreadKey::part(peer, Some(id))),
                    Grid {
                        column_definitions: "Auto,*,Auto",
                        margin: (12.0, 0.0),
                        TopicMark { tint: topic.color, size: 42.0 }
                        StackPanel {
                            Grid.column: 1,
                            margin: (13.0, 0.0),
                            spacing: 3.0,
                            vertical_alignment: VerticalAlignment::Center,
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 5.0,
                                { strong(topic.title.clone(), Font::BODY + 0.5, p.text_primary) }
                                if topic.closed {
                                    Icon { path: icons::LOCK, size: 13.0, color: p.text_tertiary }
                                }
                            }
                            { line(excerpt, Font::BODY - 0.5, p.text_secondary) }
                        }
                        StackPanel {
                            Grid.column: 2,
                            spacing: 6.0,
                            vertical_alignment: VerticalAlignment::Center,
                            { line(date, Font::SMALL, p.text_secondary).horizontal_alignment(HorizontalAlignment::Right) }
                            if topic.unread > 0 {
                                Badge { text: time::compact_count(topic.unread) }
                            } else if topic.pinned {
                                Decorator { horizontal_alignment: HorizontalAlignment::Right, Icon { path: icons::PIN, size: 15.0, color: p.text_tertiary } }
                            }
                        }
                    }
                }
            }
        })
        .collect();
    rsx! {
        ScrollViewer {
            horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
            Border {
                background: color(p.surface_elevated),
                corner_radius: Radius::DIALOG,
                margin: 14.0,
                padding: 6.0,
                max_width: 760.0,
                vertical_alignment: VerticalAlignment::Top,
                StackPanel { spacing: 1.0, { in_order(rows) } }
            }
        }
    }
}
