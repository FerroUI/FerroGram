//! The sizes that every view shares.

/// Corner radii, from the smallest part to the largest.
pub struct Radius;

impl Radius {
    /// Marks inside a line of text and small labels.
    pub const MICRO: f64 = 4.0;
    /// Buttons, inputs and rows of a list.
    pub const CONTROL: f64 = 8.0;
    /// Cards and attachments.
    pub const SURFACE: f64 = 10.0;
    /// Dialogs, menus and message bubbles.
    pub const DIALOG: f64 = 14.0;
}

/// Font sizes of the interface. The text of messages has a size of its own in the settings.
pub struct Font;

impl Font {
    pub const SMALL: f64 = 11.5;
    pub const CAPTION: f64 = 12.5;
    pub const BODY: f64 = 14.0;
    pub const TITLE: f64 = 15.5;
    pub const HEADING: f64 = 20.0;
    pub const HERO: f64 = 26.0;
}
