//! A view of source code: line numbers, folding and the colours of a grammar.

use ferrogram_theme::{Palette, Theme};
use ferroui_base::media::FontFamily;
use ferroui_base::{ferro_thread_local, Ref};
use ferroui_edit::{TextDocument, TextEditor};
use ferroui_textmate::{BundledCatalog, Registry, ThemeName};
use ferroui_view::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Shared cached TextMate grammar catalog & registry on the UI thread.
pub struct SharedTextMate {
    pub catalog: BundledCatalog,
    pub registry: Registry,
}

ferro_thread_local! {
    static SHARED_TEXTMATE: RefCell<Option<Rc<SharedTextMate>>> = const { RefCell::new(None) };
}

/// Returns the cached UI-thread `BundledCatalog` and `Registry` for TextMate highlighting.
pub fn shared_textmate() -> Result<Rc<SharedTextMate>, String> {
    if let Some(cached) = SHARED_TEXTMATE.with(|slot| slot.borrow().clone()) {
        return Ok(cached);
    }
    let catalog = BundledCatalog::new().map_err(|e| e.to_string())?;
    let registry = catalog.registry().map_err(|e| e.to_string())?;
    let shared = Rc::new(SharedTextMate { catalog, registry });
    SHARED_TEXTMATE.with(|slot| *slot.borrow_mut() = Some(shared.clone()));
    Ok(shared)
}

/// Resolves an arbitrary language label or file extension to a TextMate language ID.
pub fn normalize_language_id(lang: &str, filename: &str) -> String {
    let l = lang.trim().to_ascii_lowercase();
    match l.as_str() {
        "rs" | "rust" | "wgsl" => return "rust".to_string(),
        "ts" | "tsx" | "typescript" => return "typescript".to_string(),
        "js" | "jsx" | "javascript" => return "javascript".to_string(),
        "py" | "python" => return "python".to_string(),
        "cs" | "c#" | "csharp" => return "csharp".to_string(),
        "md" | "markdown" => return "markdown".to_string(),
        "sh" | "bash" | "zsh" | "shell" | "shellscript" => return "shellscript".to_string(),
        "yml" | "yaml" => return "yaml".to_string(),
        "json" | "html" | "css" | "sql" | "go" | "cpp" | "xml" => return l,
        _ => {}
    }
    let ext = filename
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "rs" | "wgsl" => "rust".to_string(),
        "ts" | "tsx" => "typescript".to_string(),
        "js" | "mjs" => "javascript".to_string(),
        "py" => "python".to_string(),
        "cs" => "csharp".to_string(),
        "json" => "json".to_string(),
        "md" => "markdown".to_string(),
        "html" | "htm" => "html".to_string(),
        "css" => "css".to_string(),
        "sql" => "sql".to_string(),
        "yaml" | "yml" => "yaml".to_string(),
        "sh" => "shellscript".to_string(),
        "go" => "go".to_string(),
        "cpp" | "cc" | "h" => "cpp".to_string(),
        "xml" | "xaml" | "axaml" | "svg" | "plist" => "xml".to_string(),
        "java" | "kt" | "swift" | "toml" | "ini" | "php" | "rb" | "lua" | "dart" | "c" | "ps1" | "bat" => ext,
        _ => "plaintext".to_string(),
    }
}

/// Gives an editor the colours of the theme and the grammar of a language.
fn dress(editor: &TextEditor, language_id: &str, theme: Theme, word_wrap: bool, font_size: f64) {
    let p = theme.palette();
    editor.set_show_line_numbers(true);
    editor.set_word_wrap(word_wrap);
    editor.set_font_size(font_size);
    editor.set_is_read_only(true);
    editor.set_font_family(
        FontFamily::parse("fonts:FerroGram#Noto Mono")
            .unwrap_or_else(|_| FontFamily::new("monospace")),
    );
    editor.set_background(Some(Palette::brush(p.code_bg)));
    editor.set_foreground(Some(Palette::brush(p.text_primary)));
    editor.set_line_numbers_foreground(Some(Palette::brush(p.text_tertiary)));
    editor.set_selection_brush(Some(Palette::brush(p.selection_bg)));

    if let Ok(tm) = shared_textmate() {
        let tm_theme_name = if theme.dark {
            ThemeName::DarkPlus
        } else {
            ThemeName::LightPlus
        };
        if let Some(lang) = tm
            .catalog
            .language_by_id(language_id)
        {
            if let (Some(scope), Ok(tm_theme)) =
                (lang.scope_name.as_deref(), tm.catalog.theme(tm_theme_name))
            {
                if let Ok(grammar) = tm.registry.load_grammar(scope) {
                    let ids: HashMap<_, _> = tm
                        .catalog
                        .languages()
                        .iter()
                        .enumerate()
                        .filter_map(|(index, l)| {
                            Some((l.id.as_str(), u8::try_from(index + 1).ok()?))
                        })
                        .collect();
                    let installation = editor.install_textmate(grammar, tm_theme);
                    if let Ok(mut config) = tm
                        .catalog
                        .grammar_configuration(scope, |id| ids.get(id).copied())
                    {
                        if let Some(&lang_num) = ids.get(lang.id.as_str()) {
                            config.initial_language = lang_num;
                            let languages = tm
                                .catalog
                                .languages()
                                .iter()
                                .filter_map(|l| {
                                    let id = *ids.get(l.id.as_str())?;
                                    (id == lang_num
                                        || config.embedded_languages.values().any(|v| *v == id))
                                    .then_some((id, l))
                                })
                                .collect::<Vec<_>>();
                            let embedded = languages.iter().filter_map(|&(id, l)| {
                                (id != lang_num).then_some((id, l.configuration.as_ref()?))
                            });
                            let _ = installation.set_language_configurations(
                                config,
                                lang.configuration.as_ref(),
                                embedded,
                            );
                        }
                    }
                    let _ = editor.install_language_folding();
                }
            }
        }
    }
}

/// Shows a file of source code. It can be selected and copied, not changed.
#[component(rerender)]
pub fn CodeView(
    code: String,
    language: String,
    theme: Theme,
    #[prop(default = false)] word_wrap: bool,
    #[prop(default = 13.0)] font_size: f64,
) -> Element {
    let editor: Ref<TextEditor> = use_hook(|| {
        ferroui_edit::register_types();
        TextEditor::new()
    });
    let shown = use_hook(|| RefCell::new(None::<String>));
    let dressed = use_hook(|| RefCell::new(None::<(String, Theme, bool, u32)>));
    if shown.borrow().as_deref() != Some(code.as_str()) {
        editor.set_document(TextDocument::from_text(&code));
        *shown.borrow_mut() = Some(code);
        *dressed.borrow_mut() = None;
    }
    let look = (language, theme, word_wrap, (font_size * 10.0) as u32);
    if dressed.borrow().as_ref() != Some(&look) {
        dress(&editor, &look.0, theme, word_wrap, font_size);
        *dressed.borrow_mut() = Some(look);
    }
    Element::Existing(editor.upcast())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_are_found_by_name_and_by_file() {
        assert_eq!(normalize_language_id("rs", "main.rs"), "rust");
        assert_eq!(normalize_language_id("", "shader.wgsl"), "rust");
        assert_eq!(normalize_language_id("", "index.tsx"), "typescript");
        assert_eq!(normalize_language_id("C#", "App.cs"), "csharp");
        assert_eq!(normalize_language_id("md", "README.md"), "markdown");
        assert_eq!(normalize_language_id("", "notes.txt"), "plaintext");
    }
}
