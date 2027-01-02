//! The articles of the demo.

use super::*;
use crate::article::*;

const STORY: &str = "https://ferroui.com";
const CLIENT: &str = "https://github.com/FerroUI/FerroGram";

fn line(kind: LineKind, text: &str) -> Block {
    Block::Line(kind, parse_markup(text))
}

fn words(text: &str) -> Block {
    line(LineKind::Paragraph, text)
}

/// Gives a part of a text a look that the markup of messages has no signs for.
fn with(mut text: RichText, part: &str, kind: EntityKind) -> RichText {
    if let Some(start) = text.text.find(part) {
        text.entities.push(TextEntity { start, len: part.len(), kind });
        text.entities.sort_by_key(|entity| (entity.start, std::cmp::Reverse(entity.len)));
    }
    text
}

fn caption(text: &str, credit: &str) -> Caption {
    Caption { text: parse_markup(text), credit: parse_markup(credit) }
}

fn shown(seed: u32, (width, height): (usize, usize), text: &str) -> Block {
    Block::Photo { photo: photo(seed, width, height), caption: caption(text, ""), url: String::new() }
}

fn item(number: &str, text: &str) -> Item {
    Item { number: number.into(), blocks: vec![words(text)] }
}

fn cell(text: &str) -> Cell {
    Cell { text: parse_markup(text), columns: 1, rows: 1, ..Cell::default() }
}

/// The article of an address.
pub fn article(url: &str) -> Option<Article> {
    let bare = |url: &str| url.split_once("://").map(|(_, rest)| rest.split('#').next().unwrap_or_default().trim_end_matches('/').to_string());
    let asked = bare(url)?;
    if Some(&asked) == bare(STORY).as_ref() {
        Some(story())
    } else if Some(&asked) == bare(CLIENT).as_ref() {
        Some(about_client())
    } else {
        None
    }
}

fn story() -> Article {
    let now = crate::time::now();
    let head = |text: &str| Cell { header: true, ..cell(text) };
    let side = |text: &str| Cell { rows: 2, down: 1, ..cell(text) };
    let formula = with(with(RichText::plain("Water is H2O, and energy is mc2."), "2O", EntityKind::Lowered), "2.", EntityKind::Raised);
    let formula = RichText {
        entities: formula.entities.into_iter().map(|entity| TextEntity { len: 1, ..entity }).collect(),
        ..formula
    };
    let blocks = vec![
        shown(2, (1280, 640), ""),
        line(LineKind::Kicker, "FerroUI"),
        line(LineKind::Title, "One interface for every screen"),
        line(LineKind::Subtitle, "How one program in Rust becomes an app for the desktop and a page of the web."),
        Block::Author { name: RichText::plain("FerroUI News"), date: now - 2 * DAY },
        Block::Line(
            LineKind::Paragraph,
            with(
                parse_markup(
                    "Most applications are written once for each system. **This one is not.** The same code lays out the text, draws the pictures and moves the panels wherever it runs, and [a chat client](https://github.com/FerroUI/FerroGram) is a good way to see it. In a hurry? Go to [the short version](https://ferroui.com#short).",
                ),
                "The same code",
                EntityKind::Marked,
            ),
        ),
        line(LineKind::Header, "What it is made of"),
        words("Each layer knows only the one below it:"),
        Block::Table(Table {
            title: RichText::plain("The layers of the client"),
            rows: vec![
                vec![head("Side"), head("Layer"), head("What it does")],
                vec![side("**Network**"), cell("`ferrogram-mtproto`"), cell("Encryption and transport")],
                vec![cell("`ferrogram-client`"), cell("Accounts, chats and files")],
                vec![side("**Screen**"), cell("`ferrogram-controls`"), cell("Bubbles, text and motion")],
                vec![cell("`ferrogram-app`"), cell("Pages, panels and menus")],
            ],
            bordered: true,
            striped: true,
        }),
        line(LineKind::Header, "A component"),
        words("A part of the interface is a function. It says what there is to see, and the library finds out what changed."),
        Block::Code {
            text: RichText::plain(
                "#[component]\npub fn Counter(start: i32) -> Element {\n    let count = signal(start);\n    rsx! {\n        Button {\n            on_click: move |_| count.update(|count| *count += 1),\n            TextBlock { text: format!(\"{} times\", count.get()) }\n        }\n    }\n}",
            ),
            language: "rust".into(),
        },
        Block::Quote {
            text: RichText::plain("What moves tells where things come from and where they went."),
            caption: RichText::plain("From the guide to motion of this client"),
            pulled: true,
        },
        line(LineKind::Header, "Pictures and films"),
        Block::Pictures {
            items: vec![shown(1, (960, 600), "Morning"), shown(3, (960, 600), "Noon"), shown(5, (960, 600), "Night")],
            caption: caption("Three drawings, one after the other.", "Drawn by the demo itself"),
            turned: true,
        },
        Block::Media {
            document: film(6031, "sintel-sample.mp4", 423_728, (640, 360), 12.0, DocumentKind::Video { round: false }),
            caption: caption("A film plays where it stands, and what is drawn over it stays above it.", "Sintel, the Blender Foundation"),
            by_itself: false,
        },
        Block::Pictures {
            items: vec![shown(4, (640, 480), ""), shown(6, (480, 480), ""), shown(7, (640, 360), "")],
            caption: caption("Or beside each other.", ""),
            turned: false,
        },
        line(LineKind::Header, "Small things that matter"),
        Block::List(vec![
            item("", "Text can be **selected**, copied and read aloud."),
            item("", "Everything works with the keyboard."),
            Item {
                number: String::new(),
                blocks: vec![
                    words("Movement follows the settings of the system:"),
                    Block::List(vec![item("1.", "all of it,"), item("2.", "less of it,"), item("3.", "none.")]),
                ],
            },
        ]),
        Block::Details {
            title: RichText::plain("What about formulas?"),
            blocks: vec![Block::Line(LineKind::Paragraph, formula)],
            open: false,
        },
        Block::Divider,
        Block::Anchor("short".into()),
        line(LineKind::Subheader, "The short version"),
        Block::Quote {
            text: parse_markup("One language, one set of controls, one way to draw."),
            caption: RichText::default(),
            pulled: false,
        },
        line(LineKind::Footer, "This article belongs to the demo. It was written for it and is on no server."),
        Block::More {
            title: RichText::plain("Read next"),
            articles: vec![Related {
                url: CLIENT.into(),
                title: "FerroGram from the inside".into(),
                description: "A client in Rust, from the protocol to the pixels.".into(),
                photo: Some(photo(5, 640, 360)),
                author: "FerroUI News".into(),
                date: now - 6 * HOUR,
            }],
        },
    ];
    Article {
        url: STORY.into(),
        site: "FerroUI".into(),
        title: "One interface for every screen".into(),
        blocks,
        views: 18_200,
        leads: [CLIENT.to_string()].into(),
    }
}

fn about_client() -> Article {
    Article {
        url: CLIENT.into(),
        site: "GitHub".into(),
        title: "FerroGram from the inside".into(),
        blocks: vec![
            line(LineKind::Title, "FerroGram from the inside"),
            Block::Author { name: RichText::plain("FerroUI News"), date: crate::time::now() - 6 * HOUR },
            shown(5, (1280, 640), "The evening of the demo."),
            words("The client speaks the protocol of Telegram itself. Nothing stands between it and the server, and nothing is kept anywhere but on the device."),
            line(LineKind::Header, "Where to begin"),
            Block::List(vec![
                item("1.", "Read how a message becomes a bubble."),
                item("2.", "Open a file of code in a tab beside the chats."),
                item("3.", "Go back to [the first article](https://ferroui.com)."),
            ]),
        ],
        views: 4_310,
        leads: [STORY.to_string()].into(),
    }
}
