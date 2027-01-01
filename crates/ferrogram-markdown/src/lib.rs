//! A view of Markdown documents, with coloured code.

use ferrogram_code::shared_textmate;
use ferrogram_theme::{Palette, Theme};
use ferroui_base::ferro_thread_local;
use ferroui_base::media::FontFamily;
use ferroui_controls_markdown::{MarkdownCodeHighlighter, MarkdownTextBlock, TextMateCodeHighlighter};
use ferroui_textmate::ThemeName;
use ferroui_view::prelude::*;
use std::cell::RefCell;

ferro_thread_local! {
    static DARK_HIGHLIGHTER: RefCell<Option<MarkdownCodeHighlighter>> = const { RefCell::new(None) };
    static LIGHT_HIGHLIGHTER: RefCell<Option<MarkdownCodeHighlighter>> = const { RefCell::new(None) };
}

/// The colours of fenced code.
fn highlighter(dark: bool) -> Option<MarkdownCodeHighlighter> {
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

/// Turns hidden parts (`||text||`) and task lists into what every Markdown view shows. Fenced code
/// stays as it is.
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

/// Shows a Markdown document.
#[component(rerender)]
pub fn MarkdownView(markdown: String, theme: Theme, #[prop(default = 14.5)] font_size: f64) -> Element {
    let p = theme.palette();
    let dark = theme.dark;
    rsx! {
        MarkdownTextBlock {
            markdown: normalize_telegram_markdown(&markdown),
            font_size: font_size,
            foreground: Palette::color(p.text_primary),
            code_background: Palette::color(p.code_bg),
            code_foreground: Palette::color(p.accent_light),
            quote_foreground: Palette::color(p.text_secondary),
            horizontal_rule_brush: Palette::color(p.divider),
            table_border_brush: Palette::color(p.border_subtle),
            table_header_background: Palette::color(p.surface_elevated),
            code_font_family: FontFamily::parse("fonts:FerroGram#Noto Mono")
                .unwrap_or_else(|_| FontFamily::new("monospace")),
            with(move |control| {
                if let Some(view) = control.cast::<MarkdownTextBlock>() {
                    view.set_code_highlighter(highlighter(dark));
                }
            }),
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
