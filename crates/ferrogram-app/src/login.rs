//! The sign-in page.

use crate::common::*;
use ferrogram_client::host::host;
use ferrogram_client::{CodeKind, LinkState, LoginStep};
use ferrogram_controls::QrCode;
use ferrogram_controls::reading::room;
use ferrogram_mtproto::encode_qr;

#[component(rerender)]
pub fn LoginPage() -> Element {
    let theme = theme();
    let p = theme.palette();
    let phone = ui().is_phone();
    let step = client().login.with(|login| login.step.clone());
    let holder: NodeRef<ferroui_controls::Decorator> = use_hook(NodeRef::new);
    let last = use_hook(|| Rc::new(std::cell::Cell::new(std::mem::discriminant(&step))));
    if last.replace(std::mem::discriminant(&step)) != std::mem::discriminant(&step) {
        if let Some(holder) = holder.get() {
            motion::arrives_now(&holder, Way::Right);
        }
    }
    // The form is made again only when another step begins, so that a new code keeps what is typed.
    let form = match step {
        LoginStep::Credentials => rsx! { CredentialsForm { key: "id" } },
        LoginStep::Qr { link, .. } => rsx! { QrForm { key: "qr", link } },
        LoginStep::Phone => rsx! { PhoneForm { key: "phone" } },
        LoginStep::Code { phone, kind, length, again_at, can_resend } => {
            rsx! { CodeForm { key: "code", phone, kind, length, again_at, can_resend } }
        }
        LoginStep::Password { hint, can_recover } => rsx! { PasswordForm { key: "password", hint, can_recover } },
        LoginStep::Recovery { email } => rsx! { RecoveryForm { key: "recovery", email } },
        LoginStep::SignUp { .. } => rsx! { SignUpForm { key: "name" } },
        LoginStep::Bot => rsx! { BotForm { key: "bot" } },
    };
    let dark = theme.dark;
    // An account that stays signed in while another one is added.
    let waiting = client().accounts.with(|accounts| accounts.others().last().map(|account| account.name.clone()));
    rsx! {
        Grid {
            if phone {
                Border { background: color(p.surface_elevated) }
            } else {
                ferrogram_controls::Wallpaper { theme, sparse: true }
            }
            ScrollViewer {
                horizontal_scroll_bar_visibility: ScrollBarVisibility::Disabled,
                // The buttons in the corners scroll with the page, so that no text runs below them.
                Grid {
                    Border {
                        width: if phone { f64::NAN } else { 430.0 },
                        margin: if phone { 0.0 } else { 24.0 },
                        padding: (if phone { 22.0 } else { 38.0 }, 34.0),
                        vertical_alignment: VerticalAlignment::Center,
                        background: color(p.surface_elevated),
                        border_brush: color(p.border_subtle),
                        border_thickness: if phone { 0.0 } else { 1.0 },
                        corner_radius: if phone { 0.0 } else { 18.0 },
                        box_shadow: shadow(0.0, 18.0, 50.0, color(if phone { 0 } else { 0x30000000 })),
                        StackPanel {
                            Border {
                                width: 68.0,
                                height: 68.0,
                                corner_radius: 20.0,
                                background: color(p.accent_fill),
                                horizontal_alignment: HorizontalAlignment::Center,
                                Icon { path: icons::PLANE, size: 38.0, color: 0xFFFFFFFF }
                            }
                            Decorator { node_ref(holder), { form } }
                            Trouble {}
                        }
                    }
                    if let Some(name) = waiting {
                        Decorator {
                            horizontal_alignment: HorizontalAlignment::Left,
                            vertical_alignment: VerticalAlignment::Top,
                            margin: 12.0,
                            WordButton { text: format!("Back to {name}"), press: act(|| client().cancel_sign_in()) }
                        }
                    }
                    Decorator {
                        horizontal_alignment: HorizontalAlignment::Right,
                        vertical_alignment: VerticalAlignment::Top,
                        margin: 12.0,
                        IconButton {
                            icon: if dark { icons::SUN } else { icons::MOON },
                            tip: if dark { "Light theme" } else { "Dark theme" },
                            press: act(move || client().set(|settings| {
                                settings.theme = if dark { ferrogram_client::ThemeChoice::Light } else { ferrogram_client::ThemeChoice::Dark };
                            })),
                        }
                    }
                }
            }
        }
    }
}

/// What went wrong, and whether Telegram is reached.
#[component(rerender)]
fn Trouble() -> Element {
    let p = theme().palette();
    let error = client().login.with(|login| login.error.clone());
    // Each new mistake shakes its words.
    let words_of: NodeRef<Border> = use_hook(NodeRef::new);
    use_effect_with(error.clone(), move |error: &String| {
        if let Some(shown) = words_of.get().filter(|_| !error.is_empty()) {
            motion::shakes(&shown);
            crate::system::feel(ferroui_controls::HapticFeedbackType::Reject);
        }
    });
    let waits = client().login.with(|login| login.step != LoginStep::Credentials) && client().link.get() != LinkState::Online;
    rsx! {
        StackPanel {
            if !error.is_empty() {
                Border {
                    node_ref(words_of),
                    with(|words| motion::arrives(words, Way::Fade)),
                    margin: (0.0, 14.0, 0.0, 0.0),
                    padding: (12.0, 9.0),
                    corner_radius: Radius::CONTROL,
                    background: color(with_alpha(p.danger, 0x22)),
                    { words(error, Font::BODY - 0.5, p.danger).text_alignment(TextAlignment::Center) }
                }
            } else if waits {
                StackPanel {
                    orientation: Orientation::Horizontal,
                    horizontal_alignment: HorizontalAlignment::Center,
                    spacing: 8.0,
                    margin: (0.0, 14.0, 0.0, 0.0),
                    Spinner { size: 14.0 }
                    { line("Connecting to Telegram...", Font::CAPTION, p.text_secondary) }
                }
            }
        }
    }
}

/// The title and the explanation of a step.
#[component(rerender)]
fn Head(title: String, text: String) -> Element {
    let p = theme().palette();
    rsx! {
        StackPanel {
            spacing: 7.0,
            margin: (0.0, 18.0, 0.0, 20.0),
            { strong(title, Font::HEADING + 1.0, p.text_primary).horizontal_alignment(HorizontalAlignment::Center) }
            { words(text, Font::BODY, p.text_secondary).text_alignment(TextAlignment::Center) }
        }
    }
}

fn busy() -> bool {
    client().login.with(|login| login.busy)
}

fn other(text: &str, press: impl Fn() + 'static) -> Element {
    rsx! {
        Decorator {
            horizontal_alignment: HorizontalAlignment::Center,
            WordButton { text: text.to_string(), look: "link", press: act(press) }
        }
    }
}

fn demo_button() -> Element {
    other("Try the demo", || client().open_demo())
}

#[component(rerender)]
fn CredentialsForm() -> Element {
    let p = theme().palette();
    let (id, hash) = (use_signal(String::new), use_signal(String::new));
    let go = act(move || client().use_credentials(&id.get_untracked(), &hash.get_untracked()));
    let complete = id.with(|id| !id.trim().is_empty()) && hash.with(|hash| !hash.trim().is_empty());
    let number = |number: &'static str, text: &'static str| {
        rsx! {
            Grid {
                column_definitions: "Auto,*",
                Border {
                    width: 24.0,
                    height: room(24.0, &[Font::BODY]),
                    corner_radius: 12.0,
                    background: color(p.accent_subtle),
                    vertical_alignment: VerticalAlignment::Top,
                    { strong(number, Font::CAPTION, p.accent_light).horizontal_alignment(HorizontalAlignment::Center) }
                }
                { words(text, Font::BODY - 0.5, p.text_primary).grid_column(1).margin((11.0, 2.0, 0.0, 0.0)) }
            }
        }
    };
    let steps = vec![
        number("1", "Open my.telegram.org and sign in with your phone number."),
        number("2", "Choose \u{201C}API development tools\u{201D} and create an application."),
        number("3", "Enter your api_id and api_hash below. They are stored only on this device."),
    ];
    rsx! {
        StackPanel {
            Head { title: "Welcome to FerroGram", text: "Telegram requires every app to use its own API key. You only need to do this once." }
            StackPanel { spacing: 10.0, margin: (0.0, 0.0, 0.0, 6.0), { in_order(steps) } }
            Decorator {
                horizontal_alignment: HorizontalAlignment::Center,
                margin: (0.0, 0.0, 0.0, 12.0),
                WordButton { text: "Open my.telegram.org", icon: icons::OPEN, look: "link", press: act(|| host().open_url("https://my.telegram.org/apps")) }
            }
            StackPanel {
                spacing: 12.0,
                Field { value: id, label: "api_id", hint: "1234567", most: 12 }
                Field { value: hash, label: "api_hash", hint: "32 characters", most: 40, enter: Some(go.clone()) }
                WordButton { text: "Continue", wide: true, enabled: complete, press: go }
                { demo_button() }
            }
        }
    }
}

#[component(rerender)]
fn QrForm(link: String) -> Element {
    let p = theme().palette();
    let matrix = if link.is_empty() { None } else { encode_qr(link.as_bytes()).ok() };
    let waits = matrix.is_none();
    let failed = client().login.with(|login| !login.error.is_empty());
    rsx! {
        StackPanel {
            Head { title: "Log in by QR code", text: "Open Telegram on your phone, go to Settings > Devices > Link Desktop Device and scan this code." }
            Border {
                width: 236.0,
                height: 236.0,
                corner_radius: 18.0,
                background: color(0xFFFFFFFF),
                border_brush: color(p.border_subtle),
                border_thickness: 1.0,
                horizontal_alignment: HorizontalAlignment::Center,
                if waits {
                    if failed {
                        Decorator {
                            horizontal_alignment: HorizontalAlignment::Center,
                            WordButton { text: "Try again", icon: icons::REFRESH, press: act(|| client().choose_login(LoginStep::Qr { link: String::new(), expires: 0 })) }
                        }
                    } else {
                        Spinner { size: 34.0 }
                    }
                } else {
                    QrCode { matrix, size: 212.0, accent: 0xFF12171D }
                }
            }
            StackPanel {
                spacing: 2.0,
                margin: (0.0, 18.0, 0.0, 0.0),
                WordButton { text: "Log in by phone number", look: "soft", wide: true, icon: icons::PHONE, press: act(|| client().choose_login(LoginStep::Phone)) }
                Decorator { margin: (0.0, 6.0, 0.0, 0.0), { demo_button() } }
                { other("Log in as a bot", || client().choose_login(LoginStep::Bot)) }
                { other("Change API key", || client().change_credentials()) }
            }
        }
    }
}

#[component(rerender)]
fn PhoneForm() -> Element {
    let number = use_signal(|| "+".to_string());
    let go = act(move || client().send_phone(&number.get_untracked()));
    let complete = number.with(|number| number.chars().filter(char::is_ascii_digit).count() >= 7);
    rsx! {
        StackPanel {
            Head { title: "Your phone number", text: "Enter your number with the country code. Telegram will send you a login code." }
            StackPanel {
                spacing: 12.0,
                Field { value: number, label: "Phone number", kind: Some(Asked::TelephoneNumber), hint: "+1 234 567 8900", focus: true, most: 24, enter: Some(go.clone()) }
                WordButton { text: "Next", wide: true, enabled: complete, busy: busy(), press: go }
                { other("Log in by QR code", || client().choose_login(LoginStep::Qr { link: String::new(), expires: 0 })) }
            }
        }
    }
}

#[component(rerender)]
fn CodeForm(phone: String, kind: CodeKind, length: i32, again_at: i64, can_resend: bool) -> Element {
    let code = use_signal(String::new);
    let second = use_signal(time::now);
    use_hook(move || {
        fn tick(second: Signal<i64>) {
            ferrogram_client::host::after(std::time::Duration::from_secs(1), move || {
                if second.is_alive() {
                    second.set(time::now());
                    tick(second);
                }
            });
        }
        tick(second);
    });
    let go = act(move || client().submit_code(&code.get_untracked()));
    // The last digit sends the code.
    use_effect_with(code.get(), move |code: &String| {
        if length > 0 && code.trim().chars().count() as i32 == length && code.trim().chars().all(|c| c.is_ascii_digit()) {
            client().submit_code(code);
        }
    });
    let text = match kind {
        CodeKind::App => "We've sent the code to the Telegram app on your other device.".to_string(),
        CodeKind::Sms => "We've sent you a text message with the code.".to_string(),
        CodeKind::Call => "Telegram will call you with the code.".to_string(),
        CodeKind::Email(address) if !address.is_empty() => format!("We've sent the code to {address}."),
        CodeKind::Email(_) => "We've sent the code to your email.".to_string(),
        CodeKind::Other(text) => text,
    };
    let left = (again_at - second.get()).max(0);
    let again = match left {
        0 => "Resend the code".to_string(),
        left => format!("Resend the code in {}", time::duration(left as f64)),
    };
    rsx! {
        StackPanel {
            Head { title: phone, text }
            StackPanel {
                spacing: 12.0,
                Field { value: code, label: "Code", kind: Some(Asked::OneTimeCode), focus: true, most: 32, enter: Some(go.clone()) }
                WordButton { text: "Next", wide: true, enabled: code.with(|code| !code.trim().is_empty()), busy: busy(), press: go }
                if can_resend {
                    Decorator {
                        horizontal_alignment: HorizontalAlignment::Center,
                        WordButton { text: again, look: "link", enabled: left == 0, press: act(|| client().resend_code()) }
                    }
                }
                { other("Change phone number", || client().choose_login(LoginStep::Phone)) }
            }
        }
    }
}

#[component(rerender)]
fn PasswordForm(hint: String, can_recover: bool) -> Element {
    let password = use_signal(String::new);
    let go = act(move || {
        crate::system::password_entered();
        client().submit_password(&password.get_untracked());
    });
    let text = match hint.is_empty() {
        true => "Your account is protected with two-step verification.".to_string(),
        false => format!("Your account is protected with two-step verification. Hint: {hint}"),
    };
    rsx! {
        StackPanel {
            Head { title: "Your password", text }
            StackPanel {
                spacing: 12.0,
                Field { value: password, label: "Password", kind: Some(Asked::Password), secret: true, focus: true, enter: Some(go.clone()) }
                WordButton { text: "Log in", wide: true, enabled: password.with(|password| !password.is_empty()), busy: busy(), press: go }
                if can_recover {
                    { other("Forgot password?", || client().recover_password()) }
                }
                { other("Start over", || client().choose_login(LoginStep::Qr { link: String::new(), expires: 0 })) }
            }
        }
    }
}

#[component(rerender)]
fn RecoveryForm(email: String) -> Element {
    let code = use_signal(String::new);
    let go = act(move || client().submit_recovery(&code.get_untracked()));
    rsx! {
        StackPanel {
            Head { title: "Check your email", text: format!("We've sent a code to {email}. It will log you in and turn off two-step verification.") }
            StackPanel {
                spacing: 12.0,
                Field { value: code, label: "Code", kind: Some(Asked::OneTimeCode), focus: true, most: 16, enter: Some(go.clone()) }
                WordButton { text: "Log in", wide: true, enabled: code.with(|code| !code.trim().is_empty()), busy: busy(), press: go }
                { other("Start over", || client().choose_login(LoginStep::Qr { link: String::new(), expires: 0 })) }
            }
        }
    }
}

#[component(rerender)]
fn SignUpForm() -> Element {
    let p = theme().palette();
    let (first, last) = (use_signal(String::new), use_signal(String::new));
    let go = act(move || client().sign_up(&first.get_untracked(), &last.get_untracked()));
    rsx! {
        StackPanel {
            Head { title: "Your name", text: "This number has no account yet. Enter your name to create one." }
            StackPanel {
                spacing: 12.0,
                Field { value: first, label: "First name", kind: Some(Asked::GivenName), focus: true, most: 64 }
                Field { value: last, label: "Last name", kind: Some(Asked::FamilyName), most: 64, enter: Some(go.clone()) }
                WordButton { text: "Create account", wide: true, enabled: first.with(|name| !name.trim().is_empty()), busy: busy(), press: go }
                Button {
                    class: "link",
                    horizontal_alignment: HorizontalAlignment::Center,
                    on_click: |_| host().open_url("https://telegram.org/tos"),
                    { line("Telegram Terms of Service", Font::CAPTION, p.accent_light) }
                }
                { other("Change phone number", || client().choose_login(LoginStep::Phone)) }
            }
        }
    }
}

#[component(rerender)]
fn BotForm() -> Element {
    let token = use_signal(String::new);
    let go = act(move || client().sign_in_bot(&token.get_untracked()));
    rsx! {
        StackPanel {
            Head { title: "Log in as a bot", text: "Enter the token you received from @BotFather. Bots only see new messages." }
            StackPanel {
                spacing: 12.0,
                Field { value: token, label: "Token", hint: "123456789:AA...", secret: true, focus: true, enter: Some(go.clone()) }
                WordButton { text: "Log in", wide: true, enabled: token.with(|token| !token.trim().is_empty()), busy: busy(), press: go }
                { other("Log in by QR code", || client().choose_login(LoginStep::Qr { link: String::new(), expires: 0 })) }
            }
        }
    }
}
