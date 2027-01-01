//! The workspace: two side panels that can be pinned, kept at the edge or hidden, and the
//! documents between them as tabs that can be split and floated.

mod documents;
mod drop_places;
mod panels;

pub use documents::{Documents, Dragged, MAIN};
pub use panels::{Panel, Panels, Place, Side};
