//! A list of rows of one height that makes only the rows that can be seen.

use ferroui_base::layout::VerticalAlignment;
use ferroui_controls::primitives::ScrollBarVisibility;
use ferroui_controls::ScrollViewer;
use crate::motion::{self, Way};
use ferroui_view::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Makes the row with a number: what it is known by and what it shows.
#[derive(Clone)]
pub struct RowMaker(pub Rc<dyn Fn(usize) -> (Key, Element)>);

/// The rows to make for a place in the list, with some before and after it.
pub fn visible(offset: f64, height: f64, row: f64, count: usize) -> (usize, usize) {
    const STEP: usize = 4;
    let first = (offset.max(0.0) / row) as usize;
    let last = ((offset.max(0.0) + height.max(0.0)) / row).ceil() as usize;
    let from = (first / STEP * STEP).saturating_sub(STEP);
    (from.min(count), ((last / STEP + 2) * STEP).min(count))
}

/// New rows among those that were there: this many come in one by one, more are another list.
const NEW: usize = 3;

/// Which of `next` were not there before, when the rows at the places from `from` on were `known`.
/// A row that comes into sight because the list is scrolled is none of them.
fn fresh(known: &[Key], from: usize, next: &[(Key, usize)]) -> Vec<usize> {
    let within = |at: usize| at >= from && at < from + known.len();
    let new: Vec<usize> = next.iter().filter(|(key, at)| within(*at) && !known.contains(key)).map(|(_, at)| *at).collect();
    if new.len() > NEW { Vec::new() } else { new }
}

/// A row in its place. When the list changes around it, it goes to its new place from the old one.
#[component(rerender, always)]
fn Place(top: f64, height: f64, fresh: bool, children: Element) -> Element {
    let row: NodeRef<Border> = use_hook(NodeRef::new);
    let last = use_hook(|| Rc::new(Cell::new(top)));
    let before = last.replace(top);
    if before != top {
        if let Some(row) = row.get() {
            motion::moved_from(&row, 0.0, before - top);
        }
    }
    rsx! {
        Border {
            node_ref(row),
            with(move |row| {
                if fresh {
                    motion::arrives_once(row, Way::Fade);
                }
            }),
            height,
            vertical_alignment: VerticalAlignment::Top,
            margin: (0.0, top, 0.0, 0.0),
            { children }
        }
    }
}

/// `above` scrolls with the rows; `near_end` is called when the last rows come into sight.
#[component(rerender, always)]
pub fn Rows(
    count: usize,
    row_height: f64,
    row: RowMaker,
    #[prop(default = None)] above: Option<Element>,
    #[prop(default = None)] near_end: Option<Rc<dyn Fn()>>,
    #[prop(default = 0.0)] end_space: f64,
) -> Element {
    let viewer: NodeRef<ScrollViewer> = use_hook(NodeRef::new);
    let range = use_signal(|| (0_usize, 28_usize));
    let (from, to) = range.get();
    // The list may have become shorter.
    let (from, to) = (from.min(count), to.min(count));
    let from = if from == to { to.saturating_sub(28) } else { from };
    let made: Vec<(Key, Element)> = (from..to).map(|index| (row.0)(index)).collect();
    let known = use_hook(|| Rc::new(RefCell::new((0_usize, Vec::<Key>::new()))));
    let keys: Vec<(Key, usize)> = made.iter().enumerate().map(|(at, (key, _))| (key.clone(), from + at)).collect();
    let new = fresh(&known.borrow().1, known.borrow().0, &keys);
    *known.borrow_mut() = (from, keys.into_iter().map(|(key, _)| key).collect());
    let rows: Vec<(Key, Element, f64, bool)> = made
        .into_iter()
        .enumerate()
        .map(|(at, (key, element))| (key, element, (from + at) as f64 * row_height, new.contains(&(from + at))))
        .collect();

    rsx! {
        ScrollViewer {
            node_ref(viewer),
            horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
            vertical_scroll_bar_visibility: ScrollBarVisibility::Auto,
            on_scroll_changed: move |_| {
                if let Some(viewer) = viewer.get() {
                    let offset = viewer.offset().y;
                    let next = visible(offset, viewer.viewport().height, row_height, count);
                    range.set_if_changed(next);
                    if let Some(near_end) = &near_end {
                        if offset + viewer.viewport().height * 2.0 >= viewer.extent().height {
                            near_end();
                        }
                    }
                }
            },
            StackPanel {
                { above }
                Panel {
                    height: count as f64 * row_height + end_space,
                    for row in rows {
                        Place { key: row.0, top: row.2, height: row_height, fresh: row.3, { row.1 } }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{fresh, visible};
    use ferroui_view::prelude::Key;

    fn keys(ids: &[i64]) -> Vec<Key> {
        ids.iter().map(|id| Key::from(*id)).collect()
    }

    fn at(from: usize, ids: &[i64]) -> Vec<(Key, usize)> {
        ids.iter().enumerate().map(|(at, id)| (Key::from(*id), from + at)).collect()
    }

    #[test]
    fn only_a_row_that_is_new_to_the_list_comes_in() {
        // A new chat at the top, and one that only moved there.
        assert_eq!(vec![0], fresh(&keys(&[1, 2, 3]), 0, &at(0, &[9, 1, 2, 3])));
        assert!(fresh(&keys(&[1, 2, 3]), 0, &at(0, &[3, 1, 2])).is_empty());
        // Scrolled: the rows below those that were made are not new.
        assert!(fresh(&keys(&[1, 2, 3]), 0, &at(2, &[3, 4, 5])).is_empty());
        // Another list, and the first one.
        assert!(fresh(&keys(&[1, 2, 3, 4]), 0, &at(0, &[5, 6, 7, 8])).is_empty());
        assert!(fresh(&[], 0, &at(0, &[1, 2])).is_empty());
    }

    #[test]
    fn the_rows_in_sight_are_made_with_some_around_them() {
        assert_eq!(visible(0.0, 640.0, 64.0, 1000), (0, 16));
        let (from, to) = visible(6400.0, 640.0, 64.0, 1000);
        assert!(from <= 96 && to >= 112 && to - from < 30, "{from} {to}");
        assert_eq!(visible(0.0, 640.0, 64.0, 3), (0, 3));
        assert_eq!(visible(99999.0, 640.0, 64.0, 10), (10, 10));
    }
}
