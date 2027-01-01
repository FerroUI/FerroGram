//! A list of rows of one height that makes only the rows that can be seen.

use ferroui_base::layout::VerticalAlignment;
use ferroui_controls::primitives::ScrollBarVisibility;
use ferroui_controls::ScrollViewer;
use ferroui_view::prelude::*;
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
    let rows: Vec<(Key, Element, f64)> = (from..to)
        .map(|index| {
            let (key, element) = (row.0)(index);
            (key, element, index as f64 * row_height)
        })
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
                        Border {
                            key: row.0,
                            height: row_height,
                            vertical_alignment: VerticalAlignment::Top,
                            margin: (0.0, row.2, 0.0, 0.0),
                            { row.1 }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::visible;

    #[test]
    fn the_rows_in_sight_are_made_with_some_around_them() {
        assert_eq!(visible(0.0, 640.0, 64.0, 1000), (0, 16));
        let (from, to) = visible(6400.0, 640.0, 64.0, 1000);
        assert!(from <= 96 && to >= 112 && to - from < 30, "{from} {to}");
        assert_eq!(visible(0.0, 640.0, 64.0, 3), (0, 3));
        assert_eq!(visible(99999.0, 640.0, 64.0, 10), (10, 10));
    }
}
