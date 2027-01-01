//! Text that no font of the application can show, drawn with the fonts of the device.
//!
//! A browser does not hand out its fonts, but it draws with them. So every character that is
//! missing is drawn once by the browser, comes back as an outline (or as a picture, for a colour
//! emoji) and becomes a glyph of a font made here. Until it arrives its place stays empty.
//!
//! What is drawn is a cluster: an emoji with its skin tone, a letter with its marks, a letter of
//! a joined script with the joints it has in its word. A shaper of our own maps the text to
//! clusters, so scripts with rules of their own come out as the device draws them.

use crate::font_file::{font_file, FontFace, FontGlyph, GlyphPicture, UNITS};
use crate::text_view::TextView;
use ferroui_base::media::fonts::IFontCollection;
use ferroui_base::media::text_formatting::unicode::GraphemeEnumerator;
use ferroui_base::media::text_formatting::{GlyphInfo, ShapedBuffer, TextShaperOptions};
use ferroui_base::media::{
    FontFamily, FontManager, FontSimulations, FontStretch, FontStyle, FontWeight, GlyphTypeface, ITextShaperTypeface,
    Typeface,
};
use ferroui_base::platform::ITextShaperImpl;
use ferroui_base::threading::{DispatcherPriority, DispatcherTimer};
use ferroui_base::utilities::{Locale, ReadOnlyMemory};
use ferroui_base::{ferro_thread_local, FerroLocator, LocatorExtensions, Ref, Visual};
use ferroui_controls::presenters::TextPresenter;
use ferroui_controls::{Application, TextBlock};
use std::any::Any;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::RangeInclusive;
use std::rc::Rc;
use std::time::Duration;

/// A cluster the device has to draw.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Wanted {
    pub text: String,
    pub bold: bool,
}

/// Draws clusters and answers later, never at once, in the format of [`read_drawn`].
pub type Drawer = Rc<dyn Fn(Vec<Wanted>, Box<dyn FnOnce(Vec<u8>)>)>;

/// The pixels of an em in the pictures of a drawer.
pub const PICTURE_PIXELS: u16 = 96;

const FAMILY: &str = "FerroGram Device ";
const JOINER: char = '\u{200D}';
const NON_JOINER: char = '\u{200C}';
/// The glyph that is drawn for every cluster that has not arrived.
const EMPTY: u16 = 1;
const MOST_GLYPHS: usize = 60_000;

/// Characters that only change the one before them. Every font claims them.
const CHANGERS: [(u32, u32); 6] = [
    (0x200C, 0x200D),
    (0x20E3, 0x20E3),
    (0xFE0E, 0xFE0F),
    (0x1F3FB, 0x1F3FF),
    (0xE0020, 0xE007F),
    (0xE0100, 0xE01EF),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct PageKey {
    page: u32,
    bold: bool,
}

const EAST_ASIAN: u32 = 1;
const ARABIC: u32 = 2;
const SYMBOLS: u32 = 3;
const PICTURES: u32 = 0x10000;
const OTHERS: u32 = 0x20000;

fn is_east_asian(character: u32) -> bool {
    matches!(character,
        0x1100..=0x11FF | 0x2E80..=0xA4CF | 0xA960..=0xA97F | 0xAC00..=0xD7FF | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x1F200..=0x1F2FF | 0x20000..=0x3FFFF)
}

fn is_arabic(character: u32) -> bool {
    matches!(character, 0x0600..=0x06FF | 0x0750..=0x077F | 0x0870..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFC)
}

/// The page of a character: the font that has it. Text that is written together has one font, so
/// that it stays one run, and emoji have many small ones, so that each stays quick to make.
fn page_of(character: u32) -> Option<u32> {
    Some(match character {
        0..=0x1F | 0x7F..=0x9F | 0xD800..=0xF8FF | 0xFDD0..=0xFDEF | 0xF0000.. => return None,
        _ if character & 0xFFFE == 0xFFFE => return None,
        _ if is_east_asian(character) => EAST_ASIAN,
        _ if is_arabic(character) => ARABIC,
        0x2000..=0x2BFF | 0xFE00..=0xFE0F | 0xE0020..=0xE01EF => SYMBOLS,
        0x1F000..=0x1FAFF => PICTURES + (character >> 6),
        _ => OTHERS + (character >> 8),
    })
}

/// The characters a page claims, ascending.
fn characters_of(page: u32) -> Vec<(u32, u32)> {
    let mut all: Vec<(u32, u32)> = match page {
        EAST_ASIAN => vec![
            (0x1100, 0x11FF),
            (0x2E80, 0xA4CF),
            (0xA960, 0xA97F),
            (0xAC00, 0xD7FF),
            (0xF900, 0xFAFF),
            (0xFE30, 0xFE4F),
            (0xFF00, 0xFFEF),
            (0x1F200, 0x1F2FF),
            (0x20000, 0x3FFFF),
        ],
        ARABIC => vec![(0x0600, 0x06FF), (0x0750, 0x077F), (0x0870, 0x08FF), (0xFB50, 0xFDFF), (0xFE70, 0xFEFC)],
        SYMBOLS => {
            vec![(0x23, 0x23), (0x2A, 0x2A), (0x30, 0x39), (0xA9, 0xA9), (0xAE, 0xAE), (0x2000, 0x2BFF), (0xFE00, 0xFE0D)]
        }
        PICTURES..OTHERS => {
            let first = (page - PICTURES) << 6;
            vec![(first, first + 0x3F)]
        }
        _ => {
            let first = (page - OTHERS) << 8;
            vec![(first, first + 0xFF)]
        }
    };
    all.extend(CHANGERS);
    all.sort_unstable();
    let mut joined: Vec<(u32, u32)> = Vec::new();
    for (first, last) in all {
        match joined.last_mut() {
            Some(known) if first <= known.1 + 1 => known.1 = known.1.max(last),
            _ => joined.push((first, last)),
        }
    }
    joined
}

fn key_of(character: u32, weight: FontWeight) -> Option<PageKey> {
    let page = page_of(character)?;
    Some(PageKey { page, bold: weight.0 >= 600 && !(PICTURES..OTHERS).contains(&page) })
}

/// The name of the font of a page. The two weights have names of their own, so that the shaper
/// finds the page by the name alone.
fn family_of(key: PageKey) -> String {
    format!("{FAMILY}{}{:x}", if key.bold { 'b' } else { 'r' }, key.page)
}

fn page_of_family(name: &str) -> Option<PageKey> {
    let rest = name.strip_prefix(FAMILY)?;
    let bold = rest.starts_with('b');
    Some(PageKey { page: u32::from_str_radix(rest.get(1..)?, 16).ok()?, bold })
}

struct Page {
    glyphs: Vec<FontGlyph>,
    known: HashMap<String, u16>,
    face: Rc<GlyphTypeface>,
}

struct Book {
    drawer: Drawer,
    pages: HashMap<PageKey, Page>,
    wanted: Vec<(PageKey, String)>,
    asked: HashSet<(PageKey, String)>,
    /// Whether a request is on its way or about to be.
    busy: bool,
}

ferro_thread_local! {
    static BOOK: RefCell<Option<Book>> = const { RefCell::new(None) };
}

/// Uses the fonts of the device for what the fonts of the application lack. It comes before the
/// application is built.
pub fn install(drawer: Drawer) {
    BOOK.with(|book| {
        *book.borrow_mut() = Some(Book {
            drawer,
            pages: HashMap::new(),
            wanted: Vec::new(),
            asked: HashSet::new(),
            busy: false,
        });
    });
}

pub fn is_installed() -> bool {
    BOOK.with(|book| book.borrow().is_some())
}

/// The fonts of the device as the fonts of the system. The font manager asks them last.
pub fn collection() -> Rc<dyn IFontCollection> {
    Rc::new(DeviceFonts)
}

/// Puts the shaper for the fonts of the device before the one of the renderer, which has to be
/// registered already.
pub fn add_shaper() {
    let inner = FerroLocator::current().get_required_service::<dyn ITextShaperImpl>();
    let shaper: Rc<dyn ITextShaperImpl> = Rc::new(DeviceShaper { inner });
    FerroLocator::current_mutable().bind::<dyn ITextShaperImpl>().to_constant(shaper);
}

fn make_face(key: PageKey, glyphs: &[FontGlyph]) -> Option<Rc<GlyphTypeface>> {
    let family = family_of(key);
    let file = font_file(
        &FontFace { family: &family, bold: key.bold, characters: &characters_of(key.page), pixels: PICTURE_PIXELS },
        glyphs,
    );
    let typeface = FontManager::current()
        .platform_impl()
        .try_create_glyph_typeface_from_stream(&mut file.as_slice(), FontSimulations::None)?;
    GlyphTypeface::try_create(typeface, FontSimulations::None)
}

fn face_of(key: PageKey) -> Option<Rc<GlyphTypeface>> {
    let known = BOOK.with(|book| Some(book.borrow().as_ref()?.pages.get(&key)?.face.clone()));
    if known.is_some() {
        return known;
    }
    let blank = FontGlyph { advance: UNITS as u16 / 2, ..FontGlyph::default() };
    let glyphs = vec![blank.clone(), blank];
    let face = make_face(key, &glyphs)?;
    BOOK.with(|book| {
        let mut book = book.borrow_mut();
        let page = Page { glyphs, known: HashMap::new(), face: face.clone() };
        book.as_mut()?.pages.insert(key, page);
        Some(())
    })?;
    Some(face)
}

struct DeviceFonts;

impl IFontCollection for DeviceFonts {
    fn key(&self) -> url::Url {
        FontManager::system_fonts_key()
    }
    fn count(&self) -> usize {
        0
    }
    fn get(&self, _index: usize) -> FontFamily {
        FontFamily::default()
    }
    fn font_families(&self) -> Vec<FontFamily> {
        Vec::new()
    }
    fn try_get_glyph_typeface(&self, family: &str, _: FontStyle, _: FontWeight, _: FontStretch) -> Option<Rc<GlyphTypeface>> {
        face_of(page_of_family(family)?)
    }
    fn try_match_character(
        &self,
        codepoint: i32,
        style: FontStyle,
        weight: FontWeight,
        stretch: FontStretch,
        _family: Option<&str>,
        _culture: Option<&Locale>,
    ) -> Option<Typeface> {
        let key = key_of(u32::try_from(codepoint).ok()?, weight)?;
        face_of(key)?;
        Some(Typeface::from_name_with_style(&family_of(key), style, weight, stretch))
    }
    fn try_get_family_typefaces(&self, _family: &str) -> Option<Vec<Typeface>> {
        None
    }
    fn try_create_synthetic_glyph_typeface(
        &self,
        _face: &Rc<GlyphTypeface>,
        _style: FontStyle,
        _weight: FontWeight,
        _stretch: FontStretch,
    ) -> Option<Rc<GlyphTypeface>> {
        None
    }
    fn try_get_nearest_match(&self, family: &str, _: FontStyle, _: FontWeight, _: FontStretch) -> Option<Rc<GlyphTypeface>> {
        face_of(page_of_family(family)?)
    }
    fn dispose(&self) {}
    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// How a letter of the Arabic script joins its neighbours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Joining {
    None,
    /// Only the letter before it.
    Before,
    Both,
    /// A mark: what is around it joins over it.
    Through,
}

fn joining(character: u32) -> Joining {
    match character {
        0x0610..=0x061A | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC | 0x06DF..=0x06E4 | 0x06E7 | 0x06E8
        | 0x06EA..=0x06ED | 0x0897..=0x089F | 0x08CA..=0x08FF => Joining::Through,
        0x0622..=0x0625 | 0x0627 | 0x0629 | 0x062F..=0x0632 | 0x0648 | 0x0671..=0x0673 | 0x0675..=0x0677
        | 0x0688..=0x0699 | 0x06C0 | 0x06C3..=0x06CB | 0x06CD | 0x06CF | 0x06D2 | 0x06D3 | 0x06D5 | 0x06EE | 0x06EF
        | 0x0759..=0x075B | 0x076B | 0x076C | 0x0771 | 0x0773 | 0x0774 | 0x0778 | 0x0779 | 0x0870..=0x0882
        | 0x08AA..=0x08AC | 0x08AE | 0x08B1 | 0x08B2 | 0x08B9 => Joining::Before,
        0x0620..=0x064A | 0x066E..=0x06D3 | 0x06FA..=0x06FC | 0x06FF | 0x0750..=0x077F | 0x0886 | 0x0889..=0x088D
        | 0x08A0..=0x08C8
            if character != 0x0621 && character != 0x0674 =>
        {
            Joining::Both
        }
        0x200D => Joining::Both,
        _ => Joining::None,
    }
}

/// Scripts whose letters join and that are drawn by the word.
fn is_drawn_by_word(character: u32) -> bool {
    const SCRIPTS: [RangeInclusive<u32>; 7] = [
        0x0700..=0x074F,
        0x07C0..=0x07FF,
        0x0840..=0x086F,
        0x1820..=0x18AF,
        0xA840..=0xA87F,
        0x10AC0..=0x10AFF,
        0x1E900..=0x1E95F,
    ];
    SCRIPTS.iter().any(|script| script.contains(&character))
}

/// A cluster: where it starts and ends in UTF-16, and the text the device draws for it.
#[derive(Clone, Debug, PartialEq)]
struct Cluster {
    start: usize,
    end: usize,
    text: String,
}

/// The characters that are drawn as a picture also without the mark for it. The older ones stand for
/// a letter in black then, but the clients of Telegram send them for the picture.
fn is_emoji(character: u32) -> bool {
    const EMOJI: [RangeInclusive<u32>; 46] = [
        0x231A..=0x231B, 0x23E9..=0x23F3, 0x23F8..=0x23FA, 0x2600..=0x2604, 0x260E..=0x260E, 0x2611..=0x2611,
        0x2614..=0x2615, 0x2618..=0x2618, 0x261D..=0x261D, 0x2620..=0x2620, 0x2622..=0x2623, 0x2626..=0x2626,
        0x262A..=0x262A, 0x262E..=0x262F, 0x2638..=0x263A, 0x2648..=0x2653, 0x265F..=0x2660, 0x2663..=0x2663,
        0x2665..=0x2666, 0x2668..=0x2668, 0x267B..=0x267B, 0x267E..=0x267F, 0x2692..=0x2697, 0x2699..=0x2699,
        0x269B..=0x269C, 0x26A0..=0x26A1, 0x26AA..=0x26AB, 0x26B0..=0x26B1, 0x26BD..=0x26BE, 0x26C4..=0x26C5,
        0x26C8..=0x26C8, 0x26CE..=0x26CF, 0x26D1..=0x26D1, 0x26D3..=0x26D4, 0x26E9..=0x26EA, 0x26F0..=0x26FD,
        0x2702..=0x2702, 0x2708..=0x270F, 0x2721..=0x2728, 0x2733..=0x2734, 0x2744..=0x2744, 0x2763..=0x2764,
        0x2B50..=0x2B50, 0x2B55..=0x2B55, 0x1F300..=0x1F64F, 0x1F680..=0x1FAFF,
    ];
    EMOJI.iter().any(|range| range.contains(&character))
}

fn first_of(text: &str) -> u32 {
    text.chars().next().map_or(0, u32::from)
}

/// The clusters of a part of a text. Its neighbours count for the joints of its letters.
fn clusters(whole: &[u16], start: usize, end: usize) -> Vec<Cluster> {
    let mut all: Vec<Cluster> = Vec::new();
    let mut graphemes = GraphemeEnumerator::new(&whole[start..end]);
    let mut place = start;
    while let Some(grapheme) = graphemes.move_next() {
        let text = String::from_utf16_lossy(&whole[place..place + grapheme.length()]);
        let after = place + grapheme.length();
        let first = first_of(&text);
        if let Some(last) = all.last_mut() {
            let (before, mut rest) = (first_of(&last.text), last.text.chars().skip(1));
            // Lam and alef are one letter form.
            let lam = before == 0x0644 && rest.all(|mark| joining(u32::from(mark)) == Joining::Through);
            if (lam && matches!(first, 0x0622 | 0x0623 | 0x0625 | 0x0627))
                || (is_drawn_by_word(before) && is_drawn_by_word(first))
            {
                last.end = after;
                last.text.push_str(&text);
                place = after;
                continue;
            }
        }
        all.push(Cluster { start: place, end: after, text });
        place = after;
    }
    for cluster in &mut all {
        if cluster.text.chars().count() == 1 && is_emoji(first_of(&cluster.text)) {
            cluster.text.push('\u{FE0F}');
        } else if is_arabic(first_of(&cluster.text)) {
            let (before, after) = joints(whole, cluster);
            if before {
                cluster.text.insert(0, JOINER);
            }
            if after {
                cluster.text.push(JOINER);
            }
        }
    }
    all
}

/// Whether the letter of a cluster joins the letter before it and the one after it.
fn joints(whole: &[u16], cluster: &Cluster) -> (bool, bool) {
    let letters: Vec<Joining> =
        cluster.text.chars().map(|letter| joining(u32::from(letter))).filter(|kind| *kind != Joining::Through).collect();
    let (Some(first), Some(last)) = (letters.first(), letters.last()) else { return (false, false) };
    let neighbour = |unit: u16| joining(u32::from(unit));
    let before = || {
        whole[..cluster.start].iter().rev().map(|unit| neighbour(*unit)).find(|kind| *kind != Joining::Through)
    };
    let after = || whole[cluster.end..].iter().map(|unit| neighbour(*unit)).find(|kind| *kind != Joining::Through);
    (
        *first != Joining::None && before() == Some(Joining::Both),
        *last == Joining::Both
            && !cluster.text.ends_with(NON_JOINER)
            && matches!(after(), Some(Joining::Both | Joining::Before)),
    )
}

/// The width of a cluster until it arrives, in ems.
fn expected_width(text: &str) -> f64 {
    let first = text.chars().map(u32::from).find(|character| *character != 0x200D).unwrap_or(0);
    match first {
        0x1F000..=0x1FAFF => 1.25,
        _ if is_east_asian(first) => 1.0,
        _ if is_arabic(first) => 0.5,
        _ => 0.6,
    }
}

struct DeviceShaper {
    inner: Rc<dyn ITextShaperImpl>,
}

impl DeviceShaper {
    fn shape(key: PageKey, text: &ReadOnlyMemory<u16>, options: &TextShaperOptions) -> Rc<ShapedBuffer> {
        let (whole, start): (&[u16], usize) = match text.owner() {
            Some(owner) => (owner, text.offset_in_owner()),
            None => (text.span(), 0),
        };
        let size = options.font_rendering_em_size();
        let face = options.glyph_typeface();
        let (mut glyphs, mut missing) = (Vec::new(), Vec::new());
        BOOK.with(|book| {
            let book = book.borrow();
            let page = book.as_ref().and_then(|book| book.pages.get(&key));
            for cluster in clusters(whole, start, start + text.len()) {
                let place = (cluster.start - start) as i32;
                let first = cluster.text.chars().next().unwrap_or(' ');
                if first.is_whitespace() || first.is_control() {
                    let width = if first.is_control() && first != '\t' { 0.0 } else { 0.28 * size + options.letter_spacing() };
                    glyphs.push(GlyphInfo::new(EMPTY, place, width));
                    continue;
                }
                let known = page.and_then(|page| {
                    let at = *page.known.get(&cluster.text)?;
                    Some((at, f64::from(page.glyphs[usize::from(at)].advance) / f64::from(UNITS)))
                });
                let (glyph, width) = match known {
                    // A text that was laid out before the last glyphs came still has the old face.
                    Some((at, width)) if u32::from(at) < face.glyph_count() as u32 => (at, width),
                    Some((_, width)) => (EMPTY, width),
                    None => (EMPTY, expected_width(&cluster.text)),
                };
                if known.is_none() {
                    missing.push((key, cluster.text));
                }
                glyphs.push(GlyphInfo::new(glyph, place, width * size + options.letter_spacing()));
            }
        });
        want(missing);
        if options.bidi_level() & 1 != 0 {
            glyphs.reverse();
        }
        let flags = options
            .produce_concat_flags()
            .then(|| vec![ShapedBuffer::UNSAFE_TO_BREAK | ShapedBuffer::UNSAFE_TO_CONCAT; glyphs.len()]);
        let buffer = ShapedBuffer::from_glyphs(text.clone(), glyphs, face.clone(), size, options.bidi_level());
        if let Some(flags) = flags {
            buffer.set_concat_flags(flags.into());
        }
        buffer
    }
}

impl ITextShaperImpl for DeviceShaper {
    fn shape_text(&self, text: &ReadOnlyMemory<u16>, options: &TextShaperOptions) -> Rc<ShapedBuffer> {
        match page_of_family(options.glyph_typeface().family_name()) {
            Some(key) => Self::shape(key, text, options),
            None => self.inner.shape_text(text, options),
        }
    }

    fn shape_ascii(&self, text: &[u8], options: &TextShaperOptions, glyphs: &mut Vec<GlyphInfo>) {
        self.inner.shape_ascii(text, options, glyphs);
    }

    fn create_typeface(&self, face: &GlyphTypeface) -> Rc<dyn ITextShaperTypeface> {
        self.inner.create_typeface(face)
    }
}

/// Notes what is missing. It is asked for once the layout is done, together with the rest of it.
fn want(missing: Vec<(PageKey, String)>) {
    let start = BOOK.with(|book| {
        let mut book = book.borrow_mut();
        let Some(book) = book.as_mut() else { return false };
        for item in missing {
            if book.asked.insert(item.clone()) {
                book.wanted.push(item);
            }
        }
        !book.wanted.is_empty() && !std::mem::replace(&mut book.busy, true)
    });
    if start {
        DispatcherTimer::run_once(ask, Duration::from_millis(1), DispatcherPriority::DEFAULT).detach();
    }
}

fn ask() {
    let request = BOOK.with(|book| {
        let mut book = book.borrow_mut();
        let book = book.as_mut()?;
        let wanted = std::mem::take(&mut book.wanted);
        book.busy = !wanted.is_empty();
        book.busy.then(|| (book.drawer.clone(), wanted))
    });
    let Some((drawer, wanted)) = request else { return };
    let list = wanted.iter().map(|(key, text)| Wanted { text: text.clone(), bold: key.bold }).collect();
    drawer(
        list,
        Box::new(move |bytes| {
            take(wanted, read_drawn(&bytes));
            // What the last layout missed while the answer was on its way.
            ask();
        }),
    );
}

fn take(wanted: Vec<(PageKey, String)>, drawn: Vec<FontGlyph>) {
    let mut changed: HashMap<PageKey, Vec<FontGlyph>> = HashMap::new();
    BOOK.with(|book| {
        let mut book = book.borrow_mut();
        let Some(book) = book.as_mut() else { return };
        for ((key, text), glyph) in wanted.into_iter().zip(drawn) {
            let Some(page) = book.pages.get_mut(&key).filter(|page| page.glyphs.len() < MOST_GLYPHS) else { continue };
            page.known.insert(text, page.glyphs.len() as u16);
            page.glyphs.push(glyph);
            changed.insert(key, Vec::new());
        }
        for (key, glyphs) in &mut changed {
            glyphs.clone_from(&book.pages[key].glyphs);
        }
    });
    if changed.is_empty() {
        return;
    }
    for (key, glyphs) in changed {
        let Some(face) = make_face(key, &glyphs) else { continue };
        BOOK.with(|book| {
            if let Some(page) = book.borrow_mut().as_mut().and_then(|book| book.pages.get_mut(&key)) {
                page.face = face;
            }
        });
    }
    FontManager::current().invalidate_glyph_typefaces();
    lay_out_again();
}

/// Whether a text may need a font of the device: the fonts of the application have the Latin,
/// Greek and Cyrillic letters.
fn may_need_device(text: &str) -> bool {
    text.chars().any(|letter| u32::from(letter) >= 0x0530)
}

fn refresh(visual: &Ref<Visual>) {
    if let Some(text) = visual.cast::<TextBlock>() {
        if text.text().is_none_or(|text| text.is_empty() || may_need_device(&text)) {
            text.invalidate_text_layout();
            text.invalidate_measure();
        }
    } else if let Some(text) = visual.cast::<TextPresenter>() {
        text.invalidate_text_layout();
        text.invalidate_measure();
    } else if let Some(text) = visual.cast::<TextView>() {
        if text.shows(may_need_device) {
            text.forget_layout();
        }
    }
}

fn lay_out_again() {
    let Some(lifetime) = Application::current().and_then(|application| application.application_lifetime()) else {
        return;
    };
    let mut roots: Vec<Ref<Visual>> = Vec::new();
    if let Some(view) = lifetime.as_single_view_application_lifetime().and_then(|single| single.main_view()) {
        roots.extend(view.cast::<Visual>());
    }
    if let Some(desktop) = lifetime.as_classic_desktop_style_application_lifetime() {
        roots.extend(desktop.windows().iter().filter_map(|window| window.cast::<Visual>()));
    }
    for root in roots {
        refresh(&root);
        for visual in root.get_visual_descendants() {
            refresh(&visual);
        }
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn i16(&mut self) -> Option<i16> {
        Some(i16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }
    fn u16(&mut self) -> Option<u16> {
        Some(self.i16()? as u16)
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn glyph(&mut self) -> Option<FontGlyph> {
        let kind = self.u8()?;
        let mut glyph = FontGlyph { advance: self.u16()?, ..FontGlyph::default() };
        match kind {
            1 => {
                for _ in 0..self.u16()? {
                    let count = self.u16()?;
                    glyph.outline.push((0..count).map(|_| Some((self.i16()?, self.i16()?))).collect::<Option<_>>()?);
                }
            }
            2 => {
                let (left, bottom) = (self.i16()?, self.i16()?);
                let length = self.u32()? as usize;
                glyph.picture = Some(GlyphPicture { left, bottom, png: self.take(length)?.to_vec() });
            }
            _ => {}
        }
        Some(glyph)
    }
}

/// Reads the answer of a drawer, little-endian. For each cluster: the kind (0 nothing, 1 an
/// outline, 2 a picture) as a byte and the width in units as 16 bits; for an outline the number of
/// lines and for each the number of points and the points, all in 16 bits; for a picture the place
/// of its left and lower edge in 16 bits, the length in 32 and the PNG.
pub fn read_drawn(bytes: &[u8]) -> Vec<FontGlyph> {
    let mut reader = Reader(bytes);
    std::iter::from_fn(|| reader.glyph()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(text: &str) -> Vec<String> {
        let units: Vec<u16> = text.encode_utf16().collect();
        clusters(&units, 0, units.len()).into_iter().map(|cluster| cluster.text).collect()
    }

    #[test]
    fn emoji_with_parts_are_one_cluster() {
        assert_eq!(cut("👩🏽‍💻🇵🇱1️⃣"), ["👩🏽‍💻", "🇵🇱", "1️⃣"]);
    }

    #[test]
    fn an_emoji_alone_is_a_picture() {
        assert_eq!(cut("\u{2764}\u{26A0}\u{FE0E}\u{2713}"), ["\u{2764}\u{FE0F}", "\u{26A0}\u{FE0E}", "\u{2713}"]);
    }

    #[test]
    fn arabic_letters_know_their_joints() {
        // Seen, lam with alef, meem.
        assert_eq!(cut("سلام"), ["س\u{200D}", "\u{200D}لا", "م"]);
        // Alef does not join what follows it.
        assert_eq!(cut("باب"), ["ب\u{200D}", "\u{200D}ا", "ب"]);
        // Marks do not break a joint, a non-joiner does.
        assert_eq!(cut("بَب"), ["بَ\u{200D}", "\u{200D}ب"]);
        assert_eq!(cut("ب\u{200C}ب"), ["ب\u{200C}", "ب"]);
    }

    #[test]
    fn conjuncts_stay_together() {
        assert_eq!(cut("क्षमा"), ["क्ष", "मा"]);
    }

    #[test]
    fn pages_have_their_characters() {
        for character in [0x4E2D, 0x3042, 0xAC00, 0x0633, 0x2764, 0x1F600, 0x1F1E6, 0x0E01, 0x0915, 0x10330, 0xFE0F] {
            let page = page_of(character).expect("a page");
            let claimed = characters_of(page);
            assert!(claimed.iter().any(|(first, last)| (*first..=*last).contains(&character)), "{character:x}");
            assert!(claimed.windows(2).all(|pair| pair[0].1 < pair[1].0));
            let key = PageKey { page, bold: false };
            assert_eq!(page_of_family(&family_of(key)), Some(key));
        }
        assert_eq!(page_of(0xE000), None);
    }

    #[test]
    fn answers_are_read() {
        let mut bytes = vec![0, 0, 4];
        bytes.extend([1, 0, 8, 1, 0, 3, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 0, 1, 0]);
        bytes.extend([2, 0, 9, 1, 0, 255, 255, 2, 0, 0, 0, 7, 8]);
        let glyphs = read_drawn(&bytes);
        assert_eq!(glyphs.len(), 3);
        assert_eq!(glyphs[1].outline, [vec![(0, 0), (1, 0), (1, 1)]]);
        assert_eq!(glyphs[2].picture, Some(GlyphPicture { left: 1, bottom: -1, png: vec![7, 8] }));
    }
}
