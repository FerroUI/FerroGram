//! Pictures that stand in a text or a reaction in place of an emoji. The server names them by a number.

use crate::convert::{self, objects};
use crate::host::after;
use crate::Client;
use ferrogram_core::{Document, DocumentKind};
use ferrogram_mtproto::{call, TlValue};
use ferroui_view::prelude::*;
use ferroui_view::reactive::Owner;
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;

/// A text asks for all its pictures at once, and a chat for those of all its texts.
const WAIT: Duration = Duration::from_millis(40);
/// As many as the server gives at once.
const MOST: usize = 200;

pub(crate) struct CustomEmoji {
    owner: Owner,
    known: RefCell<HashMap<i64, Signal<Option<Document>>>>,
    wanted: RefCell<Vec<i64>>,
}

impl CustomEmoji {
    pub fn new(owner: Owner) -> Self {
        Self { owner, known: RefCell::default(), wanted: RefCell::default() }
    }

    /// The pictures of an account can only be loaded by it.
    pub fn clear(&self) {
        self.known.borrow_mut().clear();
        self.wanted.borrow_mut().clear();
    }
}

impl Client {
    /// The picture with this number, once it is known. What reads it runs again then.
    pub fn custom_emoji(&self, id: i64) -> Signal<Option<Document>> {
        if let Some(known) = self.emoji.known.borrow().get(&id) {
            return *known;
        }
        let here = self.store.borrow().sticker_sets.iter().flat_map(|set| &set.stickers).find(|sticker| sticker.id == id).cloned();
        let missing = here.is_none();
        let state = self.emoji.owner.with(|| signal(here));
        self.emoji.known.borrow_mut().insert(id, state);
        if missing && self.is_live() {
            let first = self.emoji.wanted.borrow().is_empty();
            self.emoji.wanted.borrow_mut().push(id);
            if first {
                let client = self.rc();
                after(WAIT, move || client.load_custom_emoji());
            }
        }
        state
    }

    fn load_custom_emoji(&self) {
        let wanted = std::mem::take(&mut *self.emoji.wanted.borrow_mut());
        for part in wanted.chunks(MOST) {
            // A text has an emoji in its place as long as there is no answer.
            self.try_ask(call("messages.getCustomEmojiDocuments").arg("document_id", part.to_vec()), |client, answer| {
                let Ok(value) = answer else { return };
                for object in value.as_vec().unwrap_or_default().iter().filter_map(TlValue::as_obj) {
                    // These are only an outline that takes the colour of the text: the emoji says as much.
                    let outline = objects(object, "attributes").any(|attribute| attribute.flag("text_color"));
                    let Some(document) = convert::document(object, false).filter(|document| !outline && matches!(document.kind, DocumentKind::Sticker { .. })) else {
                        continue;
                    };
                    let state = client.emoji.known.borrow().get(&document.id).copied();
                    if let Some(state) = state {
                        state.set(Some(document));
                    }
                }
            });
        }
    }
}
