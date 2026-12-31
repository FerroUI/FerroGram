//! Custom ProGPU `DrawingContext` audio waveform visualizer control & Telegram voice-note player.

use ferrogram_theme::{Radius, ThemePalette, ThemePreset};
use ferroui_base::input::InputElementImpl;
use ferroui_base::interactivity::InteractiveImpl;
use ferroui_base::layout::{LayoutableImpl, Orientation, VerticalAlignment};
use ferroui_base::media::immutable::ImmutableSolidColorBrush;
use ferroui_base::media::{DrawingContext, FontWeight, IBrush, TextWrapping};
use ferroui_base::threading::{DispatcherPriority, DispatcherTimer};
use ferroui_base::{
    ferro_class, ferro_class_info, ferro_impl_classes, instantiate, FerroObjectImpl, Rect, Ref,
    Size, StyledElementImpl, Visual, VisualImpl,
};
use ferroui_controls::{Control, ControlImpl};
use ferroui_view::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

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
            available_size.width.clamp(80.0, 220.0)
        } else {
            160.0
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

/// Interactive Telegram Voice Note player card with ProGPU waveform, timer-driven playback,
/// interactive click-to-scrub, speed selector (`1×` / `1.5×` / `2×`), and collapsible transcript.
#[component(rerender)]
pub fn VoiceNotePlayer(
    duration_secs: u32,
    waveform: Vec<f32>,
    transcript: Option<String>,
    theme: ThemePreset,
) -> Element {
    let p = theme.palette();
    let playing = use_signal(|| false);
    let progress = use_signal(|| 0.0_f32);
    let speed_idx = use_signal(|| 0u8);
    let show_transcript = use_signal(|| false);
    let play_generation = use_hook(|| Rc::new(Cell::new(0u64)));
    let alive = use_hook(|| {
        let flag = Rc::new(Cell::new(true));
        let f = flag.clone();
        ferroui_view::on_cleanup(move || f.set(false));
        flag
    });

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
    let wf_visual: Ref<Visual> = wf_control.clone().upcast();

    let dur = duration_secs.max(1);
    let elapsed = ((dur as f32) * progress.get()).round().min(dur as f32) as u32;
    let el_min = elapsed / 60;
    let el_sec = elapsed % 60;
    let dur_min = dur / 60;
    let dur_sec = dur % 60;

    rsx! {
        Border {
            background: ThemePalette::color(p.surface_bg),
            border_brush: ThemePalette::color(p.border_subtle),
            border_thickness: 1.0,
            corner_radius: Radius::SURFACE,
            padding: (10.0, 8.0),
            StackPanel {
                spacing: 6.0,
                Grid {
                    column_definitions: [auto(), star(1.0), auto(), auto()],
                    Button {
                        Grid.column: 0,
                        class: "fg-accent",
                        width: 36.0,
                        height: 36.0,
                        corner_radius: Radius::CONTROL,
                        padding: 0.0,
                        vertical_alignment: VerticalAlignment::Center,
                        margin: (0.0, 0.0, 8.0, 0.0),
                        on_click: {
                            let alive_flag = alive.clone();
                            let gen_counter = play_generation.clone();
                            move |_| {
                                let next = !playing.get();
                                let next_gen = gen_counter.get().wrapping_add(1);
                                gen_counter.set(next_gen);
                                playing.set(next);
                                if next {
                                    if progress.get() >= 0.99 {
                                        progress.set(0.0);
                                    }
                                    let a = alive_flag.clone();
                                    let gc = gen_counter.clone();
                                    let _timer = DispatcherTimer::run(
                                        move || {
                                            if !a.get() || gc.get() != next_gen || !playing.get() {
                                                return false;
                                            }
                                            let mult = match speed_idx.get() {
                                                1 => 1.5_f32,
                                                2 => 2.0_f32,
                                                _ => 1.0_f32,
                                            };
                                            let step = (0.10 * mult) / (dur as f32);
                                            let updated = progress.get() + step;
                                            if updated >= 1.0 {
                                                progress.set(1.0);
                                                playing.set(false);
                                                return false;
                                            }
                                            progress.set(updated);
                                            true
                                        },
                                        Duration::from_millis(100),
                                        DispatcherPriority::NORMAL,
                                    )
                                    .detach();
                                }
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
                        Grid.column: 1,
                        spacing: 3.0,
                        vertical_alignment: VerticalAlignment::Center,
                        margin: (0.0, 0.0, 6.0, 0.0),
                        Border {
                            background: ThemePalette::color(0x00000000),
                            clip_to_bounds: true,
                            on_pointer_pressed: {
                                let vis = wf_visual.clone();
                                move |e: &ferroui_base::input::PointerPressedEventArgs| {
                                    let pos = e.get_position(Some(&vis));
                                    let w = vis.bounds().size().width.max(40.0);
                                    let frac = (pos.x / w).clamp(0.0, 1.0) as f32;
                                    progress.set(frac);
                                }
                            },
                            { Element::Existing(wf_control.upcast()) }
                        }
                        StackPanel {
                            orientation: Orientation::Horizontal,
                            spacing: 6.0,
                            TextBlock {
                                text: format!("{el_min}:{el_sec:02} / {dur_min}:{dur_sec:02}"),
                                foreground: ThemePalette::color(p.text_secondary),
                                font_size: 10.5,
                            }
                            TextBlock {
                                text: if playing.get() { "Playing" } else if progress.get() >= 0.99 { "Played" } else { "Voice" },
                                foreground: ThemePalette::color(p.accent_light),
                                font_size: 10.5,
                                font_weight: FontWeight::SemiBold,
                            }
                        }
                    }
                    Button {
                        Grid.column: 2,
                        class: "fg-pill",
                        padding: (6.0, 2.0),
                        font_size: 10.5,
                        vertical_alignment: VerticalAlignment::Center,
                        margin: (0.0, 0.0, 4.0, 0.0),
                        on_click: move |_| speed_idx.update(|i| *i = (*i + 1) % 3),
                        { speed_label }
                    }
                    if transcript.is_some() {
                        Button {
                            Grid.column: 3,
                            class: if show_transcript.get() { "fg-pill-active" } else { "fg-pill" },
                            padding: (6.0, 2.0),
                            font_size: 10.5,
                            vertical_alignment: VerticalAlignment::Center,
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
