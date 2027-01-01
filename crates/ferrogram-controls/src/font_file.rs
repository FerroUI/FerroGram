//! Makes a TrueType font out of glyphs: outlines, pictures or both.

/// The units of an em in every font made here.
pub const UNITS: i32 = 2048;

const ASCENT: i16 = 1984;
const DESCENT: i16 = -494;

/// A picture that is drawn for a glyph.
#[derive(Clone, Debug, PartialEq)]
pub struct GlyphPicture {
    /// The place of the left and the lower edge, in pixels from the origin of the glyph, upwards.
    pub left: i16,
    pub bottom: i16,
    pub png: Vec<u8>,
}

/// A glyph: its width in units, and what is drawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FontGlyph {
    pub advance: u16,
    /// Closed lines of points in units, upwards. A hole runs the other way round.
    pub outline: Vec<Vec<(i16, i16)>>,
    pub picture: Option<GlyphPicture>,
}

/// What a font is called and which characters it says it has.
pub struct FontFace<'a> {
    pub family: &'a str,
    pub bold: bool,
    /// Ranges of characters, ascending. All of them lead to the glyph 1.
    pub characters: &'a [(u32, u32)],
    /// The pixels of an em in the pictures.
    pub pixels: u16,
}

#[derive(Default)]
struct Table(Vec<u8>);

impl Table {
    fn u8(&mut self, value: u8) -> &mut Self {
        self.0.push(value);
        self
    }
    fn u16(&mut self, value: u16) -> &mut Self {
        self.0.extend_from_slice(&value.to_be_bytes());
        self
    }
    fn i16(&mut self, value: i16) -> &mut Self {
        self.u16(value as u16)
    }
    fn u32(&mut self, value: u32) -> &mut Self {
        self.0.extend_from_slice(&value.to_be_bytes());
        self
    }
    fn zeros(&mut self, count: usize) -> &mut Self {
        self.0.resize(self.0.len() + count, 0);
        self
    }
    fn align(&mut self) {
        while self.0.len() % 4 != 0 {
            self.0.push(0);
        }
    }
}

/// The bounds of an outline: left, bottom, right, top.
fn bounds(outline: &[Vec<(i16, i16)>]) -> Option<[i16; 4]> {
    outline.iter().flatten().fold(None, |known, &(x, y)| {
        Some(match known {
            None => [x, y, x, y],
            Some([left, bottom, right, top]) => [left.min(x), bottom.min(y), right.max(x), top.max(y)],
        })
    })
}

/// The data of a glyph that has an outline: every point is a corner.
fn glyph_data(outline: &[Vec<(i16, i16)>], table: &mut Table) {
    let Some([left, bottom, right, top]) = bounds(outline) else { return };
    table.i16(outline.len() as i16).i16(left).i16(bottom).i16(right).i16(top);
    let mut end = 0;
    for line in outline {
        end += line.len() as u16;
        table.u16(end - 1);
    }
    table.u16(0);
    const ON_LINE: u8 = 1;
    let mut flags = Vec::new();
    let (mut across, mut up) = (Table::default(), Table::default());
    let (mut x, mut y) = (0i32, 0i32);
    for &(next_x, next_y) in outline.iter().flatten() {
        let mut flag = ON_LINE;
        for (table, delta, short, same) in [
            (&mut across, i32::from(next_x) - x, 0x02, 0x10),
            (&mut up, i32::from(next_y) - y, 0x04, 0x20),
        ] {
            if delta == 0 {
                flag |= same;
            } else if delta.abs() < 256 {
                flag |= short | if delta > 0 { same } else { 0 };
                table.u8(delta.unsigned_abs() as u8);
            } else {
                table.i16(delta as i16);
            }
        }
        flags.push(flag);
        (x, y) = (i32::from(next_x), i32::from(next_y));
    }
    table.0.extend(flags);
    table.0.extend(across.0);
    table.0.extend(up.0);
}

fn character_map(characters: &[(u32, u32)]) -> Vec<u8> {
    let mut table = Table::default();
    table.u16(0).u16(1).u16(3).u16(10).u32(12);
    table.u16(13).u16(0).u32(16 + 12 * characters.len() as u32).u32(0).u32(characters.len() as u32);
    for &(first, last) in characters {
        table.u32(first).u32(last).u32(1);
    }
    table.0
}

fn names(family: &str, bold: bool) -> Vec<u8> {
    let style = if bold { "Bold" } else { "Regular" };
    let all = [(1, family.to_string()), (2, style.to_string()), (4, format!("{family} {style}"))];
    let (mut table, mut text) = (Table::default(), Table::default());
    table.u16(0).u16(all.len() as u16).u16(6 + 12 * all.len() as u16);
    for (id, name) in &all {
        let start = text.0.len() as u16;
        for unit in name.encode_utf16() {
            text.u16(unit);
        }
        table.u16(3).u16(1).u16(0x409).u16(*id).u16(text.0.len() as u16 - start).u16(start);
    }
    table.0.extend(text.0);
    table.0
}

fn pictures(glyphs: &[FontGlyph], pixels: u16) -> Vec<u8> {
    let mut table = Table::default();
    table.u16(1).u16(1).u32(1).u32(12).u16(pixels).u16(72);
    let mut place = 4 + 4 * (glyphs.len() + 1);
    let mut data = Table::default();
    for glyph in glyphs {
        table.u32(place as u32);
        if let Some(picture) = &glyph.picture {
            data.i16(picture.left).i16(picture.bottom);
            data.0.extend_from_slice(b"png ");
            data.0.extend_from_slice(&picture.png);
            place += 8 + picture.png.len();
        }
    }
    table.u32(place as u32);
    table.0.extend(data.0);
    table.0
}

/// The bytes of a font with these glyphs. The first is the one for what is missing.
pub fn font_file(face: &FontFace, glyphs: &[FontGlyph]) -> Vec<u8> {
    let count = glyphs.len() as u16;
    let (mut data, mut places, mut widths) = (Table::default(), Table::default(), Table::default());
    let mut all: Option<[i16; 4]> = None;
    for glyph in glyphs {
        places.u32(data.0.len() as u32);
        glyph_data(&glyph.outline, &mut data);
        data.align();
        let own = bounds(&glyph.outline);
        widths.u16(glyph.advance).i16(own.map_or(0, |bounds| bounds[0]));
        all = match (all, own) {
            (Some(all), Some(own)) => {
                Some([all[0].min(own[0]), all[1].min(own[1]), all[2].max(own[2]), all[3].max(own[3])])
            }
            (all, own) => all.or(own),
        };
    }
    places.u32(data.0.len() as u32);
    if data.0.is_empty() {
        data.zeros(4);
    }
    let [left, bottom, right, top] = all.unwrap_or([0, DESCENT, UNITS as i16, ASCENT]);
    let widest = glyphs.iter().map(|glyph| glyph.advance).max().unwrap_or(0);

    let mut head = Table::default();
    head.u32(0x0001_0000).u32(0x0001_0000).u32(0).u32(0x5F0F_3CF5).u16(0x000B).u16(UNITS as u16).zeros(16);
    head.i16(left).i16(bottom).i16(right).i16(top);
    head.u16(u16::from(face.bold)).u16(8).i16(2).i16(1).i16(0);

    let mut across = Table::default();
    across.u32(0x0001_0000).i16(ASCENT).i16(DESCENT).i16(0).u16(widest).i16(left).i16(0).i16(right).i16(1).zeros(14).u16(count);

    let lines = glyphs.iter().map(|glyph| glyph.outline.len()).max().unwrap_or(0) as u16;
    let points = glyphs.iter().map(|glyph| glyph.outline.iter().map(Vec::len).sum::<usize>()).max().unwrap_or(0) as u16;
    let mut most = Table::default();
    most.u32(0x0001_0000).u16(count).u16(points).u16(lines).zeros(4).u16(2).zeros(16);

    let mut system = Table::default();
    system.u16(4).i16(UNITS as i16 / 2).u16(if face.bold { 700 } else { 400 }).u16(5).u16(0);
    system.i16(1331).i16(1433).i16(0).i16(287).i16(1331).i16(1433).i16(0).i16(977);
    system.i16(102).i16(530).i16(0).zeros(10).zeros(16).u32(u32::from_be_bytes(*b"FGRM"));
    system.u16(if face.bold { 0xA0 } else { 0xC0 }).u16(0xFFFF).u16(0xFFFF);
    system.i16(ASCENT).i16(DESCENT).i16(0).u16(ASCENT as u16).u16(DESCENT.unsigned_abs());
    system.zeros(8).i16(1118).i16(1490).u16(0).u16(32).u16(1);

    let mut post = Table::default();
    post.u32(0x0003_0000).u32(0).i16(-300).i16(150).zeros(20);

    let mut tables = vec![
        (*b"OS/2", system.0),
        (*b"cmap", character_map(face.characters)),
        (*b"glyf", data.0),
        (*b"head", head.0),
        (*b"hhea", across.0),
        (*b"hmtx", widths.0),
        (*b"loca", places.0),
        (*b"maxp", most.0),
        (*b"name", names(face.family, face.bold)),
        (*b"post", post.0),
    ];
    if glyphs.iter().any(|glyph| glyph.picture.is_some()) {
        tables.push((*b"sbix", pictures(glyphs, face.pixels)));
    }

    let number = tables.len() as u16;
    let power = 15 - number.leading_zeros() as u16;
    let mut file = Table::default();
    file.u32(0x0001_0000).u16(number).u16(16 << power).u16(power).u16(number * 16 - (16 << power));
    let mut place = 12 + 16 * tables.len();
    for (tag, table) in &tables {
        let sum = table.chunks(4).fold(0u32, |sum, chunk| {
            let mut word = [0; 4];
            word[..chunk.len()].copy_from_slice(chunk);
            sum.wrapping_add(u32::from_be_bytes(word))
        });
        file.0.extend_from_slice(tag);
        file.u32(sum).u32(place as u32).u32(table.len() as u32);
        place += table.len().next_multiple_of(4);
    }
    for (_, table) in tables {
        file.0.extend(table);
        file.align();
    }
    file.0
}
