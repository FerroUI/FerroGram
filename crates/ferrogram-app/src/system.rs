//! What the system around the window offers: its way back, its share sheet and what the hand feels.

use crate::common::*;
use crate::ui::Question;
use ferroui_base::ferro_thread_local;
use ferroui_base::input::text_input::{TextInputContentType, TextInputOptions, TextInputReturnKeyType};
use ferroui_base::media::imaging::Bitmap;
use ferroui_base::platform::{IOptionalFeatureProvider, ShareUIOptions};
use ferroui_base::threading::Dispatcher;
use ferroui_base::{Ref, WeakRef};
use ferroui_controls::platform::{IPlatformDialogImpl, PlatformAlertRequest};
use ferroui_controls::{Autofill, ContentDialogButton, ContentDialogResult, DataTransferManager, HapticFeedback, HapticFeedbackType, TextBox, TopLevel};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use url::Url;

ferro_thread_local! {
    static WINDOW: RefCell<Option<WeakRef<TopLevel>>> = const { RefCell::new(None) };
    static SHARED: RefCell<Option<Shared>> = const { RefCell::new(None) };
    static ANSWERS: Cell<bool> = const { Cell::new(false) };
    static ENTERED: Cell<bool> = const { Cell::new(false) };
}

/// The window that holds the chats, and not a floating document.
pub fn window() -> Option<Ref<TopLevel>> {
    WINDOW.with(|window| window.borrow().as_ref().and_then(WeakRef::upgrade))
}

/// The window is on the screen. The way back of the system (the button of a browser or of Android, a
/// swipe from the edge, the side button of a mouse) goes where Escape goes.
pub fn follow_window(window: &Ref<TopLevel>) {
    if WINDOW.with(|known| known.borrow().as_ref().and_then(WeakRef::upgrade)).is_some_and(|known| known.ptr_eq(window)) {
        return;
    }
    WINDOW.with(|known| *known.borrow_mut() = Some(window.downgrade()));
    crate::taking::follow(window);
    crate::lock::follow_hands(window);
    window.back_requested(|_, e| {
        if !e.handled() && ui().back() {
            e.set_handled(true);
        }
    });
}

/// Whether the key for commands is the one of Apple, also in a browser there.
pub fn uses_command() -> bool {
    ferroui_controls::Application::current()
        .and_then(|application| application.platform_settings())
        .is_some_and(|settings| settings.hotkey_configuration().command_modifiers.contains(ferroui_base::input::KeyModifiers::META))
}

// ---- Questions ------------------------------------------------------------------------------

/// Asks with the alert of the system, where it has one. It holds text alone, so a question with an
/// option to tick is not asked here. It tells whether the system asks.
pub fn asks(question: &Question) -> bool {
    if question.option.is_some() || !client().settings.with_untracked(|settings| settings.system_menus) {
        return false;
    }
    let alerts = window().and_then(|window| window.platform_impl()).and_then(|platform| {
        let features: &dyn IOptionalFeatureProvider = &*platform;
        features.try_get::<dyn IPlatformDialogImpl>()
    });
    let yes = ContentDialogButton::Primary;
    let request = PlatformAlertRequest {
        title: Some(question.title.clone()),
        message: Some(question.text.clone()),
        primary_button_text: Some(question.yes.clone()),
        close_button_text: Some("Cancel".into()),
        is_primary_button_enabled: true,
        // Return takes nothing away.
        default_button: if question.danger { ContentDialogButton::Close } else { yes },
        destructive_button: if question.danger { yes } else { ContentDialogButton::None },
        ..PlatformAlertRequest::default()
    };
    let Some(answer) = alerts.and_then(|alerts| alerts.show_alert(request)) else { return false };
    let run = question.run.clone();
    answer.on_completed(move |chosen| {
        if chosen == ContentDialogResult::Primary {
            run(false);
        }
    });
    true
}

// ---- What the hand feels --------------------------------------------------------------------

/// A short answer to the finger, where the device has one.
pub fn feel(kind: HapticFeedbackType) {
    if let Some(window) = window() {
        HapticFeedback::perform(&window, kind);
    }
}

// ---- Sharing with other applications --------------------------------------------------------

/// What goes to another application.
#[derive(Clone, Default)]
pub struct Shared {
    pub title: String,
    pub text: String,
    pub link: Option<String>,
    pub picture: Option<Rc<[u8]>>,
}

pub fn can_share() -> bool {
    window().is_some_and(|window| DataTransferManager::for_top_level(&window).is_supported())
}

/// Opens the share sheet of the system. Called while a press is handled: a browser allows it only then.
pub fn share(what: Shared) {
    let Some(window) = window() else { return };
    let manager = DataTransferManager::for_top_level(&window);
    if !ANSWERS.replace(true) {
        let answers = manager.data_requested(|_, e| {
            let Some(shared) = SHARED.with(|shared| shared.borrow_mut().take()) else { return };
            let data = e.request().data();
            data.properties().set_title(&shared.title);
            data.properties().set_application_name("FerroGram");
            if !shared.text.is_empty() {
                data.set_text(&shared.text);
            }
            if let Some(link) = shared.link.and_then(|link| Url::parse(&link).ok()) {
                data.set_web_link(link);
            }
            if let Some(picture) = shared.picture.and_then(|bytes| Bitmap::from_stream(&mut &bytes[..]).ok()) {
                data.set_bitmap(Rc::new(picture));
            }
        });
        answers.detach();
    }
    SHARED.with(|shared| *shared.borrow_mut() = Some(what));
    let shown = manager.show_share_ui(ShareUIOptions::default());
    Dispatcher::ui_thread().start_local(async move {
        if let Err(error) = shown.await {
            client().complain(format!("This cannot be shared: {error}"));
        }
    });
}

// ---- What an input is for -------------------------------------------------------------------

/// Tells the system what is asked for, for its keyboard, its passwords and the codes it gets. What has
/// no kind is left alone.
pub fn asks_for(input: &Ref<TextBox>, kind: Option<TextInputContentType>, goes_on: bool) {
    match kind {
        Some(kind) => TextInputOptions::set_content_type(input, kind),
        None => Autofill::set_is_enabled(input, false),
    }
    if goes_on {
        TextInputOptions::set_return_key_type(input, TextInputReturnKeyType::Go);
    }
}

/// A password was entered. Whether it is right is known later.
pub fn password_entered() {
    ENTERED.set(true);
}

/// The login is over. After a password the system may offer to keep it.
pub fn login_ended() {
    if ENTERED.replace(false) {
        Autofill::commit(None);
    }
}
