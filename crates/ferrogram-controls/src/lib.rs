//! The controls of FerroGram that know nothing about accounts or connections.

pub mod avatar;
pub mod chart;
pub mod effects;
pub mod device_fonts;
pub mod font_file;
pub mod icons;
pub mod lottie;
pub mod motion;
pub mod moving;
pub mod photo;
pub mod picture;
pub mod qr_code;
pub mod reading;
pub mod rows;
pub mod surface;
pub mod text_font;
pub mod text_view;
pub mod wallpaper;
pub mod waveform;

pub use avatar::{Avatar, Face, Ring};
pub use icons::{glyph, Icon};
pub use moving::Moving;
pub use picture::{decoded, set_decoder, unreadable, Fit, Picture, PictureKey, Pixels};
pub use qr_code::QrCode;
pub use rows::{RowMaker, Rows};
pub use surface::Surface;
pub use text_view::{
    clear_selection, link_under_pointer, on_text_action, selected_text, set_picture_source, shows, FormattedText, TextLook, TextView, TextPress,
};
pub use wallpaper::Wallpaper;
pub use waveform::{Seek, Waveform};
