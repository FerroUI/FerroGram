//! Pure-Rust PDF 1.4+ parser and content-stream interpreter for zero-C-dependency
//! ProGPU vector & text rendering in WebAssembly browsers and native desktop builds.

use std::collections::HashMap;

/// Extracted `/Info` dictionary metadata.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PdfInfo {
    pub title: String,
    pub author: String,
    pub subject: String,
    pub creator: String,
    pub producer: String,
}

/// Extracted `/Outlines` bookmark item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfOutlineEntry {
    pub title: String,
    pub page_index: usize,
}

/// Resolved vector or text drawing command in PDF page coordinates (origin bottom-left, points).
#[derive(Clone, Debug, PartialEq)]
pub enum PdfDrawOp {
    FillRect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        rgb: (u8, u8, u8),
    },
    StrokeRect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        line_width: f64,
        rgb: (u8, u8, u8),
    },
    StrokeLine {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        line_width: f64,
        rgb: (u8, u8, u8),
    },
    Text {
        x: f64,
        y: f64,
        font_size: f64,
        bold: bool,
        mono: bool,
        rgb: (u8, u8, u8),
        text: String,
    },
}

/// One parsed PDF page with dimensions, drawing operations, and searchable text lines.
#[derive(Clone, Debug, PartialEq)]
pub struct ParsedPdfPage {
    pub index: usize,
    pub width_pt: f64,
    pub height_pt: f64,
    pub ops: Vec<PdfDrawOp>,
}

impl ParsedPdfPage {
    /// Concatenated plain text of all text runs on this page.
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        for op in &self.ops {
            if let PdfDrawOp::Text { text, .. } = op {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(text);
            }
        }
        out
    }
}

/// Search match location in PDF page coordinates (points, bottom-left origin).
#[derive(Clone, Debug, PartialEq)]
pub struct PdfSearchHit {
    pub page_index: usize,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub excerpt: String,
}

/// Fully parsed pure-Rust PDF document.
#[derive(Clone, Debug, PartialEq)]
pub struct ParsedPdfDocument {
    pub info: PdfInfo,
    pub outlines: Vec<PdfOutlineEntry>,
    pub pages: Vec<ParsedPdfPage>,
    pub byte_len: usize,
}

impl ParsedPdfDocument {
    /// Parses PDF 1.4+ bytes into pages, metadata, outlines, and drawing commands.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if !bytes.starts_with(b"%PDF-") {
            return Err("Input does not start with %PDF- header".to_string());
        }
        let text = String::from_utf8_lossy(bytes);
        let objects = extract_indirect_objects(&text);
        if objects.is_empty() {
            return Err("No indirect PDF objects found".to_string());
        }

        // Extract /Info metadata
        let mut info = PdfInfo::default();
        for body in objects.values() {
            if body.contains("/Title") && (body.contains("/Author") || body.contains("/Creator")) {
                if let Some(v) = extract_pdf_dict_string(body, "/Title") {
                    info.title = v;
                }
                if let Some(v) = extract_pdf_dict_string(body, "/Author") {
                    info.author = v;
                }
                if let Some(v) = extract_pdf_dict_string(body, "/Subject") {
                    info.subject = v;
                }
                if let Some(v) = extract_pdf_dict_string(body, "/Creator") {
                    info.creator = v;
                }
                if let Some(v) = extract_pdf_dict_string(body, "/Producer") {
                    info.producer = v;
                }
            }
        }

        // Discover ordered page object IDs via /Type /Pages -> /Kids [...]
        let mut page_obj_ids = Vec::new();
        for body in objects.values() {
            if body.contains("/Type /Pages") {
                if let Some(kids) = extract_kids_refs(body) {
                    page_obj_ids = kids;
                    break;
                }
            }
        }
        if page_obj_ids.is_empty() {
            let mut fallback: Vec<usize> = objects
                .iter()
                .filter(|(_, body)| {
                    body.contains("/Type /Page") && !body.contains("/Type /Pages")
                })
                .map(|(id, _)| *id)
                .collect();
            fallback.sort_unstable();
            page_obj_ids = fallback;
        }

        let mut page_id_to_index = HashMap::new();
        let mut pages = Vec::with_capacity(page_obj_ids.len());
        for (idx, page_id) in page_obj_ids.iter().enumerate() {
            page_id_to_index.insert(*page_id, idx);
            let Some(page_body) = objects.get(page_id) else {
                continue;
            };
            let (width_pt, height_pt) = extract_media_box(page_body).unwrap_or((612.0, 792.0));
            let content_ids = extract_contents_refs(page_body);
            let mut ops = Vec::new();
            for cid in content_ids {
                if let Some(stream_obj) = objects.get(&cid) {
                    if let Some(stream_data) = extract_stream_body(stream_obj) {
                        parse_content_stream(stream_data, &mut ops);
                    }
                }
            }
            pages.push(ParsedPdfPage {
                index: idx,
                width_pt,
                height_pt,
                ops,
            });
        }

        // Extract /Outlines bookmark items
        let mut outlines = Vec::new();
        let mut outline_entries: Vec<(usize, PdfOutlineEntry)> = Vec::new();
        for (id, body) in &objects {
            if body.contains("/Dest") && body.contains("/Title") {
                if let Some(title) = extract_pdf_dict_string(body, "/Title") {
                    let target_page = extract_dest_page_ref(body)
                        .and_then(|pid| page_id_to_index.get(&pid).copied())
                        .unwrap_or(0);
                    outline_entries.push((
                        *id,
                        PdfOutlineEntry {
                            title,
                            page_index: target_page,
                        },
                    ));
                }
            }
        }
        outline_entries.sort_by_key(|(id, _)| *id);
        for (_, entry) in outline_entries {
            outlines.push(entry);
        }

        if pages.is_empty() {
            return Err("PDF contains no readable pages".to_string());
        }

        Ok(Self {
            info,
            outlines,
            pages,
            byte_len: bytes.len(),
        })
    }

    /// Case-insensitive full-text search across every page.
    pub fn search(&self, query: &str) -> Vec<PdfSearchHit> {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        let mut hits = Vec::new();
        for page in &self.pages {
            for op in &page.ops {
                if let PdfDrawOp::Text {
                    x,
                    y,
                    font_size,
                    text,
                    ..
                } = op
                {
                    let lower = text.to_ascii_lowercase();
                    if let Some(pos) = lower.find(&q) {
                        let char_w = font_size * 0.54;
                        let hit_x = *x + (pos as f64) * char_w;
                        let hit_w = ((q.len() as f64) * char_w).max(font_size * 1.2);
                        hits.push(PdfSearchHit {
                            page_index: page.index,
                            x: hit_x,
                            y: *y - font_size * 0.2,
                            w: hit_w,
                            h: font_size * 1.25,
                            excerpt: text.clone(),
                        });
                    }
                }
            }
        }
        hits
    }
}

fn extract_indirect_objects(text: &str) -> HashMap<usize, String> {
    let mut map = HashMap::new();
    let mut rest = text;
    while let Some(obj_pos) = rest.find(" 0 obj") {
        let prefix = &rest[..obj_pos];
        let num_start = prefix
            .rfind(|c: char| !c.is_ascii_digit())
            .map(|i| i + 1)
            .unwrap_or(0);
        let obj_num = prefix[num_start..].trim().parse::<usize>().ok();
        let after_header = &rest[obj_pos + 6..];
        let Some(end_pos) = after_header.find("endobj") else {
            break;
        };
        if let Some(id) = obj_num {
            map.insert(id, after_header[..end_pos].trim().to_string());
        }
        rest = &after_header[end_pos + 6..];
    }
    map
}

fn extract_pdf_dict_string(body: &str, key: &str) -> Option<String> {
    let idx = body.find(key)?;
    let after = body[idx + key.len()..].trim_start();
    if !after.starts_with('(') {
        return None;
    }
    parse_pdf_literal_string(after).map(|(s, _)| s)
}

fn parse_pdf_literal_string(input: &str) -> Option<(String, usize)> {
    let bytes = input.as_bytes();
    if bytes.first() != Some(&b'(') {
        return None;
    }
    let mut out = String::new();
    let mut depth = 0_i32;
    let mut i = 0;
    while i < bytes.len() {
        let ch = bytes[i] as char;
        if ch == '\\' && i + 1 < bytes.len() {
            let next = bytes[i + 1] as char;
            match next {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                '(' | ')' | '\\' => out.push(next),
                _ => out.push(next),
            }
            i += 2;
            continue;
        }
        if ch == '(' {
            if depth > 0 {
                out.push('(');
            }
            depth += 1;
        } else if ch == ')' {
            depth -= 1;
            if depth == 0 {
                return Some((out, i + 1));
            }
            out.push(')');
        } else {
            out.push(ch);
        }
        i += 1;
    }
    Some((out, bytes.len()))
}

fn extract_kids_refs(body: &str) -> Option<Vec<usize>> {
    let idx = body.find("/Kids")?;
    let after = &body[idx + 5..];
    let lb = after.find('[')?;
    let rb = after[lb + 1..].find(']')?;
    let inside = &after[lb + 1..lb + 1 + rb];
    Some(extract_obj_refs(inside))
}

fn extract_contents_refs(body: &str) -> Vec<usize> {
    let Some(idx) = body.find("/Contents") else {
        return Vec::new();
    };
    let after = body[idx + 9..].trim_start();
    if after.starts_with('[') {
        if let Some(rb) = after.find(']') {
            return extract_obj_refs(&after[1..rb]);
        }
    }
    extract_obj_refs(after).into_iter().take(1).collect()
}

fn extract_dest_page_ref(body: &str) -> Option<usize> {
    let idx = body.find("/Dest")?;
    let after = &body[idx + 5..];
    let lb = after.find('[')?;
    let rb = after[lb + 1..].find(']')?;
    extract_obj_refs(&after[lb + 1..lb + 1 + rb])
        .into_iter()
        .next()
}

fn extract_obj_refs(slice: &str) -> Vec<usize> {
    let tokens: Vec<&str> = slice.split_whitespace().collect();
    let mut refs = Vec::new();
    let mut i = 0;
    while i + 2 < tokens.len() {
        if tokens[i + 2] == "R" && tokens[i + 1] == "0" {
            if let Ok(id) = tokens[i].parse::<usize>() {
                refs.push(id);
                i += 3;
                continue;
            }
        }
        i += 1;
    }
    refs
}

fn extract_media_box(body: &str) -> Option<(f64, f64)> {
    let idx = body.find("/MediaBox")?;
    let after = &body[idx + 9..];
    let lb = after.find('[')?;
    let rb = after[lb + 1..].find(']')?;
    let nums: Vec<f64> = after[lb + 1..lb + 1 + rb]
        .split_whitespace()
        .filter_map(|t| t.parse::<f64>().ok())
        .collect();
    if nums.len() >= 4 {
        Some(((nums[2] - nums[0]).abs(), (nums[3] - nums[1]).abs()))
    } else {
        None
    }
}

fn extract_stream_body(obj_body: &str) -> Option<&str> {
    let start = obj_body.find("stream")?;
    let mut s = &obj_body[start + 6..];
    if let Some(stripped) = s.strip_prefix("\r\n") {
        s = stripped;
    } else if let Some(stripped) = s.strip_prefix('\n') {
        s = stripped;
    }
    let end = s.find("endstream")?;
    Some(&s[..end])
}

#[derive(Clone, Debug)]
enum Token {
    Num(f64),
    Name(String),
    Str(String),
    Op(String),
}

fn tokenize_stream(stream: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let bytes = stream.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let ch = bytes[i] as char;
        if ch.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if ch == '%' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if ch == '(' {
            if let Some((s, consumed)) = parse_pdf_literal_string(&stream[i..]) {
                tokens.push(Token::Str(s));
                i += consumed;
                continue;
            }
        }
        if ch == '[' || ch == ']' {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() {
            let c = bytes[i] as char;
            if c.is_ascii_whitespace() || matches!(c, '(' | ')' | '[' | ']' | '%') {
                break;
            }
            i += 1;
        }
        let word = &stream[start..i];
        if word.starts_with('/') {
            tokens.push(Token::Name(word.to_string()));
        } else if let Ok(n) = word.parse::<f64>() {
            tokens.push(Token::Num(n));
        } else if !word.is_empty() {
            tokens.push(Token::Op(word.to_string()));
        }
    }
    tokens
}

fn f_to_u8(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn parse_content_stream(stream: &str, ops: &mut Vec<PdfDrawOp>) {
    let tokens = tokenize_stream(stream);
    let mut stack: Vec<Token> = Vec::new();

    let mut fill_rgb: (u8, u8, u8) = (0, 0, 0);
    let mut stroke_rgb: (u8, u8, u8) = (0, 0, 0);
    let mut line_width: f64 = 1.0;

    let mut cur_rect: Option<(f64, f64, f64, f64)> = None;
    let mut cur_move: Option<(f64, f64)> = None;
    let mut cur_line: Option<(f64, f64, f64, f64)> = None;

    let mut text_x: f64 = 0.0;
    let mut text_y: f64 = 0.0;
    let mut font_size: f64 = 11.0;
    let mut font_bold = false;
    let mut font_mono = false;

    for tok in tokens {
        match tok {
            Token::Op(op) => {
                let pop_num = |st: &mut Vec<Token>| -> f64 {
                    match st.pop() {
                        Some(Token::Num(n)) => n,
                        _ => 0.0,
                    }
                };
                match op.as_str() {
                    "rg" => {
                        let b = pop_num(&mut stack);
                        let g = pop_num(&mut stack);
                        let r = pop_num(&mut stack);
                        fill_rgb = (f_to_u8(r), f_to_u8(g), f_to_u8(b));
                    }
                    "RG" => {
                        let b = pop_num(&mut stack);
                        let g = pop_num(&mut stack);
                        let r = pop_num(&mut stack);
                        stroke_rgb = (f_to_u8(r), f_to_u8(g), f_to_u8(b));
                    }
                    "g" => {
                        let v = f_to_u8(pop_num(&mut stack));
                        fill_rgb = (v, v, v);
                    }
                    "G" => {
                        let v = f_to_u8(pop_num(&mut stack));
                        stroke_rgb = (v, v, v);
                    }
                    "w" => {
                        line_width = pop_num(&mut stack).max(0.5);
                    }
                    "re" => {
                        let h = pop_num(&mut stack);
                        let w = pop_num(&mut stack);
                        let y = pop_num(&mut stack);
                        let x = pop_num(&mut stack);
                        cur_rect = Some((x, y, w, h));
                    }
                    "m" => {
                        let y = pop_num(&mut stack);
                        let x = pop_num(&mut stack);
                        cur_move = Some((x, y));
                    }
                    "l" => {
                        let y2 = pop_num(&mut stack);
                        let x2 = pop_num(&mut stack);
                        if let Some((x1, y1)) = cur_move {
                            cur_line = Some((x1, y1, x2, y2));
                        }
                    }
                    "f" | "f*" | "F" => {
                        if let Some((x, y, w, h)) = cur_rect.take() {
                            ops.push(PdfDrawOp::FillRect {
                                x,
                                y,
                                w,
                                h,
                                rgb: fill_rgb,
                            });
                        }
                    }
                    "S" | "s" => {
                        if let Some((x, y, w, h)) = cur_rect.take() {
                            ops.push(PdfDrawOp::StrokeRect {
                                x,
                                y,
                                w,
                                h,
                                line_width,
                                rgb: stroke_rgb,
                            });
                        }
                        if let Some((x1, y1, x2, y2)) = cur_line.take() {
                            ops.push(PdfDrawOp::StrokeLine {
                                x1,
                                y1,
                                x2,
                                y2,
                                line_width,
                                rgb: stroke_rgb,
                            });
                        }
                    }
                    "B" | "B*" => {
                        if let Some((x, y, w, h)) = cur_rect.take() {
                            ops.push(PdfDrawOp::FillRect {
                                x,
                                y,
                                w,
                                h,
                                rgb: fill_rgb,
                            });
                            ops.push(PdfDrawOp::StrokeRect {
                                x,
                                y,
                                w,
                                h,
                                line_width,
                                rgb: stroke_rgb,
                            });
                        }
                    }
                    "BT" => {
                        text_x = 0.0;
                        text_y = 0.0;
                    }
                    "ET" => {}
                    "Tf" => {
                        font_size = pop_num(&mut stack).max(6.0);
                        if let Some(Token::Name(font_name)) = stack.pop() {
                            font_bold = font_name == "/F2" || font_name.to_ascii_lowercase().contains("bold");
                            font_mono = font_name == "/F3" || font_name.to_ascii_lowercase().contains("courier");
                        }
                    }
                    "Td" | "TD" => {
                        let ty = pop_num(&mut stack);
                        let tx = pop_num(&mut stack);
                        text_x += tx;
                        text_y += ty;
                    }
                    "Tm" => {
                        let ty = pop_num(&mut stack);
                        let tx = pop_num(&mut stack);
                        let _d = pop_num(&mut stack);
                        let _c = pop_num(&mut stack);
                        let _b = pop_num(&mut stack);
                        let _a = pop_num(&mut stack);
                        text_x = tx;
                        text_y = ty;
                    }
                    "T*" => {
                        text_y -= font_size * 1.3;
                    }
                    "Tj" => {
                        if let Some(Token::Str(s)) = stack.pop() {
                            if !s.is_empty() {
                                ops.push(PdfDrawOp::Text {
                                    x: text_x,
                                    y: text_y,
                                    font_size,
                                    bold: font_bold,
                                    mono: font_mono,
                                    rgb: fill_rgb,
                                    text: s,
                                });
                            }
                        }
                    }
                    "TJ" => {
                        let mut combined = String::new();
                        for t in stack.drain(..) {
                            if let Token::Str(s) = t {
                                combined.push_str(&s);
                            }
                        }
                        if !combined.is_empty() {
                            ops.push(PdfDrawOp::Text {
                                x: text_x,
                                y: text_y,
                                font_size,
                                bold: font_bold,
                                mono: font_mono,
                                rgb: fill_rgb,
                                text: combined,
                            });
                        }
                    }
                    _ => {}
                }
                stack.clear();
            }
            other => stack.push(other),
        }
    }
}
