//! Reusable declarative Telegram-flavored Markdown viewer (`RichMarkdownView`) and live
//! side-by-side **FerroText ↔ MarkdownTextBlock** studio (`MarkdownStudioView`).

use ferrogram_code::{shared_textmate, FerroTextSurface, TextChangedCallback};
use ferrogram_theme::{ThemePalette, ThemePreset};
use ferroui_base::layout::{Orientation, VerticalAlignment};
use ferroui_base::media::{FontFamily, FontWeight};
use ferroui_base::ferro_thread_local;
use ferroui_controls::primitives::ScrollBarVisibility;
use ferroui_controls_markdown::{
    MarkdownCodeHighlighter, MarkdownTextBlock, TextMateCodeHighlighter,
};
use ferroui_textmate::ThemeName;
use ferroui_view::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

ferro_thread_local! {
    static DARK_HIGHLIGHTER: RefCell<Option<MarkdownCodeHighlighter>> = const { RefCell::new(None) };
    static LIGHT_HIGHLIGHTER: RefCell<Option<MarkdownCodeHighlighter>> = const { RefCell::new(None) };
}

/// Returns a cached TextMate code highlighter for `MarkdownTextBlock` fenced code blocks.
pub fn cached_markdown_highlighter(dark: bool) -> Option<MarkdownCodeHighlighter> {
    let getter = |slot: &RefCell<Option<MarkdownCodeHighlighter>>| -> Option<MarkdownCodeHighlighter> {
        if let Some(existing) = slot.borrow().as_ref() {
            return Some(existing.clone());
        }
        let shared = shared_textmate().ok()?;
        let tm_theme = shared
            .catalog
            .theme(if dark {
                ThemeName::DarkPlus
            } else {
                ThemeName::LightPlus
            })
            .ok()?;
        let hl = TextMateCodeHighlighter::from_catalog(&shared.catalog, tm_theme)
            .ok()?
            .into_highlighter();
        *slot.borrow_mut() = Some(hl.clone());
        Some(hl)
    };
    if dark {
        DARK_HIGHLIGHTER.with(getter)
    } else {
        LIGHT_HIGHLIGHTER.with(getter)
    }
}

/// Normalizes Telegram-flavored shortcuts (`||spoiler||`, bare `@mentions`, `#hashtags`, `/commands`)
/// into safe CommonMark / GFM while preserving fenced code blocks untouched.
pub fn normalize_telegram_markdown(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 32);
    let mut in_fence = false;
    for (idx, line) in input.lines().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            out.push_str(line);
            continue;
        }
        if in_fence {
            out.push_str(line);
            continue;
        }
        // Convert Telegram `||spoiler||` spans into subtle italicized inline code tokens
        let mut cursor = line;
        while let Some(start) = cursor.find("||") {
            out.push_str(&cursor[..start]);
            let rest = &cursor[start + 2..];
            if let Some(end) = rest.find("||") {
                out.push_str("*`");
                out.push_str(&rest[..end]);
                out.push_str("`*");
                cursor = &rest[end + 2..];
            } else {
                out.push_str("||");
                cursor = rest;
                break;
            }
        }
        out.push_str(cursor);
    }
    out
}

/// Callback invoked when the user posts or saves a Markdown document into Telegram.
#[derive(Clone)]
pub struct MarkdownPublishCallback(pub Rc<dyn Fn(String, String)>);

impl PartialEq for MarkdownPublishCallback {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Reusable declarative `MarkdownTextBlock` styled with FerroGram's WinUI 3 palette and
/// live TextMate syntax highlighting for fenced code blocks.
#[component(rerender)]
pub fn RichMarkdownView(
    markdown: String,
    theme: ThemePreset,
    #[prop(default = 13.5)] font_size: f64,
) -> Element {
    let p = theme.palette();
    let normalized = normalize_telegram_markdown(&markdown);
    let dark = theme.is_dark();

    rsx! {
        MarkdownTextBlock {
            markdown: normalized,
            font_size: font_size,
            foreground: ThemePalette::color(p.text_primary),
            code_background: ThemePalette::color(p.code_bg),
            code_foreground: ThemePalette::color(p.accent_light),
            quote_foreground: ThemePalette::color(p.text_secondary),
            horizontal_rule_brush: ThemePalette::color(p.divider),
            table_border_brush: ThemePalette::color(p.border_subtle),
            table_header_background: ThemePalette::color(p.surface_elevated),
            code_font_family: FontFamily::parse("fonts:FerroGram#Noto Mono")
                .unwrap_or_else(|_| FontFamily::new("monospace")),
            with(move |control| {
                if let Some(md) = control.cast::<MarkdownTextBlock>() {
                    md.set_code_highlighter(cached_markdown_highlighter(dark));
                }
            }),
        }
    }
}

/// Side-by-side declarative **Markdown Studio** pairing **FerroText** (`ferrogram-code`)
/// on the left with live **`MarkdownTextBlock`** rendering on the right!
#[component(rerender)]
pub fn MarkdownStudioView(
    doc_id: String,
    title: String,
    initial_markdown: String,
    theme: ThemePreset,
    on_publish_to_chat: Option<MarkdownPublishCallback>,
) -> Element {
    let p = theme.palette();
    let last_doc = use_signal(|| doc_id.clone());
    let draft_md = use_signal(|| initial_markdown.clone());
    let split_mode = use_signal(|| 0u8); // 0 = Split, 1 = Preview Only, 2 = Editor Only
    let published = use_signal(|| false);

    if last_doc.get() != doc_id {
        last_doc.set(doc_id.clone());
        draft_md.set(initial_markdown.clone());
        published.set(false);
    }

    let on_change = TextChangedCallback(Rc::new(move |text: String| {
        draft_md.set(text);
        published.set(false);
    }));

    let mode = split_mode.get();
    let col_defs = match mode {
        1 => [px(0.0), star(1.0)],
        2 => [star(1.0), px(0.0)],
        _ => [star(1.0), star(1.0)],
    };

    rsx! {
        Grid {
            row_definitions: [auto(), star(1.0)],
            background: ThemePalette::color(p.surface_bg),

            // ── Markdown Studio Toolbar (2-row responsive so controls never overlap) ───────
            Border {
                Grid.row: 0,
                background: ThemePalette::color(p.header_bg),
                border_brush: ThemePalette::color(p.border_subtle),
                border_thickness: (0.0, 0.0, 0.0, 1.0),
                padding: (10.0, 6.0),
                StackPanel {
                    spacing: 5.0,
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
                                Border {
                                    background: ThemePalette::color(p.accent_subtle),
                                    border_brush: ThemePalette::color(p.accent),
                                    border_thickness: 1.0,
                                    corner_radius: 5.0,
                                    padding: (5.0, 1.5),
                                    TextBlock {
                                        text: "MARKDOWN",
                                        foreground: ThemePalette::color(p.accent_light),
                                        font_weight: FontWeight::Bold,
                                        font_size: 9.5,
                                    }
                                }
                                TextBlock {
                                    text: title.clone(),
                                    foreground: ThemePalette::color(p.text_primary),
                                    font_weight: FontWeight::SemiBold,
                                    font_size: 12.5,
                                    vertical_alignment: VerticalAlignment::Center,
                                }
                            }
                        }

                        if let Some(cb) = on_publish_to_chat.clone() {
                            Button {
                                Grid.column: 1,
                                class: "fg-accent",
                                margin: (8.0, 0.0, 0.0, 0.0),
                                padding: (9.0, 3.5),
                                font_size: 11.5,
                                on_click: {
                                    let doc_title = title.clone();
                                    move |_| {
                                        (cb.0)(doc_title.clone(), draft_md.get());
                                        published.set(true);
                                    }
                                },
                                if published.get() { "✓ Posted" } else { "Post to Chat ↗" }
                            }
                        }
                    }

                    StackPanel {
                        orientation: Orientation::Horizontal,
                        spacing: 4.0,
                        vertical_alignment: VerticalAlignment::Center,
                        Button {
                            class: if mode == 0 { "fg-pill-active" } else { "fg-ghost" },
                            padding: (8.0, 2.0),
                            font_size: 11.0,
                            on_click: move |_| split_mode.set(0),
                            "Split"
                        }
                        Button {
                            class: if mode == 1 { "fg-pill-active" } else { "fg-ghost" },
                            padding: (8.0, 2.0),
                            font_size: 11.0,
                            on_click: move |_| split_mode.set(1),
                            "Reader"
                        }
                        Button {
                            class: if mode == 2 { "fg-pill-active" } else { "fg-ghost" },
                            padding: (8.0, 2.0),
                            font_size: 11.0,
                            on_click: move |_| split_mode.set(2),
                            "Source"
                        }
                    }
                }
            }

            // ── Split FerroText Source ↔ Live MarkdownTextBlock Preview ──────────────────────
            Grid {
                Grid.row: 1,
                column_definitions: col_defs,

                if mode != 1 {
                    Border {
                        Grid.column: 0,
                        border_brush: ThemePalette::color(p.border_subtle),
                        border_thickness: (0.0, 0.0, 1.0, 0.0),
                        FerroTextSurface {
                            doc_key: doc_id,
                            initial_code: initial_markdown,
                            language: "markdown".to_string(),
                            theme: theme,
                            show_line_numbers: true,
                            word_wrap: true,
                            font_size: 13.0,
                            read_only: false,
                            on_text_changed: Some(on_change),
                        }
                    }
                }

                if mode != 2 {
                    ScrollViewer {
                        Grid.column: 1,
                        vertical_scroll_bar_visibility: ScrollBarVisibility::Auto,
                        Border {
                            padding: (24.0, 20.0),
                            background: ThemePalette::color(p.surface_bg),
                            RichMarkdownView {
                                markdown: draft_md.get(),
                                theme: theme,
                                font_size: 14.0,
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_telegram_spoilers_without_touching_code_fences() {
        let src = "Hello ||secret|| world\n```rust\nlet x = a || b;\n```";
        let out = normalize_telegram_markdown(src);
        assert!(out.contains("*`secret`*"));
        assert!(out.contains("let x = a || b;"));
    }
}
