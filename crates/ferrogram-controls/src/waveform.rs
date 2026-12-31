//! Custom ProGPU `DrawingContext` audio waveform visualizer control & Telegram voice-note player.

use ferrogram_theme::{Radius, ThemePalette, ThemePreset};
use ferroui_base::input::InputElementImpl;
use ferroui_base::interactivity::InteractiveImpl;
use ferroui_base::layout::{LayoutableImpl, Orientation, VerticalAlignment};
use ferroui_base::media::immutable::ImmutableSolidColorBrush;
use ferroui_base::media::{DrawingContext, FontWeight, IBrush, TextWrapping};
use ferroui_base::{
    ferro_class, ferro_class_info, ferro_impl_classes, instantiate, FerroObjectImpl, Rect, Ref,
    Size, StyledElementImpl, VisualImpl,
};
use ferroui_controls::{Control, ControlImpl};
use ferroui_view::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// Custom ProGPU-rendered audio waveform bars control (`ferro_class!`).
#[repr(C)]
pub struct AudioWaveformControl {
    base: Control,
    bars: RefCell<Vec<f32>>,
    progress: Cell<f32>,
    active_color: Cell<u32>,
    inactive_color: Cell<u32>,
}

ferro_class!(AudioWaveformControl: Control);
ferro_class_info!(AudioWaveformControl { new: AudioWaveformControl::new });
ferro_impl_classes!(
    AudioWaveformControl: FerroObjectImpl,
    StyledElementImpl,
    InteractiveImpl,
    InputElementImpl,
    ControlImpl
);

impl LayoutableImpl for AudioWaveformControl {
    fn measure_override(_this: &Self, available_size: Size) -> Size {
        let w = if available_size.width.is_finite() && available_size.width > 40.0 {
            available_size.width.min(240.0)
        } else {
            190.0
        };
        Size::new(w, 28.0)
    }
}

impl VisualImpl for AudioWaveformControl {
    fn render(this: &Self, context: &mut DrawingContext) {
        let size = this.bounds().size();
        let w = size.width.max(40.0);
        let h = size.height.max(16.0);
        let bars = this.bars.borrow();
        if bars.is_empty() {
            return;
        }
        let progress = this.progress.get().clamp(0.0, 1.0);
        let active: Rc<dyn IBrush> = Rc::new(ImmutableSolidColorBrush::new(ThemePalette::color(
            this.active_color.get(),
        )));
        let inactive: Rc<dyn IBrush> = Rc::new(ImmutableSolidColorBrush::new(ThemePalette::color(
            this.inactive_color.get(),
        )));

        let count = bars.len();
        let slot_w = w / (count as f64);
        let bar_w = (slot_w * 0.58).clamp(2.0, 5.0);

        for (i, amp) in bars.iter().enumerate() {
            let frac = (i as f32) / (count.max(1) as f32);
            let bar_h = ((amp.clamp(0.12, 1.0) as f64) * (h - 4.0)).max(3.5);
            let x = (i as f64) * slot_w + (slot_w - bar_w) * 0.5;
            let y = (h - bar_h) * 0.5;
            let brush = if frac <= progress { &active } else { &inactive };
            context.fill_rectangle(brush, Rect::new(x, y, bar_w, bar_h), (bar_w * 0.5) as f32);
        }
    }
}

impl AudioWaveformControl {
    pub fn construct() -> Self {
        Self {
            base: Control::construct(),
            bars: RefCell::new(vec![0.3, 0.7, 0.5, 0.9, 0.4, 0.8, 0.6, 0.3]),
            progress: Cell::new(0.0),
            active_color: Cell::new(0xFF2AABEE),
            inactive_color: Cell::new(0x5594A3B8),
        }
    }

    pub fn new() -> Ref<Self> {
        instantiate(Self::construct())
    }

    pub fn update_waveform(&self, bars: &[f32], progress: f32, active: u32, inactive: u32) {
        *self.bars.borrow_mut() = bars.to_vec();
        self.progress.set(progress);
        self.active_color.set(active);
        self.inactive_color.set(inactive);
        self.invalidate_visual();
    }
}

/// Interactive Telegram Voice Note player card with ProGPU waveform, play/pause toggle,
/// speed selector (`1x` / `1.5x` / `2x`), and collapsible voice transcript.
#[component(rerender)]
pub fn VoiceNotePlayer(
    duration_secs: u32,
    waveform: Vec<f32>,
    transcript: Option<String>,
    theme: ThemePreset,
) -> Element {
    let p = theme.palette();
    let playing = use_signal(|| false);
    let progress = use_signal(|| 0.28_f32);
    let speed_idx = use_signal(|| 0u8);
    let show_transcript = use_signal(|| false);

    let speed_label = match speed_idx.get() {
        1 => "1.5×",
        2 => "2×",
        _ => "1×",
    };

    let wf_control = AudioWaveformControl::new();
    wf_control.update_waveform(
        &waveform,
        progress.get(),
        p.accent_light,
        p.border_strong,
    );

    let elapsed = ((duration_secs as f32) * progress.get()).round() as u32;

    rsx! {
        Border {
            background: ThemePalette::color(p.surface_bg),
            border_brush: ThemePalette::color(p.border_subtle),
            border_thickness: 1.0,
            corner_radius: Radius::SURFACE,
            padding: (10.0, 8.0),
            StackPanel {
                spacing: 6.0,
                StackPanel {
                    orientation: Orientation::Horizontal,
                    spacing: 10.0,
                    vertical_alignment: VerticalAlignment::Center,
                    Button {
                        class: "fg-accent",
                        width: 36.0,
                        height: 36.0,
                        corner_radius: Radius::CONTROL,
                        padding: 0.0,
                        on_click: move |_| {
                            let next = !playing.get();
                            playing.set(next);
                            if next {
                                progress.update(|v| *v = (*v + 0.18).fract().max(0.15));
                            }
                        },
                        {
                            crate::icons::vector_icon(
                                if playing.get() {
                                    crate::icons::ICON_PAUSE
                                } else {
                                    crate::icons::ICON_PLAY
                                },
                                16.0,
                                0xFFFFFFFF,
                            )
                        }
                    }
                    StackPanel {
                        spacing: 3.0,
                        { Element::Existing(wf_control.upcast()) }
                        StackPanel {
                            orientation: Orientation::Horizontal,
                            spacing: 8.0,
                            TextBlock {
                                text: format!("0:{elapsed:02} / 0:{duration_secs:02}"),
                                foreground: ThemePalette::color(p.text_secondary),
                                font_size: 11.0,
                            }
                            TextBlock {
                                text: if playing.get() { "Playing · ProGPU Audio" } else { "Voice Note" },
                                foreground: ThemePalette::color(p.accent_light),
                                font_size: 11.0,
                                font_weight: FontWeight::SemiBold,
                            }
                        }
                    }
                    Button {
                        class: "fg-pill",
                        padding: (6.0, 2.0),
                        font_size: 10.5,
                        on_click: move |_| speed_idx.update(|i| *i = (*i + 1) % 3),
                        { speed_label }
                    }
                    if transcript.is_some() {
                        Button {
                            class: if show_transcript.get() { "fg-pill-active" } else { "fg-pill" },
                            padding: (7.0, 2.0),
                            font_size: 10.5,
                            on_click: move |_| show_transcript.update(|v| *v = !*v),
                            "→A"
                        }
                    }
                }
                if show_transcript.get() {
                    if let Some(text) = transcript {
                        Border {
                            background: ThemePalette::color(p.code_bg),
                            corner_radius: Radius::CONTROL,
                            padding: (8.0, 6.0),
                            TextBlock {
                                text: text,
                                foreground: ThemePalette::color(p.text_secondary),
                                font_size: 12.0,
                                text_wrapping: TextWrapping::Wrap,
                            }
                        }
                    }
                }
            }
        }
    }
}
