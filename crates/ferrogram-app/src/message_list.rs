//! The messages of a chat: which of them have a row, and where the list stands.

use crate::bubble::{ChatLook, MessageRow, NotePart, ServiceRow, UnreadRow};
use crate::common::*;
use crate::sponsored::SponsoredRow;
use ferrogram_client::host::after;
use ferrogram_controls::reading::room;
use ferrogram_core::sponsored::{number_of, with_sponsored};
use ferrogram_core::{thread_rows, Row};
use ferroui_base::reactive::Subscription;
use ferroui_base::{Point, Vector, Visual};
use ferroui_controls::ScrollViewer;
use std::cell::{Cell, RefCell};
use std::time::Duration;

/// The rows made at first, and added when the list comes near to an end.
const PAGE: usize = 50;
/// More rows than this are not kept.
const MOST: usize = 260;
/// How near to an end more rows are added.
const NEAR: f64 = 900.0;

/// What names a row, whatever happens to the rows around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum RowId {
    Day(i64),
    Unread,
    Message(MessageId),
    Sponsored(u32),
    Stranger,
}

/// The last message of a row that the server knows. One that is just being sent has no number yet,
/// and what is above it has been seen as well.
fn known_in(row: &Row) -> Option<MessageId> {
    match row {
        Row::Service(message) => Some(message.id),
        Row::Bubble { messages, .. } => messages.iter().rev().map(|message| message.id).find(|id| id.server_id().is_some()),
        _ => None,
    }
}

fn row_id(row: &Row) -> RowId {
    match row {
        Row::Day { key, .. } => RowId::Day(*key),
        Row::Unread => RowId::Unread,
        Row::Service(message) => RowId::Message(message.id),
        Row::Bubble { messages, .. } => RowId::Message(messages[0].id),
        Row::Sponsored(ad) => RowId::Sponsored(number_of(&ad.id)),
        Row::Stranger => RowId::Stranger,
    }
}

/// The key of a row. A message keeps its row when the server gives it its number.
fn row_key(row: &Row) -> Key {
    match row {
        Row::Day { key, .. } => Key::from(format!("d{key}")),
        Row::Unread => Key::from("unread"),
        Row::Service(message) => Key::from(message.id.0),
        Row::Bubble { messages, .. } => match messages[0].random_id {
            0 => Key::from(messages[0].id.0),
            random => Key::from(format!("r{random}")),
        },
        Row::Sponsored(ad) => Key::from(format!("ad{}", number_of(&ad.id))),
        Row::Stranger => Key::from("stranger"),
    }
}

fn holds(row: &Row, id: MessageId) -> bool {
    match row {
        Row::Service(message) => message.id == id,
        Row::Bubble { messages, .. } => messages.iter().any(|message| message.id == id),
        _ => false,
    }
}

/// The rows that are made: from the message where they start to the one where they end. Without
/// a start these are the last ones, without an end they go on to the newest.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Span {
    start: Option<MessageId>,
    end: Option<MessageId>,
}

impl Span {
    /// The places of the first row and after the last one.
    fn range(self, rows: &[Row]) -> (usize, usize) {
        let at = |id: MessageId| {
            rows.iter().position(|row| matches!(row_id(row), RowId::Message(known) if known >= id))
        };
        let end = self.end.and_then(at).map_or(rows.len(), |at| (at + 1).min(rows.len()));
        let mut start = match self.start {
            Some(id) => at(id).unwrap_or(0),
            None => end.saturating_sub(PAGE),
        };
        // The day and the mark of new messages stay with the message below them.
        while start > 0 && !matches!(row_id(&rows[start - 1]), RowId::Message(_)) {
            start -= 1;
        }
        (start.min(end), end)
    }
}

/// The last row that is not an advertisement.
fn last_of_chat(rows: &[Row]) -> Option<&Row> {
    rows.iter().rev().find(|row| !matches!(row, Row::Sponsored(_)))
}

fn message_at(rows: &[Row], from: usize, step: isize) -> Option<MessageId> {
    let mut at = from as isize;
    while at >= 0 && (at as usize) < rows.len() {
        if let RowId::Message(id) = row_id(&rows[at as usize]) {
            return Some(id);
        }
        at += step;
    }
    None
}

/// Where the list wants to be after the next layout.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Aim {
    /// At the newest message, also when more come.
    End,
    /// Where the user scrolled to.
    Free,
    /// At a row, with the space above it.
    Row(RowId, f64),
    /// At a message, in the middle.
    Middle(MessageId),
}

struct ListState {
    thread: ThreadKey,
    scroller: NodeRef<ScrollViewer>,
    panel: NodeRef<StackPanel>,
    aim: Cell<Aim>,
    /// The offset this code has set, to tell it from a move of the user.
    expected: Cell<f64>,
    /// The row at the top and its place, to keep it there when rows above it change.
    held: RefCell<Option<(Ref<Control>, f64)>>,
    shown: RefCell<Vec<Row>>,
    wanted: Cell<Option<MessageId>>,
    span: Signal<Span>,
    at_end: Signal<bool>,
    day: Signal<String>,
    day_turn: Rc<Cell<u32>>,
    rows: Memo<Rc<Vec<Row>>>,
    /// The content or the window changed, and the rows are not in their new places yet.
    unsettled: Cell<bool>,
    layout: RefCell<Option<Subscription>>,
    /// Where the rows were before their messages changed, until the next layout.
    before: RefCell<Option<Before>>,
    /// The part of the rows that was made last.
    made: Cell<Option<Span>>,
    /// The size of the window when the list was laid out last.
    window: Cell<(f64, f64)>,
}

/// The rows before a change, by their places in the window of the list.
struct Before {
    places: Vec<(Ref<Control>, f64)>,
    /// The keys of the rows that are new, when they are few: more are another part of the chat.
    new: Vec<Key>,
}

/// As many messages come or go one by one.
const FEW: usize = 4;

/// The keys of `next` that `before` has not, and the places in `before` of those that `next` has
/// not. Nothing when the two have nothing in common, or more than a few are new.
fn come_and_gone(before: &[Key], next: &[Key]) -> Option<(Vec<Key>, Vec<usize>)> {
    use std::collections::HashSet;
    let (old, now): (HashSet<&Key>, HashSet<&Key>) = (before.iter().collect(), next.iter().collect());
    if old.is_disjoint(&now) {
        return None;
    }
    let new: Vec<Key> = next.iter().filter(|key| !old.contains(key)).cloned().collect();
    let gone: Vec<usize> = (0..before.len()).filter(|at| !now.contains(&before[*at])).collect();
    (new.len() <= FEW).then_some((new, if gone.len() > FEW { Vec::new() } else { gone }))
}

impl ListState {
    /// Called with the rows that are made next, while those of before are still there.
    fn note_change(&self, next: &[Row], span: Span) {
        let same_part = self.made.replace(Some(span)) == Some(span);
        let shown = self.shown.borrow();
        if !same_part || shown.is_empty() || self.unsettled.get() {
            return;
        }
        let (Some(panel), Some((offset, _, viewport))) = (self.panel.get(), self.height()) else { return };
        let keys = |rows: &[Row]| rows.iter().map(row_key).collect::<Vec<_>>();
        let Some((mut new, gone)) = come_and_gone(&keys(&shown), &keys(next)) else { return };
        // The change before this one was not laid out yet: a message that is sent and, in the same
        // moment, has reached the server.
        let pending = self.before.borrow_mut().take();
        let (top, children) = (self.top(), panel.children());
        let mut places = Vec::new();
        for at in 0..children.count().min(shown.len()) {
            let child = children.get(at);
            let (bounds, place) = (child.bounds(), child.bounds().y + top - offset);
            if place > -viewport && place < viewport * 2.0 {
                if gone.contains(&at) && place < viewport && place + bounds.height > 0.0 {
                    motion::leaves_now(&child, Way::Surface);
                }
                places.push((child, place));
            }
        }
        if let Some(pending) = pending {
            new.extend(pending.new);
            places = pending.places;
        }
        *self.before.borrow_mut() = Some(Before { places, new });
    }

    /// The rows are in their new places: each comes from where it was, and a new one from below.
    fn play_change(&self) {
        let Some(before) = self.before.borrow_mut().take() else { return };
        let (Some(panel), Some((offset, _, viewport))) = (self.panel.get(), self.height()) else { return };
        let (top, children, shown) = (self.top(), panel.children(), self.shown.borrow());
        let mut pushed = 0.0;
        for at in 0..children.count().min(shown.len()) {
            let child = children.get(at);
            let bounds = child.bounds();
            let place = bounds.y + top - offset;
            if place > viewport || place + bounds.height < 0.0 {
                continue;
            }
            match before.places.iter().find(|(known, _)| *known == child) {
                Some((_, was)) => {
                    let way = was - place;
                    if way.abs() > 0.5 && way.abs() < viewport {
                        motion::moved_from(&child, 0.0, way);
                        pushed = way;
                    }
                }
                None if before.new.contains(&row_key(&shown[at])) => motion::joins(&child, if pushed > 0.0 { pushed } else { 16.0 }),
                None => {}
            }
        }
    }

    fn height(&self) -> Option<(f64, f64, f64)> {
        let scroller = self.scroller.get()?;
        Some((scroller.offset().y, scroller.extent().height, scroller.viewport().height))
    }

    fn move_to(&self, offset: f64) {
        let Some(scroller) = self.scroller.get() else { return };
        let most = (scroller.extent().height - scroller.viewport().height).max(0.0);
        let offset = offset.clamp(0.0, most).round();
        self.expected.set(offset);
        if (scroller.offset().y - offset).abs() > 0.25 {
            scroller.set_offset(Vector::new(0.0, offset));
        }
    }

    fn child_of(&self, wanted: impl Fn(&Row) -> bool) -> Option<Ref<Control>> {
        let at = self.shown.borrow().iter().position(wanted)?;
        let panel = self.panel.get()?;
        let children = panel.children();
        (at < children.count()).then(|| children.get(at))
    }

    /// The height of what lies below the newest message. It comes into view when the user goes there.
    fn tail(&self) -> f64 {
        let shown = self.shown.borrow();
        let Some(panel) = self.panel.get().filter(|_| matches!(shown.last(), Some(Row::Sponsored(_)))) else { return 0.0 };
        let children = panel.children();
        if children.count() == shown.len() { children.get(shown.len() - 1).bounds().height } else { 0.0 }
    }

    /// The place of the panel in what scrolls.
    fn top(&self) -> f64 {
        self.panel.get().map_or(0.0, |panel| panel.bounds().y)
    }

    /// Remembers which row is at the top of what is seen.
    fn hold(&self) {
        let (Some(panel), Some((offset, _, _))) = (self.panel.get(), self.height()) else { return };
        let top = self.top();
        let children = panel.children();
        let (mut low, mut high) = (0, children.count());
        while low < high {
            let middle = (low + high) / 2;
            if children.get(middle).bounds().bottom() + top <= offset {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        *self.held.borrow_mut() = (low < children.count()).then(|| {
            let child = children.get(low);
            let place = child.bounds().y + top - offset;
            (child, place)
        });
    }

    /// Goes where the list wants to be, after its content or its size changed.
    fn settle(&self) {
        let Some((_, extent, viewport)) = self.height() else { return };
        if extent <= 0.0 || viewport <= 0.0 {
            return;
        }
        match self.aim.get() {
            Aim::End => self.move_to(extent - self.tail() - viewport),
            Aim::Row(id, above) => {
                if let Some(child) = self.child_of(|row| row_id(row) == id) {
                    self.move_to(child.bounds().y + self.top() - above);
                }
            }
            Aim::Middle(id) => {
                if let Some(child) = self.child_of(|row| holds(row, id)) {
                    let bounds = child.bounds();
                    let space = ((viewport - bounds.height) / 2.0).max(40.0);
                    self.move_to(bounds.y + self.top() - space);
                }
            }
            Aim::Free => {
                let held = self.held.borrow().clone();
                if let Some((child, place)) = held {
                    if child.visual_parent().is_some() {
                        self.move_to(child.bounds().y + self.top() - place);
                    }
                }
            }
        }
    }

    /// What follows from the place of the list: more rows, reading, the button to the end.
    fn look(&self, by_user: bool) {
        let Some((offset, extent, viewport)) = self.height() else { return };
        if viewport <= 0.0 {
            return;
        }
        let rows = self.rows.get_untracked();
        let span = self.span.get_untracked();
        let (start, end) = span.range(&rows);
        let (has_older, has_newer) = {
            let client = client();
            let store = client.store.borrow();
            store.thread(self.thread).map_or((false, false), |thread| (thread.has_older, thread.has_newer))
        };
        let newest_shown = end == rows.len() && !has_newer;
        let below = offset + viewport - (extent - self.tail());
        let at_end = newest_shown && below >= -24.0;
        self.at_end.set_if_changed(at_end);
        if by_user {
            self.aim.set(if at_end && below <= 24.0 { Aim::End } else { Aim::Free });
        }

        if offset < NEAR {
            if start > 0 {
                let from = start.saturating_sub(PAGE);
                let mut next = Span { start: message_at(&rows, from, 1), end: span.end };
                if end - from > MOST && offset + viewport + NEAR * 2.0 < extent {
                    next.end = message_at(&rows, from + MOST, 1);
                }
                self.change_span(next);
            } else if has_older {
                // The first row stays the first one until the older ones are there.
                if span.start.is_none() {
                    self.change_span(Span { start: message_at(&rows, 0, 1), ..span });
                }
                client().load_older(self.thread);
            }
        }
        if offset + viewport > extent - NEAR {
            if end < rows.len() {
                let to = (end + PAGE).min(rows.len());
                let mut next = Span { start: span.start, end: if to == rows.len() { None } else { message_at(&rows, to - 1, -1) } };
                if to - start > MOST && offset > NEAR * 2.0 {
                    next.start = message_at(&rows, to - MOST, 1);
                } else if next.start.is_none() {
                    next.start = message_at(&rows, start, 1);
                }
                self.change_span(next);
            } else if has_newer {
                client().load_newer(self.thread);
            }
        }
        // A list that stands at its end keeps only the rows it needs.
        if at_end && end - start > MOST {
            self.change_span(Span::default());
        }
        self.read(offset, viewport);
        if by_user {
            self.show_day(offset);
        }
    }

    fn change_span(&self, span: Span) {
        if self.span.get_untracked() != span {
            self.hold();
            let held = self.span;
            // Not in the layout that reported the move.
            after(Duration::ZERO, move || {
                if held.is_alive() {
                    held.set_if_changed(span);
                }
            });
        }
    }

    /// Tells the server what has been seen.
    fn read(&self, offset: f64, viewport: f64) {
        let Some(panel) = self.panel.get().filter(|_| client().is_seen()) else { return };
        let (top, children) = (self.top(), panel.children());
        let shown = self.shown.borrow();
        let count = children.count().min(shown.len());
        let seen = (0..count).rev().find_map(|at| {
            let bounds = children.get(at).bounds();
            let visible = bounds.y + top + 12.0 < offset + viewport && bounds.height > 0.0;
            visible.then(|| known_in(&shown[at])).flatten()
        });
        let first = (0..count).find_map(|at| {
            let bounds = children.get(at).bounds();
            (bounds.bottom() + top - 12.0 > offset && bounds.height > 0.0).then(|| known_in(&shown[at])).flatten()
        });
        // What is read may change the rows, and with them this list.
        drop(shown);
        if let Some(last) = seen {
            client().read_up_to(self.thread, last);
            client().saw(self.thread, first.unwrap_or(last), last);
        }
    }

    /// Shows the day of the messages at the top while the list moves.
    fn show_day(&self, offset: f64) {
        let Some(panel) = self.panel.get() else { return };
        let (top, children) = (self.top(), panel.children());
        let shown = self.shown.borrow();
        let first = (0..children.count().min(shown.len())).find(|at| children.get(*at).bounds().bottom() + top > offset + 30.0);
        let title = first.and_then(|first| {
            // Above the first day the row itself shows it, and below it until it has left.
            let leaves = |at: usize| matches!(shown[at], Row::Day { .. }) && children.get(at).bounds().bottom() + top > offset + 2.0;
            if matches!(shown[first], Row::Day { .. }) || first > 0 && leaves(first - 1) {
                return None;
            }
            shown[..first].iter().rev().find_map(|row| match row {
                Row::Day { title, .. } => Some(title.clone()),
                _ => None,
            })
        });
        drop(shown);
        self.day.set_if_changed(title.unwrap_or_default());
        let turn = self.day_turn.get() + 1;
        self.day_turn.set(turn);
        let (day, turns) = (self.day, self.day_turn.clone());
        after(Duration::from_millis(1300), move || {
            if turns.get() == turn && day.is_alive() {
                day.set_if_changed(String::new());
            }
        });
    }

    fn go_to_end(&self) {
        let behind = {
            let client = client();
            let store = client.store.borrow();
            store.thread(self.thread).is_some_and(|thread| thread.has_newer)
        };
        self.aim.set(Aim::End);
        self.span.set(Span::default());
        if behind {
            client().load_latest(self.thread);
        }
        self.settle();
    }

    /// Goes to a message when it is loaded; otherwise when it will be.
    fn go_to(&self, id: MessageId) {
        let rows = self.rows.get_untracked();
        let Some(at) = rows.iter().position(|row| holds(row, id)) else {
            self.wanted.set(Some(id));
            return;
        };
        self.wanted.set(None);
        let (start, end) = self.span.get_untracked().range(&rows);
        if at < start || at >= end {
            let from = at.saturating_sub(PAGE / 2);
            let to = (at + PAGE).min(rows.len());
            self.span.set(Span {
                start: message_at(&rows, from, 1),
                end: if to == rows.len() { None } else { message_at(&rows, to - 1, -1) },
            });
        }
        self.aim.set(Aim::Middle(id));
        self.settle();
        light(self.thread, id);
    }
}

/// Lets a message stand out for a moment.
fn light(thread: ThreadKey, id: MessageId) {
    let lit = ui().lit;
    lit.set(Some((thread, id)));
    after(Duration::from_millis(1700), move || {
        if lit.get_untracked() == Some((thread, id)) {
            lit.set(None);
        }
    });
}

ferroui_base::ferro_thread_local! {
    static LISTS: RefCell<Vec<Rc<ListState>>> = const { RefCell::new(Vec::new()) };
}

/// Shows the newest message of a chat, after the user sent one.
pub fn show_end(thread: ThreadKey) {
    let list = LISTS.with(|lists| lists.borrow().iter().find(|list| list.thread == thread).cloned());
    if let Some(list) = list {
        list.go_to_end();
    }
}

/// Moves the messages of a chat by the height of what is seen.
pub fn turn_page(thread: ThreadKey, up: bool) -> bool {
    let list = LISTS.with(|lists| lists.borrow().iter().find(|list| list.thread == thread).cloned());
    let Some(scroller) = list.and_then(|list| list.scroller.get()) else { return false };
    if up {
        scroller.page_up();
    } else {
        scroller.page_down();
    }
    true
}

/// Where the list of a chat is, for the checks: what it aims at, and the offset, the height of its
/// content and of its window.
pub fn place_of(thread: ThreadKey) -> Option<(String, (f64, f64, f64))> {
    let list = LISTS.with(|lists| lists.borrow().iter().find(|list| list.thread == thread).cloned())?;
    Some((format!("{:?}", list.aim.get()), list.height()?))
}

/// The message at a place of what holds the list, when it can be answered, with its row.
pub fn message_near(thread: ThreadKey, from: &Visual, point: Point) -> Option<(Ref<Control>, MessageRef)> {
    let list = LISTS.with(|lists| lists.borrow().iter().find(|list| list.thread == thread).cloned())?;
    let can_send = client().store.borrow().chats.get(&thread.peer).is_some_and(|chat| chat.can_send_in(thread));
    if !can_send || ui().selected.with_untracked(Option::is_some) {
        return None;
    }
    let panel = list.panel.get()?;
    let (at, children, shown) = (from.translate_point(point, &panel)?, panel.children(), list.shown.borrow());
    let nth = (0..children.count().min(shown.len())).find(|nth| {
        let bounds = children.get(*nth).bounds();
        at.y >= bounds.y && at.y < bounds.bottom()
    })?;
    match &shown[nth] {
        Row::Bubble { messages, .. } => {
            let message = messages.first().filter(|message| message.id.server_id().is_some())?;
            Some((children.get(nth).clone(), message.clone()))
        }
        _ => None,
    }
}

#[component(rerender)]
pub fn MessageList(look: ChatLook) -> Element {
    let thread = look.key;
    let state: Rc<ListState> = use_hook(|| {
        let client = client();
        let (unread, read) = client.store.borrow().reading(thread);
        let unread_after = (unread > 0 && read > 0).then_some(read);
        let rows = memo(move |_| {
            let client = crate::common::client();
            let now = client.minute.get();
            client.read(Part::MESSAGES, |store| {
                let Some(known) = store.thread(thread) else { return Rc::default() };
                let mut rows = thread_rows(known, unread_after, now);
                let unknown = store.chats.get(&thread.peer).is_some_and(|chat| chat.bar.about.is_some())
                    && store.users.get(&thread.peer.bare()).is_some_and(|user| !user.is_contact);
                if unknown && !known.has_older && !rows.is_empty() {
                    rows.insert(0, Row::Stranger);
                }
                let of_channel = thread.topic.is_none() && store.chats.get(&thread.peer).is_some_and(|chat| chat.is_broadcast());
                Rc::new(match store.sponsored.get(&thread.peer).filter(|_| of_channel && !known.has_newer) {
                    Some(list) => with_sponsored(rows, list),
                    None => rows,
                })
            })
        });
        let place = ui().places.borrow_mut().remove(&thread);
        let aim = match (place, unread_after) {
            (Some((id, above)), _) => Aim::Row(RowId::Message(id), above),
            (None, Some(_)) => Aim::Row(RowId::Unread, 80.0),
            (None, None) => Aim::End,
        };
        let span = {
            let rows = rows.get_untracked();
            let at = match aim {
                Aim::Row(id, _) => rows.iter().position(|row| row_id(row) == id),
                _ => None,
            };
            match at {
                Some(at) if rows.len() - at > PAGE / 2 => Span {
                    start: message_at(&rows, at.saturating_sub(PAGE / 2), 1),
                    end: if at + PAGE >= rows.len() { None } else { message_at(&rows, at + PAGE, -1) },
                },
                _ => Span::default(),
            }
        };
        let state = Rc::new(ListState {
            thread,
            scroller: NodeRef::new(),
            panel: NodeRef::new(),
            aim: Cell::new(aim),
            expected: Cell::new(-1.0),
            held: RefCell::new(None),
            shown: RefCell::default(),
            wanted: Cell::new(None),
            span: signal(span),
            at_end: signal(true),
            day: signal(String::new()),
            day_turn: Rc::default(),
            rows,
            unsettled: Cell::new(false),
            layout: RefCell::new(None),
            before: RefCell::new(None),
            made: Cell::new(None),
            window: Cell::new((0.0, 0.0)),
        });
        LISTS.with(|lists| lists.borrow_mut().push(state.clone()));
        let gone = state.clone();
        on_cleanup(move || {
            LISTS.with(|lists| lists.borrow_mut().retain(|list| !Rc::ptr_eq(list, &gone)));
            gone.keep_place();
        });
        state
    });

    let back = state.clone();
    use_hook(move || {
        effect(move || {
            if ui().seen.get() > 0 {
                if let Some((offset, _, viewport)) = back.height() {
                    untrack(|| back.read(offset, viewport));
                }
            }
        });
    });
    let jump = state.clone();
    use_hook(move || {
        effect(move || {
            if let Some((at, id, _)) = ui().jump.get() {
                if at == jump.thread {
                    let jump = jump.clone();
                    untrack(move || {
                        // The rows of a chat that was just opened come first.
                        let list = jump.clone();
                        after(Duration::from_millis(20), move || {
                            if list.span.is_alive() {
                                list.go_to(id);
                            }
                        });
                        ui().jump.set(None);
                    });
                }
            }
        });
    });

    let rows = state.rows.get();
    let span = state.span.get();
    let (start, end) = span.range(&rows);
    let shown: Vec<Row> = rows[start..end].to_vec();
    if let Some(id) = state.wanted.get() {
        if rows.iter().any(|row| holds(row, id)) {
            let list = state.clone();
            after(Duration::ZERO, move || {
                if list.span.is_alive() {
                    list.go_to(id);
                }
            });
        }
    }
    // The own messages are always shown, those of others when the newest one was in view.
    let more = last_of_chat(&state.shown.borrow()).map(row_id).zip(last_of_chat(&shown).map(row_id)).is_some_and(|(before, now)| before != now);
    let own = matches!(last_of_chat(&shown), Some(Row::Bubble { messages, .. }) if messages.iter().any(|m| m.outgoing && m.id.server_id().is_none()));
    if more && (own || span.end.is_none() && state.at_end.get_untracked()) {
        state.aim.set(Aim::End);
    }
    state.note_change(&shown, span);
    *state.shown.borrow_mut() = shown.clone();
    let loading = client().read(Part::MESSAGES, |store| {
        store.thread(thread).is_none_or(|thread| thread.loading && thread.messages.is_empty())
    });
    let empty = rows.is_empty();
    let (moved, keys) = (state.clone(), state.clone());
    let elements: Vec<Element> = shown
        .into_iter()
        .map(|row| {
            let key = row_key(&row);
            match row {
                Row::Day { title, .. } => rsx! { NotePart { key, text: title } },
                Row::Unread => rsx! { UnreadRow { key } },
                Row::Service(message) => rsx! { ServiceRow { key, message, look } },
                Row::Bubble { messages, first, last } => rsx! { MessageRow { key, messages, first, last, look } },
                Row::Sponsored(ad) => rsx! { SponsoredRow { key, ad, look } },
                Row::Stranger => rsx! { crate::suggestions::StrangerCard { key, peer: thread.peer } },
            }
        })
        .collect();
    rsx! {
        Grid {
            ScrollViewer {
                node_ref(state.scroller),
                horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                vertical_scroll_bar_visibility: ScrollBarVisibility::Auto,
                focusable: false,
                on_scroll_changed: move |e| ListState::moved(&moved, e.extent_delta(), e.viewport_delta()),
                on_key_down: move |e| {
                    if e.key == KeyName::End {
                        e.set_handled(true);
                        keys.go_to_end();
                    }
                },
                // The place of the panel in this is its place in what scrolls.
                Decorator {
                    StackPanel {
                        node_ref(state.panel),
                        vertical_alignment: VerticalAlignment::Bottom,
                        margin: (0.0, 10.0, 0.0, 8.0),
                        max_width: 1100.0,
                        { in_order(elements) }
                    }
                }
            }
            if empty {
                if loading {
                    Border {
                        width: 48.0,
                        height: 48.0,
                        corner_radius: 24.0,
                        background: color(theme().palette().surface_elevated),
                        Spinner {}
                    }
                } else {
                    EmptyChat { thread }
                }
            }
            DayMark { title: state.day }
            UnseenButtons { thread, at_end: state.at_end }
            EndButton { thread, at_end: state.at_end, go: act({ let state = state.clone(); move || state.go_to_end() }) }
        }
    }
}

impl ListState {
    fn moved(this: &Rc<Self>, extent: Vector, viewport: Vector) {
        if !this.span.is_alive() {
            return;
        }
        this.follow_layout();
        let changed = extent.y != 0.0 || viewport.y != 0.0 || viewport.x != 0.0;
        if changed {
            this.settle();
            this.unsettled.set(true);
        }
        // What opens below the messages pushes them up. A window that changes its size does not.
        let window = ui().size.get_untracked();
        let same_window = this.window.replace(window) == window;
        if viewport.y != 0.0 && viewport.x == 0.0 && same_window && this.aim.get() == Aim::End {
            if let Some(panel) = this.panel.get() {
                motion::moved_from(&panel, 0.0, -viewport.y);
            }
        }
        this.moved_to(changed);
    }

    /// Goes to the place again when the rows are where they belong, before they are drawn.
    fn follow_layout(self: &Rc<Self>) {
        if self.layout.borrow().is_some() {
            return;
        }
        let Some(panel) = self.panel.get() else { return };
        let list = Rc::downgrade(self);
        let follow = panel.layout_updated(move || {
            if let Some(list) = list.upgrade().filter(|list| list.span.is_alive()) {
                if list.unsettled.take() {
                    list.settle();
                }
                list.play_change();
            }
        });
        *self.layout.borrow_mut() = Some(follow);
    }

    fn moved_to(&self, changed: bool) {
        let Some((offset, _, _)) = self.height() else { return };
        let ours = (offset - self.expected.get()).abs() < 1.0;
        self.look(!changed && !ours);
        if !changed || self.held.borrow().is_none() {
            self.hold();
        }
    }

    /// Remembers the place for the next time the chat is opened.
    fn keep_place(&self) {
        if self.aim.get() == Aim::End || self.at_end.is_alive() && self.at_end.get_untracked() {
            return;
        }
        let held = self.held.borrow().clone();
        let (Some((child, place)), Some(panel)) = (held, self.panel.get()) else { return };
        let children = panel.children();
        let Some(at) = (0..children.count()).find(|at| children.get(*at) == child) else { return };
        let shown = self.shown.borrow();
        if let Some(RowId::Message(id)) = shown.get(at).map(row_id) {
            ui().places.borrow_mut().insert(self.thread, (id, place));
        }
    }
}

/// The day of the messages at the top, while the list moves.
#[component(rerender)]
fn DayMark(title: Signal<String>) -> Element {
    let text = title.get();
    let p = theme().palette();
    let shown = !text.is_empty();
    let last = use_hook(|| RefCell::new(String::new()));
    if shown {
        *last.borrow_mut() = text;
    }
    let text = last.borrow().clone();
    rsx! {
        Border {
            vertical_alignment: VerticalAlignment::Top,
            horizontal_alignment: HorizontalAlignment::Center,
            margin: (0.0, 8.0),
            padding: (11.0, 4.0),
            corner_radius: 13.0,
            is_hit_test_visible: false,
            background: color(p.service_bg),
            with(|mark| motion::comes_and_goes(mark, Way::Drop)),
            is_visible: shown,
            { strong(text, Font::CAPTION, p.service_text) }
        }
    }
}

/// Goes to the newest message, and shows how many are new.
#[component(rerender)]
fn EndButton(thread: ThreadKey, at_end: Signal<bool>, go: Act) -> Element {
    let p = theme().palette();
    let unread = use_memo(move || {
        client().read(Part::CHATS, |store| {
            let Some(chat) = store.chats.get(&thread.peer) else { return 0 };
            match thread.topic {
                Some(topic) => chat.topics.iter().find(|known| known.id == topic).map_or(0, |topic| topic.unread),
                None => chat.unread,
            }
        })
    });
    let unread = unread.get();
    let shown = !at_end.get();
    rsx! {
        Grid {
            horizontal_alignment: HorizontalAlignment::Right,
            vertical_alignment: VerticalAlignment::Bottom,
            margin: (0.0, 0.0, 18.0, 14.0),
            with(|button| motion::comes_and_goes(button, Way::Mark)),
            is_visible: shown,
            Button {
                class: "plain",
                width: 44.0,
                height: 44.0,
                corner_radius: 22.0,
                margin: (0.0, 8.0, 0.0, 0.0),
                ToolTip.tip: "Scroll to bottom",
                AutomationProperties.name: "Scroll to bottom",
                on_click: move |_| go(),
                Border {
                    width: 44.0,
                    height: 44.0,
                    corner_radius: 22.0,
                    background: color(p.surface_elevated),
                    border_brush: color(p.border_subtle),
                    border_thickness: 1.0,
                    Icon { path: icons::DOWN, size: 20.0, color: p.text_secondary }
                }
            }
            if unread > 0 {
                Decorator {
                    horizontal_alignment: HorizontalAlignment::Center,
                    vertical_alignment: VerticalAlignment::Top,
                    is_hit_test_visible: false,
                    margin: (0.0, 20.0 - room(20.0, &[Font::SMALL]), 0.0, 0.0),
                    Badge { text: time::compact_count(unread) }
                }
            }
        }
    }
}

/// Goes to the next message that mentions the user, and to the next one somebody reacted to.
#[component(rerender)]
fn UnseenButtons(thread: ThreadKey, at_end: Signal<bool>) -> Element {
    let counts = use_memo(move || {
        client().read(Part::CHATS, |store| store.chats.get(&thread.peer).map_or((0, 0), |chat| (chat.unread_mentions, chat.unread_reactions)))
    });
    let (mentions, reactions) = counts.get();
    if mentions == 0 && reactions == 0 {
        return border().is_visible(false).into_element();
    }
    rsx! {
        StackPanel {
            horizontal_alignment: HorizontalAlignment::Right,
            vertical_alignment: VerticalAlignment::Bottom,
            margin: (0.0, 0.0, 18.0, if at_end.get() { 14.0 } else { 74.0 }),
            spacing: 4.0,
            if reactions > 0 {
                UnseenButton { key: "reactions", thread, what: Unseen::Reactions, count: reactions }
            }
            if mentions > 0 {
                UnseenButton { key: "mentions", thread, what: Unseen::Mentions, count: mentions }
            }
        }
    }
}

#[component(rerender)]
fn UnseenButton(thread: ThreadKey, what: Unseen, count: i32) -> Element {
    let p = theme().palette();
    let (tip, all) = match what {
        Unseen::Mentions => ("Go to the next mention", "Mark all mentions as read"),
        Unseen::Reactions => ("Go to the next reaction", "Mark all reactions as read"),
    };
    let place: NodeRef<Grid> = use_hook(NodeRef::new);
    rsx! {
        Grid {
            node_ref(place),
            with(|button| motion::comes_and_goes(button, Way::Mark)),
            on_context_requested: move |e| {
                e.set_handled(true);
                if let Some(place) = place.get() {
                    show_menu(&place.upcast(), true, vec![entry(icons::CHECK, all, move || client().see_all(thread, what))]);
                }
            },
            Button {
                class: "plain",
                width: 44.0,
                height: 44.0,
                corner_radius: 22.0,
                margin: (0.0, 8.0, 0.0, 0.0),
                ToolTip.tip: tip,
                AutomationProperties.name: tip,
                on_click: move |_| client().next_unseen(thread, what, move |id| {
                    ui().open_message(thread, id);
                    client().saw(thread, id, id);
                }),
                Border {
                    width: 44.0,
                    height: 44.0,
                    corner_radius: 22.0,
                    background: color(p.surface_elevated),
                    border_brush: color(p.border_subtle),
                    border_thickness: 1.0,
                    if what == Unseen::Mentions {
                        { strong("@", Font::TITLE, p.text_secondary).horizontal_alignment(HorizontalAlignment::Center).vertical_alignment(VerticalAlignment::Center) }
                    } else {
                        Decorator {
                            horizontal_alignment: HorizontalAlignment::Center,
                            vertical_alignment: VerticalAlignment::Center,
                            Icon { path: icons::HEART, size: 21.0, color: p.text_secondary }
                        }
                    }
                }
            }
            Decorator {
                horizontal_alignment: HorizontalAlignment::Center,
                vertical_alignment: VerticalAlignment::Top,
                is_hit_test_visible: false,
                margin: (0.0, 20.0 - room(20.0, &[Font::SMALL]), 0.0, 0.0),
                Badge { text: time::compact_count(count) }
            }
        }
    }
}

/// What an empty chat shows.
#[component(rerender)]
fn EmptyChat(thread: ThreadKey) -> Element {
    let p = theme().palette();
    let (title, text) = client().read(Part::CHATS, |store| match store.chats.get(&thread.peer) {
        Some(chat) if chat.kind == ChatKind::Saved => (
            "Your cloud storage",
            "Forward messages here or send media and files. They are available on all your devices.".to_string(),
        ),
        Some(chat) if chat.kind == ChatKind::Bot && !chat.about.is_empty() => ("What can this bot do?", chat.about.clone()),
        Some(chat) if chat.is_broadcast() => ("Nothing posted yet", "Posts in this channel will appear here.".to_string()),
        Some(chat) if chat.is_group() => ("No messages yet", "Send the first message to this group.".to_string()),
        _ => ("No messages yet", "Send a message or a sticker to say hello.".to_string()),
    });
    rsx! {
        Border {
            background: color(p.surface_elevated),
            corner_radius: Radius::DIALOG,
            padding: (22.0, 18.0),
            max_width: 320.0,
            horizontal_alignment: HorizontalAlignment::Center,
            vertical_alignment: VerticalAlignment::Center,
            StackPanel {
                spacing: 6.0,
                { strong(title, Font::TITLE, p.text_primary).horizontal_alignment(HorizontalAlignment::Center) }
                { words(text, Font::BODY, p.text_secondary).text_alignment(TextAlignment::Center) }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferrogram_core::RichText;

    fn rows(count: i32) -> Vec<Row> {
        let mut rows = vec![Row::Day { key: 1, title: "Today".into() }];
        rows.extend((1..=count).map(|id| {
            let mut message = Message::new(MessageId::server(id), PeerId::user(1), 1_000_000 + id as i64);
            message.body = RichText::plain("text");
            Row::Bubble { messages: vec![MessageRef::new(message)], first: true, last: true }
        }));
        rows
    }

    #[test]
    fn without_a_start_the_last_rows_are_shown() {
        let rows = rows(200);
        assert_eq!(Span::default().range(&rows), (201 - PAGE, 201));
        assert_eq!(Span::default().range(&rows[..10]), (0, 10));
        assert_eq!(Span::default().range(&[]), (0, 0));
    }

    #[test]
    fn a_few_messages_come_and_go_and_another_part_of_the_chat_does_not() {
        let keys = |ids: std::ops::Range<i64>| ids.map(Key::from).collect::<Vec<_>>();
        let (new, gone) = come_and_gone(&keys(1..10), &keys(1..11)).unwrap();
        assert_eq!((vec![Key::from(10_i64)], Vec::<usize>::new()), (new, gone));
        let (new, gone) = come_and_gone(&keys(1..10), &keys(2..10)).unwrap();
        assert_eq!((0, vec![0]), (new.len(), gone));
        // Older messages were loaded, others are shown, and a history was cleared but for one.
        assert!(come_and_gone(&keys(50..100), &keys(1..100)).is_none());
        assert!(come_and_gone(&keys(1..50), &keys(50..100)).is_none());
        assert!(come_and_gone(&keys(1..50), &keys(49..50)).unwrap().1.is_empty());
    }

    #[test]
    fn what_is_still_being_sent_does_not_hide_what_was_read() {
        let rows = rows(3);
        let sending = MessageId::server(3).pending_after(1);
        let row = |ids: &[MessageId]| Row::Bubble {
            messages: ids.iter().map(|id| MessageRef::new(Message::new(*id, PeerId::user(1), 0))).collect(),
            first: true,
            last: true,
        };
        assert_eq!(known_in(&rows[3]), Some(MessageId::server(3)));
        assert_eq!(known_in(&row(&[sending])), None);
        assert_eq!(known_in(&row(&[MessageId::server(2), sending])), Some(MessageId::server(2)));
        assert_eq!(known_in(&rows[0]), None);
    }

    #[test]
    fn a_span_stays_at_its_messages_when_older_ones_arrive() {
        let all = rows(200);
        let span = Span { start: Some(MessageId::server(100)), end: Some(MessageId::server(150)) };
        let (start, end) = span.range(&all);
        assert!(holds(&all[start], MessageId::server(100)) && holds(&all[end - 1], MessageId::server(150)));
        let fewer: Vec<Row> = all[60..].to_vec();
        let (start, end) = span.range(&fewer);
        assert!(holds(&fewer[start], MessageId::server(100)) && holds(&fewer[end - 1], MessageId::server(150)));
    }

    #[test]
    fn the_first_message_of_a_day_takes_the_day_with_it() {
        let rows = rows(5);
        let span = Span { start: Some(MessageId::server(1)), end: None };
        assert_eq!(span.range(&rows), (0, 6));
    }
}
