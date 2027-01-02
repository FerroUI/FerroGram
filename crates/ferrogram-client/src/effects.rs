//! Effects of messages: the list of the server, and which ones have still to play.

use crate::convert::{self, objects, text};
use crate::{Client, Part};
use ferrogram_core::{demo_effects, Effect, FileRef, FileSource, Message, MessageId, PeerId};
use ferrogram_mtproto::{call, TlObject};
use std::rc::Rc;

/// The animation that belongs to a sticker with an effect: a file of its own behind the same document.
fn effect_of_sticker(object: &TlObject) -> Option<FileRef> {
    let size = objects(object, "video_thumbs").find(|size| size.name == "videoSize" && text(size, "type") == "f")?;
    let file = convert::document(object, false)?.file;
    let FileSource::Document { id, access_hash, reference, .. } = &file.source else { return None };
    Some(FileRef {
        key: format!("document/{id}/f").into(),
        source: FileSource::Document { id: *id, access_hash: *access_hash, reference: reference.clone(), thumb: "f".into() },
        dc: file.dc,
        size: i64::from(size.int("size").unwrap_or(0)),
    })
}

fn effect_of(object: &TlObject, documents: &[&TlObject]) -> Option<Effect> {
    let document = |name: &str| {
        let id = object.long(name)?;
        documents.iter().copied().find(|document| document.long("id") == Some(id))
    };
    let animation = match document("effect_animation_id") {
        Some(own) => convert::document(own, false)?.file,
        None => effect_of_sticker(document("effect_sticker_id")?)?,
    };
    Some(Effect { id: object.long("id")?, emoji: text(object, "emoticon"), premium: object.flag("premium_required"), animation })
}

impl Client {
    /// Asks for the effects, once.
    pub fn load_effects(&self) {
        if !self.first_time("effects") {
            return;
        }
        if !self.is_live() {
            return self.change(Part::ACCOUNT, |store| store.effects = demo_effects());
        }
        self.try_ask(call("messages.getAvailableEffects").arg("hash", 0), |client, answer| {
            let Ok(value) = answer else { return client.forget_asked("effects") };
            let Some(object) = value.as_obj().filter(|object| object.name == "messages.availableEffects") else { return };
            let documents: Vec<&TlObject> = objects(object, "documents").collect();
            let effects = objects(object, "effects").filter_map(|effect| effect_of(effect, &documents)).map(Rc::new).collect();
            client.change(Part::ACCOUNT, |store| store.effects = effects);
        });
    }

    /// Asks again, once for each effect that is not in the list.
    pub fn load_unknown_effect(&self, id: i64) {
        if self.is_live() && !self.store.borrow().effects.is_empty() && self.first_time(format!("effect {id}")) {
            self.forget_asked("effects");
            self.load_effects();
        }
    }

    /// Remembers that the effect of a message has not been seen yet.
    pub(crate) fn effect_waits(&self, message: &Message) {
        if message.effect != 0 {
            self.waiting_effects.borrow_mut().insert((message.peer, message.id));
        }
    }

    /// Whether the effect of a message plays by itself now. It does so once.
    pub fn take_effect(&self, peer: PeerId, id: MessageId) -> bool {
        self.waiting_effects.borrow_mut().remove(&(peer, id))
    }
}
