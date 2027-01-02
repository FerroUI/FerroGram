//! Articles of the server, and what is known of them here.

use crate::convert::{document, objects, photo, text};
use crate::*;
use ferrogram_core::article::{Article, Block, Caption, Cell, Item, LineKind, Related, Table};
use ferrogram_core::{demo, Document, EntityKind, FileRef, Photo, RichText, TextEntity};
use ferrogram_mtproto::{call, TlObject, TlValue};
use ferroui_view::prelude::*;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

/// An article on its way.
#[derive(Clone, Debug, PartialEq)]
pub enum ArticleState {
    Loading,
    Ready(Rc<Article>),
    Failed(String),
}

impl Client {
    /// An article, which is asked for unless it is here.
    pub fn article(&self, url: &str) -> Signal<ArticleState> {
        let known = self.articles.borrow().get(url).copied();
        if let Some(state) = known {
            if state.with_untracked(|state| matches!(state, ArticleState::Failed(_))) {
                self.load_article(url, state);
            }
            return state;
        }
        let state = self.files.owner.with(|| signal(ArticleState::Loading));
        self.articles.borrow_mut().insert(url.to_string(), state);
        self.load_article(url, state);
        state
    }

    fn load_article(&self, url: &str, state: Signal<ArticleState>) {
        state.set_if_changed(ArticleState::Loading);
        if !self.is_live() {
            let found = demo::article(url).map(Rc::new);
            return host::after(Duration::from_millis(250), move || {
                state.set(found.map_or_else(|| ArticleState::Failed("This page is not part of the demo.".into()), ArticleState::Ready));
            });
        }
        self.try_ask(call("messages.getWebPage").arg("url", url).arg("hash", 0), move |client, answer| {
            state.set(match answer {
                Ok(value) => match value.as_obj().and_then(|answer| {
                    client.take_people(answer);
                    answer.obj("webpage").and_then(article)
                }) {
                    Some(article) => ArticleState::Ready(Rc::new(article)),
                    None => ArticleState::Failed("Telegram has no article of this page any more.".into()),
                },
                Err(error) => ArticleState::Failed(explain(&error)),
            });
        });
    }

    /// A file of an article whose address on the server has run out, with a fresh one. It tells
    /// whether an article has the file.
    pub(crate) fn renew_article_file(&self, key: &str, done: impl FnOnce(Option<FileRef>) + 'static) -> bool {
        let known = self.articles.borrow().iter().find_map(|(url, state)| {
            let has = state.with_untracked(|state| matches!(state, ArticleState::Ready(article) if article.file(key).is_some()));
            has.then(|| (url.clone(), *state))
        });
        let Some((url, state)) = known else { return false };
        let key = key.to_string();
        self.try_ask(call("messages.getWebPage").arg("url", &url).arg("hash", 0), move |_, answer| {
            let fresh = answer.ok().and_then(|value| value.as_obj()?.obj("webpage").and_then(article));
            done(fresh.as_ref().and_then(|article| article.file(&key)));
            if let Some(article) = fresh {
                state.set(ArticleState::Ready(Rc::new(article)));
            }
        });
        true
    }
}

/// The article of a page, if the server has one.
pub fn article(page: &TlObject) -> Option<Article> {
    let kept = page.obj("cached_page")?;
    let reader = Reader {
        photos: objects(kept, "photos").filter_map(|value| Some((value.long("id")?, photo(value, false)?))).collect(),
        documents: objects(kept, "documents").filter_map(|value| Some((value.long("id")?, document(value, false)?))).collect(),
        leads: Default::default(),
    };
    let blocks = reader.blocks(kept, "blocks");
    let title = blocks.iter().find_map(|block| match block {
        Block::Line(LineKind::Title, title) => Some(title.text.clone()),
        _ => None,
    });
    Some(Article {
        url: text(page, "url"),
        site: text(page, "site_name"),
        title: title.unwrap_or_else(|| text(page, "title")),
        blocks,
        views: kept.int("views").unwrap_or(0),
        leads: reader.leads.into_inner(),
    })
}

struct Reader {
    photos: HashMap<i64, Photo>,
    documents: HashMap<i64, Document>,
    leads: std::cell::RefCell<HashSet<String>>,
}

impl Reader {
    fn blocks(&self, object: &TlObject, name: &str) -> Vec<Block> {
        let mut out = Vec::new();
        for block in objects(object, name) {
            self.block(block, &mut out);
        }
        out
    }

    /// The text of a field. The places in it that links lead to come before it.
    fn text(&self, object: &TlObject, name: &str, out: &mut Vec<Block>) -> RichText {
        let (mut body, mut anchors) = (RichText::default(), Vec::new());
        if let Some(text) = object.obj(name) {
            self.add_text(text, &mut body, &mut anchors);
        }
        body.entities.sort_by_key(|entity| (entity.start, std::cmp::Reverse(entity.len)));
        out.extend(anchors.into_iter().map(Block::Anchor));
        body
    }

    fn add_text(&self, part: &TlObject, body: &mut RichText, anchors: &mut Vec<String>) {
        let start = body.text.len();
        let kind = match part.name {
            "textPlain" => {
                body.text.push_str(part.str("text").unwrap_or_default());
                return;
            }
            "textConcat" => {
                for inner in objects(part, "texts") {
                    self.add_text(inner, body, anchors);
                }
                return;
            }
            "textAnchor" => {
                anchors.push(text(part, "name"));
                None
            }
            "textBold" => Some(EntityKind::Bold),
            "textItalic" => Some(EntityKind::Italic),
            "textUnderline" => Some(EntityKind::Underline),
            "textStrike" => Some(EntityKind::Strike),
            "textFixed" => Some(EntityKind::Code),
            "textMarked" => Some(EntityKind::Marked),
            "textSubscript" => Some(EntityKind::Lowered),
            "textSuperscript" => Some(EntityKind::Raised),
            "textEmail" => Some(EntityKind::TextUrl(format!("mailto:{}", text(part, "email")))),
            "textPhone" => Some(EntityKind::Phone),
            "textUrl" => {
                let url = text(part, "url");
                if part.long("webpage_id").is_some_and(|id| id != 0) {
                    self.leads.borrow_mut().insert(url.clone());
                }
                Some(EntityKind::TextUrl(url))
            }
            _ => None,
        };
        if let Some(inner) = part.obj("text") {
            self.add_text(inner, body, anchors);
        }
        let len = body.text.len() - start;
        if let Some(kind) = kind.filter(|_| len > 0) {
            body.entities.push(TextEntity { start, len, kind });
        }
    }

    fn caption(&self, object: &TlObject, out: &mut Vec<Block>) -> Caption {
        object.obj("caption").map_or_else(Caption::default, |caption| Caption {
            text: self.text(caption, "text", out),
            credit: self.text(caption, "credit", out),
        })
    }

    fn photo(&self, object: &TlObject, name: &str) -> Option<Photo> {
        self.photos.get(&object.long(name)?).cloned()
    }

    fn block(&self, block: &TlObject, out: &mut Vec<Block>) {
        let line = |kind: LineKind, out: &mut Vec<Block>| {
            let text = self.text(block, "text", out);
            if !text.is_empty() {
                out.push(Block::Line(kind, text));
            }
        };
        match block.name {
            "pageBlockKicker" => line(LineKind::Kicker, out),
            "pageBlockTitle" => line(LineKind::Title, out),
            "pageBlockSubtitle" => line(LineKind::Subtitle, out),
            "pageBlockHeader" => line(LineKind::Header, out),
            "pageBlockSubheader" => line(LineKind::Subheader, out),
            "pageBlockParagraph" => line(LineKind::Paragraph, out),
            "pageBlockFooter" => line(LineKind::Footer, out),
            "pageBlockAuthorDate" => {
                let name = self.text(block, "author", out);
                let date = block.int("published_date").unwrap_or(0) as i64;
                if !name.is_empty() || date > 0 {
                    out.push(Block::Author { name, date });
                }
            }
            "pageBlockPreformatted" => {
                let code = self.text(block, "text", out);
                out.push(Block::Code { text: code, language: text(block, "language") });
            }
            "pageBlockDivider" => out.push(Block::Divider),
            "pageBlockAnchor" => out.push(Block::Anchor(text(block, "name"))),
            "pageBlockList" | "pageBlockOrderedList" => {
                let items = objects(block, "items")
                    .map(|item| {
                        let mut blocks = self.blocks(item, "blocks");
                        let words = self.text(item, "text", &mut blocks);
                        if !words.is_empty() {
                            blocks.push(Block::Line(LineKind::Paragraph, words));
                        }
                        Item { number: text(item, "num"), blocks }
                    })
                    .collect();
                out.push(Block::List(items));
            }
            "pageBlockBlockquote" | "pageBlockPullquote" => {
                let words = self.text(block, "text", out);
                let caption = self.text(block, "caption", out);
                out.push(Block::Quote { text: words, caption, pulled: block.name == "pageBlockPullquote" });
            }
            "pageBlockPhoto" => {
                let caption = self.caption(block, out);
                if let Some(photo) = self.photo(block, "photo_id") {
                    let url = text(block, "url");
                    if block.long("webpage_id").is_some_and(|id| id != 0) {
                        self.leads.borrow_mut().insert(url.clone());
                    }
                    out.push(Block::Photo { photo, caption, url });
                }
            }
            "pageBlockVideo" | "pageBlockAudio" => {
                let caption = self.caption(block, out);
                let id = block.long("video_id").or_else(|| block.long("audio_id"));
                if let Some(document) = id.and_then(|id| self.documents.get(&id)).cloned() {
                    out.push(Block::Media { document, caption, by_itself: block.flag("autoplay") });
                }
            }
            "pageBlockCover" => {
                if let Some(cover) = block.obj("cover") {
                    self.block(cover, out);
                }
            }
            "pageBlockEmbed" => {
                let caption = self.caption(block, out);
                let poster = self.photo(block, "poster_photo_id");
                // Some are only a piece of a page. They have no address, and are seen in the browser.
                let url = Some(text(block, "url")).filter(|url| url.starts_with("https://")).unwrap_or_default();
                let (width, height) = (block.int("w").unwrap_or(0), block.int("h").unwrap_or(0));
                out.push(Block::Frame { url, poster, width, height, caption });
            }
            "pageBlockEmbedPost" => {
                let blocks = self.blocks(block, "blocks");
                let caption = self.caption(block, out);
                out.push(Block::Post {
                    url: text(block, "url"),
                    author: text(block, "author"),
                    face: self.photo(block, "author_photo_id"),
                    date: block.int("date").unwrap_or(0) as i64,
                    blocks,
                    caption,
                });
            }
            "pageBlockCollage" | "pageBlockSlideshow" => {
                let items = self.blocks(block, "items");
                let caption = self.caption(block, out);
                out.push(Block::Pictures { items, caption, turned: block.name == "pageBlockSlideshow" });
            }
            "pageBlockChannel" => {
                if let Some(channel) = block.obj("channel") {
                    out.push(Block::Channel { title: text(channel, "title"), username: text(channel, "username") });
                }
            }
            "pageBlockTable" => {
                let title = self.text(block, "title", out);
                let rows = objects(block, "rows")
                    .map(|row| objects(row, "cells").map(|cell| self.cell(cell, out)).collect())
                    .collect();
                out.push(Block::Table(Table { title, rows, bordered: block.flag("bordered"), striped: block.flag("striped") }));
            }
            "pageBlockDetails" => {
                let title = self.text(block, "title", out);
                out.push(Block::Details { title, blocks: self.blocks(block, "blocks"), open: block.flag("open") });
            }
            "pageBlockRelatedArticles" => {
                let title = self.text(block, "title", out);
                let articles: Vec<Related> = objects(block, "articles")
                    .map(|article| Related {
                        url: text(article, "url"),
                        title: text(article, "title"),
                        description: text(article, "description"),
                        photo: self.photo(article, "photo_id"),
                        author: text(article, "author"),
                        date: article.int("published_date").unwrap_or(0) as i64,
                    })
                    .collect();
                self.leads.borrow_mut().extend(articles.iter().map(|article| article.url.clone()));
                out.push(Block::More { title, articles });
            }
            "pageBlockMap" => {
                let caption = self.caption(block, out);
                let number = |name: &str| match block.obj("geo")?.get(name) {
                    Some(TlValue::Double(value)) => Some(*value),
                    _ => None,
                };
                if let (Some(latitude), Some(longitude)) = (number("lat"), number("long")) {
                    out.push(Block::Map { latitude, longitude, caption });
                }
            }
            _ => {}
        }
    }

    fn cell(&self, cell: &TlObject, out: &mut Vec<Block>) -> Cell {
        let side = |middle: &str, end: &str| if cell.flag(middle) { 1 } else if cell.flag(end) { 2 } else { 0 };
        Cell {
            text: self.text(cell, "text", out),
            header: cell.flag("header"),
            across: side("align_center", "align_right"),
            down: side("valign_middle", "valign_bottom"),
            columns: cell.int("colspan").unwrap_or(1),
            rows: cell.int("rowspan").unwrap_or(1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{ok, refused, Bench};
    use ferrogram_mtproto::{tl, Tl};

    fn plain(words: &str) -> Tl {
        tl("textPlain").arg("text", words)
    }

    fn no_caption() -> Tl {
        tl("pageCaption").arg("text", tl("textEmpty")).arg("credit", tl("textEmpty"))
    }

    fn page(blocks: Vec<Tl>, reference: u8) -> Tl {
        let size = tl("photoSize").arg("type", "x").arg("w", 800).arg("h", 600).arg("size", 1000);
        let photo = tl("photo")
            .arg("id", 7i64)
            .arg("access_hash", 1i64)
            .arg("file_reference", vec![reference])
            .arg("date", 1)
            .arg("sizes", vec![size])
            .arg("dc_id", 2);
        let kept = tl("page").arg("url", "https://a.b/c").arg("blocks", blocks).arg("photos", vec![photo]).arg("documents", Vec::<Tl>::new());
        let page = tl("webPage")
            .arg("id", 1i64)
            .arg("url", "https://a.b/c")
            .arg("display_url", "a.b/c")
            .arg("hash", 0)
            .arg("site_name", "A")
            .arg("title", "C")
            .arg("cached_page", kept);
        tl("messages.webPage").arg("webpage", page).arg("chats", Vec::<Tl>::new()).arg("users", Vec::<Tl>::new())
    }

    fn ready(state: Signal<ArticleState>) -> Rc<Article> {
        match state.get_untracked() {
            ArticleState::Ready(article) => article,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_article_is_read_with_its_looks_places_and_pictures() {
        let bench = Bench::live();
        let state = bench.client.article("https://a.b/c");
        let words = tl("textConcat").arg(
            "texts",
            vec![
                plain("See "),
                tl("textUrl").arg("text", tl("textBold").arg("text", plain("the next"))).arg("url", "https://a.b/d").arg("webpage_id", 3i64),
                tl("textAnchor").arg("text", tl("textSuperscript").arg("text", plain("1"))).arg("name", "note"),
            ],
        );
        let item = tl("pageListOrderedItemText").arg("num", "4.").arg("text", plain("Four"));
        let blocks = vec![
            tl("pageBlockCover").arg("cover", tl("pageBlockPhoto").arg("photo_id", 7i64).arg("caption", no_caption())),
            tl("pageBlockTitle").arg("text", plain("The title")),
            tl("pageBlockParagraph").arg("text", words),
            tl("pageBlockOrderedList").arg("items", vec![item]),
            tl("pageBlockPhoto").arg("photo_id", 8i64).arg("caption", no_caption()),
        ];
        bench.answer("messages.getWebPage", ok(page(blocks, 1)));
        let article = ready(state);
        assert_eq!((article.title.as_str(), article.site.as_str()), ("The title", "A"));
        assert!(matches!(&article.blocks[0], Block::Photo { photo, .. } if photo.id == 7));
        assert_eq!(article.blocks[2], Block::Anchor("note".into()));
        let Block::Line(LineKind::Paragraph, body) = &article.blocks[3] else { panic!() };
        assert_eq!(body.text, "See the next1");
        let kinds: Vec<_> = body.entities.iter().map(|entity| (entity.start, entity.len, entity.kind.clone())).collect();
        assert!(kinds.contains(&(4, 8, EntityKind::TextUrl("https://a.b/d".into()))));
        assert!(kinds.contains(&(4, 8, EntityKind::Bold)) && kinds.contains(&(12, 1, EntityKind::Raised)));
        assert!(matches!(&article.blocks[4], Block::List(items) if items[0].number == "4."));
        // A picture that did not come with the page has no place.
        assert_eq!(article.blocks.len(), 5);
        assert!(article.is_article("https://a.b/d"));
    }

    #[test]
    fn an_article_that_failed_is_asked_for_again() {
        let bench = Bench::live();
        let state = bench.client.article("https://a.b/c");
        bench.answer("messages.getWebPage", refused(400, "WEBPAGE_NOT_FOUND"));
        assert!(matches!(state.get_untracked(), ArticleState::Failed(_)));
        bench.client.article("https://a.b/c");
        assert_eq!(state.get_untracked(), ArticleState::Loading);
        bench.answer("messages.getWebPage", ok(page(vec![tl("pageBlockTitle").arg("text", plain("Here"))], 1)));
        assert_eq!(ready(state).title, "Here");
        // One that is here is not asked for twice.
        bench.client.article("https://a.b/c");
        assert!(!bench.open_calls().iter().any(|name| *name == "messages.getWebPage"));
    }

    #[test]
    fn a_picture_whose_address_ran_out_gets_a_fresh_one() {
        let bench = Bench::live();
        let state = bench.client.article("https://a.b/c");
        let blocks = || vec![tl("pageBlockPhoto").arg("photo_id", 7i64).arg("caption", no_caption())];
        bench.answer("messages.getWebPage", ok(page(blocks(), 1)));
        let Block::Photo { photo, .. } = &ready(state).blocks[0] else { panic!() };
        let key = photo.full.file.key.clone();
        let fresh = Rc::new(std::cell::RefCell::new(None));
        let out = fresh.clone();
        assert!(bench.client.renew_article_file(&key, move |file| *out.borrow_mut() = file));
        bench.answer("messages.getWebPage", ok(page(blocks(), 9)));
        let file = fresh.borrow_mut().take().expect("the picture is still there");
        assert_eq!(file.key, key);
        assert_ne!(file.source, photo.full.file.source);
        assert!(!bench.client.renew_article_file("another", |_| {}));
    }
}
