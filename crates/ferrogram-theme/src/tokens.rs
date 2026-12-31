//! Unified WinUI 3 Fluent 2 geometric design tokens shared across all FerroGram crates.
//!
//! Enforces a disciplined 4-step concentric corner-radius scale so buttons, inputs, cards,
//! tabs, badges, and dialogs feel crisp, architectural, and consistent on desktop and mobile
//! with zero over-rounded oval distortions.

/// Disciplined WinUI 3 Fluent 2 corner-radius scale for FerroGram.
pub struct Radius;

impl Radius {
    /// `4.0 px` — Micro tags, status chips, and compact badges (`DEMO`, `BOT`, `PDF`, `IDE`, `LIVE`, latency).
    pub const MICRO: f64 = 4.0;

    /// `6.0 px` — All interactive controls: buttons, text inputs, search bars, filter chips, segmented tabs, reactions.
    pub const CONTROL: f64 = 6.0;

    /// `8.0 px` — Elevated cards, panels, segmented group shells, list selection rows, composer bar, attachment cards.
    pub const SURFACE: f64 = 8.0;

    /// `12.0 px` — Top-level floating hero overlays (Login card, modal dialogs) and Telegram message bubbles.
    pub const DIALOG: f64 = 12.0;
}
