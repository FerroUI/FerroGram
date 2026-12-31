//! Reusable declarative WinUI 3 PDF Viewer component for FerroUI (`PdfDocumentViewer`).
//!
//! Uses `ferroui-controls-pdf::PdfView` (PDFium GPU) when linked on desktop and seamlessly
//! renders through our pure-Rust ProGPU `PdfPageCanvas` engine in WebAssembly browser builds.
//! Automatically adapts outline sidebar visibility, fit-to-width zoom, and toolbar layout
//! across Mobile (390px/430px), Tablet, Split Dock, and Desktop viewports.

pub mod canvas;
pub mod parser;

pub use canvas::PdfPageCanvas;
pub use parser::{ParsedPdfDocument, ParsedPdfPage, PdfInfo, PdfOutlineEntry, PdfSearchHit};

use ferrogram_theme::{Radius, ThemePalette, ThemePreset};
use ferroui_base::input::{Key, KeyEventArgs};
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::media::FontWeight;
use ferroui_controls::primitives::ScrollBarVisibility;
use ferroui_controls_pdf::PdfView;
use ferroui_view::prelude::*;
use std::rc::Rc;

/// Callback invoked when the user extracts plain text from the active PDF page.
#[derive(Clone)]
pub struct PdfExtractCallback(pub Rc<dyn Fn(String, usize)>);
impl PartialEq for PdfExtractCallback {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Reusable declarative PDF document viewer component with responsive toolbar, adaptive zoom,
/// collapsible outline sidebar, page thumbnails, metadata panel, real text extraction, and
/// full-text search highlights.
#[component(rerender)]
pub fn PdfDocumentViewer(
    doc_id: String,
    title: String,
    filename: String,
    bytes: Rc<Vec<u8>>,
    theme: ThemePreset,
    #[prop(default = None)] on_extract_text: Option<PdfExtractCallback>,
) -> Element {
    let p = theme.palette();

    let last_doc_id = use_signal(|| doc_id.clone());
    let parsed_doc_sig = use_signal(|| ParsedPdfDocument::parse(&bytes));
    let panel_width = use_signal(|| 0_i32);
    let current_page = use_signal(|| 0usize);
    let user_zoom = use_signal(|| Option::<u32>::None);
    let user_sidebar = use_signal(|| Option::<bool>::None);
    let search_query = use_signal(String::new);
    let active_match_idx = use_signal(|| 0usize);
    let use_pdfium = use_signal(|| {
        let probe = PdfView::new();
        probe.load_from_bytes(bytes.as_slice().to_vec(), None).is_ok()
    });
    let copied_page_marker = use_signal(|| Option::<(String, usize)>::None);

    if last_doc_id.get() != doc_id {
        last_doc_id.set(doc_id.clone());
        parsed_doc_sig.set(ParsedPdfDocument::parse(&bytes));
        current_page.set(0);
        active_match_idx.set(0);
        copied_page_marker.set(None);
    }

    let measured_w = panel_width.get();
    let is_narrow = measured_w > 0 && measured_w < 700;
    // Automatically collapse the 188px Outline sidebar on phones & narrow splits unless explicitly toggled!
    let sidebar_open = user_sidebar.get().unwrap_or(!is_narrow);

    // Compute smart fit-to-width zoom (612pt US Letter × 96/72 DPI = 816 DIPs at 100%)
    // so the full PDF page fits cleanly inside both 390/430px phones and desktop splits!
    let canvas_area_w = if measured_w > 120 {
        (measured_w as f64 - if sidebar_open { 196.0 } else { 0.0 } - if is_narrow { 24.0 } else { 44.0 }).max(240.0)
    } else {
        420.0
    };
    let fit_zoom_pct = ((canvas_area_w / 816.0) * 100.0).floor().clamp(35.0, 115.0) as u32;
    let zoom_pct = user_zoom.get().unwrap_or(fit_zoom_pct);
    let zoom_factor = (zoom_pct as f64) / 100.0;

    let doc_result = parsed_doc_sig.get();
    let query_text = search_query.get();
    let (page_count, search_hits, info, outlines) = match &doc_result {
        Ok(doc) => {
            let hits = doc.search(&query_text);
            (doc.pages.len(), hits, doc.info.clone(), doc.outlines.clone())
        }
        Err(_) => (0, Vec::new(), PdfInfo::default(), Vec::new()),
    };

    let clamped_page = if page_count == 0 {
        0
    } else {
        current_page.get().min(page_count - 1)
    };
    let hit_count = search_hits.len();
    let clamped_hit = if hit_count == 0 {
        0
    } else {
        active_match_idx.get().min(hit_count - 1)
    };
    let is_extracted_here = copied_page_marker.get() == Some((doc_id.clone(), clamped_page));
    let current_page_text = match &doc_result {
        Ok(doc) => doc
            .pages
            .get(clamped_page)
            .map(ParsedPdfPage::plain_text)
            .unwrap_or_default(),
        Err(_) => String::new(),
    };

    let engine_label = if use_pdfium.get() {
        "PDFium GPU"
    } else {
        "ProGPU PDF"
    };

    // Build main page canvas (either native PDFium PdfView or Pure-Rust ProGPU PdfPageCanvas).
    // Construct a fresh lightweight control instance per render so dynamic layout switches never
    // re-parent a live visual across rebuilt StackPanel containers.
    let page_surface: Element = if use_pdfium.get() {
        let pdf_view = PdfView::new();
        let _ = pdf_view.load_from_bytes(bytes.as_slice().to_vec(), None);
        pdf_view.set_zoom_factor(zoom_factor);
        Element::Existing(pdf_view.upcast())
    } else if let Ok(doc) = &doc_result {
        let page_canvas = PdfPageCanvas::new();
        if let Some(page) = doc.pages.get(clamped_page).cloned() {
            let page_hits: Vec<(PdfSearchHit, bool)> = search_hits
                .iter()
                .enumerate()
                .filter(|(_, h)| h.page_index == clamped_page)
                .map(|(i, h)| (h.clone(), i == clamped_hit))
                .collect();
            page_canvas.set_content(page, zoom_factor, page_hits);
        }
        rsx! {
            ScrollViewer {
                horizontal_scroll_bar_visibility: ScrollBarVisibility::Auto,
                vertical_scroll_bar_visibility: ScrollBarVisibility::Auto,
                Border {
                    padding: if is_narrow {
                        (10.0, 10.0, 10.0, 24.0)
                    } else {
                        (18.0, 16.0, 18.0, 30.0)
                    },
                    background: ThemePalette::color(p.window_bg),
                    StackPanel {
                        horizontal_alignment: HorizontalAlignment::Center,
                        spacing: 12.0,
                        { Element::Existing(page_canvas.upcast()) }
                        TextBlock {
                            text: format!("Page {} of {} · {}% · {filename}", clamped_page + 1, page_count, zoom_pct),
                            foreground: ThemePalette::color(p.text_tertiary),
                            font_size: 11.5,
                            horizontal_alignment: HorizontalAlignment::Center,
                        }
                    }
                }
            }
        }
    } else {
        rsx! {
            Border { padding: 24.0,
                TextBlock {
                    text: "Unable to parse PDF document.",
                    foreground: ThemePalette::color(p.danger),
                }
            }
        }
    };

    let jump_next_match: Rc<dyn Fn()> = {
        let hits = search_hits.clone();
        Rc::new(move || {
            if !hits.is_empty() {
                let next = (active_match_idx.get() + 1) % hits.len();
                active_match_idx.set(next);
                current_page.set(hits[next].page_index);
            }
        })
    };

    rsx! {
        Grid {
            row_definitions: [auto(), star(1.0)],
            background: ThemePalette::color(p.window_bg),
            on_size_changed: move |args| {
                let w = args.new_size().width.floor() as i32;
                if w > 120 && (panel_width.get() - w).abs() >= 4 {
                    panel_width.set(w);
                }
            },

            // ── Responsive Fluent 2 PDF Toolbar ─────────────────────────────────────────────
            Border {
                Grid.row: 0,
                background: ThemePalette::color(p.header_bg),
                border_brush: ThemePalette::color(p.divider),
                border_thickness: (0.0, 0.0, 0.0, 1.0),
                padding: if is_narrow { (10.0, 7.0) } else { (12.0, 8.0) },
                StackPanel {
                    spacing: 6.0,

                    // Row 1: Outline Toggle + Title on Left | Page & Zoom Controls on Right
                    Grid {
                        column_definitions: [star(1.0), auto()],
                        Border {
                            Grid.column: 0,
                            clip_to_bounds: true,
                            vertical_alignment: VerticalAlignment::Center,
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 7.0,
                                vertical_alignment: VerticalAlignment::Center,
                                Button {
                                    class: if sidebar_open { "fg-pill-active" } else { "fg-pill" },
                                    min_height: 30.0,
                                    padding: (9.0, 3.0),
                                    font_size: 11.0,
                                    on_click: move |_| user_sidebar.set(Some(!sidebar_open)),
                                    "Outline"
                                }
                                if !is_narrow {
                                    Border {
                                        background: ThemePalette::color(p.accent_subtle),
                                        corner_radius: Radius::MICRO,
                                        padding: (6.0, 2.0),
                                        vertical_alignment: VerticalAlignment::Center,
                                        TextBlock {
                                            text: "PDF",
                                            foreground: ThemePalette::color(p.accent_light),
                                            font_weight: FontWeight::Bold,
                                            font_size: 10.0,
                                        }
                                    }
                                    TextBlock {
                                        text: title.clone(),
                                        foreground: ThemePalette::color(p.text_primary),
                                        font_weight: FontWeight::SemiBold,
                                        font_size: 13.0,
                                        vertical_alignment: VerticalAlignment::Center,
                                    }
                                }
                            }
                        }

                        // Page & Zoom controls
                        StackPanel {
                            Grid.column: 1,
                            orientation: Orientation::Horizontal,
                            spacing: 4.0,
                            margin: (6.0, 0.0, 0.0, 0.0),
                            vertical_alignment: VerticalAlignment::Center,
                            Button {
                                class: "fg-pill",
                                min_width: 28.0,
                                min_height: 28.0,
                                padding: (7.0, 2.0),
                                font_size: 11.0,
                                on_click: move |_| current_page.update(|pg| *pg = pg.saturating_sub(1)),
                                "Prev"
                            }
                            TextBlock {
                                text: format!("{}/{}", if page_count > 0 { clamped_page + 1 } else { 0 }, page_count),
                                foreground: ThemePalette::color(p.text_primary),
                                font_size: 11.5,
                                font_weight: FontWeight::Medium,
                                margin: (3.0, 0.0),
                                vertical_alignment: VerticalAlignment::Center,
                            }
                            Button {
                                class: "fg-pill",
                                min_width: 28.0,
                                min_height: 28.0,
                                padding: (7.0, 2.0),
                                font_size: 11.0,
                                on_click: move |_| {
                                    if page_count > 0 {
                                        current_page.update(|pg| *pg = (*pg + 1).min(page_count - 1));
                                    }
                                },
                                "Next"
                            }
                            Button {
                                class: "fg-ghost",
                                min_width: 26.0,
                                min_height: 28.0,
                                padding: (6.0, 2.0),
                                font_size: 12.5,
                                on_click: move |_| user_zoom.set(Some(zoom_pct.saturating_sub(12).max(45))),
                                "−"
                            }
                            TextBlock {
                                text: format!("{zoom_pct}%"),
                                foreground: ThemePalette::color(p.text_secondary),
                                font_size: 11.5,
                                vertical_alignment: VerticalAlignment::Center,
                            }
                            Button {
                                class: "fg-ghost",
                                min_width: 26.0,
                                min_height: 28.0,
                                padding: (6.0, 2.0),
                                font_size: 12.5,
                                on_click: move |_| user_zoom.set(Some((zoom_pct + 12).min(220))),
                                "+"
                            }
                            Button {
                                class: "fg-pill",
                                min_height: 28.0,
                                padding: (8.0, 2.0),
                                font_size: 11.0,
                                on_click: move |_| user_zoom.set(None),
                                "Fit"
                            }
                        }
                    }

                    // Row 2: Flexible Search Input + Match Counter + Engine Badge / Real Text Extract
                    Grid {
                        column_definitions: [star(1.0), auto()],
                        Grid {
                            Grid.column: 0,
                            column_definitions: [star(1.0), auto()],
                            margin: (0.0, 0.0, 8.0, 0.0),
                            TextBox {
                                Grid.column: 0,
                                class: "fg-search",
                                min_height: 32.0,
                                placeholder_text: "Search PDF text...",
                                text: search_query.two_way(),
                                font_size: 12.0,
                                padding: (10.0, 4.0),
                                on_key_down: {
                                    let jump = jump_next_match.clone();
                                    move |e: &KeyEventArgs| {
                                        if e.key == Key::Return {
                                            e.set_handled(true);
                                            jump();
                                        }
                                    }
                                },
                            }
                            if hit_count > 0 {
                                StackPanel {
                                    Grid.column: 1,
                                    orientation: Orientation::Horizontal,
                                    spacing: 4.0,
                                    margin: (6.0, 0.0, 0.0, 0.0),
                                    vertical_alignment: VerticalAlignment::Center,
                                    TextBlock {
                                        text: format!("{}/{}", clamped_hit + 1, hit_count),
                                        foreground: ThemePalette::color(p.accent_light),
                                        font_size: 11.0,
                                        font_weight: FontWeight::SemiBold,
                                        vertical_alignment: VerticalAlignment::Center,
                                    }
                                    Button {
                                        class: "fg-pill",
                                        min_height: 28.0,
                                        padding: (7.0, 2.0),
                                        font_size: 10.5,
                                        on_click: {
                                            let jump = jump_next_match.clone();
                                            move |_| jump()
                                        },
                                        "Find"
                                    }
                                }
                            } else if !query_text.trim().is_empty() {
                                TextBlock {
                                    Grid.column: 1,
                                    text: "0 matches",
                                    foreground: ThemePalette::color(p.text_tertiary),
                                    font_size: 11.0,
                                    margin: (6.0, 0.0, 0.0, 0.0),
                                    vertical_alignment: VerticalAlignment::Center,
                                }
                            }
                        }

                        StackPanel {
                            Grid.column: 1,
                            orientation: Orientation::Horizontal,
                            spacing: 6.0,
                            vertical_alignment: VerticalAlignment::Center,
                            if !is_narrow {
                                Border {
                                    background: ThemePalette::color(p.card_bg),
                                    border_brush: ThemePalette::color(p.divider),
                                    border_thickness: 1.0,
                                    corner_radius: Radius::MICRO,
                                    padding: (7.0, 3.0),
                                    vertical_alignment: VerticalAlignment::Center,
                                    TextBlock {
                                        text: engine_label,
                                        foreground: ThemePalette::color(p.text_secondary),
                                        font_size: 10.5,
                                        font_weight: FontWeight::Medium,
                                    }
                                }
                            }
                            Button {
                                class: if is_extracted_here { "fg-pill-active" } else { "fg-pill" },
                                min_height: 30.0,
                                padding: (10.0, 3.0),
                                font_size: 11.0,
                                on_click: {
                                    let cb = on_extract_text.clone();
                                    let text = current_page_text.clone();
                                    let did = doc_id.clone();
                                    move |_| {
                                        copied_page_marker.set(Some((did.clone(), clamped_page)));
                                        if let Some(ref handler) = cb {
                                            (handler.0)(text.clone(), clamped_page + 1);
                                        }
                                    }
                                },
                                if is_extracted_here { "✓ Copied" } else { "Extract" }
                            }
                        }
                    }
                }
            }

            // ── Main PDF Content (Collapsible Outline Sidebar + Vector Canvas) ──────────────
            Grid {
                Grid.row: 1,
                column_definitions: if sidebar_open {
                    [px(if is_narrow { 164.0 } else { 196.0 }), star(1.0)]
                } else {
                    [px(0.0), star(1.0)]
                },

                if sidebar_open {
                    Border {
                        Grid.column: 0,
                        background: ThemePalette::color(p.sidebar_bg),
                        border_brush: ThemePalette::color(p.divider),
                        border_thickness: (0.0, 0.0, 1.0, 0.0),
                        ScrollViewer {
                            vertical_scroll_bar_visibility: ScrollBarVisibility::Auto,
                            StackPanel {
                                margin: 12.0,
                                spacing: 10.0,

                                TextBlock {
                                    text: "Outline",
                                    foreground: ThemePalette::color(p.text_secondary),
                                    font_weight: FontWeight::SemiBold,
                                    font_size: 11.5,
                                }
                                for item in outlines.iter().enumerate() {
                                    Button {
                                        key: item.0,
                                        class: if item.1.page_index == clamped_page { "fg-pill-active" } else { "fg-ghost" },
                                        horizontal_alignment: HorizontalAlignment::Stretch,
                                        horizontal_content_alignment: HorizontalAlignment::Left,
                                        padding: (9.0, 6.0),
                                        on_click: {
                                            let target = item.1.page_index;
                                            move |_| current_page.set(target)
                                        },
                                        TextBlock {
                                            text: format!("p.{} · {}", item.1.page_index + 1, item.1.title),
                                            foreground: ThemePalette::color(p.text_primary),
                                            font_size: 12.0,
                                        }
                                    }
                                }

                                Border {
                                    height: 1.0,
                                    background: ThemePalette::color(p.divider),
                                    margin: (0.0, 4.0),
                                }

                                TextBlock {
                                    text: "Pages",
                                    foreground: ThemePalette::color(p.text_secondary),
                                    font_weight: FontWeight::SemiBold,
                                    font_size: 11.5,
                                }
                                for idx in 0..page_count {
                                    Button {
                                        key: 1000 + idx,
                                        class: if idx == clamped_page { "fg-pill-active" } else { "fg-pill" },
                                        horizontal_alignment: HorizontalAlignment::Stretch,
                                        padding: (10.0, 7.0),
                                        on_click: move |_| current_page.set(idx),
                                        StackPanel {
                                            spacing: 2.0,
                                            TextBlock {
                                                text: format!("Page {}", idx + 1),
                                                foreground: ThemePalette::color(p.text_primary),
                                                font_weight: FontWeight::SemiBold,
                                                font_size: 12.0,
                                            }
                                            TextBlock {
                                                text: "612 × 792 pt · Vector",
                                                foreground: ThemePalette::color(p.text_tertiary),
                                                font_size: 10.0,
                                            }
                                        }
                                    }
                                }

                                Border {
                                    height: 1.0,
                                    background: ThemePalette::color(p.divider),
                                    margin: (0.0, 4.0),
                                }

                                TextBlock {
                                    text: "Document Info",
                                    foreground: ThemePalette::color(p.text_secondary),
                                    font_weight: FontWeight::SemiBold,
                                    font_size: 11.5,
                                }
                                TextBlock {
                                    text: filename.clone(),
                                    foreground: ThemePalette::color(p.text_primary),
                                    font_size: 11.5,
                                }
                                TextBlock {
                                    text: format!(
                                        "Author: {} · {} KB",
                                        if info.author.is_empty() { "FerroUI" } else { &info.author },
                                        (bytes.len() / 1024).max(1)
                                    ),
                                    foreground: ThemePalette::color(p.text_tertiary),
                                    font_size: 10.5,
                                }
                            }
                        }
                    }
                }

                Border {
                    Grid.column: 1,
                    { page_surface }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_generated_pdf_with_outlines_and_search() {
        let pdf = b"%PDF-1.4\n\
1 0 obj\n<< /Type /Catalog /Pages 2 0 R /Outlines 5 0 R >>\nendobj\n\
2 0 obj\n<< /Type /Pages /Kids [ 6 0 R ] /Count 1 >>\nendobj\n\
3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n\
4 0 obj\n<< /Title (ProGPU Spec) /Author (FerroUI) >>\nendobj\n\
5 0 obj\n<< /Type /Outlines /First 8 0 R /Last 8 0 R /Count 1 >>\nendobj\n\
6 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 7 0 R >>\nendobj\n\
7 0 obj\n<< /Length 74 >>\nstream\n0.1 0.4 0.8 rg 0 700 612 92 re f\nBT /F2 18 Tf 40 740 Td (Hello ProGPU) Tj ET\nendstream\nendobj\n\
8 0 obj\n<< /Title (Overview) /Parent 5 0 R /Dest [6 0 R /Fit] >>\nendobj\n%%EOF\n";

        let doc = ParsedPdfDocument::parse(pdf).expect("parses PDF");
        assert_eq!(doc.pages.len(), 1);
        assert_eq!(doc.info.title, "ProGPU Spec");
        assert_eq!(doc.outlines.len(), 1);
        assert_eq!(doc.outlines[0].title, "Overview");
        let hits = doc.search("progpu");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page_index, 0);
        let extracted = doc.pages[0].plain_text();
        assert!(
            extracted.contains("Hello ProGPU"),
            "expected extracted plain_text to contain 'Hello ProGPU', got {extracted:?}"
        );
    }
}
