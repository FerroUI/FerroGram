//! The round picture of a person or a chat, drawn by one control.

use crate::icons;
use crate::picture::{decoded, PictureKey};
use crate::text_view::label;
use ferrogram_theme::{mix, Palette, Theme};
use ferroui_base::input::InputElementImpl;
use ferroui_base::interactivity::InteractiveImpl;
use ferroui_base::layout::{HorizontalAlignment, LayoutableImpl, VerticalAlignment};
use ferroui_base::media::imaging::{Bitmap, BitmapEncoderOptions, PngBitmapEncoderOptions, RenderTargetBitmap};
use ferroui_base::media::immutable::{ImmutableGradientStop, ImmutableLinearGradientBrush, ImmutablePen};
use ferroui_base::media::{DrawingContext, GradientSpreadMethod, IBrush, IPen};
use ferroui_base::{
    ferro_class, ferro_class_info, ferro_impl_classes, instantiate, FerroObjectImpl, PixelSize, Point, Rect, Ref,
    RelativePoint, RelativeUnit, RoundedRect, Size, StyledElementImpl, VisualImpl,
};
use ferroui_controls::{Control, ControlImpl};
use ferroui_view::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

/// What an avatar shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub initials: String,
    /// The number of its colour, 0 to 6.
    pub color: i32,
    /// An icon in place of the initials, such as the bookmark of the saved messages.
    pub icon: Option<&'static str>,
    pub photo: Option<PictureKey>,
}

impl Face {
    pub fn of_icon(icon: &'static str, color: i32) -> Self {
        Self { initials: String::new(), color, icon: Some(icon), photo: None }
    }
}

/// The ring around an avatar with stories.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ring {
    None,
    Seen,
    New,
}

#[derive(Clone, Debug, PartialEq)]
struct Look {
    face: Face,
    size: f64,
    online: bool,
    ring: Ring,
    /// The surface behind it, for the edge of the online mark.
    behind: u32,
    theme: Theme,
}

#[repr(C)]
pub struct AvatarControl {
    base: Control,
    look: RefCell<Option<Look>>,
    photo: RefCell<Option<Rc<Bitmap>>>,
}

ferro_class!(AvatarControl: Control);
ferro_class_info!(AvatarControl { new: AvatarControl::new });
ferro_impl_classes!(
    AvatarControl: FerroObjectImpl,
    StyledElementImpl,
    InteractiveImpl,
    InputElementImpl,
    ControlImpl
);

impl LayoutableImpl for AvatarControl {
    fn measure_override(this: &Self, _available: Size) -> Size {
        let size = this.look.borrow().as_ref().map_or(0.0, |look| look.size);
        Size::new(size, size)
    }
}

impl VisualImpl for AvatarControl {
    fn render(this: &Self, context: &mut DrawingContext) {
        let look = this.look.borrow();
        let Some(look) = look.as_ref() else { return };
        let p = look.theme.palette();
        let size = look.size;
        let inset = if look.ring == Ring::None { 0.0 } else { (size * 0.065).clamp(2.5, 4.5) };
        let circle = Rect::new(inset, inset, size - inset * 2.0, size - inset * 2.0);
        if look.ring != Ring::None {
            let width = (size * 0.036).clamp(1.5, 2.6);
            let color = if look.ring == Ring::New { p.accent } else { p.border_strong };
            let pen: Rc<dyn IPen> = Rc::new(ImmutablePen::from_uint32(color, width));
            let edge = width / 2.0;
            context.draw_ellipse(None, Some(&pen), Rect::new(edge, edge, size - width, size - width));
        }

        match this.photo.borrow().as_ref() {
            Some(photo) => {
                let clip = context.push_rounded_clip(RoundedRect::from_radius(circle, circle.width / 2.0));
                let source = cover(photo.size(), circle.size());
                context.draw_image_with_rects(&**photo, source, circle);
                context.pop(clip);
            }
            None => {
                let (top, bottom) = gradient(look.face.color);
                let brush: Rc<dyn IBrush> = Rc::new(ImmutableLinearGradientBrush::new(
                    &[
                        ImmutableGradientStop::new(0.0, Palette::color(top)),
                        ImmutableGradientStop::new(1.0, Palette::color(bottom)),
                    ],
                    1.0,
                    None,
                    None,
                    GradientSpreadMethod::Pad,
                    Some(RelativePoint::new(0.5, 0.0, RelativeUnit::Relative)),
                    Some(RelativePoint::new(0.5, 1.0, RelativeUnit::Relative)),
                    None,
                ));
                context.fill_rectangle(&brush, circle, (circle.width / 2.0) as f32);
                if let Some(icon) = look.face.icon {
                    let part = circle.width * 0.52;
                    let at = (size - part) / 2.0;
                    icons::draw(context, icon, at, at, part, &Palette::brush(0xFFFFFFFF));
                } else if !look.face.initials.is_empty() {
                    let text = label(&look.face.initials, (circle.width * 0.37).clamp(9.0, 46.0), 0xFFFFFFFF);
                    let at = Point::new((size - text.width()) / 2.0, (size - text.height()) / 2.0);
                    text.draw(context, at);
                }
            }
        }

        if look.online {
            let dot = (size * 0.27).clamp(9.0, 16.0);
            let at = size - dot - (size * 0.01);
            context.fill_rectangle(&Palette::brush(look.behind), Rect::new(at, at, dot, dot), (dot / 2.0) as f32);
            let inner = Rect::new(at + 2.0, at + 2.0, dot - 4.0, dot - 4.0);
            context.fill_rectangle(&Palette::brush(p.online_green), inner, (inner.width / 2.0) as f32);
        }
    }
}

impl AvatarControl {
    pub fn construct() -> Self {
        Self { base: Control::construct(), look: RefCell::new(None), photo: RefCell::new(None) }
    }

    pub fn new() -> Ref<Self> {
        instantiate(Self::construct())
    }

    fn show(&self, look: Look, photo: Option<Rc<Bitmap>>) {
        let same_photo = match (&*self.photo.borrow(), &photo) {
            (Some(old), Some(new)) => Rc::ptr_eq(old, new),
            (None, None) => true,
            _ => false,
        };
        let size = self.look.borrow().as_ref().map(|old| old.size);
        if size != Some(look.size) {
            self.invalidate_measure();
        }
        if !same_photo || self.look.borrow().as_ref() != Some(&look) {
            *self.photo.borrow_mut() = photo;
            *self.look.borrow_mut() = Some(look);
            self.invalidate_visual();
        }
    }
}

/// The two ends of the colour of an avatar.
pub fn gradient(color: i32) -> (u32, u32) {
    const BASE: [u32; 7] =
        [0xFFD9534F, 0xFFD98232, 0xFF8467D7, 0xFF4BA35A, 0xFF2D98A6, 0xFF3A83CF, 0xFFCF5188];
    let base = BASE[color.rem_euclid(7) as usize];
    (mix(base, 0xFFFFFFFF, 0.80), mix(base, 0xFF000000, 0.94))
}

/// The part of a picture that fills a space without changing its shape.
pub(crate) fn cover(picture: Size, space: Size) -> Rect {
    if picture.width <= 0.0 || picture.height <= 0.0 || space.width <= 0.0 || space.height <= 0.0 {
        return Rect::new(0.0, 0.0, picture.width, picture.height);
    }
    let part = (space.width / picture.width).max(space.height / picture.height);
    let (width, height) = (space.width / part, space.height / part);
    Rect::new((picture.width - width) / 2.0, (picture.height - height) / 2.0, width, height)
}

/// A face as a file, for what other programs show.
pub fn png(face: Face, side: i32) -> Option<Vec<u8>> {
    let control = AvatarControl::new();
    let size = Size::new(f64::from(side), f64::from(side));
    control.show(Look { face, size: size.width, online: false, ring: Ring::None, behind: 0, theme: Theme::default() }, None);
    control.measure(size);
    control.arrange(Rect::from_size(size));
    let picture = RenderTargetBitmap::new(PixelSize::new(side, side));
    picture.render(&control.upcast());
    let mut file = std::io::Cursor::new(Vec::new());
    picture.save(&mut file, &BitmapEncoderOptions::Png(PngBitmapEncoderOptions::default())).ok()?;
    Some(file.into_inner())
}

#[component(rerender)]
pub fn Avatar(
    face: Face,
    #[prop(default = 40.0)] size: f64,
    #[prop(default = false)] online: bool,
    #[prop(default = Ring::None)] ring: Ring,
    #[prop(default = 0)] behind: u32,
    theme: Theme,
) -> Element {
    let control = use_hook(|| {
        let control = AvatarControl::new();
        control.set_is_hit_test_visible(false);
        control.set_vertical_alignment(VerticalAlignment::Center);
        control.set_horizontal_alignment(HorizontalAlignment::Center);
        control
    });
    let photo = face.photo.as_ref().and_then(decoded);
    let behind = if behind == 0 { theme.palette().sidebar_bg } else { behind };
    control.show(Look { face, size, online, ring, behind, theme }, photo);
    Element::Existing(control.upcast())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_picture_loses_its_sides_and_a_tall_one_its_ends() {
        let wide = cover(Size::new(200.0, 100.0), Size::new(50.0, 50.0));
        assert_eq!((wide.x, wide.y, wide.width, wide.height), (50.0, 0.0, 100.0, 100.0));
        let tall = cover(Size::new(100.0, 300.0), Size::new(50.0, 50.0));
        assert_eq!((tall.x, tall.y, tall.width, tall.height), (0.0, 100.0, 100.0, 100.0));
        assert_eq!(cover(Size::new(0.0, 0.0), Size::new(5.0, 5.0)).width, 0.0);
    }
}
