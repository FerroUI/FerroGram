//! Pure-Rust Telegram domain model, workspace store, search engine, embedded sample PDFs,
//! and live Telegram Bot API / MTProto gateway protocol support.

pub mod model;
pub mod sample_pdfs;
pub mod seed;
pub mod store;
pub mod transport;

pub use model::*;
pub use store::TelegramWorkspace;
pub use transport::{BotApiClient, HttpMethod, HttpRequest, HttpResponse};
