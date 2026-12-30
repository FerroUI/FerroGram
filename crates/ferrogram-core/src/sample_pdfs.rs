//! Generates genuine, standards-compliant multi-page PDF 1.4 binary documents for
//! embedded Telegram attachments (architecture whitepapers, specs, design guides).
//!
//! Every generated document contains valid `/Catalog`, `/Pages`, `/Info`, `/Outlines`,
//! standard Type1 fonts (`Helvetica`, `Helvetica-Bold`, `Courier`), vector graphics
//! (cards, accent banners, rules, charts), and extractable text streams so both PDFium
//! and pure-Rust PDF renderers display crisp multi-page documents with full-text search.

/// Metadata and raw PDF 1.4 bytes for an embedded sample document.
#[derive(Clone, Debug)]
pub struct GeneratedPdf {
    pub id: String,
    pub title: String,
    pub filename: String,
    pub author: String,
    pub page_count: usize,
    pub bytes: Vec<u8>,
}

struct PageSpec {
    bookmark_title: &'static str,
    header_tag: &'static str,
    accent_rgb: (f32, f32, f32),
    title: &'static str,
    subtitle: &'static str,
    sections: Vec<(&'static str, Vec<&'static str>)>,
    metrics: Vec<(&'static str, &'static str)>,
    code_lines: Vec<&'static str>,
}

fn escape_pdf_str(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            c if c.is_ascii() && (c as u32) >= 32 => out.push(c),
            '—' | '–' => out.push('-'),
            '·' | '•' => out.push('*'),
            '’' | '‘' => out.push('\''),
            '“' | '”' => out.push('"'),
            '→' => out.push_str("->"),
            '✓' => out.push_str("[ok]"),
            _ => out.push(' '),
        }
    }
    out
}

fn render_page_stream(page: &PageSpec, page_num: usize, total_pages: usize) -> String {
    let mut s = String::with_capacity(4096);
    let (r, g, b) = page.accent_rgb;

    // Clean white page background
    s.push_str("1 1 1 rg 0 0 612 792 re f\n");

    // Top accent header banner (612 x 116 pt)
    s.push_str(&format!("{r:.3} {g:.3} {b:.3} rg 0 676 612 116 re f\n"));
    // Subtle lighter accent stripe along bottom of banner
    s.push_str(&format!(
        "{:.3} {:.3} {:.3} rg 0 672 612 4 re f\n",
        (r + 0.18).min(1.0),
        (g + 0.18).min(1.0),
        (b + 0.18).min(1.0)
    ));

    // Header badge & title text in white
    s.push_str("1 1 1 rg\n");
    s.push_str(&format!(
        "BT /F2 9 Tf 42 764 Td ({}) Tj ET\n",
        escape_pdf_str(page.header_tag)
    ));
    s.push_str(&format!(
        "BT /F2 21 Tf 42 732 Td ({}) Tj ET\n",
        escape_pdf_str(page.title)
    ));
    s.push_str("0.90 0.94 0.98 rg\n");
    s.push_str(&format!(
        "BT /F1 11 Tf 42 706 Td ({}) Tj ET\n",
        escape_pdf_str(page.subtitle)
    ));

    let mut y = 646.0_f32;

    // Metric cards strip (if present)
    if !page.metrics.is_empty() {
        let count = page.metrics.len();
        let gap = 12.0_f32;
        let total_w = 528.0_f32;
        let card_w = (total_w - gap * (count.saturating_sub(1) as f32)) / (count as f32);
        let card_h = 54.0_f32;
        let card_y = y - card_h;

        for (i, (label, value)) in page.metrics.iter().enumerate() {
            let x = 42.0 + (i as f32) * (card_w + gap);
            // Soft card fill + crisp border
            s.push_str(&format!(
                "0.95 0.97 0.99 rg {x:.1} {card_y:.1} {card_w:.1} {card_h:.1} re f\n"
            ));
            s.push_str(&format!(
                "0.82 0.87 0.92 RG 0.8 w {x:.1} {card_y:.1} {card_w:.1} {card_h:.1} re S\n"
            ));
            // Left accent bar
            s.push_str(&format!(
                "{r:.3} {g:.3} {b:.3} rg {x:.1} {card_y:.1} 3.5 {card_h:.1} re f\n"
            ));
            // Metric value + label
            s.push_str(&format!("{r:.3} {g:.3} {b:.3} rg\n"));
            s.push_str(&format!(
                "BT /F2 15 Tf {:.1} {:.1} Td ({}) Tj ET\n",
                x + 12.0,
                card_y + 28.0,
                escape_pdf_str(value)
            ));
            s.push_str("0.32 0.38 0.46 rg\n");
            s.push_str(&format!(
                "BT /F1 8.5 Tf {:.1} {:.1} Td ({}) Tj ET\n",
                x + 12.0,
                card_y + 11.0,
                escape_pdf_str(label)
            ));
        }
        y = card_y - 24.0;
    }

    // Content sections
    for (heading, lines) in &page.sections {
        // Section heading + accent underline
        s.push_str(&format!("{r:.3} {g:.3} {b:.3} rg\n"));
        s.push_str(&format!(
            "BT /F2 13 Tf 42 {y:.1} Td ({}) Tj ET\n",
            escape_pdf_str(heading)
        ));
        y -= 6.0;
        s.push_str(&format!(
            "0.85 0.89 0.94 RG 0.7 w 42 {y:.1} m 570 {y:.1} l S\n"
        ));
        y -= 16.0;

        s.push_str("0.14 0.17 0.22 rg\n");
        for line in lines {
            s.push_str(&format!(
                "BT /F1 10.2 Tf 42 {y:.1} Td ({}) Tj ET\n",
                escape_pdf_str(line)
            ));
            y -= 15.0;
        }
        y -= 10.0;
    }

    // Embedded code callout block (if present)
    if !page.code_lines.is_empty() && y > 100.0 {
        let box_h = (page.code_lines.len() as f32) * 13.5 + 22.0;
        let box_y = (y - box_h).max(66.0);
        // Dark terminal panel
        s.push_str(&format!(
            "0.11 0.14 0.19 rg 42 {box_y:.1} 528 {box_h:.1} re f\n"
        ));
        s.push_str(&format!(
            "{r:.3} {g:.3} {b:.3} rg 42 {box_y:.1} 4 {box_h:.1} re f\n"
        ));
        let mut cy = box_y + box_h - 17.0;
        s.push_str("0.84 0.92 0.99 rg\n");
        for code in &page.code_lines {
            s.push_str(&format!(
                "BT /F3 9 Tf 54 {cy:.1} Td ({}) Tj ET\n",
                escape_pdf_str(code)
            ));
            cy -= 13.5;
        }
    }

    // Footer rule & page counter
    s.push_str("0.86 0.89 0.93 RG 0.6 w 42 48 m 570 48 l S\n");
    s.push_str("0.42 0.48 0.56 rg\n");
    s.push_str(&format!(
        "BT /F1 8.5 Tf 42 32 Td (FerroGram Document Pipeline  |  Rendered via FerroUI ProGPU) Tj ET\n"
    ));
    s.push_str(&format!(
        "BT /F2 8.5 Tf 516 32 Td (Page {page_num} of {total_pages}) Tj ET\n"
    ));

    s
}

fn build_pdf_document(title: &str, author: &str, subject: &str, pages: &[PageSpec]) -> Vec<u8> {
    let mut out = Vec::with_capacity(16384);
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    let mut offsets: Vec<usize> = vec![0]; // obj 0 placeholder

    let mut push_obj = |body: String| -> usize {
        let id = offsets.len();
        offsets.push(out.len());
        out.extend_from_slice(format!("{id} 0 obj\n{body}\nendobj\n").as_bytes());
        id
    };

    // Reserve fixed IDs:
    // 1 = Catalog, 2 = Pages, 3 = F1 (Helvetica), 4 = F2 (Helvetica-Bold), 5 = F3 (Courier),
    // 6 = Info, 7 = Outlines root
    let total_pages = pages.len();
    let first_page_id = 8;
    // Each page uses 2 objects: Page + Content stream, plus 1 outline item after all pages.
    let first_outline_id = first_page_id + total_pages * 2;

    let mut page_ids = Vec::with_capacity(total_pages);
    for i in 0..total_pages {
        page_ids.push(first_page_id + i * 2);
    }

    // 1: Catalog
    push_obj(format!(
        "<< /Type /Catalog /Pages 2 0 R /Outlines 7 0 R /PageMode /UseOutlines >>"
    ));

    // 2: Pages
    let kids = page_ids
        .iter()
        .map(|id| format!("{id} 0 R"))
        .collect::<Vec<_>>()
        .join(" ");
    push_obj(format!(
        "<< /Type /Pages /Kids [ {kids} ] /Count {total_pages} >>"
    ));

    // 3, 4, 5: Standard Type1 Fonts
    push_obj("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string());
    push_obj("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>".to_string());
    push_obj("<< /Type /Font /Subtype /Type1 /BaseFont /Courier >>".to_string());

    // 6: Info dictionary
    push_obj(format!(
        "<< /Title ({}) /Author ({}) /Subject ({}) /Creator (FerroGram PDF Builder) /Producer (FerroUI ProGPU) >>",
        escape_pdf_str(title),
        escape_pdf_str(author),
        escape_pdf_str(subject),
    ));

    // 7: Outlines root
    if total_pages > 0 {
        let first = first_outline_id;
        let last = first_outline_id + total_pages - 1;
        push_obj(format!(
            "<< /Type /Outlines /First {first} 0 R /Last {last} 0 R /Count {total_pages} >>"
        ));
    } else {
        push_obj("<< /Type /Outlines /Count 0 >>".to_string());
    }

    // Pages + content streams
    for (idx, spec) in pages.iter().enumerate() {
        let content_id = first_page_id + idx * 2 + 1;
        push_obj(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R >> >> /Contents {content_id} 0 R >>"
        ));
        let stream = render_page_stream(spec, idx + 1, total_pages);
        push_obj(format!(
            "<< /Length {} >>\nstream\n{}endstream",
            stream.len(),
            stream
        ));
    }

    // Outline items
    for (idx, spec) in pages.iter().enumerate() {
        let page_id = page_ids[idx];
        let prev = if idx > 0 {
            format!(" /Prev {} 0 R", first_outline_id + idx - 1)
        } else {
            String::new()
        };
        let next = if idx + 1 < total_pages {
            format!(" /Next {} 0 R", first_outline_id + idx + 1)
        } else {
            String::new()
        };
        push_obj(format!(
            "<< /Title ({}) /Parent 7 0 R{prev}{next} /Dest [{page_id} 0 R /Fit] >>",
            escape_pdf_str(spec.bookmark_title)
        ));
    }

    // Cross-reference table
    let xref_offset = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", offsets.len()).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for offset in offsets.iter().skip(1) {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }

    // Trailer
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info 6 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
            offsets.len()
        )
        .as_bytes(),
    );
    out
}

/// Builds the 3-page FerroUI ProGPU Architecture whitepaper PDF.
pub fn progpu_architecture_pdf() -> GeneratedPdf {
    let pages = vec![
        PageSpec {
            bookmark_title: "1. ProGPU WebGPU Architecture",
            header_tag: "FERROUI ARCHITECTURE WHITEPAPER  *  REV 2026.12",
            accent_rgb: (0.06, 0.45, 0.78),
            title: "ProGPU Rendering Pipeline",
            subtitle: "Zero-Skia hardware-accelerated 2D/UI composition on WebGPU and native GPU",
            metrics: vec![
                ("WASM Wire Size (Brotli)", "Compact"),
                ("Frame Budget (60-120 Hz)", "< 2.4 ms"),
                ("GPU Backends", "WebGPU / Metal / VK"),
            ],
            sections: vec![
                (
                    "1.1 Executive Summary",
                    vec![
                        "FerroUI ProGPU replaces heavyweight C++ rasterizers with a dedicated Rust GPU",
                        "renderer targeting WebGPU in the browser and native Vulkan, Metal, and Direct3D 12",
                        "on desktop. Every glyph run, rounded surface, drop shadow, clip geometry, and PDF",
                        "vector stream executes directly through batched GPU command buffers.",
                    ],
                ),
                (
                    "1.2 Browser Binary Bridge & Memory Discipline",
                    vec![
                        "In wasm32-unknown-emscripten builds, ProGPU encodes compact command batches over",
                        "the browser WebGPU bridge without linking Skia, Vello, HarfBuzz, or wgpu-core.",
                        "Inter fonts load in parallel as separate assets through ferroui-loader.js while",
                        "the Brotli-11 WebAssembly module streams and compiles in the background.",
                    ],
                ),
            ],
            code_lines: vec![
                "// Enable ProGPU on browser hosts with zero Skia/Vello dependencies:",
                "use ferroui_progpu::ProGpuApplicationExtensions;",
                "ferroui_browser::register_progpu_renderer(|b| b.use_progpu());",
                "options.renderer = BrowserRenderer::ProGpu;",
            ],
        },
        PageSpec {
            bookmark_title: "2. Declarative RSX & Retained Controls",
            header_tag: "FERROUI ARCHITECTURE WHITEPAPER  *  SECTION 2",
            accent_rgb: (0.10, 0.40, 0.68),
            title: "Declarative RSX & TreeDataGrid",
            subtitle: "Fine-grained signals combined with React-style component reconciliation",
            metrics: vec![
                ("Virtual Rows Realized", "19 of 10,000"),
                ("Signal Patch Cost", "O(changed)"),
                ("Dock Layout Persistence", "JSON / Live"),
            ],
            sections: vec![
                (
                    "2.1 Dual Reactivity Model",
                    vec![
                        "ferroui-view unifies SolidJS-style run-once signals with React-style rerendering",
                        "components inside a single Element tree. High-frequency chat badges, audio meters,",
                        "and typing indicators bind straight to retained properties while complex pane",
                        "layouts reconcile cleanly with minimal control moves.",
                    ],
                ),
                (
                    "2.2 Virtualized TreeDataGrid & FerroDock",
                    vec![
                        "TreeDataGrid recycles row containers and ComponentHost instances across hierarchical",
                        "folder/chat/topic trees. FerroDock orchestrates splitters, tabbed documents, pinned",
                        "tool strips, and floating browser windows using the same WinUI 3 resource tokens.",
                    ],
                ),
            ],
            code_lines: vec![
                "#[component(rerender)]",
                "pub fn ChatHeader(title: String, unread: u32) -> Element {",
                "    rsx! { TextBlock { text: format!(\"{title} ({unread})\") } }",
                "}",
            ],
        },
        PageSpec {
            bookmark_title: "3. Performance Telemetry & Checklist",
            header_tag: "FERROUI ARCHITECTURE WHITEPAPER  *  SECTION 3",
            accent_rgb: (0.05, 0.50, 0.56),
            title: "Production Readiness & Benchmarks",
            subtitle: "Verification pipeline for desktop and GitHub Pages browser deployments",
            metrics: vec![
                ("Smoke Errors Allowed", "0"),
                ("CI Targets", "Desktop + WASM"),
                ("PDF Vector Caching", "128 MiB GPU"),
            ],
            sections: vec![
                (
                    "3.1 Automated Quality Gates",
                    vec![
                        "Every push to main verifies Cargo feature coherence, runs unit and component tests,",
                        "confirms the ProGPU-only dependency graph via scripts/check-renderer.sh, packages",
                        "Brotli-11 WebAssembly artifacts, and executes headless Chrome smoke assertions.",
                    ],
                ),
                (
                    "3.2 Document Rendering Architecture",
                    vec![
                        "Desktop builds link PDFium directly into FerroUI's DrawingContext with 128 MiB GPU",
                        "tile caching. Browser WASM builds execute FerroGram's pure-Rust PDF parser and",
                        "vector DrawingContext renderer so every document renders smoothly in any browser.",
                    ],
                ),
            ],
            code_lines: vec![
                "$ bash scripts/check-renderer.sh wasm32-unknown-emscripten",
                "Verified FerroUI ProGPU without Skia/Vello for ferrogram-browser",
            ],
        },
    ];
    let bytes = build_pdf_document(
        "FerroUI ProGPU Architecture Whitepaper",
        "FerroUI Core Engineering",
        "ProGPU WebGPU, Declarative RSX, FerroDock, and TreeDataGrid",
        &pages,
    );
    GeneratedPdf {
        id: "pdf-progpu-arch".to_string(),
        title: "FerroUI ProGPU Architecture Whitepaper".to_string(),
        filename: "FerroUI_ProGPU_Architecture.pdf".to_string(),
        author: "FerroUI Core Engineering".to_string(),
        page_count: pages.len(),
        bytes,
    }
}

/// Builds the 2-page WinUI 3 Fluent Design Spec PDF.
pub fn winui3_design_spec_pdf() -> GeneratedPdf {
    let pages = vec![
        PageSpec {
            bookmark_title: "1. WinUI 3 Mica Surfaces & Palette",
            header_tag: "FERROGRAM DESIGN SYSTEM  *  WINUI 3 EDITION",
            accent_rgb: (0.16, 0.44, 0.84),
            title: "WinUI 3 Custom Theme Spec",
            subtitle: "Mica elevation layers, Telegram azure accents, and unified Dock/Grid tokens",
            metrics: vec![
                ("Theme Presets", "5 Curated"),
                ("Corner Radii", "4 / 8 / 12 px"),
                ("Contrast Target", "WCAG AA+"),
            ],
            sections: vec![
                (
                    "1.1 Layered Surface Hierarchy",
                    vec![
                        "FerroGram extends FerroUI's native WinUITheme with five curated surface systems:",
                        "Telegram Cobalt Dark, Daylight Mica Light, Midnight Obsidian AMOLED, Emerald",
                        "Graphite, and WinUI High Contrast. Each surface defines base, elevated card,",
                        "subtle border, hover fill, and active accent brushes shared across all controls.",
                    ],
                ),
                (
                    "1.2 Unified Control Bridging",
                    vec![
                        "Resource dictionaries bridge WinUI 3 tokens into FerroDock tab strips, splitters,",
                        "TreeDataGrid column headers and row selections, MarkdownTextBlock code blocks,",
                        "PdfView paper borders, and FerroText TextMate themes dynamically at runtime.",
                    ],
                ),
            ],
            code_lines: vec![
                "Cobalt Dark:  Base #141922  Layer #1B2230  Card #222B3B  Accent #38BDF8",
                "Daylight:     Base #F3F6FA  Layer #FFFFFF  Card #FFFFFF  Accent #0088CC",
                "Obsidian:     Base #0B0F17  Layer #131924  Card #192130  Accent #60A5FA",
            ],
        },
        PageSpec {
            bookmark_title: "2. Typography, Motion & Density",
            header_tag: "FERROGRAM DESIGN SYSTEM  *  SECTION 2",
            accent_rgb: (0.09, 0.56, 0.44),
            title: "Typography & Compact Density",
            subtitle: "Inter variable weights paired with crisp vector iconography",
            metrics: vec![
                ("Primary Typeface", "Inter"),
                ("Code Font", "Monospace"),
                ("Density Modes", "Normal / Compact"),
            ],
            sections: vec![
                (
                    "2.1 Visual Clarity at Every DPI",
                    vec![
                        "All navigation chrome, message delivery checkmarks, verification stars, audio",
                        "waveforms, and dock actions render via crisp ProGPU vector paths so icons stay",
                        "razor sharp from 100% standard displays up to 300% Retina scaling.",
                    ],
                ),
                (
                    "2.2 Message Bubble Readability",
                    vec![
                        "Incoming and outgoing bubbles keep line widths readable while supporting rich",
                        "Markdown tables, GFM alerts, inline code, syntax-highlighted fenced blocks, PDF",
                        "cards, polls, emoji reactions, and keyboard-accessible quick actions.",
                    ],
                ),
            ],
            code_lines: vec![
                "WinUITheme::set_density_style(DensityStyle::Compact);",
                "FerroGramTheme::apply_palette(&app, ThemePalette::TelegramCobalt);",
            ],
        },
    ];
    let bytes = build_pdf_document(
        "WinUI 3 Custom Theme Design Specification",
        "FerroGram Design Guild",
        "WinUI 3 custom theme, Mica elevation, and FerroDock styling",
        &pages,
    );
    GeneratedPdf {
        id: "pdf-winui-spec".to_string(),
        title: "WinUI 3 Custom Theme Spec".to_string(),
        filename: "WinUI3_Fluent2_Design_Spec.pdf".to_string(),
        author: "FerroGram Design Guild".to_string(),
        page_count: pages.len(),
        bytes,
    }
}

/// Builds the 2-page MTProto 2.0 Security Brief PDF.
pub fn mtproto_security_pdf() -> GeneratedPdf {
    let pages = vec![
        PageSpec {
            bookmark_title: "1. MTProto 2.0 & E2E Secret Chats",
            header_tag: "SECURITY & CRYPTOGRAPHY RFC  *  MTPROTO 2.0",
            accent_rgb: (0.36, 0.25, 0.72),
            title: "MTProto & Secret Chat Security",
            subtitle: "Diffie-Hellman key exchange, AES-256-IGE transport, and Bot API TLS",
            metrics: vec![
                ("Cipher Suite", "AES-256-IGE"),
                ("Key Agreement", "2048-bit DH"),
                ("Auth Key Hash", "SHA-256"),
            ],
            sections: vec![
                (
                    "1.1 Cloud & Secret Chat Guarantees",
                    vec![
                        "Cloud chats synchronize across desktop and browser sessions via server-client",
                        "MTProto 2.0 encryption, while Secret Chats negotiate ephemeral 2048-bit",
                        "Diffie-Hellman keys directly between endpoints with verifiable key fingerprints.",
                    ],
                ),
                (
                    "1.2 Browser Live Connection Architecture",
                    vec![
                        "FerroGram supports instant zero-network local workspace exploration alongside",
                        "live Telegram Bot API HTTPS connectivity and configurable MTProto WebSocket",
                        "gateways without storing plaintext credentials in source control.",
                    ],
                ),
            ],
            code_lines: vec![
                "msg_key_large = SHA256(substr(auth_key, 88+x, 32) || plaintext);",
                "msg_key       = substr(msg_key_large, 8, 16);",
                "aes_key, aes_iv = kdf_mtproto_v2(auth_key, msg_key, x);",
            ],
        },
        PageSpec {
            bookmark_title: "2. Sandboxed Content & Untrusted Markdown",
            header_tag: "SECURITY & CRYPTOGRAPHY RFC  *  SECTION 2",
            accent_rgb: (0.28, 0.34, 0.68),
            title: "Safe Markdown & Document Parsing",
            subtitle: "Hardened parsing bounds for untrusted messages and attachments",
            metrics: vec![
                ("Max Span Depth", "16 Levels"),
                ("HTML Execution", "Disabled"),
                ("Link Schemes", "http/https/mailto"),
            ],
            sections: vec![
                (
                    "2.1 Defensive Rich Content Handling",
                    vec![
                        "MarkdownTextBlock renders raw HTML strictly as inert text, restricts clickable",
                        "links to safe schemes, caps table dimensions, and avoids unbounded recursion on",
                        "hostile payloads. PDF attachments run without JavaScript or XFA execution.",
                    ],
                ),
            ],
            code_lines: vec![
                "// All untrusted Telegram links are routed through FerroGram's link policy:",
                "match scheme { \"https\" | \"http\" | \"mailto\" => allow(), _ => ignore() }",
            ],
        },
    ];
    let bytes = build_pdf_document(
        "MTProto 2.0 & FerroGram Security Brief",
        "FerroGram Security Team",
        "MTProto 2.0 encryption, Secret Chats, and safe Markdown/PDF parsing",
        &pages,
    );
    GeneratedPdf {
        id: "pdf-mtproto-sec".to_string(),
        title: "MTProto 2.0 Security Brief".to_string(),
        filename: "FerroGram_MTProto_Security_Brief.pdf".to_string(),
        author: "FerroGram Security Team".to_string(),
        page_count: pages.len(),
        bytes,
    }
}
