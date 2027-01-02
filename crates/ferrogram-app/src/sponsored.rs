//! The messages of advertisers: below the posts of a channel, above the chat of a bot, over the
//! videos of a channel, and in the search.
//!
//! They look like what stands around them and are always marked as what they are. Where one leads is
//! asked first, unless it stays inside Telegram.

use crate::bubble::ChatLook;
use crate::common::*;
use crate::dialogs::{close, Sheet};
use crate::media::{inks, picture_size, PartButton};
use crate::people::{PeerAction, PeerRow};
use ferrogram_client::host::{after, host};
use ferrogram_client::ReportStep;
use ferrogram_controls::text_view::TextPress;
use ferrogram_core::sponsored::{as_message, is_of_telegram};
use ferrogram_core::{EntityKind, RichText, SponsorInfo, Sponsored, SponsoredId, SponsoredList, SponsoredPeer};
use ferroui_base::CornerRadius as Corners;
use std::cell::{Cell, RefCell};
use std::time::Duration;

/// Opens an address of an advertiser.
fn open(url: &str) {
    if is_of_telegram(url) {
        return ui().follow(url);
    }
    let address = url.to_string();
    ui().ask("Open this link?", url, "Open", false, move || host().open_url(&address));
}

/// Follows a sponsored message. `media` by its picture, `whole` from over the whole window.
pub fn follow(ad: &Sponsored, media: bool, whole: bool) {
    client().pressed_sponsored(&ad.id, media, whole);
    open(&ad.url);
}

fn entries(id: &SponsoredId, sponsor: &SponsorInfo, can_report: bool) -> Vec<Entry> {
    let mut entries = Vec::new();
    if !sponsor.is_empty() {
        let sponsor = sponsor.clone();
        entries.push(entry(icons::INFO, "Sponsor info", move || ui().show(Dialog::Sponsor(sponsor.clone()))));
    }
    entries.push(entry(icons::EYE, "What is this?", || {
        let text = "Telegram shows messages like this one in public channels and in the chats of bots. They are chosen by what the channel is about and not by who reads it. FerroGram passes them on as they are and earns nothing from them.";
        ui().ask("Sponsored messages", text, "Learn more", false, || host().open_url("https://promote.telegram.org"));
    }));
    if can_report {
        let id = id.clone();
        entries.push(danger(icons::WARNING, "Report", move || ui().show(Dialog::ReportSponsored(id.clone()))));
    }
    entries
}

/// What counts as seen once the whole of it was on the screen, with the window in front.
#[component(rerender, always)]
fn Counted(id: SponsoredId, children: Element) -> Element {
    let node: NodeRef<Decorator> = use_hook(NodeRef::new);
    let view = use_hook(|| Rc::new(Cell::new(ferroui_base::Rect::default())));
    let known = view.clone();
    let look: Rc<dyn Fn()> = use_hook(move || {
        let seen = Cell::new(false);
        let look: Rc<dyn Fn()> = Rc::new(move || {
            let Some(node) = node.get().filter(|_| !seen.get()) else { return };
            let (size, view) = (node.bounds(), known.get());
            // Half a pixel may be lost to rounding.
            let whole = view.x <= 0.5 && view.y <= 0.5 && view.right() >= size.width - 0.5 && view.bottom() >= size.height - 0.5;
            if whole && size.width > 0.0 && size.height > 0.0 && client().is_seen() && node.is_effectively_visible() {
                seen.set(true);
                SEEN.set(SEEN.get() + 1);
                client().saw_sponsored(&id);
            }
        });
        // The window may come to the front later.
        let again = look.clone();
        effect(move || {
            if ui().seen.get() > 0 {
                untrack(|| again());
            }
        });
        look
    });
    rsx! {
        Decorator {
            node_ref(node),
            with(move |part| {
                let (view, look) = (view.clone(), look.clone());
                part.effective_viewport_changed(move |e| {
                    view.set(e.effective_viewport());
                    look();
                })
                .detach();
            }),
            { children }
        }
    }
}

ferroui_base::ferro_thread_local! {
    /// How many were seen, for the checks.
    static SEEN: Cell<u32> = const { Cell::new(0) };
}

pub fn seen() -> u32 {
    SEEN.get()
}

#[component(rerender)]
fn MoreButton(id: SponsoredId, sponsor: SponsorInfo, can_report: bool, tint: u32) -> Element {
    let place: NodeRef<Decorator> = use_hook(NodeRef::new);
    let open = act(move || {
        if let Some(place) = place.get() {
            show_menu(&place.upcast(), false, entries(&id, &sponsor, can_report));
        }
    });
    rsx! {
        Decorator {
            node_ref(place),
            vertical_alignment: VerticalAlignment::Center,
            IconButton { icon: icons::MORE, tip: "More", size: 28.0, glyph_size: 16.0, tint, press: open }
        }
    }
}

// ---- In a channel ---------------------------------------------------------------------------

/// A sponsored message among the posts of a channel.
#[component(rerender)]
pub fn SponsoredRow(ad: Rc<Sponsored>, look: ChatLook) -> Element {
    let theme = theme();
    let p = theme.palette();
    let i = inks(theme, false);
    let accent = ad.color.map_or(i.accent, |color| theme.peer(color));
    let size = client().settings.with(|settings| settings.text_size as f64);
    let most = look.most.min(430.0);
    let row: NodeRef<Border> = use_hook(NodeRef::new);
    let side = if look.phone { 8.0 } else { 16.0 };
    let face = ad.photo.as_ref().and_then(|photo| ready(&photo.preview.file, 128));
    let picture = ad.media.as_ref().and_then(|media| match media {
        Media::Photo(photo) => Some((photo.full.clone(), false)),
        Media::Document(document) => document.thumb.clone().map(|thumb| (thumb, matches!(document.kind, DocumentKind::Video { .. }))),
        _ => None,
    });
    let mut look_of_text = TextLook::bubble(theme, size, false);
    look_of_text.link = accent;
    let text_press = {
        let ad = ad.clone();
        TextPress::new(move |kind, text| {
            client().pressed_sponsored(&ad.id, false, false);
            match kind {
                EntityKind::TextUrl(url) => open(url),
                EntityKind::Url => open(&ferrogram_core::text::with_scheme(text)),
                EntityKind::Mention => ui().follow(&format!("https://t.me/{}", text.trim_start_matches('@'))),
                _ => open(&ad.url),
            }
        })
    };
    let (by_title, by_button, by_media) = (ad.clone(), ad.clone(), ad.clone());
    let peer = look.key.peer;
    let (menu_id, menu_sponsor, can_report) = (ad.id.clone(), ad.sponsor.clone(), ad.can_report);
    let inner = most - 24.0;
    rsx! {
        Border {
            node_ref(row),
            background: color(0),
            padding: (side, 10.0, side, 4.0),
            on_context_requested: move |e| {
                e.set_handled(true);
                if let Some(row) = row.get() {
                    show_menu(&row.upcast(), true, entries(&menu_id, &menu_sponsor, can_report));
                }
            },
            Grid {
                max_width: most,
                horizontal_alignment: HorizontalAlignment::Left,
                Surface { fill: p.bubble_in_bg, shadow: p.bubble_shadow, edge: p.bubble_edge, corners: Corners::new(16.0, 16.0, 16.0, 5.0) }
                StackPanel {
                    margin: (12.0, 8.0, 12.0, 11.0),
                    spacing: 7.0,
                    Grid {
                        column_definitions: "*,Auto",
                        Button {
                            class: "veil",
                            horizontal_alignment: HorizontalAlignment::Left,
                            on_click: move |_| follow(&by_title, false, false),
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 10.0,
                                if let Some(face) = face {
                                    Border { width: 36.0, height: 36.0, Picture { source: Some(face), radius: Corners::uniform(18.0) } }
                                }
                                StackPanel {
                                    vertical_alignment: VerticalAlignment::Center,
                                    spacing: 1.0,
                                    { strong(ad.title.clone(), Font::BODY, accent).horizontal_alignment(HorizontalAlignment::Left) }
                                    { line(ad.mark(), Font::CAPTION, i.second).horizontal_alignment(HorizontalAlignment::Left) }
                                }
                            }
                        }
                        Decorator {
                            Grid.column: 1,
                            margin: (10.0, 0.0, -6.0, 0.0),
                            vertical_alignment: VerticalAlignment::Top,
                            MoreButton { id: ad.id.clone(), sponsor: ad.sponsor.clone(), can_report: ad.can_report, tint: i.second }
                        }
                    }
                    if let Some((picture, video)) = picture {
                        SponsoredPicture { ad: by_media, picture, video, peer, most: inner }
                    }
                    Counted { id: ad.id.clone(), FormattedText { body: ad.body.clone(), look: look_of_text, press: Some(text_press) } }
                    if !ad.button.is_empty() {
                        PartButton { text: ad.button.clone(), outgoing: false, press: act(move || follow(&by_button, false, false)) }
                    }
                }
            }
        }
    }
}

/// The picture or the video of a sponsored message. A video is opened over the whole window.
#[component(rerender)]
fn SponsoredPicture(ad: Rc<Sponsored>, picture: ferrogram_core::Picture, video: bool, peer: PeerId, most: f64) -> Element {
    let (width, height) = picture_size(picture.width, picture.height, most);
    let source = ready(&picture.file, 800);
    let small = picture.tiny.as_ref().map(|tiny| PictureKey::new(tiny, 0));
    let home = crate::ui::home_of(&as_message(&ad, peer, 0));
    rsx! {
        Button {
            class: "veil",
            AutomationProperties.name: if video { "Video of the ad" } else { "Picture of the ad" },
            corner_radius: Radius::SURFACE,
            on_click: move |_| {
                if !video {
                    return follow(&ad, true, false);
                }
                client().pressed_sponsored(&ad.id, true, false);
                ui().view_sponsored(ad.clone(), as_message(&ad, peer, time::now()));
            },
            Grid {
                with(move |picture| motion::lives(picture, home.clone())),
                width,
                height,
                Picture { source, small, fit: Fit::Cover, radius: Corners::uniform(Radius::SURFACE) }
                if video {
                    crate::media::TransferMark { progress: None, icon: icons::PLAY, size: 52.0 }
                }
            }
        }
    }
}

// ---- In the chat of a bot -------------------------------------------------------------------

/// The bar above the chat of a bot.
#[component(rerender)]
pub fn SponsoredBar(peer: PeerId) -> Element {
    let theme = theme();
    let p = theme.palette();
    let ad = use_memo(move || {
        client().read(Part::MESSAGES.and(Part::CHATS), |store| {
            let bot = store.chats.get(&peer).is_some_and(|chat| chat.kind == ferrogram_core::ChatKind::Bot);
            store.sponsored.get(&peer).filter(|_| bot).and_then(|list| list.messages.first().cloned())
        })
    });
    let Some(ad) = ad.get() else { return border().into_element() };
    let accent = ad.color.map_or(p.accent_light, |color| theme.peer(color));
    let thumb = ad.photo.as_ref().and_then(|photo| ready(&photo.preview.file, 96));
    let pressed = ad.clone();
    rsx! {
        Border {
            key: format!("{:?}", ad.id),
            with(|bar| motion::arrives(bar, Way::Drop)),
            background: color(p.header_bg),
            border_brush: color(p.divider),
            border_thickness: (0.0, 0.0, 0.0, 1.0),
            Grid {
                column_definitions: "*,Auto",
                Button {
                    class: "row",
                    corner_radius: 0.0,
                    on_click: move |_| follow(&pressed, false, false),
                    Grid {
                        column_definitions: "*,Auto",
                        margin: (14.0, 7.0),
                        StackPanel {
                            spacing: 1.0,
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 6.0,
                                { strong(if ad.recommended { "Recommended" } else { "Ad" }, Font::CAPTION, accent) }
                                { strong(ad.title.clone(), Font::CAPTION, p.text_primary) }
                            }
                            Counted { id: ad.id.clone(), { words(ad.body.text.clone(), Font::BODY - 0.5, p.text_primary) } }
                        }
                        if let Some(thumb) = thumb {
                            Decorator { Grid.column: 1, width: 38.0, height: 38.0, margin: (10.0, 0.0, 0.0, 0.0), Picture { source: Some(thumb), radius: Corners::uniform(6.0) } }
                        }
                    }
                }
                Decorator { Grid.column: 1, margin: (0.0, 0.0, 8.0, 0.0), MoreButton { id: ad.id.clone(), sponsor: ad.sponsor.clone(), can_report: ad.can_report, tint: p.text_secondary } }
            }
        }
    }
}

// ---- Over a video ---------------------------------------------------------------------------

/// Where the messages over the videos of a channel are. Their time runs only while a video plays.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Turn {
    /// Which one comes next, or is shown.
    at: usize,
    shown: bool,
    /// The seconds since the last change.
    played: f64,
}

impl Turn {
    /// What is there after some more seconds of the video.
    fn after(mut self, seconds: f64, list: &SponsoredList) -> Self {
        let Some(ad) = list.messages.get(self.at) else { return self };
        self.played += seconds;
        let wait = if self.at == 0 { list.delays.0 } else { list.delays.1 };
        match self.shown {
            false if self.played >= wait as f64 => Turn { shown: true, played: 0.0, ..self },
            true if self.played >= ad.seconds.1.max(1) as f64 => self.hidden(),
            _ => self,
        }
    }

    fn hidden(self) -> Self {
        Turn { at: self.at + 1, shown: false, played: 0.0 }
    }

    fn can_hide(&self, list: &SponsoredList) -> bool {
        list.messages.get(self.at).is_some_and(|ad| self.shown && self.played >= ad.seconds.0 as f64)
    }
}

const STEP: f64 = 0.5;

fn run(list: Signal<SponsoredList>, turn: Signal<Turn>, place: Rc<Cell<f64>>) {
    after(Duration::from_secs_f64(STEP), move || {
        if !turn.is_alive() {
            return;
        }
        let now = crate::player::watched_seconds();
        if place.replace(now) != now {
            let next = list.with_untracked(|list| turn.get_untracked().after(STEP, list));
            turn.set_if_changed(next);
        }
        run(list, turn, place);
    });
}

/// The small box over the videos of a channel. It belongs to the open viewer and not to one video.
#[component(rerender)]
pub fn VideoSponsored(peer: PeerId, video: MessageId) -> Element {
    let list = use_signal(SponsoredList::default);
    let turn = use_signal(Turn::default);
    use_hook(move || {
        client().load_video_sponsored(peer, video, move |found| {
            if list.is_alive() {
                list.set(found);
            }
        });
        run(list, turn, Rc::new(Cell::new(0.0)));
    });
    let now = turn.get();
    let ad = list.with(|list| list.messages.get(now.at).cloned()).filter(|_| now.shown);
    let Some(ad) = ad else { return border().into_element() };
    let can_hide = list.with(|list| now.can_hide(list));
    let pressed = ad.clone();
    rsx! {
        Border {
            key: now.at as i64,
            with(|card| motion::arrives(card, Way::Surface)),
            max_width: 340.0,
            corner_radius: Radius::SURFACE,
            background: color(0xE61A222B),
            Grid {
                column_definitions: "*,Auto",
                Button {
                    class: "veil",
                    corner_radius: Radius::SURFACE,
                    on_click: move |_| follow(&pressed, false, true),
                    StackPanel {
                        margin: (12.0, 9.0, 8.0, 10.0),
                        spacing: 2.0,
                        StackPanel {
                            orientation: Orientation::Horizontal,
                            spacing: 6.0,
                            { strong(if ad.recommended { "Recommended" } else { "Ad" }, Font::CAPTION, 0xFF7CC4FF) }
                            { strong(ad.title.clone(), Font::CAPTION, 0xFFF3F6F9) }
                        }
                        Counted { id: ad.id.clone(), { words(ad.body.text.clone(), Font::BODY - 0.5, 0xFFF3F6F9) } }
                    }
                }
                StackPanel {
                    Grid.column: 1,
                    margin: (0.0, 4.0, 4.0, 4.0),
                    vertical_alignment: VerticalAlignment::Top,
                    orientation: Orientation::Horizontal,
                    MoreButton { id: ad.id.clone(), sponsor: ad.sponsor.clone(), can_report: ad.can_report, tint: 0xFFB3BEC9 }
                    IconButton { icon: icons::CLOSE, tip: "Hide", size: 28.0, glyph_size: 14.0, tint: 0xFFB3BEC9, enabled: can_hide, press: act(move || turn.update(|turn| *turn = turn.hidden())) }
                }
            }
        }
    }
}

// ---- In the search --------------------------------------------------------------------------

/// A chat that somebody pays for to be found.
#[component(rerender)]
pub fn SponsoredPeerRow(found: SponsoredPeer) -> Element {
    let p = theme().palette();
    let id = found.id.clone();
    rsx! {
        Grid {
            column_definitions: "*,Auto,Auto",
            Counted {
                id: found.id.clone(),
                PeerRow {
                    peer: found.peer,
                    press: PeerAction(Rc::new(move |peer| {
                        client().pressed_sponsored(&id, false, false);
                        ui().open_peer(peer);
                    })),
                }
            }
            Border {
                Grid.column: 1,
                margin: (6.0, 0.0),
                padding: (6.0, 1.0),
                corner_radius: 7.0,
                vertical_alignment: VerticalAlignment::Center,
                background: color(p.accent_subtle),
                { strong("Ad", Font::SMALL, p.accent_light) }
            }
            Decorator { Grid.column: 2, MoreButton { id: found.id.clone(), sponsor: found.sponsor.clone(), can_report: true, tint: p.text_secondary } }
        }
    }
}

// ---- Dialogs --------------------------------------------------------------------------------

/// Who is behind a sponsored message.
#[component(rerender)]
pub fn SponsorDialog(sponsor: SponsorInfo) -> Element {
    let text = [sponsor.who.as_str(), sponsor.more.as_str()].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n\n");
    let mut body = RichText::plain(text);
    ferrogram_core::text::detect_links(&mut body);
    rsx! {
        Sheet {
            title: "Sponsor info".to_string(),
            no: "Close",
            FormattedText { body, look: TextLook::plain(theme(), Font::BODY) }
        }
    }
}

/// Asks what is wrong with a sponsored message, as often as the server wants to know more.
#[component(rerender)]
pub fn ReportSponsoredDialog(id: SponsoredId) -> Element {
    let step = use_signal(|| None::<ReportStep>);
    let send: Rc<dyn Fn(Rc<[u8]>)> = Rc::new(move |chosen| {
        step.set(None);
        client().report_sponsored(&id, &chosen, move |next| {
            if !step.is_alive() {
                return;
            }
            match next {
                ReportStep::Choose { .. } => step.set(Some(next)),
                _ => close(),
            }
        });
    });
    let first = RefCell::new(Some(send.clone()));
    use_hook(move || {
        if let Some(send) = first.take() {
            after(Duration::ZERO, move || send(Rc::from([])));
        }
    });
    let (title, options) = match step.get() {
        Some(ReportStep::Choose { title, options }) => (title, options),
        _ => ("Report".to_string(), Vec::new()),
    };
    let p = theme().palette();
    let waits = options.is_empty();
    let rows: Vec<Element> = options
        .into_iter()
        .map(|(text, code)| {
            let send = send.clone();
            rsx! {
                Button {
                    key: text.clone(),
                    class: "row",
                    corner_radius: Radius::SURFACE,
                    min_height: 44.0,
                    on_click: move |_| send(code.clone()),
                    Grid {
                        column_definitions: "*,Auto",
                        margin: (12.0, 8.0),
                        { words(text, Font::BODY, p.text_primary).vertical_alignment(VerticalAlignment::Center) }
                        Decorator { Grid.column: 1, vertical_alignment: VerticalAlignment::Center, Icon { path: icons::RIGHT, size: 15.0, color: p.text_secondary } }
                    }
                }
            }
        })
        .collect();
    rsx! {
        Sheet {
            title,
            if waits {
                Decorator { height: 90.0, Spinner {} }
            } else {
                StackPanel { margin: (-8.0, 0.0), { in_order(rows) } }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferrogram_core::demo;

    #[test]
    fn what_is_over_a_video_follows_the_time_it_was_played() {
        let ad = Rc::new(Sponsored { seconds: (5, 10), ..demo::advert() });
        let list = SponsoredList { delays: (5, 10), messages: vec![ad.clone(), ad], ..SponsoredList::default() };
        let mut turn = Turn::default();
        let mut changes = Vec::new();
        for half in 1..=100 {
            let before = (turn.shown, turn.can_hide(&list));
            turn = turn.after(0.5, &list);
            if (turn.shown, turn.can_hide(&list)) != before {
                changes.push((half as f64 / 2.0, turn.at, turn.shown, turn.can_hide(&list)));
            }
        }
        // After five seconds the first one, which can be hidden five seconds later and goes after
        // ten; the second one ten seconds after that.
        assert_eq!(
            changes,
            [(5.0, 0, true, false), (10.0, 0, true, true), (15.0, 1, false, false), (25.0, 1, true, false), (30.0, 1, true, true), (35.0, 2, false, false)]
        );
        // Hidden by hand, the time until the next one starts there.
        let turn = Turn { at: 0, shown: true, played: 6.0 }.hidden();
        assert!(!turn.after(9.5, &list).shown && turn.after(10.0, &list).shown);
    }
}
