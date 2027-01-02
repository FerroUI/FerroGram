//! The domain of the client: the model, the store and its rules, formatted text, local time, and
//! the demo workspace.

pub mod art;
pub mod article;
pub mod backdrop;
pub mod effect;
pub mod bar;
pub mod demo;
pub mod demo_stats;
pub mod emoji;
pub mod export;
pub mod menu_apps;
pub mod model;
pub mod notice;
pub mod notify;
pub mod robot;
pub mod sample_pdfs;
pub mod saved;
pub mod shelf;
pub mod sponsored;
pub mod stats;
pub mod store;
pub mod text;
pub mod time;
pub mod voice;

pub use backdrop::{demo_styles, Backdrop, ChatStyle, StyleSide, FILLS};
pub use effect::{demo_effects, Effect};
pub use model::*;
pub use notify::{
    Alert, NotifyBook, NotifyPlace, NotifyScope, NotifySettings, Quiet, ReactionSettings, ReactionsFrom, Tone, Wishes, FOREVER,
};
pub use saved::{SavedChat, SavedTag, HIDDEN_AUTHOR};
pub use menu_apps::{AppPlaces, MenuApp};
pub use shelf::{Shelf, StoryAlbum, StoryShelf, MOST_PINS};
pub use sponsored::{SponsorInfo, Sponsored, SponsoredId, SponsoredList, SponsoredPeer};
pub use store::{presence_text, thread_rows, LoadedPart, Row, Store};
