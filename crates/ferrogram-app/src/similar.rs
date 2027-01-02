//! Channels and bots that are like another one.

use crate::common::*;
use crate::info::back;
use crate::people::{PeerAction, PeerRow};
use ferrogram_controls::reading::room;
use ferrogram_core::Similar;

fn of(peer: PeerId) -> Similar {
    client().read(Part::CHATS, |store| store.similar.get(&peer).cloned()).unwrap_or_default()
}

/// The row of a profile that leads to them.
#[component(rerender)]
pub fn SimilarRow(peer: PeerId, bot: bool) -> Element {
    use_hook(move || client().load_similar(peer));
    let similar = of(peer);
    if similar.list.is_empty() {
        return border().is_visible(false).into_element();
    }
    rsx! {
        Card {
            LinkRow {
                icon: if bot { icons::DEVICES } else { icons::CHANNEL },
                title: if bot { "Similar bots" } else { "Similar channels" },
                value: time::grouped(similar.list.len() as i32 + similar.hidden),
                leads: true,
                press: act(move || ui().push_right(RightPage::Similar(peer))),
            }
        }
    }
}

#[component(rerender)]
pub fn SimilarPage(peer: PeerId) -> Element {
    use_hook(move || client().load_similar(peer));
    let p = theme().palette();
    let similar = of(peer);
    let bot = peer.is_user();
    let open = PeerAction(Rc::new(move |peer| ui().open_peer(peer)));
    let rows: Vec<Element> = similar.list.iter().map(|&other| rsx! { PeerRow { key: other.0, peer: other, press: open.clone() } }).collect();
    let more = match similar.hidden {
        0 => String::new(),
        count => format!("Telegram Premium shows {} more.", time::grouped(count)),
    };
    rsx! {
        Page {
            title: if bot { "Similar bots" } else { "Similar channels" },
            back: back(),
            StackPanel {
                Card { StackPanel { { rows } } }
                { words(more.clone(), Font::CAPTION, p.text_secondary).margin((14.0, 2.0)).is_visible(!more.is_empty()) }
            }
        }
    }
}

/// Above a channel that was just joined: others that its readers like.
#[component(rerender)]
pub fn SimilarBar(peer: PeerId) -> Element {
    let p = theme().palette();
    let shown = client().read(Part::CHATS, |store| store.just_joined == Some(peer) && store.similar.get(&peer).is_some_and(|similar| !similar.list.is_empty()));
    // What is shown stays while it fades.
    let last = use_hook(|| Rc::new(std::cell::RefCell::new(Vec::<PeerId>::new())));
    if shown {
        *last.borrow_mut() = of(peer).list;
    }
    let list = last.borrow().clone();
    if list.is_empty() {
        return border().is_visible(false).into_element();
    }
    let faces: Vec<Element> = list.into_iter().map(|other| rsx! { SimilarFace { key: other.0, peer: other } }).collect();
    rsx! {
        Border {
            is_visible: shown,
            with(|bar| motion::comes_and_goes(bar, Way::Drop)),
            background: color(p.header_bg),
            border_brush: color(p.divider),
            border_thickness: (0.0, 0.0, 0.0, 1.0),
            StackPanel {
                margin: (0.0, 6.0, 0.0, 8.0),
                Grid {
                    column_definitions: "*,Auto",
                    margin: (16.0, 0.0, 8.0, 0.0),
                    { strong("Similar channels", Font::CAPTION, p.text_secondary).horizontal_alignment(HorizontalAlignment::Left) }
                    Decorator { Grid.column: 1, IconButton { icon: icons::CLOSE, tip: "Hide", size: 28.0, glyph_size: 14.0, press: act(|| client().hide_similar()) } }
                }
                ScrollViewer {
                    horizontal_scroll_bar_visibility: ScrollBarVisibility::Hidden,
                    vertical_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                    StackPanel { orientation: Orientation::Horizontal, margin: (8.0, 0.0), { faces } }
                }
            }
        }
    }
}

#[component(rerender)]
fn SimilarFace(peer: PeerId) -> Element {
    let p = theme().palette();
    let (name, members) = client().read(Part::CHATS, |store| (store.peer_name(peer), store.chats.get(&peer).map_or(0, |chat| chat.member_count)));
    rsx! {
        Button {
            class: "row",
            width: 92.0,
            height: room(92.0, &[Font::CAPTION, Font::SMALL]),
            padding: (4.0, 4.0),
            corner_radius: Radius::SURFACE,
            ToolTip.tip: name.clone(),
            on_click: move |_| ui().open_peer(peer),
            StackPanel {
                spacing: 3.0,
                horizontal_alignment: HorizontalAlignment::Center,
                Decorator { horizontal_alignment: HorizontalAlignment::Center, PeerFace { peer, size: 46.0 } }
                { line(name.clone(), Font::CAPTION, p.text_primary).max_width(82.0) }
                { line(if members > 0 { time::compact_count(members) } else { String::new() }, Font::SMALL, p.text_secondary) }
            }
        }
    }
}
