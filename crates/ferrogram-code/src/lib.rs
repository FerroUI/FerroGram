//! Declarative FerroText (`ferroui-edit::TextEditor` + `ferroui-textmate`) reusable code editor
//! control and interactive workbench for FerroGram.

use ferrogram_theme::{Radius, ThemePalette, ThemePreset};
use ferroui_base::interactivity::RoutingStrategies;
use ferroui_base::layout::{Orientation, VerticalAlignment};
use ferroui_base::media::{FontFamily, FontWeight};
use ferroui_base::{ferro_thread_local, Ref};
use ferroui_edit::{TextDocument, TextEditor};
use ferroui_textmate::{BundledCatalog, Registry, ThemeName};
use ferroui_view::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Supported curated languages exposed in the FerroText toolbar selector.
pub const FEATURED_LANGUAGES: &[(&str, &str)] = &[
    ("rust", "Rust"),
    ("typescript", "TypeScript"),
    ("javascript", "JavaScript"),
    ("python", "Python"),
    ("csharp", "C#"),
    ("json", "JSON"),
    ("markdown", "Markdown"),
    ("html", "HTML"),
    ("css", "CSS"),
    ("sql", "SQL"),
    ("yaml", "YAML"),
    ("shellscript", "Shell"),
    ("go", "Go"),
    ("cpp", "C++"),
];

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
        _ => "rust".to_string(),
    }
}

/// Applies TextMate syntax highlighting, code folding, and WinUI 3 palette brushes onto a `TextEditor`.
pub fn configure_editor_theme_and_grammar(
    editor: &TextEditor,
    language_id: &str,
    theme: ThemePreset,
    show_line_numbers: bool,
    word_wrap: bool,
    font_size: f64,
    read_only: bool,
) {
    let p = theme.palette();
    editor.set_show_line_numbers(show_line_numbers);
    editor.set_word_wrap(word_wrap);
    editor.set_font_size(font_size);
    editor.set_is_read_only(read_only);
    editor.set_font_family(
        FontFamily::parse("fonts:FerroGram#Noto Mono")
            .unwrap_or_else(|_| FontFamily::new("monospace")),
    );
    editor.set_background(Some(ThemePalette::brush(p.code_bg)));
    editor.set_foreground(Some(ThemePalette::brush(p.text_primary)));
    editor.set_line_numbers_foreground(Some(ThemePalette::brush(p.text_tertiary)));
    editor.set_selection_brush(Some(ThemePalette::brush(p.selection_bg)));

    if let Ok(tm) = shared_textmate() {
        let tm_theme_name = if theme.is_dark() {
            ThemeName::DarkPlus
        } else {
            ThemeName::LightPlus
        };
        if let Some(lang) = tm
            .catalog
            .language_by_id(language_id)
            .or_else(|| tm.catalog.language_by_id("rust"))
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

/// Callback invoked when the user clicks "Send to Chat" from the FerroText workbench.
#[derive(Clone)]
pub struct CodeActionCallback(pub Rc<dyn Fn(String, String, String)>);

impl PartialEq for CodeActionCallback {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Callback invoked whenever the editor text changes (used by live Markdown split editor).
#[derive(Clone)]
pub struct TextChangedCallback(pub Rc<dyn Fn(String)>);

impl PartialEq for TextChangedCallback {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// Reusable bare declarative FerroText editor (`ferroui-edit::TextEditor`) suitable for embedding
/// inside split Markdown editors, message composers, or custom developer panes.
#[component(rerender)]
pub fn FerroTextSurface(
    doc_key: String,
    initial_code: String,
    language: String,
    theme: ThemePreset,
    #[prop(default = true)] show_line_numbers: bool,
    #[prop(default = false)] word_wrap: bool,
    #[prop(default = 13.0)] font_size: f64,
    #[prop(default = false)] read_only: bool,
    on_text_changed: Option<TextChangedCallback>,
) -> Element {
    let editor: Ref<TextEditor> = use_hook(|| {
        ferroui_edit::register_types();
        let ed = TextEditor::new();
        let mut opts = ed.options();
        opts.auto_indent_on_paste = true;
        ed.set_options(opts);
        ed
    });

    // Track last applied document key & config so we don't clobber user edits on rerender.
    let applied_key = use_hook(|| Rc::new(RefCell::new(String::new())));
    let applied_style = use_hook(|| {
        Rc::new(RefCell::new((
            String::new(),
            ThemePreset::TelegramCobalt,
            false,
            false,
            0u32,
            false,
        )))
    });
    let change_cb_slot = use_hook(|| Rc::new(RefCell::new(on_text_changed.clone())));
    *change_cb_slot.borrow_mut() = on_text_changed.clone();

    let wired_events = use_hook(|| Rc::new(RefCell::new(false)));
    if !*wired_events.borrow() {
        *wired_events.borrow_mut() = true;
        let ed_weak = editor.downgrade();
        let slot = change_cb_slot.clone();
        let _ = editor.add_handler_with(
            TextEditor::text_changed_event(),
            move |_, _| {
                if let (Some(ed), Some(cb)) = (ed_weak.upgrade(), slot.borrow().as_ref()) {
                    (cb.0)(ed.text());
                }
            },
            RoutingStrategies::BUBBLE,
            false,
        );
    }

    if *applied_key.borrow() != doc_key {
        *applied_key.borrow_mut() = doc_key.clone();
        editor.set_document(TextDocument::from_text(&initial_code));
        // Force style & grammar re-application after setting new document
        applied_style.borrow_mut().0.clear();
    }

    let style_sig = (
        language.clone(),
        theme,
        show_line_numbers,
        word_wrap,
        (font_size * 10.0) as u32,
        read_only,
    );
    if *applied_style.borrow() != style_sig {
        *applied_style.borrow_mut() = style_sig;
        configure_editor_theme_and_grammar(
            &editor,
            &language,
            theme,
            show_line_numbers,
            word_wrap,
            font_size,
            read_only,
        );
    }

    Element::Existing(editor.upcast())
}

/// Full-featured declarative **FerroText Code Workbench** component with language switcher,
/// line numbers/wrap/font controls, live line/character stats, and "Send Code to Chat" integration.
#[component(rerender)]
pub fn CodeWorkbenchView(
    doc_id: String,
    filename: String,
    initial_language: String,
    initial_code: String,
    theme: ThemePreset,
    on_send_to_chat: Option<CodeActionCallback>,
) -> Element {
    let p = theme.palette();

    let last_doc = use_signal(|| doc_id.clone());
    let active_lang = use_signal(|| normalize_language_id(&initial_language, &filename));
    let current_code = use_signal(|| initial_code.clone());
    let show_lines = use_signal(|| true);
    let word_wrap = use_signal(|| false);
    let font_size = use_signal(|| 13.5_f64);
    let sent_flash = use_signal(|| false);
    let panel_width = use_signal(|| 0_i32);

    if last_doc.get() != doc_id {
        last_doc.set(doc_id.clone());
        active_lang.set(normalize_language_id(&initial_language, &filename));
        current_code.set(initial_code.clone());
        sent_flash.set(false);
    }

    let is_narrow = panel_width.get() > 0 && panel_width.get() < 560;
    let lang_now = active_lang.get();
    let code_snapshot = current_code.get();
    let line_count = code_snapshot.lines().count().max(1);
    let char_count = code_snapshot.chars().count();

    let on_change = TextChangedCallback(Rc::new(move |updated: String| {
        current_code.set(updated);
        sent_flash.set(false);
    }));

    rsx! {
        Grid {
            row_definitions: [auto(), star(1.0), auto()],
            background: ThemePalette::color(p.code_bg),
            on_size_changed: move |args| {
                let w = args.new_size().width.floor() as i32;
                if w > 120 && (panel_width.get() - w).abs() >= 4 {
                    panel_width.set(w);
                }
            },

            // ── FerroText Fluent 2 Responsive Toolbar ────────────────────────────────────────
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
                                        text: "IDE",
                                        foreground: ThemePalette::color(p.accent_light),
                                        font_weight: FontWeight::Bold,
                                        font_size: 10.0,
                                    }
                                }
                                TextBlock {
                                    text: filename.clone(),
                                    foreground: ThemePalette::color(p.text_primary),
                                    font_weight: FontWeight::SemiBold,
                                    font_size: 13.0,
                                    vertical_alignment: VerticalAlignment::Center,
                                }
                            }
                        }

                        if let Some(cb) = on_send_to_chat.clone() {
                            Button {
                                Grid.column: 1,
                                class: "fg-accent",
                                margin: (8.0, 0.0, 0.0, 0.0),
                                min_height: 30.0,
                                padding: (12.0, 4.0),
                                font_size: 11.5,
                                font_weight: FontWeight::SemiBold,
                                on_click: {
                                    let fname = filename.clone();
                                    let lang = lang_now.clone();
                                    move |_| {
                                        (cb.0)(fname.clone(), lang.clone(), current_code.get());
                                        sent_flash.set(true);
                                    }
                                },
                                if sent_flash.get() { "✓ Sent" } else { "Send to Chat" }
                            }
                        }
                    }

                    // Row 2: Language controls + editor toggles (single clean row on 390px/430px mobile!)
                    WrapPanel {
                        orientation: Orientation::Horizontal,
                        vertical_alignment: VerticalAlignment::Center,
                        for lang_pair in &FEATURED_LANGUAGES[..5] {
                            Button {
                                key: lang_pair.0,
                                class: if lang_now == lang_pair.0 { "fg-pill-active" } else { "fg-ghost" },
                                min_height: 26.0,
                                padding: if is_narrow { (6.0, 2.0) } else { (8.0, 2.0) },
                                margin: (0.0, 0.0, if is_narrow { 3.0 } else { 4.0 }, 2.0),
                                font_size: 11.0,
                                on_click: move |_| active_lang.set(lang_pair.0.to_string()),
                                {
                                    if is_narrow {
                                        match lang_pair.0 {
                                            "typescript" => "TS",
                                            "javascript" => "JS",
                                            "python" => "Py",
                                            _ => lang_pair.1,
                                        }
                                    } else {
                                        lang_pair.1
                                    }
                                }
                            }
                        }
                        Border {
                            width: 1.0,
                            height: 15.0,
                            background: ThemePalette::color(p.divider),
                            margin: if is_narrow { (3.0, 0.0, 5.0, 2.0) } else { (4.0, 0.0, 8.0, 2.0) },
                            vertical_alignment: VerticalAlignment::Center,
                        }
                        Button {
                            class: if show_lines.get() { "fg-pill-active" } else { "fg-pill" },
                            min_height: 26.0,
                            padding: if is_narrow { (7.0, 2.0) } else { (8.0, 2.0) },
                            margin: (0.0, 0.0, 3.0, 2.0),
                            font_size: 11.0,
                            on_click: move |_| show_lines.update(|v| *v = !*v),
                            "Lines"
                        }
                        Button {
                            class: if word_wrap.get() { "fg-pill-active" } else { "fg-pill" },
                            min_height: 26.0,
                            padding: if is_narrow { (7.0, 2.0) } else { (8.0, 2.0) },
                            margin: (0.0, 0.0, 3.0, 2.0),
                            font_size: 11.0,
                            on_click: move |_| word_wrap.update(|v| *v = !*v),
                            "Wrap"
                        }
                        Button {
                            class: "fg-ghost",
                            min_height: 26.0,
                            padding: (5.0, 2.0),
                            margin: (0.0, 0.0, 2.0, 2.0),
                            font_size: 11.0,
                            on_click: move |_| font_size.update(|s| *s = (*s - 1.0).max(10.0)),
                            "A−"
                        }
                        Button {
                            class: "fg-ghost",
                            min_height: 26.0,
                            padding: (5.0, 2.0),
                            margin: (0.0, 0.0, 0.0, 2.0),
                            font_size: 11.0,
                            on_click: move |_| font_size.update(|s| *s = (*s + 1.0).min(22.0)),
                            "A+"
                        }
                    }
                }
            }

            // ── Native FerroText (ferroui-edit::TextEditor + TextMate) ──────────────────────
            Border {
                Grid.row: 1,
                background: ThemePalette::color(p.code_bg),
                FerroTextSurface {
                    doc_key: doc_id,
                    initial_code: initial_code,
                    language: lang_now.clone(),
                    theme: theme,
                    show_line_numbers: show_lines.get(),
                    word_wrap: word_wrap.get(),
                    font_size: font_size.get(),
                    read_only: false,
                    on_text_changed: Some(on_change),
                }
            }

            // ── FerroText Status Strip ───────────────────────────────────────────────────────
            Border {
                Grid.row: 2,
                background: ThemePalette::color(p.header_bg),
                border_brush: ThemePalette::color(p.divider),
                border_thickness: (0.0, 1.0, 0.0, 0.0),
                padding: (12.0, 5.0),
                Grid {
                    column_definitions: [star(1.0), auto()],
                    Border {
                        Grid.column: 0,
                        clip_to_bounds: true,
                        StackPanel {
                            orientation: Orientation::Horizontal,
                            spacing: 10.0,
                            TextBlock {
                                text: format!("TextMate · {}", lang_now.to_uppercase()),
                                foreground: ThemePalette::color(p.accent_light),
                                font_size: 10.5,
                                font_weight: FontWeight::SemiBold,
                            }
                            TextBlock {
                                text: format!("{line_count} lines · {char_count} chars"),
                                foreground: ThemePalette::color(p.text_secondary),
                                font_size: 10.5,
                            }
                        }
                    }
                    StackPanel {
                        Grid.column: 1,
                        orientation: Orientation::Horizontal,
                        spacing: 10.0,
                        margin: (10.0, 0.0, 0.0, 0.0),
                        TextBlock {
                            text: format!("UTF-8 · {}pt · Fold", font_size.get()),
                            foreground: ThemePalette::color(p.text_tertiary),
                            font_size: 10.5,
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
    fn normalizes_languages_and_extensions() {
        assert_eq!(normalize_language_id("rs", "main.rs"), "rust");
        assert_eq!(normalize_language_id("", "shader.wgsl"), "rust");
        assert_eq!(normalize_language_id("", "index.tsx"), "typescript");
        assert_eq!(normalize_language_id("C#", "App.cs"), "csharp");
        assert_eq!(normalize_language_id("md", "README.md"), "markdown");
    }
}
