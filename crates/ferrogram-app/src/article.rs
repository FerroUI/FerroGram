//! Articles: pages of the web that are read here. Each opens in a tab beside the chats, and on a
//! phone over the whole window.

use crate::common::*;
use crate::media::{album_rows, MovingPart, SoundPart, TransferMark};
use crate::ui::LoosePhoto;
use crate::viewer::{TextSize, VideoPage};
use crate::web::{PageSource, WebPlace};
use ferrogram_client::host::after;
use ferrogram_client::ArticleState;
use ferrogram_controls::text_view::TextPress;
use ferrogram_controls::reading::room;
use ferrogram_controls::TextLook;
use ferrogram_core::article::{Article, Block, Caption, Item, LineKind, Related, Table};
use ferrogram_core::{EntityKind, Photo, RichText};
use ferroui_base::{CornerRadius as Corners, Point, Vector, WeakRef};
use ferroui_controls::{ScrollViewer, StackPanel};
use ferroui_controls_webview::WebViewFrameAccess;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::Duration;

/// The widest a column of text is: about seventy letters in a line.
const COLUMN: f64 = 680.0;
/// How many blocks are made at once. The rest of a long article follows while the first are read.
const AT_ONCE: usize = 24;
/// How far outside of what is seen the pictures are loaded.
const AHEAD: f64 = 900.0;
/// The space at the sides of a cell.
const CELL_PAD: f64 = 10.0;
const TAB: &str = "article:";

/// The name of the tab of an article.
pub fn tab_of(url: &str) -> String {
    format!("{TAB}{}", url.split('#').next().unwrap_or_default())
}

pub fn address_of(tab: &str) -> Option<&str> {
    tab.strip_prefix(TAB)
}

/// What the blocks of an open article share.
struct Reader {
    tab: String,
    article: Rc<Article>,
    scroller: NodeRef<ScrollViewer>,
    column: NodeRef<StackPanel>,
    places: RefCell<HashMap<String, WeakRef<Decorator>>>,
    /// The place that a link asked for. What is folded around it opens.
    wanted: Signal<Option<String>>,
    photos: Vec<LoosePhoto>,
    press: RefCell<Option<TextPress>>,
}

/// The same reader is the same property.
#[derive(Clone)]
struct Shared(Rc<Reader>);

impl PartialEq for Shared {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl std::ops::Deref for Shared {
    type Target = Reader;
    fn deref(&self) -> &Reader {
        &self.0
    }
}

/// How the blocks look: the size of the text and the width there is.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    theme: Theme,
    size: f64,
    room: f64,
}

impl Look {
    fn text(&self, size: f64) -> TextLook {
        TextLook { leading: 1.5, whole: Some(TextAlignment::Left), ..TextLook::plain(self.theme, size) }
    }

    fn narrower(self, by: f64) -> Self {
        Self { room: (self.room - by).max(80.0), ..self }
    }
}

fn all_photos(tab: &str, title: &str, blocks: &[Block], found: &mut Vec<LoosePhoto>) {
    for block in blocks {
        if let Block::Photo { photo, caption, .. } = block {
            let title = if caption.text.is_empty() { title.to_string() } else { caption.text.text.clone() };
            let home = home_of(tab, &photo.full.file.key);
            found.push(LoosePhoto { file: photo.full.file.clone(), small: Some(photo.preview.file.clone()), title, date: 0, home });
        }
        match block {
            Block::List(items) => items.iter().for_each(|item| all_photos(tab, title, &item.blocks, found)),
            Block::Details { blocks, .. } | Block::Post { blocks, .. } | Block::Pictures { items: blocks, .. } => {
                all_photos(tab, title, blocks, found);
            }
            _ => {}
        }
    }
}

/// Where a picture of an article is, for the viewer that opens out of it.
fn home_of(tab: &str, key: &str) -> String {
    format!("{tab}:{key}")
}

type Handles = (NodeRef<ferroui_controls::ScrollViewer>, NodeRef<ferroui_controls::StackPanel>, Signal<Option<String>>);

impl Shared {
    /// The handles belong to the page: what is made here lasts longer than the run that makes it.
    fn new(tab: &str, article: Rc<Article>, (scroller, column, wanted): Handles) -> Self {
        let mut photos = Vec::new();
        all_photos(tab, &article.title, &article.blocks, &mut photos);
        let reader = Self(Rc::new(Reader {
            tab: tab.to_string(),
            article,
            scroller,
            column,
            places: RefCell::default(),
            wanted,
            photos,
            press: RefCell::default(),
        }));
        let weak = Rc::downgrade(&reader.0);
        *reader.press.borrow_mut() = Some(TextPress::new(move |kind, text| {
            if let Some(reader) = weak.upgrade() {
                Self(reader).pressed(kind, text);
            }
        }));
        reader
    }

    fn pressed(&self, kind: &EntityKind, text: &str) {
        match kind {
            EntityKind::TextUrl(url) => self.follow(url),
            EntityKind::Url => self.follow(text),
            EntityKind::Code => client().copy(text, "The code"),
            EntityKind::Phone => client().copy(text, "The phone number"),
            _ => {}
        }
    }

    /// A link leads to another place of the article, to another article or out of here.
    fn follow(&self, url: &str) {
        match self.article.anchor(url) {
            Some(name) if name.is_empty() || self.article.has_anchor(name) => self.go(name),
            _ if self.article.is_article(url) => ui().open_article(url, ""),
            _ => ui().follow(url),
        }
    }

    fn go(&self, name: &str) {
        if name.is_empty() {
            return self.scroll_to(0.0);
        }
        self.wanted.set(Some(name.to_string()));
        let (reader, name) = (self.clone(), name.to_string());
        // What had to open first has its size then.
        after(Duration::from_millis(60), move || {
            if !reader.wanted.is_alive() {
                return;
            }
            reader.wanted.set(None);
            let place = reader.places.borrow().get(&name).and_then(WeakRef::upgrade);
            let at = place.zip(reader.column.get()).and_then(|(place, column)| {
                Some(place.translate_point(Point::new(0.0, 0.0), &column)?.y + column.bounds().y)
            });
            if let Some(at) = at {
                reader.scroll_to(at - 12.0);
            }
        });
    }

    /// The page is there at once. Its last steps show where it came from.
    fn scroll_to(&self, offset: f64) {
        let Some(scroller) = self.scroller.get() else { return };
        let most = (scroller.extent().height - scroller.viewport().height).max(0.0);
        let (before, offset) = (scroller.offset().y, offset.clamp(0.0, most).round());
        scroller.set_offset(Vector::new(0.0, offset));
        if let Some(column) = self.column.get() {
            motion::moved_from(&column, 0.0, (offset - before).clamp(-40.0, 40.0));
        }
    }

    fn view(&self, photo: &Photo) {
        let at = self.photos.iter().position(|known| known.file.key == photo.full.file.key).unwrap_or(0);
        ui().view_photos(self.photos.clone(), at);
    }

    fn text(&self, body: &RichText, look: TextLook) -> Element {
        rsx! { FormattedText { body: body.clone(), look, press: self.press.borrow().clone() } }
    }
}

// ---- The page -------------------------------------------------------------------------------

/// The page of an article with its bar.
#[component(rerender)]
pub fn ArticlePage(id: String) -> Element {
    let theme = theme();
    let p = theme.palette();
    let url = address_of(&id).unwrap_or_default().to_string();
    let state = use_hook(|| client().article(&url));
    let size = use_signal(|| client().settings.with_untracked(|settings| settings.text_size as f64) + 2.0);
    let width = use_signal(|| 0.0_f64);
    let bar: NodeRef<Border> = use_hook(NodeRef::new);
    let handles: Handles = use_hook(|| (NodeRef::new(), NodeRef::new(), signal(None)));
    let known = use_hook(|| Rc::new(RefCell::new(None::<Shared>)));
    let now = state.get();
    let reader = match &now {
        ArticleState::Ready(article) => {
            let same = known.borrow().as_ref().is_some_and(|known| Rc::ptr_eq(&known.article, article));
            if !same {
                *known.borrow_mut() = Some(Shared::new(&id, article.clone(), handles));
                ui().name_document(&id, &article.title);
            }
            known.borrow().clone()
        }
        _ => None,
    };
    let phone = ui().is_phone();
    let (title, detail) = match &reader {
        Some(reader) => {
            let site = if reader.article.site.is_empty() { host_of(&url).to_string() } else { reader.article.site.clone() };
            (reader.article.title.clone(), site)
        }
        None => (host_of(&url).to_string(), "Instant View".to_string()),
    };
    let content = match (&now, &reader) {
        (_, Some(reader)) => {
            let side = if phone { 16.0 } else { 28.0 };
            let room = (width.get() - side * 2.0).min(COLUMN);
            let look = Look { theme, size: size.get(), room };
            if room > 0.0 {
                rsx! { ArticleBody { key: "article", reader: reader.clone(), look, bar } }
            } else {
                border().is_visible(false).into_element()
            }
        }
        (ArticleState::Failed(reason), _) => {
            let (again, outside) = (url.clone(), url.clone());
            rsx! {
                StackPanel {
                    key: "failed",
                    vertical_alignment: VerticalAlignment::Center,
                    spacing: 14.0,
                    Empty { icon: icons::WARNING, title: "This article cannot be shown", text: reason.clone() }
                    StackPanel {
                        orientation: Orientation::Horizontal,
                        horizontal_alignment: HorizontalAlignment::Center,
                        spacing: 8.0,
                        WordButton { text: "Open in the browser", icon: icons::GLOBE, press: act(move || host().open_url(&outside)) }
                        WordButton { text: "Try again", icon: icons::REFRESH, look: "soft", press: act(move || { client().article(&again); }) }
                    }
                }
            }
        }
        _ => rsx! { Spinner { key: "loading" } },
    };
    let (closed, copied, shared, outside) = (id.clone(), url.clone(), url.clone(), url.clone());
    let more: NodeRef<Decorator> = use_hook(NodeRef::new);
    let (menu_copied, menu_shared) = (url.clone(), url.clone());
    let menu = act(move || {
        let Some(more) = more.get() else { return };
        let (copied, shared) = (menu_copied.clone(), menu_shared.clone());
        let entries = vec![
            entry(icons::PLUS, "Larger text", move || size.update(|size| *size = (*size + 1.0).min(26.0))),
            entry(icons::EYE, "Smaller text", move || size.update(|size| *size = (*size - 1.0).max(11.0))),
            Entry::Line,
            entry(icons::LINK, "Copy link", move || client().copy(&copied, "The link")),
            entry(icons::FORWARD, "Share", move || ui().show(Dialog::Share(shared.clone()))),
        ];
        show_menu(&more.upcast(), false, entries);
    });
    rsx! {
        Grid {
            background: color(p.surface_bg),
            row_definitions: "Auto,*",
            on_size_changed: move |e| width.set_if_changed(e.new_size().width),
            Border {
                height: room(52.0, &[Font::BODY, Font::CAPTION]),
                background: color(p.header_bg),
                border_brush: color(p.divider),
                border_thickness: (0.0, 0.0, 0.0, 1.0),
                Grid {
                    column_definitions: "Auto,*,Auto",
                    if phone {
                        Decorator { margin: (6.0, 0.0, 0.0, 0.0), IconButton { icon: icons::BACK, tip: "Back", press: act(move || ui().close_document(&closed)) } }
                    }
                    StackPanel {
                        Grid.column: 1,
                        vertical_alignment: VerticalAlignment::Center,
                        margin: (if phone { 6.0 } else { 16.0 }, 0.0, 8.0, 0.0),
                        { strong(title, Font::BODY, p.text_primary).horizontal_alignment(HorizontalAlignment::Left) }
                        { line(detail, Font::CAPTION, p.text_secondary).horizontal_alignment(HorizontalAlignment::Left) }
                    }
                    StackPanel {
                        Grid.column: 2,
                        orientation: Orientation::Horizontal,
                        vertical_alignment: VerticalAlignment::Center,
                        margin: (0.0, 0.0, 8.0, 0.0),
                        if !phone {
                            TextSize { size, least: 11.0, most: 26.0 }
                            IconButton { icon: icons::LINK, tip: "Copy link", press: act(move || client().copy(&copied, "The link")) }
                            IconButton { icon: icons::FORWARD, tip: "Share", press: act(move || ui().show(Dialog::Share(shared.clone()))) }
                        }
                        IconButton { icon: icons::GLOBE, tip: "Open in the browser", press: act(move || host().open_url(&outside)) }
                        if phone {
                            Decorator { node_ref(more), IconButton { icon: icons::MORE, tip: "More", press: menu } }
                        }
                    }
                    // How much of it was read.
                    Border {
                        node_ref(bar),
                        Grid.column_span: 3,
                        height: 2.0,
                        width: 0.0,
                        background: color(p.accent),
                        is_hit_test_visible: false,
                        horizontal_alignment: HorizontalAlignment::Left,
                        vertical_alignment: VerticalAlignment::Bottom,
                    }
                }
            }
            Decorator { Grid.row: 1, { content } }
        }
    }
}

fn host_of(url: &str) -> &str {
    url.split_once("://").map_or(url, |(_, rest)| rest).split(['/', '?', '#']).next().unwrap_or_default().trim_start_matches("www.")
}

#[component(rerender)]
fn ArticleBody(reader: Shared, look: Look, bar: NodeRef<Border>) -> Element {
    let p = look.theme.palette();
    let all = reader.article.blocks.len();
    let count = use_signal(|| AT_ONCE.min(all));
    let wanted = reader.wanted;
    let shown = count.get();
    if shown < all {
        let now = if wanted.get().is_some() { all } else { (shown + AT_ONCE).min(all) };
        after(Duration::from_millis(16), move || {
            if count.is_alive() {
                count.set_if_changed(now);
            }
        });
    }
    let blocks: Vec<Element> = reader
        .article
        .blocks
        .iter()
        .take(shown.min(all))
        .enumerate()
        .map(|(at, block)| {
            let before = at.checked_sub(1).and_then(|at| reader.article.blocks.get(at));
            let space = space(before, block);
            rsx! { Decorator { key: at as i64, margin: (0.0, space, 0.0, 0.0), { show(&reader, block, look) } } }
        })
        .collect();
    let views = reader.article.views;
    let (node, column) = (reader.scroller, reader.column);
    let pressed: NodeRef<Border> = use_hook(NodeRef::new);
    let url = reader.article.url.clone();
    rsx! {
        ScrollViewer {
            node_ref(node),
            focusable: true,
            horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
            with(|view| {
                motion::arrives(view, Way::Up);
                // The keys for paging work at once.
                let view = view.downgrade();
                after(Duration::from_millis(60), move || {
                    if let Some(view) = view.upgrade() {
                        view.focus();
                    }
                });
            }),
            on_scroll_changed: move |_| {
                if let Some((scroller, bar)) = node.get().zip(bar.get()) {
                    let most = scroller.extent().height - scroller.viewport().height;
                    let part = if most > 1.0 { (scroller.offset().y / most).clamp(0.0, 1.0) } else { 0.0 };
                    bar.set_width((scroller.bounds().width * part).round());
                }
            },
            Border {
                node_ref(pressed),
                background: color(0),
                padding: (0.0, 24.0, 0.0, 56.0),
                on_context_requested: move |e| {
                    let Some(pressed) = pressed.get() else { return };
                    e.set_handled(true);
                    let mut entries = crate::links::entries();
                    if let Some(text) = ferrogram_controls::selected_text() {
                        entries.push(entry(icons::COPY, "Copy selected text", move || client().copy(&text, "The selection")));
                    }
                    let (copied, outside) = (url.clone(), url.clone());
                    entries.push(entry(icons::LINK, "Copy link of the article", move || client().copy(&copied, "The link")));
                    entries.push(entry(icons::GLOBE, "Open in the browser", move || host().open_url(&outside)));
                    show_menu(&pressed.upcast(), true, entries);
                },
                StackPanel {
                    node_ref(column),
                    width: look.room,
                    horizontal_alignment: HorizontalAlignment::Center,
                    { blocks }
                    if views > 0 && shown >= all {
                        Decorator {
                            margin: (0.0, 24.0, 0.0, 0.0),
                            { line(format!("{} views", time::compact_count(views)), Font::CAPTION, p.text_secondary).horizontal_alignment(HorizontalAlignment::Left) }
                        }
                    }
                }
            }
        }
    }
}

/// The space above a block.
fn space(before: Option<&Block>, block: &Block) -> f64 {
    use LineKind::*;
    let Some(before) = before else { return 0.0 };
    match (before, block) {
        (_, Block::Anchor(_)) => 0.0,
        (_, Block::Line(Header | Subheader, _)) => 28.0,
        (Block::Line(Kicker, _), Block::Line(Title, _)) => 4.0,
        (Block::Line(Title, _), Block::Line(Subtitle, _)) => 8.0,
        (_, Block::Author { .. }) => 12.0,
        (Block::Line(Header | Subheader, _), _) => 10.0,
        (Block::Line(Paragraph, _), Block::Line(Paragraph, _)) => 14.0,
        (Block::Anchor(_), _) => 12.0,
        (Block::Line(..), _) | (_, Block::Line(..)) => 16.0,
        _ => 20.0,
    }
}

// ---- The blocks -----------------------------------------------------------------------------

fn show_all(reader: &Shared, blocks: &[Block], look: Look) -> Element {
    let mut before = None;
    let blocks: Vec<Element> = blocks
        .iter()
        .map(|block| {
            let space = space(before.replace(block), block).min(12.0);
            rsx! { Decorator { margin: (0.0, space, 0.0, 0.0), { show(reader, block, look) } } }
        })
        .collect();
    rsx! { StackPanel { { in_order(blocks) } } }
}

fn show(reader: &Shared, block: &Block, look: Look) -> Element {
    let p = look.theme.palette();
    let size = look.size;
    match block {
        Block::Line(kind, text) => {
            let heavy = |size: f64| TextLook { weight: FontWeight::SemiBold, leading: 1.28, ..look.text(size) };
            let style = match kind {
                LineKind::Title => TextLook { weight: FontWeight::Bold, leading: 1.2, ..look.text(size * 1.9) },
                LineKind::Subtitle => TextLook { text: p.text_secondary, leading: 1.4, ..look.text(size * 1.15) },
                LineKind::Kicker => TextLook { text: p.accent_light, weight: FontWeight::SemiBold, ..look.text(size * 0.85) },
                LineKind::Header => heavy(size * 1.42),
                LineKind::Subheader => heavy(size * 1.18),
                LineKind::Paragraph => look.text(size),
                LineKind::Footer => TextLook { text: p.text_secondary, ..look.text(size * 0.85) },
            };
            reader.text(text, style)
        }
        Block::Author { name, date } => {
            let mut body = name.clone();
            if *date > 0 {
                let space = if body.is_empty() { "" } else { " \u{00b7} " };
                body.text.push_str(&format!("{space}{}", time::day_title(*date, time::now())));
            }
            reader.text(&body, TextLook { text: p.text_secondary, ..look.text(size * 0.9) })
        }
        Block::Code { text, language } => {
            let mut body = text.clone();
            let whole = ferrogram_core::TextEntity { start: 0, len: body.text.len(), kind: EntityKind::Pre(language.clone()) };
            body.entities = vec![whole];
            reader.text(&body, TextLook { size: size - 1.0, ..look.text(size) })
        }
        Block::Divider => rsx! { Border { width: (look.room * 0.4).min(200.0), height: 1.0, background: color(p.border_strong), horizontal_alignment: HorizontalAlignment::Center } },
        Block::Anchor(name) => {
            let (reader, name) = (reader.clone(), name.clone());
            rsx! { Decorator { height: 0.0, with(move |place| { reader.places.borrow_mut().insert(name.clone(), place.downgrade()); }) } }
        }
        Block::List(items) => list(reader, items, look),
        Block::Quote { text, caption, pulled } => quote(reader, text, caption, *pulled, look),
        Block::Photo { photo, caption, url } => {
            let (width, height) = fitted((photo.full.width, photo.full.height), look.room);
            let picture = rsx! { PicturePart { reader: reader.clone(), photo: photo.clone(), width, height, url: url.clone() } };
            with_caption(reader, picture, caption, look)
        }
        Block::Media { document, caption, by_itself } => {
            let media = match document.kind {
                DocumentKind::Audio { .. } | DocumentKind::Voice { .. } => {
                    let message = ferrogram_core::article::as_message(document, &reader.article.title);
                    rsx! { SoundPart { message, document: document.clone(), outgoing: false, most: look.room } }
                }
                _ => {
                    let (width, height) = fitted((document.width, document.height), look.room);
                    rsx! { Film { document: document.clone(), width, height, by_itself: *by_itself } }
                }
            };
            with_caption(reader, media, caption, look)
        }
        Block::Frame { url, poster, width, height, caption } => {
            let frame = rsx! {
                FramePart { url: url.clone(), page: reader.article.url.clone(), poster: poster.clone(), size: (*width, *height), room: look.room }
            };
            with_caption(reader, frame, caption, look)
        }
        Block::Post { url, author, face, date, blocks, caption } => {
            let inner = look.narrower(33.0);
            let source = face.as_ref().and_then(|face| ready(&face.preview.file, 96));
            let when = if *date > 0 { time::full(*date) } else { String::new() };
            let (link, follower) = (url.clone(), reader.clone());
            let post = rsx! {
                Border {
                    border_brush: color(p.accent),
                    border_thickness: (3.0, 0.0, 0.0, 0.0),
                    background: color(p.part_in),
                    corner_radius: Radius::CONTROL,
                    padding: (14.0, 12.0, 16.0, 14.0),
                    StackPanel {
                        spacing: 10.0,
                        Button {
                            class: "plain",
                            horizontal_alignment: HorizontalAlignment::Left,
                            padding: (0.0, 0.0, 8.0, 0.0),
                            on_click: move |_| follower.follow(&link),
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 10.0,
                                if source.is_some() {
                                    Border { width: 36.0, height: 36.0, corner_radius: 18.0, clip_to_bounds: true, Picture { source, radius: Corners::uniform(18.0) } }
                                }
                                StackPanel {
                                    vertical_alignment: VerticalAlignment::Center,
                                    { strong(author.clone(), Font::BODY, p.text_primary).horizontal_alignment(HorizontalAlignment::Left) }
                                    if !when.is_empty() {
                                        { line(when, Font::CAPTION, p.text_secondary).horizontal_alignment(HorizontalAlignment::Left) }
                                    }
                                }
                            }
                        }
                        { show_all(reader, blocks, inner) }
                    }
                }
            };
            with_caption(reader, post, caption, look)
        }
        Block::Pictures { items, caption, turned } => {
            let pictures = match turned {
                true => rsx! { Slides { reader: reader.clone(), items: items.clone(), look } },
                false => beside(reader, items, look.room),
            };
            with_caption(reader, pictures, caption, look)
        }
        Block::Channel { title, username } => {
            let link = format!("https://t.me/{username}");
            let known = !username.is_empty();
            rsx! {
                Border {
                    background: color(p.part_in),
                    corner_radius: Radius::CONTROL,
                    padding: (14.0, 10.0, 10.0, 10.0),
                    Grid {
                        column_definitions: "Auto,*,Auto",
                        Icon { path: icons::CHANNEL, size: 20.0, color: p.accent_light }
                        Decorator { Grid.column: 1, margin: (12.0, 0.0), vertical_alignment: VerticalAlignment::Center, { strong(title.clone(), Font::BODY, p.text_primary).horizontal_alignment(HorizontalAlignment::Left) } }
                        if known {
                            Decorator { Grid.column: 2, WordButton { text: "View channel", look: "soft", press: act(move || ui().follow(&link)) } }
                        }
                    }
                }
            }
        }
        Block::Table(table) => show_table(reader, table, look),
        Block::Details { title, blocks, open } => {
            rsx! { DetailsPart { reader: reader.clone(), title: title.clone(), blocks: blocks.clone(), first: *open, look } }
        }
        Block::More { title, articles } => more(reader, title, articles, look),
        Block::Map { latitude, longitude, caption } => {
            let place = format!("{latitude:.5}, {longitude:.5}");
            let url = crate::media::map_of(*latitude, *longitude);
            let map = rsx! {
                crate::media::InfoPart { icon: icons::PLACE, title: "Place", text: place, outgoing: false, most: look.room.min(360.0), action: Some(("Open map".to_string(), act(move || host().open_url(&url)))) }
            };
            with_caption(reader, map, caption, look)
        }
    }
}

/// As large as there is room, but not larger than it is, nor higher than a window.
fn fitted(size: (i32, i32), room: f64) -> (f64, f64) {
    let (width, height) = match size {
        (width, height) if width > 0 && height > 0 => (width as f64, height as f64),
        _ => (16.0 * 60.0, 9.0 * 60.0),
    };
    let part = (room / width).min(760.0 / height).min(1.5);
    ((width * part).round(), (height * part).round())
}

fn with_caption(reader: &Shared, content: Element, caption: &Caption, look: Look) -> Element {
    let p = look.theme.palette();
    if caption.is_empty() {
        return content;
    }
    let small = TextLook { text: p.text_secondary, leading: 1.4, ..look.text(look.size * 0.84) };
    let credit = TextLook { text: p.text_tertiary, ..small.clone() };
    let (has_text, has_credit) = (!caption.text.is_empty(), !caption.credit.is_empty());
    rsx! {
        StackPanel {
            spacing: 4.0,
            { content }
            if has_text {
                Decorator { margin: (0.0, 4.0, 0.0, 0.0), { reader.text(&caption.text, small) } }
            }
            if has_credit {
                { reader.text(&caption.credit, credit) }
            }
        }
    }
}

fn list(reader: &Shared, items: &[Item], look: Look) -> Element {
    let p = look.theme.palette();
    let longest = items.iter().map(|item| item.number.chars().count()).max().unwrap_or(0) as f64;
    let side = (14.0 + longest * look.size * 0.6).max(22.0);
    let inner = look.narrower(side);
    let rows: Vec<Element> = items
        .iter()
        .map(|item| {
            let mark = if item.number.is_empty() { "\u{2022}".to_string() } else { item.number.clone() };
            let style = TextLook { text: p.text_secondary, ..look.text(look.size) };
            rsx! {
                Grid {
                    column_definitions: format!("{side},*"),
                    Decorator { { reader.text(&RichText::plain(mark), style) } }
                    Decorator { Grid.column: 1, { show_all(reader, &item.blocks, inner) } }
                }
            }
        })
        .collect();
    rsx! { StackPanel { spacing: 8.0, { in_order(rows) } } }
}

fn quote(reader: &Shared, text: &RichText, caption: &RichText, pulled: bool, look: Look) -> Element {
    let p = look.theme.palette();
    let has_caption = !caption.is_empty();
    let second = TextLook { text: p.text_secondary, leading: 1.4, ..look.text(look.size * 0.88) };
    if pulled {
        let middle = Some(TextAlignment::Center);
        let style = TextLook { whole: middle, weight: FontWeight::SemiBold, leading: 1.4, ..look.text(look.size * 1.25) };
        return rsx! {
            StackPanel {
                margin: (24.0, 8.0),
                spacing: 8.0,
                { reader.text(text, style) }
                if has_caption {
                    { reader.text(caption, TextLook { whole: middle, ..second }) }
                }
            }
        };
    }
    rsx! {
        Border {
            border_brush: color(p.accent),
            border_thickness: (3.0, 0.0, 0.0, 0.0),
            padding: (16.0, 2.0, 0.0, 2.0),
            StackPanel {
                spacing: 6.0,
                { reader.text(text, look.text(look.size)) }
                if has_caption {
                    { reader.text(caption, second) }
                }
            }
        }
    }
}

/// A picture of an article. It is loaded when it comes near, and a press opens it with the others.
#[component(rerender)]
fn PicturePart(reader: Shared, photo: Photo, width: f64, height: f64, url: String, #[prop(default = Radius::CONTROL)] radius: f64) -> Element {
    let p = theme().palette();
    let client = client();
    let near = use_signal(|| false);
    let node: NodeRef<Border> = use_hook(NodeRef::new);
    let automatic = client.settings.with(|settings| settings.load_photos);
    let wanted = if (photo.preview.width.max(photo.preview.height) as f64) < width.max(height) * 1.2 { &photo.full } else { &photo.preview };
    let state = client.file(&wanted.file);
    if near.get() && automatic {
        client.load_file(&wanted.file, None);
    }
    let state = state.get();
    let source = state.blob().map(|blob| PictureKey::new(blob, (width.max(height) * 2.0) as u32));
    let tiny = wanted.tiny.as_ref().or(photo.preview.tiny.as_ref()).map(|tiny| PictureKey::new(tiny, 0));
    let waits = source.is_none() && (state.progress().is_some() || !automatic || matches!(state, FileState::Failed(_)));
    let failed = matches!(state, FileState::Failed(_));
    let (progress, missing) = (state.progress(), source.is_none());
    let home = home_of(&reader.tab, &photo.full.file.key);
    let (file, pressed) = (wanted.file.clone(), photo.clone());
    rsx! {
        Border {
            node_ref(node),
            with(move |picture| {
                motion::lives(picture, home.clone());
                picture.effective_viewport_changed(move |e| {
                    let view = e.effective_viewport();
                    if view.width > 0.0 && view.y < height + AHEAD && view.bottom() > -AHEAD {
                        near.set_if_changed(true);
                    }
                }).detach();
            }),
            width: width,
            height: height,
            corner_radius: radius,
            clip_to_bounds: true,
            background: color(p.card_bg),
            horizontal_alignment: HorizontalAlignment::Center,
            cursor: ferroui_base::input::Cursor::new(ferroui_base::input::StandardCursorType::Hand),
            on_tapped: move |e| {
                e.set_handled(true);
                if missing && (!automatic || failed) {
                    return crate::common::client().load_file(&file, None);
                }
                if url.is_empty() { reader.view(&pressed) } else { reader.follow(&url) }
            },
            Grid {
                Picture { source, small: tiny, fit: Fit::Cover, radius: Corners::uniform(radius) }
                if waits {
                    TransferMark { progress, icon: if failed { icons::REFRESH } else { icons::DOWN } }
                }
            }
        }
    }
}

/// A film. It plays where it stands.
#[component(rerender)]
fn Film(document: Document, width: f64, height: f64, by_itself: bool) -> Element {
    let on = use_signal(|| false);
    let moving = client().settings.with(|settings| settings.play_gifs);
    let alone = (by_itself || document.kind == DocumentKind::Gif) && moving && crate::player::can_play();
    let small = document.thumb.as_ref().and_then(|thumb| ready(&thumb.file, 800).or_else(|| thumb.tiny.as_ref().map(|tiny| PictureKey::new(tiny, 0))));
    let length = if document.duration > 0.0 { time::duration(document.duration) } else { String::new() };
    let content = if on.get() {
        rsx! { VideoPage { key: "film", document: document.clone(), origin: None } }
    } else {
        rsx! {
            Button {
                key: "picture",
                class: "veil",
                corner_radius: Radius::CONTROL,
                horizontal_alignment: HorizontalAlignment::Stretch,
                vertical_alignment: VerticalAlignment::Stretch,
                horizontal_content_alignment: HorizontalAlignment::Stretch,
                vertical_content_alignment: VerticalAlignment::Stretch,
                AutomationProperties.name: "Play",
                on_click: move |_| on.set(true),
                Grid {
                    Picture { source: small, fit: Fit::Cover, radius: Corners::uniform(Radius::CONTROL) }
                    if alone {
                        MovingPart { document: document.clone(), at: None }
                    } else {
                        TransferMark { progress: None, icon: icons::PLAY, size: 60.0 }
                    }
                    if !alone && !length.is_empty() {
                        Border {
                            horizontal_alignment: HorizontalAlignment::Left,
                            vertical_alignment: VerticalAlignment::Top,
                            margin: 8.0,
                            padding: (6.0, 2.0),
                            corner_radius: 9.0,
                            background: color(0x80000000),
                            { strong(length, Font::SMALL, 0xFFFFFFFF) }
                        }
                    }
                }
            }
        }
    };
    rsx! {
        Border {
            width: width,
            height: height,
            corner_radius: Radius::CONTROL,
            clip_to_bounds: true,
            background: color(0xFF101418),
            horizontal_alignment: HorizontalAlignment::Center,
            { content }
        }
    }
}

/// A part of another site. That site learns of the reader only when it is opened.
#[component(rerender)]
fn FramePart(url: String, page: String, poster: Option<Photo>, size: (i32, i32), room: f64) -> Element {
    let p = theme().palette();
    let on = use_signal(|| false);
    let (width, height) = match size {
        (width, height) if width > 0 && height > 0 => {
            let part = room / width as f64;
            (room, (height as f64 * part).clamp(120.0, 760.0))
        }
        (_, height) if height > 0 => (room, (height as f64).clamp(120.0, 760.0)),
        _ => (room, (room * 9.0 / 16.0).round()),
    };
    if on.get() {
        return rsx! {
            Border {
                key: "page",
                width: width,
                height: height,
                corner_radius: Radius::CONTROL,
                clip_to_bounds: true,
                background: color(p.card_bg),
                WebPlace { source: PageSource::Address(url), access: WebViewFrameAccess::OwnOrigin }
            }
        };
    }
    let small = poster.as_ref().and_then(|poster| ready(&poster.preview.file, 800));
    let on_picture = small.is_some();
    // A piece of a page without an address of its own is seen on that page.
    let here = !url.is_empty();
    let (text, site) = if here { ("Show content of", host_of(&url).to_string()) } else { ("Open in the browser:", host_of(&page).to_string()) };
    let outside = if url.is_empty() { page.clone() } else { url.clone() };
    let high = if on_picture { height } else { height.min(150.0) };
    rsx! {
        Button {
            key: "closed",
            class: "veil",
            width: width,
            height: high,
            corner_radius: Radius::CONTROL,
            horizontal_content_alignment: HorizontalAlignment::Stretch,
            vertical_content_alignment: VerticalAlignment::Stretch,
            on_click: move |_| if here { on.set(true) } else { host().open_url(&outside) },
            Border {
                background: color(p.part_in),
                corner_radius: Radius::CONTROL,
                clip_to_bounds: true,
                Grid {
                    if on_picture {
                        Picture { source: small, fit: Fit::Cover, radius: Corners::uniform(Radius::CONTROL) }
                    }
                    StackPanel {
                        horizontal_alignment: HorizontalAlignment::Center,
                        vertical_alignment: VerticalAlignment::Center,
                        spacing: 10.0,
                        TransferMark { progress: None, icon: if here { icons::PLAY } else { icons::GLOBE }, size: 52.0 }
                        Border {
                            padding: (10.0, 4.0),
                            corner_radius: 12.0,
                            background: color(if on_picture { 0x99000000 } else { 0 }),
                            { strong(format!("{text} {site}"), Font::CAPTION, if on_picture { 0xFFFFFFFF } else { p.text_secondary }) }
                        }
                    }
                }
            }
        }
    }
}

fn shape(block: &Block) -> f64 {
    let (width, height) = match block {
        Block::Photo { photo, .. } => (photo.full.width, photo.full.height),
        Block::Media { document, .. } => (document.width, document.height),
        _ => (1, 1),
    };
    if width > 0 && height > 0 { width as f64 / height as f64 } else { 1.0 }
}

fn one_of(reader: &Shared, block: &Block, (width, height): (f64, f64)) -> Element {
    match block {
        Block::Photo { photo, url, .. } => {
            rsx! { PicturePart { key: photo.id, reader: reader.clone(), photo: photo.clone(), width, height, url: url.clone(), radius: Radius::MICRO } }
        }
        Block::Media { document, by_itself, .. } => {
            rsx! { Film { key: document.id, document: document.clone(), width, height, by_itself: *by_itself } }
        }
        _ => border().is_visible(false).into_element(),
    }
}

/// Pictures beside each other, in rows as wide as the text.
fn beside(reader: &Shared, items: &[Block], room: f64) -> Element {
    let mut rows = Vec::new();
    // The plan of an album has ten places.
    for part in items.chunks(10) {
        let shapes: Vec<f64> = part.iter().map(shape).collect();
        let mut at = 0;
        for (height, widths) in album_rows(&shapes, room) {
            let count = widths.len();
            let pictures: Vec<Element> = widths.into_iter().zip(&part[at..]).map(|(width, item)| one_of(reader, item, (width, height))).collect();
            at += count;
            rows.push(rsx! { StackPanel { orientation: Orientation::Horizontal, spacing: 2.0, { in_order(pictures) } } });
        }
    }
    rsx! { StackPanel { spacing: 2.0, { in_order(rows) } } }
}

/// Pictures one after the other.
#[component(rerender)]
fn Slides(reader: Shared, items: Vec<Block>, look: Look) -> Element {
    let p = look.theme.palette();
    let at = use_signal(|| 0_usize);
    let last = use_hook(|| Rc::new(Cell::new(0_usize)));
    let count = items.len();
    let now = at.get().min(count.saturating_sub(1));
    let way = if now >= last.replace(now) { Way::Right } else { Way::Left };
    let Some(item) = items.get(now) else { return border().is_visible(false).into_element() };
    // All have the room of the highest one, so the text below stays where it is.
    let high = items.iter().map(|item| (look.room / shape(item)).min(look.room * 0.8)).fold(120.0, f64::max).round();
    let wide = (high * shape(item)).min(look.room).round();
    let size = (wide, (wide / shape(item)).round());
    let caption = match item {
        Block::Photo { caption, .. } | Block::Media { caption, .. } => caption.text.text.clone(),
        _ => String::new(),
    };
    let step = move |by: isize| at.update(|at| *at = at.saturating_add_signed(by).min(count - 1));
    let marks: Vec<Element> = (0..count)
        .map(|index| {
            let on = index == now;
            rsx! { Border { width: if on { 16.0 } else { 6.0 }, height: 6.0, corner_radius: 3.0, background: color(if on { p.accent } else { p.border_strong }) } }
        })
        .collect();
    rsx! {
        StackPanel {
            spacing: 10.0,
            Border {
                height: high,
                background: color(p.card_bg),
                corner_radius: Radius::CONTROL,
                clip_to_bounds: true,
                focusable: true,
                AutomationProperties.name: format!("Picture {} of {count}", now + 1),
                on_key_down: move |e| match e.key {
                    KeyName::Left => { e.set_handled(true); step(-1); }
                    KeyName::Right => { e.set_handled(true); step(1); }
                    _ => {}
                },
                Grid {
                    Decorator {
                        key: now as i64,
                        with(move |slide| motion::arrives(slide, way)),
                        vertical_alignment: VerticalAlignment::Center,
                        { one_of(&reader, item, size) }
                    }
                    if now > 0 {
                        Decorator { horizontal_alignment: HorizontalAlignment::Left, vertical_alignment: VerticalAlignment::Center, margin: (10.0, 0.0), crate::viewer::VeilButton { icon: icons::LEFT, tip: "Previous", size: 40.0, press: act(move || step(-1)) } }
                    }
                    if now + 1 < count {
                        Decorator { horizontal_alignment: HorizontalAlignment::Right, vertical_alignment: VerticalAlignment::Center, margin: (10.0, 0.0), crate::viewer::VeilButton { icon: icons::RIGHT, tip: "Next", size: 40.0, press: act(move || step(1)) } }
                    }
                }
            }
            if count > 1 {
                StackPanel { orientation: Orientation::Horizontal, horizontal_alignment: HorizontalAlignment::Center, spacing: 5.0, { in_order(marks) } }
            }
            if !caption.is_empty() {
                { words(caption, look.size * 0.84, p.text_secondary).horizontal_alignment(HorizontalAlignment::Center) }
            }
        }
    }
}

/// A part that is folded until its title is pressed.
#[component(rerender)]
fn DetailsPart(reader: Shared, title: RichText, blocks: Vec<Block>, first: bool, look: Look) -> Element {
    let p = look.theme.palette();
    let open = use_signal(move || first);
    let wanted = reader.wanted;
    if let Some(name) = wanted.get() {
        let inside = Article { blocks: blocks.clone(), ..Article::default() };
        if inside.has_anchor(&name) {
            open.set_if_changed(true);
        }
    }
    let on = open.get();
    rsx! {
        Border {
            border_brush: color(p.divider),
            border_thickness: (0.0, 1.0),
            StackPanel {
                Button {
                    class: "row",
                    horizontal_alignment: HorizontalAlignment::Stretch,
                    horizontal_content_alignment: HorizontalAlignment::Stretch,
                    padding: (4.0, 10.0),
                    on_click: move |_| open.update(|on| *on = !*on),
                    Grid {
                        column_definitions: "*,Auto",
                        { words(title.text.clone(), look.size, p.text_primary).font_weight(FontWeight::SemiBold) }
                        Decorator { Grid.column: 1, margin: (10.0, 0.0, 0.0, 0.0), Icon { path: if on { icons::UP } else { icons::DOWN }, size: 18.0, color: p.text_secondary } }
                    }
                }
                Decorator {
                    is_visible: on,
                    margin: (4.0, 2.0, 4.0, 16.0),
                    with(|inside| motion::comes_and_goes(inside, Way::Drop)),
                    { show_all(&reader, &blocks, look.narrower(8.0)) }
                }
            }
        }
    }
}

/// The widths of the columns of a table: each has room for its longest word, and the rest goes to the
/// longer texts. A table that needs more than there is gets wider than the text.
fn columns_of(table: &Table, columns: i32, room: f64, size: f64) -> Vec<f64> {
    let mut columns = vec![(0.0_f64, 2.0_f64); columns as usize];
    for at in table.places().1.iter().filter(|at| at.cell.columns <= 1) {
        let text = &at.cell.text.text;
        let count = |part: &str| part.chars().count() as f64;
        let word = text.split(|ch: char| ch.is_whitespace() || ch == '-' || ch == '/').map(count).fold(0.0, f64::max);
        let longest = text.lines().map(count).fold(0.0, f64::max);
        let (least, weight) = &mut columns[at.column as usize];
        // Bold letters and those of code are about so wide.
        *least = least.max((word + 1.0).min(24.0) * size * 0.62 + 2.0 * CELL_PAD);
        *weight = weight.max(longest.min(48.0).sqrt());
    }
    let least: f64 = columns.iter().map(|(least, _)| least).sum();
    let weights: f64 = columns.iter().map(|(_, weight)| weight).sum();
    let rest = (room - least).max(0.0);
    columns.iter().map(|(least, weight)| (least + rest * weight / weights).floor()).collect()
}

fn show_table(reader: &Shared, table: &Table, look: Look) -> Element {
    let p = look.theme.palette();
    let (columns, places) = table.places();
    if columns == 0 {
        return border().is_visible(false).into_element();
    }
    let size = look.size * 0.92;
    let widths = columns_of(table, columns, look.room - 2.0, size);
    let rows = table.rows.len() as i32;
    let cells: Vec<Element> = places
        .iter()
        .map(|at| {
            let cell = at.cell;
            let (tall, wide) = (cell.rows.clamp(1, rows - at.row), cell.columns.clamp(1, columns - at.column));
            let fill = match (cell.header, table.striped && at.row % 2 == 0) {
                (true, _) => p.part_in,
                (_, true) => with_alpha(p.part_in, (p.part_in >> 24) / 2),
                _ => 0,
            };
            let side = match cell.across {
                1 => Some(TextAlignment::Center),
                _ => Some(TextAlignment::Left),
            };
            let style = TextLook {
                whole: side.filter(|_| cell.across != 2),
                weight: if cell.header { FontWeight::SemiBold } else { FontWeight::Normal },
                leading: 1.35,
                ..look.text(size)
            };
            let down = match cell.down {
                1 => VerticalAlignment::Center,
                2 => VerticalAlignment::Bottom,
                _ => VerticalAlignment::Top,
            };
            let (right, below) = (at.column + wide < columns, at.row + tall < rows);
            let edge = if table.bordered { (0.0, 0.0, if right { 1.0 } else { 0.0 }, if below { 1.0 } else { 0.0 }) } else { (0.0, 0.0, 0.0, if below { 1.0 } else { 0.0 }) };
            rsx! {
                Border {
                    Grid.row: at.row,
                    Grid.column: at.column,
                    Grid.row_span: tall,
                    Grid.column_span: wide,
                    background: color(fill),
                    border_brush: color(p.divider),
                    border_thickness: edge,
                    padding: (CELL_PAD, 7.0),
                    Decorator {
                        vertical_alignment: down,
                        horizontal_alignment: if cell.across == 2 { HorizontalAlignment::Right } else { HorizontalAlignment::Stretch },
                        { reader.text(&cell.text, style) }
                    }
                }
            }
        })
        .collect();
    let columns: Vec<String> = widths.iter().map(f64::to_string).collect();
    let rows = vec!["Auto"; table.rows.len()].join(",");
    let has_title = !table.title.is_empty();
    let title = TextLook { weight: FontWeight::SemiBold, ..look.text(size) };
    rsx! {
        StackPanel {
            spacing: 8.0,
            if has_title {
                { reader.text(&table.title, title) }
            }
            ScrollViewer {
                horizontal_scroll_bar_visibility: ScrollBarVisibility::Auto,
                vertical_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                Border {
                    horizontal_alignment: HorizontalAlignment::Left,
                    border_brush: color(p.divider),
                    border_thickness: if table.bordered { 1.0 } else { 0.0 },
                    corner_radius: if table.bordered { Radius::MICRO } else { 0.0 },
                    clip_to_bounds: true,
                    Grid { column_definitions: columns.join(","), row_definitions: rows, { in_order(cells) } }
                }
            }
        }
    }
}

fn more(reader: &Shared, title: &RichText, articles: &[Related], look: Look) -> Element {
    let p = look.theme.palette();
    let rows: Vec<Element> = articles
        .iter()
        .map(|article| {
            let source = article.photo.as_ref().and_then(|photo| ready(&photo.preview.file, 200));
            let mut detail: Vec<String> = [article.author.clone()].into_iter().filter(|author| !author.is_empty()).collect();
            if article.date > 0 {
                detail.push(time::day_title(article.date, time::now()));
            }
            let (has_text, has_picture) = (!article.description.is_empty(), source.is_some());
            let (reader, url) = (reader.clone(), article.url.clone());
            let name = if article.title.is_empty() { host_of(&article.url).to_string() } else { article.title.clone() };
            rsx! {
                Button {
                    class: "row",
                    horizontal_alignment: HorizontalAlignment::Stretch,
                    horizontal_content_alignment: HorizontalAlignment::Stretch,
                    padding: (12.0, 10.0),
                    on_click: move |_| reader.follow(&url),
                    Grid {
                        column_definitions: "*,Auto",
                        StackPanel {
                            spacing: 3.0,
                            vertical_alignment: VerticalAlignment::Center,
                            { words(name, Font::BODY + 0.5, p.text_primary).font_weight(FontWeight::SemiBold).max_lines(2) }
                            if has_text {
                                { words(article.description.clone(), Font::BODY - 0.5, p.text_secondary).max_lines(2).text_trimming(<dyn TextTrimming>::word_ellipsis()) }
                            }
                            if !detail.is_empty() {
                                { line(detail.join(" \u{00b7} "), Font::CAPTION, p.text_secondary).horizontal_alignment(HorizontalAlignment::Left) }
                            }
                        }
                        if has_picture {
                            Border {
                                Grid.column: 1,
                                width: 76.0,
                                height: 60.0,
                                margin: (14.0, 0.0, 0.0, 0.0),
                                vertical_alignment: VerticalAlignment::Center,
                                Picture { source, fit: Fit::Cover, radius: Corners::uniform(Radius::MICRO + 2.0) }
                            }
                        }
                    }
                }
            }
        })
        .collect();
    let has_title = !title.is_empty();
    rsx! {
        Border {
            background: color(p.card_bg),
            corner_radius: Radius::SURFACE,
            padding: (4.0, 10.0, 4.0, 4.0),
            StackPanel {
                if has_title {
                    Decorator { margin: (12.0, 2.0, 12.0, 6.0), { strong(title.text.clone(), Font::CAPTION + 0.5, p.accent_light).horizontal_alignment(HorizontalAlignment::Left) } }
                }
                { in_order(rows) }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferrogram_core::article::Cell;

    fn row(texts: &[&str]) -> Vec<Cell> {
        texts.iter().map(|text| Cell { text: RichText::plain(*text), columns: 1, rows: 1, ..Cell::default() }).collect()
    }

    #[test]
    fn a_table_fills_the_text_and_grows_only_when_it_has_to() {
        let few = Table { rows: vec![row(&["a", "a longer text than the first one"])], ..Table::default() };
        let widths = columns_of(&few, 2, 600.0, 15.0);
        assert!(widths[1] > widths[0]);
        assert!((590.0..=600.0).contains(&widths.iter().sum::<f64>()));
        // No word is broken, whatever the width of the page.
        let words = Table { rows: vec![row(&["Network", "ferrogram-controls", "What it does"])], ..Table::default() };
        assert!(columns_of(&words, 3, 356.0, 15.0)[0] >= 7.0 * 9.0 + 2.0 * CELL_PAD);
        let many = Table { rows: vec![row(&["thousands"; 12])], ..Table::default() };
        assert!(columns_of(&many, 12, 600.0, 15.0).iter().sum::<f64>() > 1000.0);
    }

    #[test]
    fn the_tab_of_an_article_knows_its_address() {
        assert_eq!(address_of(&tab_of("https://a.b/c#part")), Some("https://a.b/c"));
        assert_eq!(address_of("file:a"), None);
        assert_eq!(host_of("https://www.a.b/c?d"), "a.b");
    }

    #[test]
    fn pictures_keep_their_shape() {
        assert_eq!(fitted((1280, 640), 640.0), (640.0, 320.0));
        assert_eq!(fitted((100, 50), 640.0), (150.0, 75.0));
        assert_eq!(fitted((0, 0), 480.0), (480.0, 270.0));
        assert_eq!(fitted((500, 5000), 640.0).1, 760.0);
    }
}
