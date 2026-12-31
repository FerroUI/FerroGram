//! Memoization-friendly (`Clone + PartialEq`) callback wrappers for declarative `#[component(rerender)]` controls.

use ferrogram_core::{Attachment, ChatId, FolderId, MessageId, ReplyPreview, TopicId, UserId};
use std::rc::Rc;

/// Actions a user can invoke on a single message bubble.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MessageAction {
    Reply(ReplyPreview),
    StartEdit(MessageId, String),
    CopyText(String),
    TogglePin(MessageId),
    ForwardToSaved(MessageId),
    Delete(MessageId),
    ToggleReaction(MessageId, String),
    VotePoll(MessageId, usize),
    BotCallback(String),
}

/// Request to open a rich attachment inside a dedicated FerroDock workbench tab.
#[derive(Clone, Debug)]
pub enum OpenArtifactRequest {
    Code {
        id: String,
        filename: String,
        language: String,
        code: String,
    },
    Pdf {
        id: String,
        title: String,
        filename: String,
        bytes: Rc<Vec<u8>>,
    },
    Markdown {
        id: String,
        title: String,
        markdown: String,
    },
}

/// Payload emitted when the composer sends or edits a message.
#[derive(Clone, Debug)]
pub enum ComposerSubmit {
    Send {
        text: String,
        reply_to: Option<ReplyPreview>,
        attachment: Option<Attachment>,
        scheduled: Option<String>,
    },
    Edit {
        message_id: MessageId,
        new_text: String,
    },
}

macro_rules! rc_callback {
    ($name:ident, $($arg:ty),*) => {
        #[derive(Clone)]
        pub struct $name(pub Rc<dyn Fn($($arg),*)>);

        impl $name {
            pub fn new(f: impl Fn($($arg),*) + 'static) -> Self {
                Self(Rc::new(f))
            }
        }

        impl PartialEq for $name {
            fn eq(&self, other: &Self) -> bool {
                Rc::ptr_eq(&self.0, &other.0)
            }
        }
    };
}

rc_callback!(ChatSelectCallback, ChatId, Option<TopicId>);
rc_callback!(FolderSelectCallback, FolderId);
rc_callback!(ContactSelectCallback, UserId);
rc_callback!(MessageActionCallback, ChatId, MessageAction);
rc_callback!(ComposerSubmitCallback, ChatId, ComposerSubmit);
rc_callback!(OpenArtifactCallback, OpenArtifactRequest);
rc_callback!(ChatToggleCallback, ChatId, &'static str);
rc_callback!(VoiceControlCallback, &'static str);
rc_callback!(DraftChangedCallback, ChatId, String);
rc_callback!(SearchQueryChangedCallback, String);
