//! The page on which a photo is cropped, turned and drawn on before it is sent.

use crate::common::*;
use ferrogram_client::host::{after, PickedFile};
use ferrogram_controls::decoded;
use ferrogram_controls::photo::{finished, Brush, Changed, Edits, PhotoEditor, Task as Work};
use ferroui_base::input::KeyModifiers;
use ferroui_base::Size;
use ferroui_controls::Slider;
use std::time::Duration;

/// The longest side of a photo that was worked on. The server makes photos no larger than that.
pub const MOST: f64 = 2560.0;
const PAGE: u32 = 0xFF0C1117;
const LIGHT: u32 = 0xFFF3F6F9;
const SOFT: u32 = 0xFFB3BEC9;
const COLORS: [(&str, u32); 8] = [
    ("White", 0xFFFFFFFF),
    ("Black", 0xFF14181D),
    ("Red", 0xFFE5484D),
    ("Orange", 0xFFF29B38),
    ("Yellow", 0xFFF7D038),
    ("Green", 0xFF46B35A),
    ("Blue", 0xFF3A8FE0),
    ("Purple", 0xFF9A5BD6),
];
/// The shapes a photo can be cut to. Without a number it is free, or the one of the photo.
const SHAPES: [(&str, f64); 6] = [("Square", 1.0), ("4:3", 4.0 / 3.0), ("3:4", 0.75), ("16:9", 16.0 / 9.0), ("9:16", 9.0 / 16.0), ("3:2", 1.5)];
const BRUSHES: [(Brush, &str, &str); 3] =
    [(Brush::Pen, "Pen", icons::EDIT), (Brush::Marker, "Marker", icons::MARKER), (Brush::Arrow, "Arrow", icons::ARROW)];

/// A photo that is worked on, and what happens with it then.
#[derive(Clone)]
pub struct Editing {
    file: PickedFile,
    /// It becomes the picture of somebody or of a chat.
    face: bool,
    done: Rc<dyn Fn(PickedFile)>,
}

impl PartialEq for Editing {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.done, &other.done)
    }
}

pub fn can_edit(file: &PickedFile) -> bool {
    matches!(file.mime.as_str(), "image/jpeg" | "image/png" | "image/webp" | "image/bmp")
}

/// Opens a photo to work on it. Nothing happens when that is cancelled.
pub fn edit(file: PickedFile, done: impl Fn(PickedFile) + 'static) {
    ui().editing.set(Some(Editing { file, face: false, done: Rc::new(done) }));
}

/// Lets the user choose the part of a photo that becomes a picture of somebody. A picture that cannot
/// be worked on is taken as it is.
pub fn edit_face(file: PickedFile, done: impl Fn(PickedFile) + 'static) {
    if can_edit(&file) {
        ui().editing.set(Some(Editing { file, face: true, done: Rc::new(done) }));
    } else {
        done(file);
    }
}

/// What was done, step by step.
#[derive(Clone, Debug, PartialEq)]
struct Steps {
    all: Vec<Edits>,
    at: usize,
}

impl Steps {
    fn new(first: Edits) -> Self {
        Self { all: vec![first], at: 0 }
    }

    fn now(&self) -> &Edits {
        &self.all[self.at]
    }

    /// What was taken back is gone once something else is done.
    fn add(&mut self, edits: Edits) {
        if *self.now() != edits {
            self.all.truncate(self.at + 1);
            self.all.push(edits);
            self.at += 1;
        }
    }

    fn can(&self, by: isize) -> bool {
        self.at.checked_add_signed(by).is_some_and(|at| at < self.all.len())
    }

    fn step(&mut self, by: isize) {
        if self.can(by) {
            self.at = self.at.saturating_add_signed(by);
        }
    }
}

/// The name of the file that is made from another one.
pub fn named(name: &str, png: bool) -> String {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    format!("{}.{}", if stem.is_empty() { "photo" } else { stem }, if png { "png" } else { "jpg" })
}

/// How wide a photo is read, so that its longest side is no longer than what is sent. Small ones are read as they are.
pub fn width_to_read(width: i32, height: i32) -> u32 {
    let (width, height) = (f64::from(width), f64::from(height));
    let longest = width.max(height);
    if longest <= MOST { 0 } else { (width * MOST / longest).round().max(1.0) as u32 }
}

/// The page over everything else, while a photo is worked on.
#[component(rerender)]
pub fn PhotoEditors() -> Element {
    let frame: NodeRef<Border> = use_hook(NodeRef::new);
    let now = ui().editing.get();
    use_keys_while_open(now.is_some(), frame);
    let Some(Opened { what: editing, leaving, turn }) = use_opened(now) else {
        return border().is_visible(false).into_element();
    };
    rsx! {
        Border {
            key: turn as i64,
            node_ref(frame),
            focusable: true,
            is_visible: !leaving,
            with(|page| motion::comes_and_goes(page, Way::Fade)),
            background: color(PAGE),
            EditorPage { editing }
        }
    }
}

#[component(rerender)]
fn EditorPage(editing: Editing) -> Element {
    let face = editing.face;
    let source = use_hook(|| PictureKey::new(&Blob(editing.file.bytes.clone()), width_to_read(editing.file.width, editing.file.height)));
    let photo = decoded(&source);
    let size = photo.as_ref().map(|photo| {
        let size = photo.pixel_size();
        Size::new(f64::from(size.width), f64::from(size.height))
    });
    let steps = use_signal(|| Steps::new(Edits::default()));
    let draws = use_signal(|| false);
    let ratio = use_signal(move || face.then_some(1.0));
    let brush = use_signal(|| Brush::Pen);
    let (ink, width) = (use_signal(|| COLORS[2].1), use_signal(|| 0.35));
    let busy = use_signal(|| false);
    let changed = use_hook(move || Changed(Rc::new(move |edits| steps.update(|steps| steps.add(edits)))));
    // The picture of somebody starts as the largest square.
    use_effect_with(size, move |size: &Option<Size>| {
        if let (Some(size), true) = (size, face) {
            steps.set(Steps::new(Edits::default().shaped(*size, 1.0)));
        }
    });
    let now = steps.get();
    let edits = now.now().clone();
    let (back, forth) = (now.can(-1), now.can(1));
    let phone = ui().is_phone();

    let finish = {
        let (photo, editing) = (photo.clone(), editing.clone());
        act(move || {
            let Some(photo) = photo.clone().filter(|_| !busy.get_untracked()) else { return };
            let edits = steps.with_untracked(|steps| steps.now().clone());
            if !face && edits.is_nothing() {
                return ui().editing.set(None);
            }
            busy.set(true);
            let editing = editing.clone();
            // The mark that it works is seen first.
            after(Duration::from_millis(40), move || {
                let png = editing.file.mime == "image/png";
                let made = finished(&photo, &edits, MOST, png);
                ui().editing.set(None);
                match made {
                    Some((bytes, width, height)) => (editing.done)(PickedFile {
                        name: named(&editing.file.name, png),
                        mime: if png { "image/png" } else { "image/jpeg" }.into(),
                        bytes: bytes.into(),
                        width,
                        height,
                        duration: 0.0,
                    }),
                    None => client().complain("The photo could not be changed."),
                }
            });
        })
    };
    let turn = act(move || {
        // A shape that is kept is turned as well.
        ratio.update(|ratio| *ratio = ratio.map(|ratio| 1.0 / ratio));
        steps.update(|steps| steps.add(steps.now().turned()));
    });
    let mirror = act(move || steps.update(|steps| steps.add(steps.now().mirrored())));
    let (undo, redo) = (act(move || steps.update(|steps| steps.step(-1))), act(move || steps.update(|steps| steps.step(1))));

    let work = match draws.get() {
        // From thin to thick, as a part of the longest side.
        true => Work::Draw { brush: brush.get(), color: ink.get(), width: 0.002 + 0.02 * width.get() },
        false => Work::Crop { ratio: ratio.get(), round: face },
    };
    let options = if draws.get() {
        rsx! { Decorator { key: "draw", with(|row| motion::arrives(row, Way::Fade)), BrushRow { brush, ink, width } } }
    } else if face {
        rsx! { Decorator { key: "face", { line("Move the frame to what should be seen", Font::CAPTION, SOFT).horizontal_alignment(HorizontalAlignment::Center) } } }
    } else {
        rsx! { Decorator { key: "crop", with(|row| motion::arrives(row, Way::Fade)), ShapeRow { steps, ratio, size } } }
    };
    let (confirm, on_undo, on_redo) = (finish.clone(), undo.clone(), redo.clone());
    let gap = if phone { 2.0 } else { 6.0 };
    let tool = move |icon: &'static str, tip: &'static str, on: bool, enabled: bool, press: Act| {
        rsx! { EditorButton { key: tip, icon, tip, active: on, enabled, press } }
    };
    let middle = vec![
        tool(icons::CROP, "Crop", !draws.get(), true, act(move || draws.set(false))),
        tool(icons::BRUSH, "Draw", draws.get(), true, act(move || draws.set(true))),
        rsx! { Border { key: "line", width: 1.0, height: 22.0, margin: (gap, 0.0), background: color(0x33FFFFFF) } },
        tool(icons::ROTATE, "Rotate", false, true, turn),
        tool(icons::FLIP, "Flip", false, true, mirror),
        tool(icons::UNDO, "Undo", false, back, undo),
        tool(icons::REDO, "Redo", false, forth, redo),
    ];
    rsx! {
        Grid {
            row_definitions: "*,Auto,Auto",
            on_key_down: move |e| {
                let command = e.key_modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::META);
                match e.key {
                    KeyName::Z if command && e.key_modifiers.contains(KeyModifiers::SHIFT) => on_redo(),
                    KeyName::Z if command => on_undo(),
                    KeyName::Y if command => on_redo(),
                    KeyName::Enter => confirm(),
                    KeyName::Escape => ui().editing.set(None),
                    _ => return,
                }
                e.set_handled(true);
            },
            Decorator {
                margin: if phone { (8.0, 12.0, 8.0, 4.0) } else { (24.0, 20.0, 24.0, 8.0) },
                if photo.is_some() {
                    PhotoEditor { photo, edits, task: work, changed: changed.clone() }
                } else {
                    Spinner { tint: LIGHT }
                }
            }
            Decorator { Grid.row: 1, margin: (8.0, 4.0), min_height: 44.0, { options } }
            Grid {
                Grid.row: 2,
                column_definitions: "*,Auto,*",
                max_width: 720.0,
                margin: (if phone { 8.0 } else { 20.0 }, 4.0, if phone { 8.0 } else { 20.0 }, 16.0),
                EditorWord { text: "Cancel", press: act(|| ui().editing.set(None)) }
                StackPanel { Grid.column: 1, orientation: Orientation::Horizontal, spacing: gap, { middle } }
                Decorator {
                    Grid.column: 2,
                    horizontal_alignment: HorizontalAlignment::Right,
                    WordButton { text: "Done", enabled: size.is_some(), busy: busy.get(), press: finish }
                }
            }
        }
    }
}

/// A button on the dark page, in any theme.
#[component(rerender)]
fn EditorButton(icon: &'static str, tip: &'static str, press: Act, active: bool, enabled: bool) -> Element {
    let size = if ui().is_phone() { 32.0 } else { 40.0 };
    rsx! {
        Button {
            class: "dim",
            width: size,
            height: size,
            min_width: 0.0,
            corner_radius: size / 2.0,
            is_enabled: enabled,
            background: color(if active { 0x3DFFFFFF } else { 0 }),
            opacity: if enabled { 1.0 } else { 0.35 },
            ToolTip.tip: tip,
            AutomationProperties.name: tip,
            on_click: move |_| press(),
            Icon { path: icon, size: 21.0, color: if active { LIGHT } else { SOFT } }
        }
    }
}

#[component(rerender)]
fn EditorWord(text: &'static str, press: Act) -> Element {
    rsx! {
        Button {
            class: "dim",
            horizontal_alignment: HorizontalAlignment::Left,
            vertical_alignment: VerticalAlignment::Center,
            corner_radius: Radius::CONTROL,
            padding: (12.0, 8.0),
            on_click: move |_| press(),
            { strong(text, Font::BODY, LIGHT) }
        }
    }
}

/// A word that is chosen or not, on the dark page.
#[component(rerender)]
fn EditorChip(text: &'static str, active: bool, press: Act) -> Element {
    rsx! {
        Button {
            class: "dim",
            corner_radius: 15.0,
            padding: (12.0, 5.0),
            background: color(if active { 0x3DFFFFFF } else { 0x14FFFFFF }),
            on_click: move |_| press(),
            { strong(text, Font::CAPTION, if active { LIGHT } else { SOFT }) }
        }
    }
}

/// The shapes a photo can be cut to.
#[component(rerender)]
fn ShapeRow(steps: Signal<Steps>, ratio: Signal<Option<f64>>, size: Option<Size>) -> Element {
    let own = size.map(|size| {
        let turned = steps.with(|steps| steps.now().turns % 2 == 1);
        if turned { size.height / size.width } else { size.width / size.height }
    });
    let now = ratio.get();
    let same = |one: f64| now.is_some_and(|now| (now - one).abs() < 1e-3);
    let shape = move |wanted: f64| {
        act(move || {
            let Some(size) = size else { return };
            ratio.set(Some(wanted));
            steps.update(|steps| steps.add(steps.now().shaped(size, wanted)));
        })
    };
    let mut chips = vec![rsx! { EditorChip { key: "free", text: "Free", active: now.is_none(), press: act(move || ratio.set(None)) } }];
    if let Some(own) = own {
        chips.push(rsx! { EditorChip { key: "own", text: "Original", active: same(own), press: shape(own) } });
    }
    for (name, wanted) in SHAPES {
        let active = same(wanted) && !own.is_some_and(|own| (own - wanted).abs() < 1e-3);
        chips.push(rsx! { EditorChip { key: name, text: name, active, press: shape(wanted) } });
    }
    rsx! {
        ScrollViewer {
            horizontal_scroll_bar_visibility: ScrollBarVisibility::Hidden,
            vertical_scroll_bar_visibility: ScrollBarVisibility::Disabled,
            horizontal_alignment: HorizontalAlignment::Center,
            StackPanel { orientation: Orientation::Horizontal, spacing: 6.0, vertical_alignment: VerticalAlignment::Center, { chips } }
        }
    }
}

/// What is drawn with: the brush, its colour and how wide it is.
#[component(rerender)]
fn BrushRow(brush: Signal<Brush>, ink: Signal<u32>, width: Signal<f64>) -> Element {
    let brushes: Vec<Element> = BRUSHES
        .into_iter()
        .map(|(kind, name, icon)| {
            rsx! { EditorButton { key: name, icon, tip: name, active: brush.get() == kind, enabled: true, press: act(move || brush.set(kind)) } }
        })
        .collect();
    let colors: Vec<Element> = COLORS
        .into_iter()
        .map(|(name, argb)| {
            let chosen = ink.get() == argb;
            rsx! {
                Button {
                    key: name,
                    class: "veil",
                    width: 30.0,
                    height: 30.0,
                    min_width: 0.0,
                    corner_radius: 15.0,
                    ToolTip.tip: name,
                    AutomationProperties.name: name,
                    on_click: move |_| ink.set(argb),
                    Border {
                        width: if chosen { 26.0 } else { 20.0 },
                        height: if chosen { 26.0 } else { 20.0 },
                        corner_radius: 13.0,
                        background: color(argb),
                        border_brush: color(if chosen { LIGHT } else { 0x59FFFFFF }),
                        border_thickness: if chosen { 3.0 } else { 1.0 },
                    }
                }
            }
        })
        .collect();
    let narrow = ui().size.get().0 < 620.0;
    rsx! {
        StackPanel {
            orientation: if narrow { Orientation::Vertical } else { Orientation::Horizontal },
            horizontal_alignment: HorizontalAlignment::Center,
            spacing: if narrow { 4.0 } else { 14.0 },
            StackPanel {
                orientation: Orientation::Horizontal,
                horizontal_alignment: HorizontalAlignment::Center,
                spacing: 4.0,
                { brushes }
                Slider {
                    width: 130.0,
                    margin: (10.0, 0.0, 0.0, 0.0),
                    vertical_alignment: VerticalAlignment::Center,
                    AutomationProperties.name: "Width of the line",
                    minimum: 0.0,
                    maximum: 1.0,
                    value: width,
                    on_value_changed: move |e| width.set_if_changed(e.new_value()),
                }
            }
            StackPanel { orientation: Orientation::Horizontal, horizontal_alignment: HorizontalAlignment::Center, spacing: 2.0, { colors } }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_go_back_and_forth_until_something_else_is_done() {
        let mut steps = Steps::new(Edits::default());
        assert!(!steps.can(-1) && !steps.can(1));
        steps.add(Edits::default());
        assert!(!steps.can(-1), "nothing was done");
        steps.add(Edits::default().turned());
        steps.add(Edits::default().turned().mirrored());
        steps.step(-1);
        steps.step(-1);
        steps.step(-1);
        assert!(steps.now().is_nothing() && steps.can(1));
        steps.step(1);
        assert_eq!(*steps.now(), Edits::default().turned());
        steps.add(Edits::default());
        assert!(!steps.can(1));
    }

    #[test]
    fn the_file_keeps_its_name_and_a_large_one_is_read_smaller() {
        assert_eq!(named("holiday.webp", false), "holiday.jpg");
        assert_eq!(named("screen", true), "screen.png");
        assert_eq!(named("", false), "photo.jpg");
        assert_eq!(width_to_read(1200, 800), 0);
        assert_eq!(width_to_read(5120, 2560), 2560);
        assert_eq!(width_to_read(2560, 5120), 1280);
    }
}
