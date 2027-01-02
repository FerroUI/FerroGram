//! Pictures: decoded once, kept while they are used, drawn with round corners.

use crate::avatar::cover;
use ferrogram_core::model::Blob;
use ferrogram_theme::Palette;
use ferroui_base::input::InputElementImpl;
use ferroui_base::interactivity::InteractiveImpl;
use ferroui_base::layout::LayoutableImpl;
use ferroui_base::media::imaging::{Bitmap, BitmapInterpolationMode};
use ferroui_base::media::{DrawingContext, RenderOptions};
use ferroui_base::platform::{AlphaFormat, PixelFormat};
use ferroui_base::{
    ferro_class, ferro_class_info, ferro_impl_classes, ferro_thread_local, instantiate, CornerRadius,
    FerroObjectImpl, PixelSize, Rect, Ref, RoundedRect, Size, StyledElementImpl, Vector, VisualImpl,
};
use ferroui_controls::{Control, ControlImpl};
use ferroui_view::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// The bytes of a picture and the longest side it is shown with, in pixels; 0 for its own size.
#[derive(Clone, Debug)]
pub struct PictureKey {
    pub bytes: Blob,
    pub side: u32,
}

impl PictureKey {
    pub fn new(bytes: &Blob, side: u32) -> Self {
        Self { bytes: bytes.clone(), side }
    }

    fn id(&self) -> (usize, u32) {
        (self.bytes.0.as_ptr() as usize, self.side)
    }
}

impl PartialEq for PictureKey {
    fn eq(&self, other: &Self) -> bool {
        self.id() == other.id() && self.bytes.0.len() == other.bytes.0.len()
    }
}

/// Pixels of a picture that was decoded elsewhere: red, green, blue and alpha, not multiplied.
pub struct Pixels {
    pub width: i32,
    pub height: i32,
    pub data: Vec<u8>,
}

/// Decodes a picture without blocking the interface. It gives `None` when it cannot.
pub type Decoder = Rc<dyn Fn(Rc<[u8]>, u32, Box<dyn FnOnce(Option<Pixels>)>)>;

struct Entry {
    /// Held so that the address of the bytes stays theirs.
    _bytes: Blob,
    bitmap: RefCell<Option<Rc<Bitmap>>>,
    /// Set when the picture is there. It outlives the entry: a view may still watch it.
    ready: Signal<bool>,
    used: Cell<u64>,
    weight: Cell<usize>,
}

/// How much memory the decoded pictures may take before those unused for longest go.
const MOST: usize = 160 << 20;

ferro_thread_local! {
    static KNOWN: RefCell<HashMap<(usize, u32), Entry>> = RefCell::new(HashMap::new());
    static DECODER: RefCell<Option<Decoder>> = const { RefCell::new(None) };
    static CLOCK: Cell<u64> = const { Cell::new(0) };
    static ROOT: Owner = Owner::new_root();
}

pub fn set_decoder(decoder: Option<Decoder>) {
    DECODER.with(|slot| *slot.borrow_mut() = decoder);
}

/// A picture, once it is decoded. A component that calls it runs again when it is.
pub fn decoded(key: &PictureKey) -> Option<Rc<Bitmap>> {
    let now = CLOCK.with(|clock| {
        clock.set(clock.get() + 1);
        clock.get()
    });
    let known = |key: &PictureKey| {
        KNOWN.with(|known| {
            known.borrow().get(&key.id()).map(|entry| {
                entry.used.set(now);
                (entry.ready, entry.bitmap.borrow().clone())
            })
        })
    };
    if known(key).is_none() {
        let entry = Entry {
            _bytes: key.bytes.clone(),
            bitmap: RefCell::new(None),
            ready: ROOT.with(|root| root.with(|| signal(false))),
            used: Cell::new(now),
            weight: Cell::new(0),
        };
        KNOWN.with(|known| known.borrow_mut().insert(key.id(), entry));
        decode(key);
    }
    let (ready, bitmap) = known(key)?;
    ready.get();
    bitmap
}

/// Whether a picture was read and is none that can be shown.
pub fn unreadable(key: &PictureKey) -> bool {
    let known = KNOWN.with(|known| known.borrow().get(&key.id()).map(|entry| (entry.ready, entry.bitmap.borrow().is_none())));
    known.is_some_and(|(ready, nothing)| ready.get() && nothing)
}

fn decode(key: &PictureKey) {
    let id = key.id();
    let bytes = key.bytes.0.clone();
    let side = key.side;
    let store = move |bitmap: Option<Bitmap>| {
        let Some(bitmap) = bitmap else { return };
        let size = bitmap.pixel_size();
        let ready = KNOWN.with(|known| {
            known.borrow().get(&id).map(|entry| {
                entry.weight.set((size.width.max(0) as usize) * (size.height.max(0) as usize) * 4);
                *entry.bitmap.borrow_mut() = Some(Rc::new(bitmap));
                entry.ready
            })
        });
        if let Some(ready) = ready {
            ready.set(true);
        }
        trim();
    };
    let here = move |bytes: &[u8]| {
        let mut stream = bytes;
        if side > 0 {
            // Large pictures are made smaller while they are read.
            let wide = Bitmap::decode_to_width(&mut stream, side as i32, BitmapInterpolationMode::MediumQuality);
            if let Ok(bitmap) = wide {
                return Some(bitmap);
            }
            stream = bytes;
        }
        Bitmap::from_stream(&mut stream).ok()
    };
    match DECODER.with(|slot| slot.borrow().clone()) {
        Some(decoder) => {
            let again = bytes.clone();
            decoder(
                bytes,
                side,
                Box::new(move |pixels| {
                    store(match pixels {
                        Some(pixels) if pixels.width > 0 && pixels.height > 0 => Some(Bitmap::from_pixels(
                            PixelFormat::RGBA8888,
                            AlphaFormat::Unpremul,
                            &pixels.data,
                            PixelSize::new(pixels.width, pixels.height),
                            Vector::new(96.0, 96.0),
                            pixels.width * 4,
                        )),
                        _ => here(&again),
                    })
                }),
            );
        }
        None => store(here(&bytes)),
    }
}

fn trim() {
    KNOWN.with(|known| {
        let mut known = known.borrow_mut();
        let mut total: usize = known.values().map(|entry| entry.weight.get()).sum();
        if total <= MOST {
            return;
        }
        let mut order: Vec<_> = known.iter().map(|(id, entry)| (entry.used.get(), *id)).collect();
        order.sort_unstable();
        // The newest stay, so that what is on the screen is not read again and again.
        let old = order.len().saturating_sub(24);
        for (_, id) in order.into_iter().take(old) {
            if total <= MOST * 3 / 4 {
                break;
            }
            if let Some(entry) = known.remove(&id) {
                total -= entry.weight.get();
            }
        }
    });
}

/// How a picture fills its space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// The whole space is covered and the sides are cut.
    Cover,
    /// The whole picture is shown.
    Contain,
}

#[repr(C)]
pub struct PictureControl {
    base: Control,
    picture: RefCell<Option<Rc<Bitmap>>>,
    small: RefCell<Option<Rc<Bitmap>>>,
    fit: Cell<Fit>,
    radius: Cell<CornerRadius>,
    empty: Cell<u32>,
}

ferro_class!(PictureControl: Control);
ferro_class_info!(PictureControl { new: PictureControl::new });
ferro_impl_classes!(
    PictureControl: FerroObjectImpl,
    StyledElementImpl,
    InteractiveImpl,
    InputElementImpl,
    ControlImpl
);

impl LayoutableImpl for PictureControl {
    fn measure_override(_this: &Self, available: Size) -> Size {
        let finite = |value: f64| if value.is_finite() { value } else { 0.0 };
        Size::new(finite(available.width), finite(available.height))
    }
}

impl VisualImpl for PictureControl {
    fn render(this: &Self, context: &mut DrawingContext) {
        let size = this.bounds().size();
        let space = Rect::new(0.0, 0.0, size.width, size.height);
        let clip = context.push_rounded_clip(RoundedRect::from_corner_radius(space, this.radius.get()));
        let empty = this.empty.get();
        if empty >> 24 > 0 {
            context.fill_rectangle(&Palette::brush(empty), space, 0.0);
        }
        let picture = this.picture.borrow();
        let small = this.small.borrow();
        if let Some(bitmap) = picture.as_ref().or(small.as_ref()) {
            let options = RenderOptions {
                bitmap_interpolation_mode: BitmapInterpolationMode::HighQuality,
                ..Default::default()
            };
            let state = context.push_render_options(options);
            match this.fit.get() {
                Fit::Cover => context.draw_image_with_rects(&**bitmap, cover(bitmap.size(), size), space),
                Fit::Contain => {
                    let whole = bitmap.size();
                    let part = (size.width / whole.width.max(1.0)).min(size.height / whole.height.max(1.0));
                    let (width, height) = (whole.width * part, whole.height * part);
                    let place = Rect::new((size.width - width) / 2.0, (size.height - height) / 2.0, width, height);
                    context.draw_image(&**bitmap, place);
                }
            }
            context.pop(state);
        }
        context.pop(clip);
    }
}

impl PictureControl {
    pub fn construct() -> Self {
        Self {
            base: Control::construct(),
            picture: RefCell::new(None),
            small: RefCell::new(None),
            fit: Cell::new(Fit::Cover),
            radius: Cell::new(CornerRadius::uniform(0.0)),
            empty: Cell::new(0),
        }
    }

    pub fn new() -> Ref<Self> {
        instantiate(Self::construct())
    }
}

/// A picture with an optional small one that stands in until it is there.
#[component(rerender)]
pub fn Picture(
    source: Option<PictureKey>,
    #[prop(default = None)] small: Option<PictureKey>,
    #[prop(default = Fit::Cover)] fit: Fit,
    #[prop(default = CornerRadius::uniform(0.0))] radius: CornerRadius,
    #[prop(default = 0)] empty: u32,
) -> Element {
    let control = use_hook(|| {
        let control = PictureControl::new();
        control.set_is_hit_test_visible(false);
        control
    });
    let full = source.as_ref().and_then(decoded);
    let stand_in = if full.is_none() { small.as_ref().and_then(decoded) } else { None };
    *control.picture.borrow_mut() = full;
    *control.small.borrow_mut() = stand_in;
    control.fit.set(fit);
    control.radius.set(radius);
    control.empty.set(empty);
    control.invalidate_visual();
    Element::Existing(control.upcast())
}
