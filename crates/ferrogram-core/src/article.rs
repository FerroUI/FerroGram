//! Articles: pages of the web that Telegram keeps in a form of its own, to be read at once.

use crate::model::{Document, FileRef, Media, Message, MessageId, MessageRef, PeerId, Photo, RichText};
use std::collections::HashSet;

/// A page as an article.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Article {
    pub url: String,
    pub site: String,
    pub title: String,
    pub blocks: Vec<Block>,
    pub views: i32,
    /// The addresses in it that are articles as well.
    pub leads: HashSet<String>,
}

/// What a line of an article is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    /// What stands above the title.
    Kicker,
    Title,
    Subtitle,
    Header,
    Subheader,
    Paragraph,
    Footer,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Caption {
    pub text: RichText,
    /// Who made it.
    pub credit: RichText,
}

impl Caption {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.credit.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// The number of an item that has one.
    pub number: String,
    pub blocks: Vec<Block>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub text: RichText,
    pub header: bool,
    /// Left is 0, the middle 1 and right 2; the same from above to below.
    pub across: u8,
    pub down: u8,
    pub columns: i32,
    pub rows: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub title: RichText,
    pub rows: Vec<Vec<Cell>>,
    pub bordered: bool,
    pub striped: bool,
}

/// A cell with the place it has in its table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed<'a> {
    pub row: i32,
    pub column: i32,
    pub cell: &'a Cell,
}

impl Table {
    /// Where the cells are: one that is taller than its row moves those of the next rows aside.
    pub fn places(&self) -> (i32, Vec<Placed<'_>>) {
        let (mut taken, mut found, mut columns) = (HashSet::new(), Vec::new(), 0);
        for (row, cells) in self.rows.iter().enumerate() {
            let (row, mut column) = (row as i32, 0);
            for cell in cells {
                while taken.contains(&(row, column)) {
                    column += 1;
                }
                let wide = cell.columns.clamp(1, 64);
                let tall = cell.rows.clamp(1, self.rows.len() as i32 - row);
                taken.extend((row..row + tall).flat_map(|row| (column..column + wide).map(move |column| (row, column))));
                found.push(Placed { row, column, cell });
                column += wide;
                columns = columns.max(column);
            }
        }
        (columns, found)
    }
}

/// An article that another one leads to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Related {
    pub url: String,
    pub title: String,
    pub description: String,
    pub photo: Option<Photo>,
    pub author: String,
    pub date: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Line(LineKind, RichText),
    Author { name: RichText, date: i64 },
    Code { text: RichText, language: String },
    Divider,
    /// A place that links lead to.
    Anchor(String),
    List(Vec<Item>),
    /// Words of somebody. One that is `pulled` repeats what the article says, to make it stand out.
    Quote { text: RichText, caption: RichText, pulled: bool },
    Photo { photo: Photo, caption: Caption, url: String },
    /// A film, or music.
    Media { document: Document, caption: Caption, by_itself: bool },
    /// A part of another site.
    Frame { url: String, poster: Option<Photo>, width: i32, height: i32, caption: Caption },
    /// A post of another site.
    Post { url: String, author: String, face: Option<Photo>, date: i64, blocks: Vec<Block>, caption: Caption },
    /// Pictures beside each other, or one after the other.
    Pictures { items: Vec<Block>, caption: Caption, turned: bool },
    Channel { title: String, username: String },
    Table(Table),
    Details { title: RichText, blocks: Vec<Block>, open: bool },
    More { title: RichText, articles: Vec<Related> },
    Map { latitude: f64, longitude: f64, caption: Caption },
}

impl Block {
    /// The blocks inside of it.
    pub fn inside(&self) -> Vec<&Block> {
        match self {
            Self::List(items) => items.iter().flat_map(|item| &item.blocks).collect(),
            Self::Post { blocks, .. } | Self::Details { blocks, .. } | Self::Pictures { items: blocks, .. } => blocks.iter().collect(),
            _ => Vec::new(),
        }
    }

    fn files(&self, found: &mut Vec<FileRef>) {
        let mut photo = |photo: &Photo| found.extend([photo.preview.file.clone(), photo.full.file.clone()]);
        match self {
            Self::Photo { photo: shown, .. } => photo(shown),
            Self::Frame { poster, .. } => poster.iter().for_each(photo),
            Self::Post { face, .. } => face.iter().for_each(photo),
            Self::More { articles, .. } => articles.iter().filter_map(|article| article.photo.as_ref()).for_each(photo),
            Self::Media { document, .. } => {
                found.push(document.file.clone());
                found.extend(document.thumb.iter().map(|thumb| thumb.file.clone()));
            }
            _ => {}
        }
        for block in self.inside() {
            block.files(found);
        }
    }

    fn anchors<'a>(&'a self, found: &mut Vec<&'a str>) {
        if let Self::Anchor(name) = self {
            found.push(name);
        }
        for block in self.inside() {
            block.anchors(found);
        }
    }
}

impl Article {
    /// The file of a picture, a film or a sound in it.
    pub fn file(&self, key: &str) -> Option<FileRef> {
        let mut found = Vec::new();
        for block in &self.blocks {
            block.files(&mut found);
        }
        found.into_iter().find(|file| &*file.key == key)
    }

    /// The place in this article that an address leads to. An empty one is its beginning.
    pub fn anchor<'a>(&self, link: &'a str) -> Option<&'a str> {
        let (page, name) = link.split_once('#')?;
        (page.is_empty() || same_page(page, &self.url)).then_some(name)
    }

    pub fn has_anchor(&self, name: &str) -> bool {
        let mut found = Vec::new();
        for block in &self.blocks {
            block.anchors(&mut found);
        }
        found.contains(&name)
    }

    pub fn is_article(&self, link: &str) -> bool {
        let page = link.split('#').next().unwrap_or_default();
        self.leads.iter().any(|lead| same_page(lead.split('#').next().unwrap_or_default(), page))
    }
}

/// The sound of an article as the player takes it. It belongs to no chat.
pub fn as_message(document: &Document, title: &str) -> MessageRef {
    let mut message = Message::new(MessageId(-1 - (document.id & i64::from(i32::MAX))), PeerId(0), crate::time::now());
    message.sender_name = title.into();
    message.media = Some(Media::Document(document.clone()));
    MessageRef::new(message)
}

fn same_page(one: &str, other: &str) -> bool {
    let bare = |url: &str| url.split_once("://").map_or(url, |(_, rest)| rest).split('#').next().unwrap_or_default().trim_end_matches('/').to_string();
    bare(one) == bare(other)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(columns: i32, rows: i32) -> Cell {
        Cell { columns, rows, ..Cell::default() }
    }

    #[test]
    fn a_tall_cell_moves_the_next_row_aside() {
        let table = Table { rows: vec![vec![cell(1, 2), cell(2, 1)], vec![cell(0, 0), cell(1, 9)]], ..Table::default() };
        let (columns, places) = table.places();
        assert_eq!(columns, 3);
        assert_eq!(places.iter().map(|at| (at.row, at.column)).collect::<Vec<_>>(), [(0, 0), (0, 1), (1, 1), (1, 2)]);
    }

    #[test]
    fn links_lead_to_places_of_the_page_and_to_other_articles() {
        let article = Article {
            url: "https://ferroui.com/story/".into(),
            blocks: vec![Block::Details { title: RichText::default(), blocks: vec![Block::Anchor("end".into())], open: false }],
            leads: ["https://ferroui.com/next".to_string()].into(),
            ..Article::default()
        };
        assert_eq!(article.anchor("#end"), Some("end"));
        assert_eq!(article.anchor("http://ferroui.com/story#end"), Some("end"));
        assert_eq!(article.anchor("https://ferroui.com/next#end"), None);
        assert!(article.has_anchor("end") && !article.has_anchor("start"));
        assert!(article.is_article("https://ferroui.com/next/#end") && !article.is_article("https://ferroui.com"));
    }
}
