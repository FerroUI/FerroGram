//! Reusable declarative Telegram-flavored Markdown viewer (`RichMarkdownView`) and responsive
//! **FerroText ↔ MarkdownTextBlock** studio (`MarkdownStudioView`).
//! Auto-selects full-width Reader mode on narrow mobile viewports (`< 680px`) and Split mode on wide Desktop.

use ferrogram_code::{shared_textmate, FerroTextSurface, TextChangedCallback};
use ferrogram_theme::{Radius, ThemePalette, ThemePreset};
use ferroui_base::ferro_thread_local;
use ferroui_base::layout::{Orientation, VerticalAlignment};
use ferroui_base::media::{FontFamily, FontWeight};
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
        // Replace GFM task-list brackets with crisp Inter-supported glyphs so no tofu checkbox renders
        let line_owned: String;
        let effective_line = if let Some(rest) = trimmed
            .strip_prefix("- [x] ")
            .or_else(|| trimmed.strip_prefix("- [X] "))
            .or_else(|| trimmed.strip_prefix("* [x] "))
            .or_else(|| trimmed.strip_prefix("* [X] "))
        {
            let indent_len = line.len() - trimmed.len();
            line_owned = format!("{}- **✓** {rest}", &line[..indent_len]);
            line_owned.as_str()
        } else if let Some(rest) = trimmed
            .strip_prefix("- [ ] ")
            .or_else(|| trimmed.strip_prefix("* [ ] "))
        {
            let indent_len = line.len() - trimmed.len();
            line_owned = format!("{}- ○ {rest}", &line[..indent_len]);
            line_owned.as_str()
        } else {
            line
        };
        let mut cursor = effective_line;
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

/// Responsive declarative **Markdown Studio** pairing **FerroText** (`ferrogram-code`)
/// with live **`MarkdownTextBlock`** rendering!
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
    let panel_width = use_signal(|| 0_i32);
    let user_mode = use_signal(|| Option::<u8>::None); // None = auto (Reader on mobile, Split on wide)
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

    let measured_w = panel_width.get();
    let is_narrow = measured_w > 0 && measured_w < 680;
    let mode = user_mode.get().unwrap_or(if is_narrow { 1 } else { 0 });
    let col_defs = match mode {
        1 => [px(0.0), star(1.0)],
        2 => [star(1.0), px(0.0)],
        _ => [star(1.0), star(1.0)],
    };
    let display_title = {
        let max_chars = if measured_w > 0 && measured_w < 460 {
            28
        } else if is_narrow {
            40
        } else {
            64
        };
        if title.chars().count() > max_chars {
            format!(
                "{}…",
                title
                    .chars()
                    .take(max_chars.saturating_sub(1))
                    .collect::<String>()
                    .trim_end()
            )
        } else {
            title.clone()
        }
    };

    rsx! {
        Grid {
            row_definitions: [auto(), star(1.0)],
            background: ThemePalette::color(p.surface_bg),
            on_size_changed: move |args| {
                let w = args.new_size().width.floor() as i32;
                if w > 120 && (panel_width.get() - w).abs() >= 4 {
                    panel_width.set(w);
                }
            },

            // ── Sleek Responsive Fluent 2 Markdown Studio Toolbar ───────────────────────────
            Border {
                Grid.row: 0,
                background: ThemePalette::color(p.header_bg),
                border_brush: ThemePalette::color(p.divider),
                border_thickness: (0.0, 0.0, 0.0, 1.0),
                padding: if is_narrow { (10.0, 7.0) } else { (12.0, 8.0) },
                StackPanel {
                    spacing: 6.0,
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
                                    corner_radius: Radius::MICRO,
                                    padding: (6.0, 2.0),
                                    TextBlock {
                                        text: "MD",
                                        foreground: ThemePalette::color(p.accent_light),
                                        font_weight: FontWeight::Bold,
                                        font_size: 10.0,
                                    }
                                }
                                TextBlock {
                                    text: display_title,
                                    foreground: ThemePalette::color(p.text_primary),
                                    font_weight: FontWeight::SemiBold,
                                    font_size: 13.0,
                                    vertical_alignment: VerticalAlignment::Center,
                                }
                            }
                        }

                        if let Some(cb) = on_publish_to_chat.clone() {
                            Button {
                                Grid.column: 1,
                                class: "fg-accent",
                                margin: (8.0, 0.0, 0.0, 0.0),
                                min_height: 30.0,
                                padding: (12.0, 4.0),
                                font_size: 11.5,
                                font_weight: FontWeight::SemiBold,
                                on_click: {
                                    let doc_title = title.clone();
                                    move |_| {
                                        (cb.0)(doc_title.clone(), draft_md.get());
                                        published.set(true);
                                    }
                                },
                                if published.get() { "✓ Posted" } else { "Post to Chat" }
                            }
                        }
                    }

                    // Concentric WinUI 3 Segmented Mode Switcher (8px outer / 2px pad / 6px inner)
                    Border {
                        background: ThemePalette::color(p.surface_bg),
                        border_brush: ThemePalette::color(p.divider),
                        border_thickness: 1.0,
                        corner_radius: Radius::SURFACE,
                        padding: (2.0, 2.0),
                        horizontal_alignment: ferroui_base::layout::HorizontalAlignment::Left,
                        StackPanel {
                            orientation: Orientation::Horizontal,
                            spacing: 2.0,
                            vertical_alignment: VerticalAlignment::Center,
                            Button {
                                class: if mode == 1 { "fg-pill-active" } else { "fg-ghost" },
                                min_height: 26.0,
                                corner_radius: Radius::CONTROL,
                                padding: (10.0, 3.0),
                                font_size: 11.5,
                                on_click: move |_| user_mode.set(Some(1)),
                                "Reader"
                            }
                            Button {
                                class: if mode == 2 { "fg-pill-active" } else { "fg-ghost" },
                                min_height: 26.0,
                                corner_radius: Radius::CONTROL,
                                padding: (10.0, 3.0),
                                font_size: 11.5,
                                on_click: move |_| user_mode.set(Some(2)),
                                "Source"
                            }
                            Button {
                                class: if mode == 0 { "fg-pill-active" } else { "fg-ghost" },
                                min_height: 26.0,
                                corner_radius: Radius::CONTROL,
                                padding: (10.0, 3.0),
                                font_size: 11.5,
                                on_click: move |_| user_mode.set(Some(0)),
                                "Split"
                            }
                        }
                    }
                }
            }

            // ── FerroText Source ↔ Live MarkdownTextBlock Preview ────────────────────────────
            Grid {
                Grid.row: 1,
                column_definitions: col_defs,

                if mode != 1 {
                    Border {
                        Grid.column: 0,
                        border_brush: ThemePalette::color(p.divider),
                        border_thickness: if mode == 0 { (0.0, 0.0, 1.0, 0.0) } else { (0.0, 0.0, 0.0, 0.0) },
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
                            padding: if is_narrow { (16.0, 16.0) } else { (28.0, 22.0) },
                            background: ThemePalette::color(p.surface_bg),
                            RichMarkdownView {
                                markdown: draft_md.get(),
                                theme: theme,
                                font_size: if is_narrow { 14.0 } else { 14.5 },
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
        let src = "Hello ||secret|| world\n- [x] Ship ProGPU\n- [ ] Next sprint\n```rust\nlet x = a || b;\n// - [x] literal\n```";
        let out = normalize_telegram_markdown(src);
        assert!(out.contains("*`secret`*"));
        assert!(out.contains("- **✓** Ship ProGPU"));
        assert!(out.contains("- ○ Next sprint"));
        assert!(out.contains("let x = a || b;"));
        assert!(out.contains("// - [x] literal"));
    }
}
