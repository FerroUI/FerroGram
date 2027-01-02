//! What every view uses.

#![allow(unused_imports)]

pub use crate::ui::{ui, Dialog, LeftPage, RightPage, Section, Ui};
pub use crate::widgets::line;
pub use crate::widgets::*;
pub use ferrogram_client::host::{host, PickKind};
pub use ferrogram_client::{client, FileState, GroupSwitch, Mode, Part, PanelPlace, SendOptions, Unseen};
pub use ferrogram_controls::motion::{self, Way};
pub use ferrogram_controls::{
    glyph, icons, Avatar, Face, Fit, FormattedText, Icon, Picture, PictureKey, Ring, RowMaker, Rows, Surface, TextLook,
};
pub use ferrogram_core::stats::StatsOf;
pub use ferrogram_core::{
    time, AllowedReactions, Blob, Chat, ChatKind, Checklist, Document, DocumentKind, FileRef, Media, Message, MessageId, MessageRef, NameMark, PeerId,
    Store, Task, ThreadKey, User,
};
pub use ferrogram_theme::{mix, with_alpha, Font, Palette, Radius, Theme};
pub use ferroui_base::input::Key as KeyName;
pub use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
pub use ferroui_base::media::{FontWeight, TextAlignment, TextDecorations, TextTrimming, TextWrapping};
pub use ferroui_base::{CornerRadius, Ref};
pub use ferroui_controls::primitives::ScrollBarVisibility;
pub use ferroui_controls::{Control, TextBox};
pub use ferroui_view::prelude::*;
pub use std::rc::Rc;

/// A colour of the palette for a property.
pub fn color(argb: u32) -> ferroui_base::media::Color {
    Palette::color(argb)
}
