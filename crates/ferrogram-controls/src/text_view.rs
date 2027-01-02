//! The text of a message, drawn by one control: formatted runs, links, quotes, code blocks,
//! hidden parts and a selection that can be copied.

use crate::picture::{decoded, PictureKey};
use ferrogram_core::model::{EntityKind, RichText, TextEntity};
use ferrogram_theme::{with_alpha, Palette, Radius, Theme};
use ferroui_base::input::{
    Cursor, InputElement, InputElementImpl, InputElementImplExt, MouseButton, PointerCaptureLostEventArgs, PointerEventArgs,
    PointerPressedEventArgs, PointerReleasedEventArgs, PointerType, StandardCursorType,
};
use ferroui_base::interactivity::InteractiveImpl;
use ferroui_base::layout::LayoutableImpl;
use ferroui_base::media::text_formatting::{
    GenericTextRunProperties, TextLayout, TextLayoutOptions, TextRunProperties,
};
use ferroui_base::media::imaging::{Bitmap, BitmapInterpolationMode};
use ferroui_base::media::{
    BaselineAlignment, DrawingContext, FlowDirection, FontFamily, FontStretch, FontStyle, FontWeight, IBrush,
    TextAlignment, TextDecorationCollection, TextDecorations, TextWrapping, Typeface, RenderOptions,
};
use ferroui_base::utilities::ValueSpan;
use ferroui_base::{
    ferro_class, ferro_class_info, ferro_impl_classes, ferro_thread_local, instantiate, BoxedValue, FerroObjectImpl, Point,
    Rect, Ref, Size, StyledElementImpl, VisualImpl, WeakRef,
};
use ferroui_controls::{Control, ControlImpl};
use ferroui_view::prelude::*;
use std::cell::{Cell, RefCell};
use std::ops::Range;
use std::rc::Rc;

/// The font of code.
pub const MONO: &str = "fonts:FerroGram#Noto Mono, Consolas, Menlo, monospace";

const GAP: f64 = 5.0;
const QUOTE_LEFT: f64 = 11.0;
const QUOTE_RIGHT: f64 = 9.0;
const QUOTE_PAD: f64 = 4.0;
const CODE_PAD: f64 = 9.0;
const CODE_HEAD: f64 = 24.0;
const RESERVE_GAP: f64 = 10.0;
/// What stands at the end of the head of a block of code.
const COPY: &str = "Copy";

/// The colours and sizes of a text.
#[derive(Clone, Debug, PartialEq)]
pub struct TextLook {
    pub size: f64,
    pub text: u32,
    pub second: u32,
    pub link: u32,
    /// The surface of a quote, of code and of a hidden part.
    pub part: u32,
    pub bar: u32,
    pub selection: u32,
    pub found: u32,
    /// Behind words that were marked with a pen.
    pub marker: u32,
    /// The space kept free after the last word, for the time of a message.
    pub reserve: (f64, f64),
    pub weight: FontWeight,
    /// How high a line is for the size of the text. 0 leaves that to the font.
    pub leading: f64,
    /// Whether the text has the whole width: in the middle, or at the side its script begins at.
    pub whole: Option<TextAlignment>,
}

impl TextLook {
    /// The look of text on a surface of the window.
    pub fn plain(theme: Theme, size: f64) -> Self {
        let p = theme.palette();
        Self {
            size,
            text: p.text_primary,
            second: p.text_secondary,
            link: p.accent_light,
            part: p.part_in,
            bar: p.accent,
            selection: p.selection_bg,
            found: with_alpha(p.warning, 0x80),
            marker: if theme.dark { 0x66E0B040 } else { 0xFFFFEC99 },
            reserve: (0.0, 0.0),
            weight: FontWeight::Normal,
            leading: 0.0,
            whole: None,
        }
    }

    /// The look of text in a message.
    pub fn bubble(theme: Theme, size: f64, outgoing: bool) -> Self {
        let p = theme.palette();
        let mut look = Self::plain(theme, size);
        if outgoing {
            look.second = p.meta_out;
            look.link = p.link_out;
            look.part = p.part_out;
            look.bar = if theme.dark { 0xFFFFFFFF } else { p.accent };
            look.selection = if theme.dark { 0x59FFFFFF } else { p.selection_bg };
        } else {
            look.second = p.meta_in;
            look.link = p.link_in;
        }
        look
    }
}

type Action = Rc<dyn Fn(&EntityKind, &str)>;

/// What a press on a link does in one text, in place of what it does everywhere.
#[derive(Clone)]
pub struct TextPress(Action);

impl TextPress {
    pub fn new(press: impl Fn(&EntityKind, &str) + 'static) -> Self {
        Self(Rc::new(press))
    }
}

impl PartialEq for TextPress {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}
type PictureSource = Rc<dyn Fn(i64) -> Option<PictureKey>>;

ferro_thread_local! {
    static ACTION: RefCell<Option<Action>> = const { RefCell::new(None) };
    static PICTURES: RefCell<Option<PictureSource>> = const { RefCell::new(None) };
    static SELECTED: RefCell<Option<WeakRef<TextView>>> = const { RefCell::new(None) };
    /// What the pointer went down on last.
    static LINK: RefCell<Option<(WeakRef<TextView>, EntityKind, String)>> = const { RefCell::new(None) };
}

/// Sets what happens on a click on a link, a name, a command or a block of code.
pub fn on_text_action(action: impl Fn(&EntityKind, &str) + 'static) {
    ACTION.with(|slot| *slot.borrow_mut() = Some(Rc::new(action)));
}

/// Sets where the pictures come from that stand in place of emoji. What it reads makes a text be
/// drawn again when a picture has arrived.
pub fn set_picture_source(source: impl Fn(i64) -> Option<PictureKey> + 'static) {
    PICTURES.with(|slot| *slot.borrow_mut() = Some(Rc::new(source)));
}

/// The pictures of a text that are there, with the places where they begin.
fn pictures_of(body: &RichText) -> Vec<(usize, Rc<Bitmap>)> {
    let Some(source) = PICTURES.with(|slot| slot.borrow().clone()) else { return Vec::new() };
    body.entities
        .iter()
        .filter_map(|entity| match entity.kind {
            EntityKind::CustomEmoji(id) => Some((entity.start, decoded(&source(id)?)?)),
            _ => None,
        })
        .collect()
}

fn run_action(kind: &EntityKind, text: &str) {
    if let Some(action) = ACTION.with(|slot| slot.borrow().clone()) {
        action(kind, text);
    }
}

/// The text selected in a message, if there is some.
pub fn selected_text() -> Option<String> {
    let view = SELECTED.with(|slot| slot.borrow().as_ref().and_then(WeakRef::upgrade))?;
    Some(view.selection_text()).filter(|text| !text.is_empty())
}

/// The link that the pointer is on, for a menu: what it is and how it is written.
pub fn link_under_pointer() -> Option<(EntityKind, String)> {
    LINK.with(|slot| {
        let slot = slot.borrow();
        let (view, kind, text) = slot.as_ref()?;
        view.upgrade()?.is_pointer_over().then(|| (kind.clone(), text.clone()))
    })
}

/// Whether a text says where its link leads.
pub fn shows(text: &str, url: &str) -> bool {
    let bare = |link: &str| {
        let link = link.trim().trim_end_matches('/').to_lowercase();
        let link = ["https://", "http://", "mailto:"].iter().find_map(|scheme| link.strip_prefix(scheme)).unwrap_or(&link).to_string();
        link.strip_prefix("www.").map_or(link.clone(), str::to_string)
    };
    bare(text) == bare(url)
}

/// Ends the selection, wherever it is.
pub fn clear_selection() {
    let view = SELECTED.with(|slot| slot.borrow_mut().take()).and_then(|view| view.upgrade());
    if let Some(view) = view {
        view.selection.set(None);
        view.invalidate_visual();
    }
}

#[derive(Clone, Debug, PartialEq)]
enum BlockKind {
    Plain,
    Quote,
    Code(String),
}

struct Block {
    kind: BlockKind,
    /// The bytes of the whole text that it shows.
    range: Range<usize>,
    right_to_left: bool,
    layout: Option<TextLayout>,
    /// Where the block and its text are.
    bounds: Rect,
    origin: Point,
}

/// A place in the text: a block and a UTF-16 position in it.
type Place = (usize, i32);

#[repr(C)]
pub struct TextView {
    base: Control,
    body: RefCell<RichText>,
    look: RefCell<Option<TextLook>>,
    find: RefCell<String>,
    /// The pictures in place of emoji, with the bytes of the text where they begin.
    pictures: RefCell<Vec<(usize, Rc<Bitmap>)>>,
    blocks: RefCell<Vec<Block>>,
    measured: Cell<Option<(f64, Size)>>,
    revealed: Cell<bool>,
    selection: Cell<Option<(Place, Place)>>,
    /// The press that may become a selection or a click.
    press: Cell<Option<(Place, bool)>>,
    over: Cell<u8>,
    action: RefCell<Option<TextPress>>,
    /// The address that the link under the pointer hides.
    hint: RefCell<Option<String>>,
}

ferro_class!(TextView: Control);
ferro_class_info!(TextView { new: TextView::new });
ferro_impl_classes!(TextView: FerroObjectImpl, StyledElementImpl, InteractiveImpl, ControlImpl);

impl LayoutableImpl for TextView {
    fn measure_override(this: &Self, available: Size) -> Size {
        let width = if available.width.is_finite() { available.width.max(20.0) } else { 100_000.0 };
        if let Some((known, size)) = this.measured.get() {
            if known == width {
                return size;
            }
        }
        let size = this.lay_out(width);
        this.measured.set(Some((width, size)));
        size
    }
}

impl VisualImpl for TextView {
    fn render(this: &Self, context: &mut DrawingContext) {
        this.draw(context);
    }
}

impl InputElementImpl for TextView {
    fn on_pointer_moved(this: &Self, e: &PointerEventArgs) {
        Self::parent_on_pointer_moved(this, e);
        let point = e.get_position(Some(this));
        if let Some((from, whole_words)) = this.press.get() {
            if e.get_current_point(Some(this)).properties.is_left_button_pressed {
                if let Some(to) = this.place_at(point, true) {
                    let selection = if whole_words { this.words(from, to) } else { (from.min(to), from.max(to)) };
                    if from != to || whole_words {
                        this.select(Some(selection));
                    }
                }
                return;
            }
        }
        let found = this.entity_at(point);
        let hint = match &found {
            Some((EntityKind::TextUrl(url), text)) if !shows(text, url) => Some(url.clone()),
            _ => None,
        };
        if *this.hint.borrow() != hint {
            ToolTip::set_tip(this, hint.clone().map(|hint| Rc::new(hint) as BoxedValue));
            *this.hint.borrow_mut() = hint;
        }
        let over = if found.is_some() {
            2
        } else {
            u8::from(this.place_at(point, false).is_some())
        };
        if this.over.replace(over) != over {
            this.set_cursor(match over {
                2 => Some(Cursor::new(StandardCursorType::Hand)),
                1 => Some(Cursor::new(StandardCursorType::Ibeam)),
                _ => None,
            });
        }
    }

    fn on_pointer_exited(this: &Self, e: &PointerEventArgs) {
        Self::parent_on_pointer_exited(this, e);
        this.over.set(0);
        this.set_cursor(None);
    }

    fn on_pointer_pressed(this: &Self, e: &PointerPressedEventArgs) {
        Self::parent_on_pointer_pressed(this, e);
        let point = e.get_current_point(Some(this));
        let link = this.entity_at(point.position).filter(|(kind, _)| is_action(kind));
        LINK.with(|slot| *slot.borrow_mut() = link.map(|(kind, text)| (this.to_ref().downgrade(), kind, text)));
        if !point.properties.is_left_button_pressed {
            return;
        }
        let Some(place) = this.place_at(e.get_position(Some(this)), true) else { return };
        let on_link = this.entity_at(e.get_position(Some(this))).is_some();
        // A finger scrolls: it only presses links.
        if e.pointer().type_() != PointerType::Mouse {
            if on_link {
                this.press.set(Some((place, false)));
                e.set_handled(true);
            }
            return;
        }
        clear_selection();
        match e.click_count() {
            2 => {
                this.press.set(Some((place, true)));
                this.select(Some(this.words(place, place)));
            }
            3 => {
                let end = this.block_length(place.0);
                this.press.set(None);
                this.select(Some(((place.0, 0), (place.0, end))));
            }
            _ => this.press.set(Some((place, false))),
        }
        let element: Ref<InputElement> = this.to_ref().upcast();
        e.pointer().capture(Some(&element));
        e.set_handled(on_link);
    }

    fn on_pointer_capture_lost(this: &Self, e: &PointerCaptureLostEventArgs) {
        Self::parent_on_pointer_capture_lost(this, e);
        if e.pointer().type_() != PointerType::Mouse {
            this.press.set(None);
        }
    }

    fn on_pointer_released(this: &Self, e: &PointerReleasedEventArgs) {
        Self::parent_on_pointer_released(this, e);
        if e.initial_press_mouse_button() != MouseButton::Left {
            return;
        }
        let pressed = this.press.take().is_some();
        let mouse = e.pointer().type_() == PointerType::Mouse;
        if mouse {
            e.pointer().capture(None);
        }
        if pressed && this.selection.get().is_none() {
            if let Some((kind, text)) = this.entity_at(e.get_position(Some(this))) {
                e.set_handled(true);
                if kind == EntityKind::Spoiler {
                    this.revealed.set(true);
                    this.measured.set(None);
                    this.invalidate_measure();
                    this.invalidate_visual();
                } else {
                    let own = this.action.borrow().clone();
                    match own {
                        Some(TextPress(action)) => action(&kind, &text),
                        None => run_action(&kind, &text),
                    }
                }
            }
        }
    }
}

impl TextView {
    pub fn construct() -> Self {
        Self {
            base: Control::construct(),
            body: RefCell::default(),
            look: RefCell::new(None),
            find: RefCell::default(),
            pictures: RefCell::default(),
            blocks: RefCell::default(),
            measured: Cell::new(None),
            revealed: Cell::new(false),
            selection: Cell::new(None),
            press: Cell::new(None),
            over: Cell::new(0),
            hint: RefCell::default(),
            action: RefCell::new(None),
        }
    }

    pub fn new() -> Ref<Self> {
        instantiate(Self::construct())
    }

    /// Whether the text of this view is one of those.
    pub(crate) fn shows(&self, these: impl Fn(&str) -> bool) -> bool {
        these(&self.body.borrow().text)
    }

    /// Where a part of the text stands, for the checks.
    pub fn place_of(&self, part: &str) -> Option<Rect> {
        let body = self.body.borrow();
        let at = body.text.find(part)?;
        let blocks = self.blocks.borrow();
        let block = blocks.iter().find(|block| block.range.contains(&at))?;
        let start = utf16(&body.text[block.range.start..at]);
        let rect = block.layout.as_ref()?.hit_test_text_range(start, utf16(part)).into_iter().next()?;
        Some(Rect::new(rect.x + block.origin.x, rect.y + block.origin.y, rect.width, rect.height))
    }

    /// Lays the text out again, for fonts that have changed.
    pub(crate) fn forget_layout(&self) {
        self.measured.set(None);
        self.invalidate_measure();
        self.invalidate_visual();
    }

    pub fn show(&self, body: &RichText, look: &TextLook, find: &str) {
        let same_body = *self.body.borrow() == *body;
        let same_look = self.look.borrow().as_ref() == Some(look);
        if !same_body {
            *self.body.borrow_mut() = body.clone();
            self.revealed.set(false);
            self.selection.set(None);
        }
        if !same_look {
            *self.look.borrow_mut() = Some(look.clone());
        }
        if *self.find.borrow() != find {
            *self.find.borrow_mut() = find.to_string();
            self.invalidate_visual();
        }
        if !same_body || !same_look {
            self.measured.set(None);
            self.invalidate_measure();
            self.invalidate_visual();
        }
    }

    fn show_pictures(&self, pictures: Vec<(usize, Rc<Bitmap>)>) {
        let same = {
            let known = self.pictures.borrow();
            known.len() == pictures.len() && known.iter().zip(&pictures).all(|(a, b)| a.0 == b.0 && Rc::ptr_eq(&a.1, &b.1))
        };
        if !same {
            *self.pictures.borrow_mut() = pictures;
            self.forget_layout();
        }
    }

    fn has_picture(&self, start: usize) -> bool {
        self.pictures.borrow().iter().any(|(at, _)| *at == start)
    }

    fn select(&self, selection: Option<(Place, Place)>) {
        if self.selection.replace(selection) != selection {
            SELECTED.with(|slot| *slot.borrow_mut() = Some(self.to_ref().downgrade()));
            self.invalidate_visual();
        }
    }

    fn lay_out(&self, width: f64) -> Size {
        let body = self.body.borrow();
        let look = self.look.borrow();
        let Some(look) = look.as_ref() else { return Size::new(0.0, 0.0) };
        let mut blocks = split(&body);
        let mut y = 0.0;
        let mut widest: f64 = 0.0;
        let count = blocks.len();
        for (index, block) in blocks.iter_mut().enumerate() {
            let (left, right, top, bottom) = match &block.kind {
                BlockKind::Plain => (0.0, 0.0, 0.0, 0.0),
                BlockKind::Quote => (QUOTE_LEFT, QUOTE_RIGHT, QUOTE_PAD, QUOTE_PAD),
                BlockKind::Code(name) => {
                    (CODE_PAD, CODE_PAD, if name.is_empty() { CODE_PAD } else { CODE_HEAD }, CODE_PAD)
                }
            };
            let inner = (width - left - right).max(20.0);
            let mut layout = self.layout(&body, look, block, inner, false);
            let mut text_width = layout.width_including_trailing_whitespace().ceil();
            if look.whole.is_some() && block.kind == BlockKind::Plain {
                text_width = inner;
                if block.right_to_left {
                    layout = self.layout(&body, look, block, inner, true);
                }
            } else if block.right_to_left {
                layout = self.layout(&body, look, block, text_width + 1.0, true);
                text_width += 1.0;
            }
            if let BlockKind::Code(name) = &block.kind {
                text_width = if look.whole.is_some() { inner } else { text_width.max(name.len() as f64 * 7.0 + 30.0) };
            }
            let mut height = layout.height().ceil();
            let mut full = left + text_width.min(inner) + right;
            // The time stands beside the last word, or below it when there is no room.
            if index + 1 == count && look.reserve.0 > 0.0 {
                let last = layout.text_lines().last().map_or(0.0, |line| line.width().ceil());
                let beside = last + RESERVE_GAP + look.reserve.0;
                if block.kind == BlockKind::Plain && !block.right_to_left && beside <= width {
                    full = full.max(beside);
                } else if block.kind == BlockKind::Plain {
                    height += look.reserve.1;
                } else {
                    height += 0.0;
                }
                full = full.max(look.reserve.0);
            }
            let outer = top + height + bottom;
            block.bounds = Rect::new(0.0, y, full, outer);
            block.origin = Point::new(left, y + top);
            block.layout = Some(layout);
            widest = widest.max(full);
            y += outer + GAP;
            if index + 1 == count {
                y -= GAP;
                if block.kind != BlockKind::Plain && look.reserve.0 > 0.0 {
                    y += look.reserve.1 + 2.0;
                }
            }
        }
        // Quotes and code fill the width of the text.
        for block in blocks.iter_mut().filter(|block| block.kind != BlockKind::Plain) {
            block.bounds = Rect::new(0.0, block.bounds.y, widest, block.bounds.height);
        }
        *self.blocks.borrow_mut() = blocks;
        Size::new(widest.min(width), y)
    }

    fn layout(&self, body: &RichText, look: &TextLook, block: &Block, width: f64, right_to_left: bool) -> TextLayout {
        let code = matches!(block.kind, BlockKind::Code(_));
        let size = match block.kind {
            BlockKind::Plain => look.size,
            BlockKind::Quote => look.size - 0.5,
            BlockKind::Code(_) => look.size - 1.0,
        };
        let text = &body.text[block.range.clone()];
        let typeface = if code { mono() } else { face(FontStyle::Normal, look.weight) };
        TextLayout::new(
            text,
            typeface,
            TextLayoutOptions {
                font_size: size,
                foreground: Some(Palette::brush(look.text)),
                text_wrapping: TextWrapping::Wrap,
                text_alignment: match look.whole {
                    Some(TextAlignment::Center) => TextAlignment::Center,
                    _ if right_to_left => TextAlignment::Right,
                    _ => TextAlignment::Left,
                },
                line_height: if look.leading > 0.0 && !code { (size * look.leading).round() } else { f64::NAN },
                flow_direction: FlowDirection::LeftToRight,
                max_width: width,
                text_style_overrides: self.styles(body, look, block, size),
                ..Default::default()
            },
        )
    }

    /// The looks of the parts of a block that differ from its text.
    fn styles(
        &self,
        body: &RichText,
        look: &TextLook,
        block: &Block,
        size: f64,
    ) -> Option<Rc<[ValueSpan<Rc<dyn TextRunProperties>>]>> {
        let inside: Vec<_> = body
            .entities
            .iter()
            .filter(|entity| entity.start < block.range.end && entity.end() > block.range.start)
            .filter(|entity| !matches!(entity.kind, EntityKind::Quote | EntityKind::Pre(_)))
            .collect();
        if inside.is_empty() {
            return None;
        }
        let mut cuts: Vec<usize> = inside
            .iter()
            .flat_map(|entity| [entity.start.max(block.range.start), entity.end().min(block.range.end)])
            .collect();
        cuts.sort_unstable();
        cuts.dedup();

        let mut spans = Vec::new();
        for pair in cuts.windows(2) {
            let (start, end) = (pair[0], pair[1]);
            let here = || inside.iter().filter(|entity| entity.start <= start && entity.end() >= end);
            if here().next().is_none() {
                continue;
            }
            let has = |kind: &EntityKind| here().any(|entity| entity.kind == *kind);
            let code = has(&EntityKind::Code);
            // The emoji keeps its place below the picture that is drawn instead of it.
            let replaced = here().any(|entity| matches!(entity.kind, EntityKind::CustomEmoji(_)) && self.has_picture(entity.start));
            let hidden = replaced || has(&EntityKind::Spoiler) && !self.revealed.get();
            let link = here().any(|entity| is_action(&entity.kind));
            let color = if hidden {
                with_alpha(look.text, 0)
            } else if link || code {
                look.link
            } else {
                look.text
            };
            let typeface = if code {
                mono()
            } else {
                let bold = has(&EntityKind::Bold) && look.weight == FontWeight::Normal;
                face(
                    if has(&EntityKind::Italic) { FontStyle::Italic } else { FontStyle::Normal },
                    if bold { FontWeight::SemiBold } else { look.weight },
                )
            };
            // Below and above the line the letters are smaller.
            let (part, line) = match (has(&EntityKind::Lowered), has(&EntityKind::Raised)) {
                (true, _) => (0.72, BaselineAlignment::Subscript),
                (_, true) => (0.72, BaselineAlignment::Superscript),
                _ => (1.0, BaselineAlignment::Baseline),
            };
            let marker = has(&EntityKind::Marked).then(|| Palette::brush(look.marker));
            let links_need_lines = look.link == look.text
                && here().any(|entity| matches!(entity.kind, EntityKind::Url | EntityKind::TextUrl(_) | EntityKind::Email));
            let decorations = decorations(has(&EntityKind::Underline) || links_need_lines, has(&EntityKind::Strike));
            let properties: Rc<dyn TextRunProperties> = Rc::new(GenericTextRunProperties::with_all(
                typeface,
                if code { size - 0.5 } else { size * part },
                decorations,
                Some(Palette::brush(color)),
                marker,
                line,
                None,
                None,
            ));
            let from = utf16(&body.text[block.range.start..start]);
            let length = utf16(&body.text[start..end]);
            spans.push(ValueSpan::new(from, length, properties));
        }
        Some(spans.into())
    }

    fn draw(&self, context: &mut DrawingContext) {
        let blocks = self.blocks.borrow();
        let body = self.body.borrow();
        let look = self.look.borrow();
        let Some(look) = look.as_ref() else { return };
        // The pointer reaches the text only where something is drawn.
        let size = self.bounds().size();
        context.fill_rectangle(&Palette::brush(0), Rect::new(0.0, 0.0, size.width, size.height), 0.0);

        let find = self.find.borrow().to_lowercase();
        for (index, block) in blocks.iter().enumerate() {
            let Some(layout) = &block.layout else { continue };
            match &block.kind {
                BlockKind::Plain => {}
                BlockKind::Quote => {
                    context.fill_rectangle(&Palette::brush(look.part), block.bounds, Radius::MICRO as f32);
                    let bar = Rect::new(0.0, block.bounds.y, 3.0, block.bounds.height);
                    context.fill_rectangle(&Palette::brush(look.bar), bar, 1.5);
                }
                BlockKind::Code(name) => {
                    context.fill_rectangle(&Palette::brush(look.part), block.bounds, Radius::MICRO as f32);
                    if !name.is_empty() {
                        let head = label(name, look.size - 2.5, look.link);
                        head.draw(context, Point::new(CODE_PAD, block.bounds.y + 5.0));
                        let copy = label(COPY, look.size - 2.5, look.link);
                        let at = block.bounds.width - CODE_PAD - copy.width();
                        // A narrow block has room for the name alone.
                        if at > CODE_PAD + head.width() + CODE_PAD {
                            copy.draw(context, Point::new(at, block.bounds.y + 5.0));
                        }
                    }
                }
            }
            let place = |rect: Rect| {
                Rect::new(rect.x + block.origin.x, rect.y + block.origin.y, rect.width, rect.height)
            };
            if !find.is_empty() {
                let text = body.text[block.range.clone()].to_lowercase();
                for (at, found) in text.match_indices(&find) {
                    let start = utf16(&text[..at]);
                    for rect in layout.hit_test_text_range(start, utf16(found)) {
                        context.fill_rectangle(&Palette::brush(look.found), place(rect), 2.0);
                    }
                }
            }
            if let Some((from, to)) = self.selection.get() {
                if from.0 <= index && index <= to.0 {
                    let start = if from.0 == index { from.1 } else { 0 };
                    let end = if to.0 == index { to.1 } else { self.length_of(&body, block) };
                    if end > start {
                        for rect in layout.hit_test_text_range(start, end - start) {
                            context.fill_rectangle(&Palette::brush(look.selection), place(rect), 0.0);
                        }
                    }
                }
            }
            layout.draw(context, block.origin);
            self.draw_pictures(context, &body, block, layout);
            if !self.revealed.get() {
                for entity in body.entities.iter().filter(|entity| entity.kind == EntityKind::Spoiler) {
                    let start = entity.start.max(block.range.start);
                    let end = entity.end().min(block.range.end);
                    if start < end {
                        let from = utf16(&body.text[block.range.start..start]);
                        for rect in layout.hit_test_text_range(from, utf16(&body.text[start..end])) {
                            hide(context, place(rect), look);
                        }
                    }
                }
            }
        }
    }

    fn draw_pictures(&self, context: &mut DrawingContext, body: &RichText, block: &Block, layout: &TextLayout) {
        let pictures = self.pictures.borrow();
        for (start, bitmap) in pictures.iter().filter(|(start, _)| block.range.contains(start)) {
            let covering = |entity: &&TextEntity| entity.start <= *start && *start < entity.end();
            let hidden = !self.revealed.get() && body.entities.iter().filter(covering).any(|entity| entity.kind == EntityKind::Spoiler);
            let entity = body.entities.iter().find(|entity| entity.start == *start && matches!(entity.kind, EntityKind::CustomEmoji(_)));
            let Some(entity) = entity.filter(|_| !hidden) else { continue };
            let from = utf16(&body.text[block.range.start..*start]);
            let length = utf16(&body.text[*start..entity.end().min(block.range.end)]);
            let Some(rect) = layout.hit_test_text_range(from, length).into_iter().next() else { continue };
            let whole = bitmap.size();
            // A little larger than the emoji, which fills its place less.
            let side = rect.width.min(rect.height) * 1.15;
            let part = side / whole.width.max(whole.height).max(1.0);
            let (width, height) = (whole.width * part, whole.height * part);
            let place = Rect::new(
                block.origin.x + rect.x + (rect.width - width) / 2.0,
                block.origin.y + rect.y + (rect.height - height) / 2.0,
                width,
                height,
            );
            let options = RenderOptions { bitmap_interpolation_mode: BitmapInterpolationMode::HighQuality, ..Default::default() };
            let state = context.push_render_options(options);
            context.draw_image(&**bitmap, place);
            context.pop(state);
        }
    }

    fn length_of(&self, body: &RichText, block: &Block) -> i32 {
        utf16(&body.text[block.range.clone()])
    }

    fn block_length(&self, index: usize) -> i32 {
        let body = self.body.borrow();
        self.blocks.borrow().get(index).map_or(0, |block| self.length_of(&body, block))
    }

    /// The place in the text at a point. Without `near` the point must be on the text.
    fn place_at(&self, point: Point, near: bool) -> Option<Place> {
        let blocks = self.blocks.borrow();
        let index = blocks
            .iter()
            .position(|block| point.y < block.bounds.y + block.bounds.height + GAP / 2.0)
            .or(near.then(|| blocks.len().checked_sub(1)).flatten())?;
        let block = &blocks[index];
        let layout = block.layout.as_ref()?;
        let local = Point::new(point.x - block.origin.x, (point.y - block.origin.y).clamp(0.0, layout.height() - 0.5));
        let hit = layout.hit_test_point(local);
        (near || hit.is_inside()).then(|| {
            let end = utf16(&self.body.borrow().text[block.range.clone()]);
            (index, hit.text_position().clamp(0, end))
        })
    }

    /// The link, name, command, hidden part or code block at a point, with its text.
    fn entity_at(&self, point: Point) -> Option<(EntityKind, String)> {
        let blocks = self.blocks.borrow();
        let body = self.body.borrow();
        let block = blocks.iter().find(|block| {
            point.y >= block.bounds.y && point.y < block.bounds.y + block.bounds.height
        })?;
        if let BlockKind::Code(name) = &block.kind {
            // The head of a code block opens it.
            let size = self.look.borrow().as_ref().map_or(14.0, |look| look.size) - 2.5;
            let copy = block.bounds.width - CODE_PAD - label(COPY, size, 0).width();
            let both = copy > CODE_PAD + label(name, size, 0).width() + CODE_PAD;
            return (!name.is_empty() && point.y < block.bounds.y + CODE_HEAD && point.x < block.bounds.width).then(|| {
                let kind = if both && point.x >= copy - 6.0 { EntityKind::Code } else { EntityKind::Pre(name.clone()) };
                (kind, body.text[block.range.clone()].to_string())
            });
        }
        let layout = block.layout.as_ref()?;
        let local = Point::new(point.x - block.origin.x, point.y - block.origin.y);
        let hidden = !self.revealed.get();
        body.entities
            .iter()
            .filter(|entity| {
                (is_action(&entity.kind) || entity.kind == EntityKind::Code)
                    || (hidden && entity.kind == EntityKind::Spoiler)
            })
            .filter(|entity| entity.start < block.range.end && entity.end() > block.range.start)
            // A hidden part is opened before a link inside it.
            .min_by_key(|entity| {
                let from = utf16(&body.text[block.range.start..entity.start.max(block.range.start)]);
                let text = &body.text[entity.start.max(block.range.start)..entity.end().min(block.range.end)];
                let inside =
                    layout.hit_test_text_range(from, utf16(text)).iter().any(|rect| rect.contains(local));
                (!inside, entity.kind != EntityKind::Spoiler)
            })
            .filter(|entity| {
                let from = utf16(&body.text[block.range.start..entity.start.max(block.range.start)]);
                let text = &body.text[entity.start.max(block.range.start)..entity.end().min(block.range.end)];
                layout.hit_test_text_range(from, utf16(text)).iter().any(|rect| rect.contains(local))
            })
            .map(|entity| (entity.kind.clone(), body.text[entity.start..entity.end()].to_string()))
    }

    /// The whole words between two places.
    fn words(&self, from: Place, to: Place) -> (Place, Place) {
        let (from, to) = (from.min(to), from.max(to));
        let body = self.body.borrow();
        let blocks = self.blocks.borrow();
        let units = |index: usize| -> Vec<u16> {
            blocks.get(index).map(|block| body.text[block.range.clone()].encode_utf16().collect()).unwrap_or_default()
        };
        let word = |unit: u16| char::from_u32(unit as u32).is_none_or(|c| c.is_alphanumeric() || c == '_');
        let text = units(from.0);
        let mut start = (from.1 as usize).min(text.len());
        while start > 0 && word(text[start - 1]) {
            start -= 1;
        }
        let text = units(to.0);
        let mut end = (to.1 as usize).min(text.len());
        while end < text.len() && word(text[end]) {
            end += 1;
        }
        ((from.0, start as i32), (to.0, end as i32))
    }

    fn selection_text(&self) -> String {
        let Some((from, to)) = self.selection.get() else { return String::new() };
        let body = self.body.borrow();
        let blocks = self.blocks.borrow();
        let mut out = String::new();
        for (index, block) in blocks.iter().enumerate().filter(|(index, _)| (from.0..=to.0).contains(index)) {
            let units: Vec<u16> = body.text[block.range.clone()].encode_utf16().collect();
            let start = if index == from.0 { from.1 as usize } else { 0 };
            let end = if index == to.0 { to.1 as usize } else { units.len() };
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&String::from_utf16_lossy(&units[start.min(units.len())..end.min(units.len())]));
        }
        out
    }
}

/// Whether a click on a part of this kind does something.
fn is_action(kind: &EntityKind) -> bool {
    matches!(
        kind,
        EntityKind::Url
            | EntityKind::TextUrl(_)
            | EntityKind::Email
            | EntityKind::Phone
            | EntityKind::Mention
            | EntityKind::MentionUser(_)
            | EntityKind::Hashtag
            | EntityKind::Command
    )
}

fn utf16(text: &str) -> i32 {
    text.encode_utf16().count() as i32
}

fn face(style: FontStyle, weight: FontWeight) -> Typeface {
    Typeface::with_style(FontFamily::default_family(), style, weight, FontStretch::Normal)
}

fn mono() -> Typeface {
    ferro_thread_local! {
        static FACE: RefCell<Option<Typeface>> = const { RefCell::new(None) };
    }
    FACE.with(|face| face.borrow_mut().get_or_insert_with(|| Typeface::from_name(MONO)).clone())
}

fn decorations(underline: bool, strike: bool) -> Option<TextDecorationCollection> {
    match (underline, strike) {
        (false, false) => None,
        (true, false) => Some(TextDecorations::underline()),
        (false, true) => Some(TextDecorations::strikethrough()),
        (true, true) => {
            let both = TextDecorations::underline();
            for line in TextDecorations::strikethrough().iter() {
                both.add(line.clone());
            }
            Some(both)
        }
    }
}

/// One line of small text.
pub(crate) fn label(text: &str, size: f64, color: u32) -> TextLayout {
    TextLayout::new(
        text,
        Typeface::with_style(FontFamily::default_family(), FontStyle::Normal, FontWeight::SemiBold, FontStretch::Normal),
        TextLayoutOptions { font_size: size, foreground: Some(Palette::brush(color)), ..Default::default() },
    )
}

/// Covers a hidden part with a field of dots.
fn hide(context: &mut DrawingContext, rect: Rect, look: &TextLook) {
    context.fill_rectangle(&Palette::brush(look.part), rect, 3.0);
    let brush: Rc<dyn IBrush> = Palette::brush(with_alpha(look.text, 0x8C));
    let (step, mut row) = (5.0, 0_u32);
    let mut y = rect.y + 2.5;
    while y < rect.y + rect.height - 1.5 {
        let mut column = 0_u32;
        let mut x = rect.x + 2.0;
        while x < rect.x + rect.width - 1.5 {
            let noise = (column.wrapping_mul(7919) ^ row.wrapping_mul(104_729)).wrapping_mul(2_654_435_761) >> 24;
            let (dx, dy) = ((noise % 5) as f64 * 0.6, (noise / 5 % 5) as f64 * 0.6);
            let size = 1.0 + (noise % 3) as f64 * 0.4;
            let dot = Rect::new(x + dx, y + dy, size, size);
            if dot.x + size < rect.x + rect.width && dot.y + size < rect.y + rect.height {
                context.fill_rectangle(&brush, dot, (size / 2.0) as f32);
            }
            x += step;
            column += 1;
        }
        y += step;
        row += 1;
    }
}

/// Cuts a text at its quotes and code blocks. The line breaks around them belong to neither side.
fn split(body: &RichText) -> Vec<Block> {
    let mut cuts: Vec<(Range<usize>, BlockKind)> = body
        .entities
        .iter()
        .filter_map(|entity| {
            let kind = match &entity.kind {
                EntityKind::Quote => BlockKind::Quote,
                EntityKind::Pre(name) => BlockKind::Code(name.clone()),
                _ => return None,
            };
            Some((entity.start..entity.end(), kind))
        })
        .collect();
    cuts.sort_by_key(|(range, _)| (range.start, usize::MAX - range.end));

    let mut blocks = Vec::new();
    let mut add = |mut range: Range<usize>, kind: BlockKind, after: bool, before: bool| {
        let text = &body.text;
        if after && text[range.clone()].starts_with('\n') {
            range.start += 1;
        }
        if before && text[range.clone()].ends_with('\n') {
            range.end -= 1;
        }
        if kind != BlockKind::Plain {
            range.end -= text[range.clone()].len() - text[range.clone()].trim_end_matches('\n').len();
        }
        if !range.is_empty() {
            blocks.push(Block {
                right_to_left: is_right_to_left(&text[range.clone()]),
                kind,
                range,
                layout: None,
                bounds: Rect::new(0.0, 0.0, 0.0, 0.0),
                origin: Point::new(0.0, 0.0),
            });
        }
    };
    let mut at = 0;
    for (range, kind) in cuts {
        if range.start < at || range.end > body.text.len() {
            continue;
        }
        add(at..range.start, BlockKind::Plain, at > 0, true);
        at = range.end;
        add(range, kind, false, false);
    }
    add(at..body.text.len(), BlockKind::Plain, at > 0, false);
    blocks
}

/// Whether the first letter of a text belongs to a script written from right to left.
fn is_right_to_left(text: &str) -> bool {
    text.chars().find(|c| c.is_alphabetic()).is_some_and(|c| {
        matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF)
    })
}

/// A formatted text that can be read, selected and clicked.
#[component(rerender)]
pub fn FormattedText(
    body: RichText,
    look: TextLook,
    #[prop(default = String::new())] find: String,
    #[prop(default = None)] press: Option<TextPress>,
) -> Element {
    let view = use_hook(TextView::new);
    *view.action.borrow_mut() = press;
    let look = TextLook { size: crate::reading::scaled(look.size), ..look };
    let pictures = pictures_of(&body);
    view.show(&body, &look, &find);
    view.show_pictures(pictures);
    Element::Existing(view.upcast())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(text: &str, entities: &[(usize, usize, EntityKind)]) -> RichText {
        RichText {
            text: text.into(),
            entities: entities
                .iter()
                .map(|(start, len, kind)| TextEntity { start: *start, len: *len, kind: kind.clone() })
                .collect(),
        }
    }

    fn parts(body: &RichText) -> Vec<(&str, BlockKind)> {
        split(body).into_iter().map(|block| (&body.text[block.range], block.kind)).collect()
    }

    #[test]
    fn quotes_and_code_become_blocks_of_their_own() {
        let text = body(
            "before\nquoted\nbetween\nlet a = 1;\nafter",
            &[(7, 6, EntityKind::Quote), (22, 11, EntityKind::Pre("rust".into()))],
        );
        assert_eq!(
            parts(&text),
            [
                ("before", BlockKind::Plain),
                ("quoted", BlockKind::Quote),
                ("between", BlockKind::Plain),
                ("let a = 1;", BlockKind::Code("rust".into())),
                ("after", BlockKind::Plain),
            ]
        );
    }

    #[test]
    fn a_text_that_is_only_a_quote_has_one_block() {
        let text = body("quoted", &[(0, 6, EntityKind::Quote)]);
        assert_eq!(parts(&text), [("quoted", BlockKind::Quote)]);
        assert!(parts(&body("", &[])).is_empty());
    }

    #[test]
    fn a_link_that_says_where_it_leads_needs_no_hint() {
        assert!(shows("ferroui.com", "https://www.ferroui.com/"));
        assert!(shows("Mail@ferroui.com", "mailto:mail@ferroui.com"));
        assert!(!shows("ferroui.com", "https://ferroui.com.example"));
        assert!(!shows("here", "https://ferroui.com"));
    }

    #[test]
    fn the_direction_follows_the_first_letter() {
        assert!(is_right_to_left("1. שלום world"));
        assert!(!is_right_to_left("hello שלום"));
        assert!(!is_right_to_left("42"));
    }
}
