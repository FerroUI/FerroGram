//! Effects of messages: the mark beside the time, and the dialog that sends a message with one.

use crate::backdrop::ChatGround;
use crate::common::*;
use crate::composer::forget_draft;
use crate::dialogs::{close, Sheet};
use crate::media::ReactionFace;
use ferrogram_client::host::after;
use ferrogram_controls::effects::{play, EffectsLayer};
use ferrogram_core::{Effect, ReactionKind};
use std::time::Duration;

/// The message has to be in its place before something goes out from it.
const SOON: Duration = Duration::from_millis(160);

/// An effect of a message, and what it needs to play.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub effect: i64,
    pub peer: PeerId,
    pub id: MessageId,
    pub outgoing: bool,
}

/// The emoji of an effect. It plays when the message is new, and when it is pressed.
#[component(rerender)]
pub fn EffectMark(shown: Shown, #[prop(default = 13.0)] size: f64) -> Element {
    let client = client();
    let place: NodeRef<Button> = use_hook(NodeRef::new);
    use_hook(|| crate::common::client().load_effects());
    let wanted = use_signal(move || crate::common::client().take_effect(shown.peer, shown.id) && motion::amount() == motion::Amount::Full);
    let known = client.read(Part::ACCOUNT, |store| store.effects.iter().find(|effect| effect.id == shown.effect).cloned());
    let file = match &known {
        Some(effect) if wanted.get() => {
            client.load_file(&effect.animation, None);
            client.file(&effect.animation).with(|state| state.blob().cloned())
        }
        Some(_) => None,
        None => {
            client.load_unknown_effect(shown.effect);
            None
        }
    };
    use_effect_with(file, move |file: &Option<Blob>| {
        let Some(file) = file.clone() else { return };
        after(SOON, move || {
            if wanted.is_alive() && wanted.get_untracked() {
                wanted.set(false);
                if let (Some(place), Some(animation)) = (place.get(), ferrogram_controls::moving::animation(&file)) {
                    play(&place, animation, !shown.outgoing);
                }
            }
        });
    });
    let Some(effect) = known else { return border().is_visible(false).into_element() };
    rsx! {
        Button {
            node_ref(place),
            class: "veil",
            corner_radius: 6.0,
            vertical_alignment: VerticalAlignment::Center,
            AutomationProperties.name: format!("Play the effect {}", effect.emoji),
            on_click: move |e| {
                e.set_handled(true);
                wanted.set(true);
            },
            ReactionFace { kind: ReactionKind::Emoji(effect.emoji.clone()), size, ink: theme().palette().text_primary }
        }
    }
}

/// Sends what was written with an effect over it.
#[component(rerender)]
pub fn EffectDialog(thread: ThreadKey, text: String) -> Element {
    let p = theme().palette();
    use_hook(|| client().load_effects());
    let chosen = use_signal(|| None::<Rc<Effect>>);
    let mark: NodeRef<Border> = use_hook(NodeRef::new);
    let (effects, premium) = client().read(Part::ACCOUNT, |store| (store.effects.clone(), store.self_user().is_some_and(|user| user.is_premium)));
    let now = chosen.get();
    let file = now.as_ref().and_then(|effect| {
        client().load_file(&effect.animation, None);
        client().file(&effect.animation).with(|state| state.blob().cloned())
    });
    // What is chosen shows itself.
    use_effect_with(file.map(|file| (file, now.as_ref().map(|effect| effect.id))), move |file: &Option<(Blob, Option<i64>)>| {
        let Some((file, _)) = file.clone() else { return };
        after(Duration::from_millis(30), move || {
            if !chosen.is_alive() || motion::amount() == motion::Amount::Off {
                return;
            }
            if let (Some(mark), Some(animation)) = (mark.get(), ferrogram_controls::moving::animation(&file)) {
                play(&mark, animation, false);
            }
        });
    });
    let choices: Vec<Element> = effects
        .iter()
        .map(|effect| {
            let (this, open) = (effect.clone(), premium || !effect.premium);
            let name = if open { format!("Effect {}", effect.emoji) } else { format!("Effect {}, needs Telegram Premium", effect.emoji) };
            let on = now.as_ref().is_some_and(|now| now.id == effect.id);
            rsx! {
                Button {
                    key: effect.id,
                    class: "veil",
                    corner_radius: Radius::CONTROL,
                    is_enabled: open,
                    AutomationProperties.name: name.clone(),
                    ToolTip.tip: name,
                    on_click: move |_| chosen.set(Some(this.clone())),
                    Border {
                        width: 52.0,
                        height: 52.0,
                        corner_radius: Radius::CONTROL,
                        opacity: if open { 1.0 } else { 0.45 },
                        background: color(if on { with_alpha(p.accent, 0x2E) } else { p.card_bg }),
                        border_thickness: 2.0,
                        border_brush: color(if on { p.accent } else { 0 }),
                        Decorator {
                            horizontal_alignment: HorizontalAlignment::Center,
                            vertical_alignment: VerticalAlignment::Center,
                            ReactionFace { kind: ReactionKind::Emoji(effect.emoji.clone()), size: 26.0, ink: p.text_primary }
                        }
                    }
                }
            }
        })
        .collect();
    let send = {
        let text = text.clone();
        act(move || {
            let Some(effect) = chosen.get_untracked() else { return };
            let (reply_to, quote, no_link_preview) = ui().writing(thread).with_untracked(|writing| {
                (writing.reply.as_ref().map(|message| message.id), writing.quote.clone(), writing.no_link_preview)
            });
            close();
            client().send_text(thread, text.trim(), SendOptions { reply_to, quote, no_link_preview, effect: effect.id, ..SendOptions::default() });
            forget_draft(thread);
        })
    };
    let emoji = now.as_ref().map(|effect| effect.emoji.clone()).unwrap_or_default();
    let none = effects.is_empty();
    rsx! {
        Sheet {
            title: "Send with an effect",
            yes: Some(("Send".to_string(), send)),
            enabled: now.is_some(),
            Grid {
                StackPanel {
                    spacing: 14.0,
                    Border {
                        corner_radius: Radius::SURFACE,
                        clip_to_bounds: true,
                        min_height: 210.0,
                        Grid {
                            ChatGround { peer: thread.peer }
                            Border {
                                background: color(p.bubble_out_bg),
                                corner_radius: 14.0,
                                padding: (12.0, 8.0),
                                margin: 16.0,
                                max_width: 300.0,
                                horizontal_alignment: HorizontalAlignment::Right,
                                vertical_alignment: VerticalAlignment::Center,
                                StackPanel {
                                    { words(text, Font::BODY, p.text_primary).max_lines(4).text_trimming(<dyn TextTrimming>::character_ellipsis()) }
                                    Border {
                                        node_ref(mark),
                                        min_height: 18.0,
                                        horizontal_alignment: HorizontalAlignment::Right,
                                        ReactionFace { kind: ReactionKind::Emoji(emoji), size: 13.0, ink: p.text_primary }
                                    }
                                }
                            }
                        }
                    }
                    if none {
                        Decorator { height: 60.0, Spinner {} }
                    } else {
                        WrapPanel { item_spacing: 8.0, line_spacing: 8.0, { in_order(choices) } }
                    }
                    { words("It plays once for both of you. A press on the emoji beside the time plays it again.", Font::CAPTION, p.text_secondary) }
                }
                EffectsLayer {}
            }
        }
    }
}
