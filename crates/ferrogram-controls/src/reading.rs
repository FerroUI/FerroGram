//! The size of the text that is drawn here, as the user reads it.

use ferroui_base::ferro_thread_local;
use ferroui_base::platform::IPlatformAccessibilitySettings;
use ferroui_view::prelude::*;
use std::cell::OnceCell;

ferro_thread_local! {
    static FACTOR: OnceCell<(Owner, Signal<f64>)> = const { OnceCell::new() };
}

fn factor() -> Signal<f64> {
    FACTOR.with(|held| {
        held.get_or_init(|| {
            let owner = Owner::new_root();
            let factor = owner.with(|| signal(1.0));
            (owner, factor)
        })
        .1
    })
}

/// How much larger than usual the text is. What read [`scaled`] runs again.
pub fn set_factor(size: f64) {
    factor().set_if_changed(size);
}

/// The size that a text is drawn with. The text blocks of FerroUI do this by themselves.
pub fn scaled(size: f64) -> f64 {
    if factor().get() == 1.0 {
        return size;
    }
    <dyn IPlatformAccessibilitySettings>::current().map_or(size, |settings| settings.text_scale(size))
}

/// A length that holds lines of text of these sizes, for text as large as it is now.
pub fn room(length: f64, lines: &[f64]) -> f64 {
    length + lines.iter().map(|size| (scaled(*size) - size) * 1.35).sum::<f64>()
}
