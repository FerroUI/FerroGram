//! Reactive application state coordinator uniting:
//! - Live Telegram MTProto 2.0 session ([`TelegramService`])
//! - Offline Demo Mode showcase workspace (strictly behind the Settings `Demo Mode` switch, OFF by default)
//! - Responsive Mobile / Tablet / Desktop navigation & viewport state
//! - `FerroGramDockController` (for desktop multi-pane power mode) and WinUI 3 `FerroGramTheme`

use crate::telegram_service::{platform_copy_text, storage_get, storage_set, TelegramService};
use ferrogram_controls::{ComposerSubmit, MessageAction, OpenArtifactRequest};
use ferrogram_core::transport::HttpFetcher;
use ferrogram_core::{
    Attachment, BotApiClient, Chat, ChatId, ChatKind, ConnectionMode, DeliveryStatus, FolderId,
    Message, MessageId, SearchResult, TelegramWorkspace, TopicId, UserId,
};
use ferrogram_dock::{
    FerroGramDockController, WorkspacePreset, DOC_INITIAL_CODE, DOC_INITIAL_MARKDOWN,
    DOC_INITIAL_PDF, PANE_CHATS, PANE_CONTACTS, PANE_SEARCH, PANE_TELEMETRY, PANE_VOICE_STAGE,
};
use ferrogram_theme::{FerroGramTheme, ThemePreset};
use ferroui_base::ferro_thread_local;
use ferroui_controls::Application;
use ferroui_view::prelude::*;
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

const SETTINGS_STORAGE_KEY: &str = "ferrogram_settings_v1";
const DEFAULT_CODE_DOC_ID: &str = "code-progpu-boot";
const DEFAULT_PDF_DOC_ID: &str = "pdf-progpu-arch";
const DEFAULT_MD_DOC_ID: &str = "md-progpu-dispatch";

/// Stored code document opened in FerroText (dock tab or mobile detail view).
#[derive(Clone, Debug)]
pub struct OpenCodeDoc {
    pub id: String,
    pub filename: String,
    pub language: String,
    pub code: String,
}

/// Stored PDF document opened in the Pure-Rust PDF Viewer.
#[derive(Clone, Debug)]
pub struct OpenPdfDoc {
    pub id: String,
    pub title: String,
    pub filename: String,
    pub bytes: Rc<Vec<u8>>,
}

/// Stored Markdown article/note opened in Markdown Studio.
#[derive(Clone, Debug)]
pub struct OpenMarkdownDoc {
    pub id: String,
    pub title: String,
    pub markdown: String,
}

/// Responsive layout tier derived from actual window / browser canvas width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewportMode {
    /// Narrow phones & portrait tablets (`width < 760px`), e.g. iPhone 390×844.
    Mobile,
    /// Landscape phones & compact tablets (`760px <= width < 1140px`), e.g. iPhone 844×390.
    Tablet,
    /// Full desktop widescreen (`width >= 1140px`), e.g. 1440×900.
    Desktop,
}

impl ViewportMode {
    pub fn from_width(w: f64) -> Self {
        if w < 760.0 {
            Self::Mobile
        } else if w < 1140.0 {
            Self::Tablet
        } else {
            Self::Desktop
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Mobile => "mobile",
            Self::Tablet => "tablet",
            Self::Desktop => "desktop",
        }
    }
}

/// Primary WinUI 3 `NavigationView` destinations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavDestination {
    Chats,
    Contacts,
    Search,
    FerroText,
    PdfViewer,
    MarkdownStudio,
    VoiceStage,
    Telemetry,
    Settings,
}

impl NavDestination {
    pub fn tag(self) -> &'static str {
        match self {
            Self::Chats => "chats",
            Self::Contacts => "contacts",
            Self::Search => "search",
            Self::FerroText => "code",
            Self::PdfViewer => "pdf",
            Self::MarkdownStudio => "markdown",
            Self::VoiceStage => "voice",
            Self::Telemetry => "telemetry",
            Self::Settings => "settings",
        }
    }

    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag {
            "chats" => Some(Self::Chats),
            "contacts" => Some(Self::Contacts),
            "search" => Some(Self::Search),
            "code" | "ferrotext" => Some(Self::FerroText),
            "pdf" => Some(Self::PdfViewer),
            "markdown" | "md" => Some(Self::MarkdownStudio),
            "voice" => Some(Self::VoiceStage),
            "telemetry" => Some(Self::Telemetry),
            "settings" => Some(Self::Settings),
            _ => None,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Chats => "Chats",
            Self::Contacts => "Contacts",
            Self::Search => "Global Search",
            Self::FerroText => "FerroText IDE",
            Self::PdfViewer => "PDF Viewer",
            Self::MarkdownStudio => "Markdown Studio",
            Self::VoiceStage => "Voice Stage",
            Self::Telemetry => "Activity Telemetry",
            Self::Settings => "Settings",
        }
    }
}

/// Pushed full-screen detail view on Mobile (`width < 760px`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MobileDetail {
    None,
    Chat(ChatId),
    SharedFiles(ChatId),
    Code(String),
    Pdf(String),
    Markdown(String),
}

/// Modal dialog currently displayed over the workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModalKind {
    None,
    NewChat,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PersistedSettings {
    demo_mode: bool,
    theme: String,
    compact_density: bool,
    layout_preset: String,
}

/// Central shared state of a running FerroGram session.
pub struct AppState {
    pub workspace: RefCell<TelegramWorkspace>,
    pub telegram: Rc<TelegramService>,
    pub revision: Signal<u64>,
    /// Offline showcase mode — strictly OFF by default, toggled via Settings switch.
    pub demo_mode: Signal<bool>,
    /// When on the Real Telegram Login screen, allows opening Settings directly to flip Demo Mode or configure API keys.
    pub show_settings_on_login: Signal<bool>,
    pub theme_preset: Signal<ThemePreset>,
    pub compact_density: Signal<bool>,
    pub layout_preset: Signal<WorkspacePreset>,
    pub active_nav: Signal<NavDestination>,
    pub mobile_detail: Signal<MobileDetail>,
    pub tablet_show_inspector: Signal<bool>,
    pub viewport_width: Signal<f64>,
    pub viewport_height: Signal<f64>,
    pub active_modal: Signal<ModalKind>,
    pub toast: Signal<Option<String>>,
    toast_ttl: Cell<u8>,
    pub code_docs: RefCell<BTreeMap<String, OpenCodeDoc>>,
    pub pdf_docs: RefCell<BTreeMap<String, OpenPdfDoc>>,
    pub md_docs: RefCell<BTreeMap<String, OpenMarkdownDoc>>,
    pub active_code_id: Signal<String>,
    pub active_pdf_id: Signal<String>,
    pub active_md_id: Signal<String>,
    pub dock: RefCell<Option<Rc<FerroGramDockController>>>,
    pub renderer_label: RefCell<String>,
}

ferro_thread_local! {
    static HTTP_FETCHER: RefCell<Option<HttpFetcher>> = const { RefCell::new(None) };
    static INITIAL_THEME: RefCell<Option<ThemePreset>> = const { RefCell::new(None) };
    static INITIAL_PRESET: RefCell<Option<WorkspacePreset>> = const { RefCell::new(None) };
    static INITIAL_DEMO_MODE: RefCell<Option<bool>> = const { RefCell::new(None) };
    static INITIAL_VIEWPORT: RefCell<(f64, f64)> = const { RefCell::new((1440.0, 900.0)) };
    static RENDERER_TAG: RefCell<String> = const { RefCell::new(String::new()) };
    static ACTIVE_STATE: RefCell<Option<Rc<AppState>>> = const { RefCell::new(None) };
}

/// Registers a platform HTTP bridge (browser `fetch` or desktop HTTP) for optional Bot API calls.
pub fn set_http_fetcher(fetcher: HttpFetcher) {
    HTTP_FETCHER.with(|slot| *slot.borrow_mut() = Some(fetcher));
}

pub fn set_initial_theme(preset: ThemePreset) {
    INITIAL_THEME.with(|slot| *slot.borrow_mut() = Some(preset));
}

pub fn set_initial_preset(preset: WorkspacePreset) {
    INITIAL_PRESET.with(|slot| *slot.borrow_mut() = Some(preset));
}

/// Explicitly overrides initial Demo Mode (e.g. `?demo=1` in URL or `--demo` on desktop CLI).
pub fn set_initial_demo_mode(enabled: bool) {
    INITIAL_DEMO_MODE.with(|slot| *slot.borrow_mut() = Some(enabled));
}

/// Sets the initial viewport dimensions known before first layout pass (e.g. browser `innerWidth/Height`).
pub fn set_initial_viewport(width: f64, height: f64) {
    if width > 100.0 && height > 100.0 {
        INITIAL_VIEWPORT.with(|slot| *slot.borrow_mut() = (width, height));
    }
}

pub fn set_renderer_label(label: impl Into<String>) {
    RENDERER_TAG.with(|slot| *slot.borrow_mut() = label.into());
}

pub fn active_state() -> Option<Rc<AppState>> {
    ACTIVE_STATE.with(|slot| slot.borrow().clone())
}

fn index_workspace_attachments(
    ws: &TelegramWorkspace,
) -> (
    BTreeMap<String, OpenCodeDoc>,
    BTreeMap<String, OpenPdfDoc>,
    BTreeMap<String, OpenMarkdownDoc>,
) {
    let mut code_docs = BTreeMap::new();
    let mut pdf_docs = BTreeMap::new();
    let mut md_docs = BTreeMap::new();

    for chat in &ws.chats {
        for msg in &chat.messages {
            if let Some(att) = &msg.attachment {
                match att {
                    Attachment::CodeSnippet {
                        id,
                        filename,
                        language,
                        code,
                        ..
                    } => {
                        code_docs.insert(
                            id.clone(),
                            OpenCodeDoc {
                                id: id.clone(),
                                filename: filename.clone(),
                                language: language.clone(),
                                code: code.clone(),
                            },
                        );
                    }
                    Attachment::PdfDocument {
                        id,
                        title,
                        filename,
                        bytes,
                        ..
                    } => {
                        pdf_docs.insert(
                            id.clone(),
                            OpenPdfDoc {
                                id: id.clone(),
                                title: title.clone(),
                                filename: filename.clone(),
                                bytes: Rc::new(bytes.clone()),
                            },
                        );
                    }
                    Attachment::MarkdownArticle {
                        id,
                        title,
                        markdown,
                        ..
                    } => {
                        md_docs.insert(
                            id.clone(),
                            OpenMarkdownDoc {
                                id: id.clone(),
                                title: title.clone(),
                                markdown: markdown.clone(),
                            },
                        );
                    }
                    _ => {}
                }
            }
        }
    }
    (code_docs, pdf_docs, md_docs)
}

fn preset_from_name(name: &str) -> WorkspacePreset {
    match name.to_ascii_lowercase().as_str() {
        "ide" | "dev" | "dev ide" | "split ide" | "developeride" => WorkspacePreset::DeveloperIde,
        "docs" | "pdf" | "docs studio" | "documentstudio" => WorkspacePreset::DocumentStudio,
        "focus" | "focuschat" => WorkspacePreset::FocusChat,
        _ => WorkspacePreset::TelegramClassic,
    }
}

impl AppState {
    pub fn new() -> Rc<Self> {
        let saved = storage_get(SETTINGS_STORAGE_KEY)
            .and_then(|json| serde_json::from_str::<PersistedSettings>(&json).ok());

        // Demo mode is strictly OFF by default unless persisted ON or explicitly forced via ?demo=1 / --demo
        let demo_enabled = INITIAL_DEMO_MODE
            .with(|s| *s.borrow())
            .or_else(|| saved.as_ref().map(|p| p.demo_mode))
            .unwrap_or(false);

        let initial_theme = INITIAL_THEME
            .with(|s| *s.borrow())
            .or_else(|| saved.as_ref().and_then(|p| ThemePreset::from_name(&p.theme)))
            .unwrap_or(ThemePreset::TelegramCobalt);

        let initial_preset = INITIAL_PRESET
            .with(|s| *s.borrow())
            .or_else(|| saved.as_ref().map(|p| preset_from_name(&p.layout_preset)))
            .unwrap_or(WorkspacePreset::TelegramClassic);

        let initial_compact = saved.as_ref().map(|p| p.compact_density).unwrap_or(false);
        let (init_w, init_h) = INITIAL_VIEWPORT.with(|s| *s.borrow());

        let ws = if demo_enabled {
            TelegramWorkspace::new()
        } else {
            TelegramWorkspace::new_live_empty()
        };
        let (code_docs, pdf_docs, md_docs) = index_workspace_attachments(&ws);

        let renderer_tag = RENDERER_TAG.with(|s| {
            let v = s.borrow().clone();
            if v.is_empty() {
                "ProGPU".to_string()
            } else {
                v
            }
        });

        let telegram = TelegramService::new();

        let state = Rc::new(Self {
            workspace: RefCell::new(ws),
            telegram: telegram.clone(),
            revision: signal(1u64),
            demo_mode: signal(demo_enabled),
            show_settings_on_login: signal(false),
            theme_preset: signal(initial_theme),
            compact_density: signal(initial_compact),
            layout_preset: signal(initial_preset),
            active_nav: signal(NavDestination::Chats),
            mobile_detail: signal(MobileDetail::None),
            tablet_show_inspector: signal(false),
            viewport_width: signal(init_w),
            viewport_height: signal(init_h),
            active_modal: signal(ModalKind::None),
            toast: signal(None),
            toast_ttl: Cell::new(0),
            code_docs: RefCell::new(code_docs),
            pdf_docs: RefCell::new(pdf_docs),
            md_docs: RefCell::new(md_docs),
            active_code_id: signal(DEFAULT_CODE_DOC_ID.to_string()),
            active_pdf_id: signal(DEFAULT_PDF_DOC_ID.to_string()),
            active_md_id: signal(DEFAULT_MD_DOC_ID.to_string()),
            dock: RefCell::new(None),
            renderer_label: RefCell::new(renderer_tag),
        });
        telegram.attach_app(&state);
        ACTIVE_STATE.with(|slot| *slot.borrow_mut() = Some(state.clone()));

        // Start MTProto 2.0 connection immediately on startup if a platform socket bridge is registered
        telegram.connect_if_needed();

        state
    }

    pub fn viewport_mode(&self) -> ViewportMode {
        ViewportMode::from_width(self.viewport_width.get())
    }

    pub fn is_workspace_unlocked(&self) -> bool {
        self.demo_mode.get()
            || self.telegram.is_authorized()
            || matches!(
                self.workspace.borrow().connection_mode,
                ConnectionMode::TelegramBotApi { connected: true, .. }
            )
    }

    pub fn update_viewport(&self, width: f64, height: f64) {
        if width < 100.0 || height < 100.0 {
            return;
        }
        let prev_w = self.viewport_width.get();
        let prev_h = self.viewport_height.get();
        if (prev_w - width).abs() >= 2.0 || (prev_h - height).abs() >= 2.0 {
            self.viewport_width.set(width);
            self.viewport_height.set(height);
        }
    }

    pub fn persist_settings(&self) {
        let settings = PersistedSettings {
            demo_mode: self.demo_mode.get(),
            theme: self.theme_preset.get().short_name().to_string(),
            compact_density: self.compact_density.get(),
            layout_preset: self.layout_preset.get().short_label().to_string(),
        };
        if let Ok(json) = serde_json::to_string(&settings) {
            storage_set(SETTINGS_STORAGE_KEY, &json);
        }
    }

    pub fn bump(&self) {
        self.revision.update(|r| *r += 1);
    }

    pub fn notify(&self, message: impl Into<String>) {
        self.toast.set(Some(message.into()));
        self.toast_ttl.set(7);
    }

    pub fn clear_toast(&self) {
        self.toast.set(None);
        self.toast_ttl.set(0);
    }

    /// Called once per second by the app timer to auto-dismiss transient toasts.
    pub fn tick_toast_1s(&self) {
        let ttl = self.toast_ttl.get();
        if ttl > 1 {
            self.toast_ttl.set(ttl - 1);
        } else if ttl == 1 {
            self.toast_ttl.set(0);
            self.toast.set(None);
        }
    }

    /// Re-indexes any newly added attachments in `chat_id` (e.g. from `@FerroBot` slash commands).
    fn index_chat_attachments(&self, chat_id: ChatId) {
        let ws = self.workspace.borrow();
        let Some(chat) = ws.chat(chat_id) else {
            return;
        };
        for msg in &chat.messages {
            if let Some(att) = &msg.attachment {
                match att {
                    Attachment::CodeSnippet {
                        id,
                        filename,
                        language,
                        code,
                        ..
                    } => {
                        let mut map = self.code_docs.borrow_mut();
                        if !map.contains_key(id) {
                            map.insert(
                                id.clone(),
                                OpenCodeDoc {
                                    id: id.clone(),
                                    filename: filename.clone(),
                                    language: language.clone(),
                                    code: code.clone(),
                                },
                            );
                        }
                    }
                    Attachment::PdfDocument {
                        id,
                        title,
                        filename,
                        bytes,
                        ..
                    } => {
                        let mut map = self.pdf_docs.borrow_mut();
                        if !map.contains_key(id) {
                            map.insert(
                                id.clone(),
                                OpenPdfDoc {
                                    id: id.clone(),
                                    title: title.clone(),
                                    filename: filename.clone(),
                                    bytes: Rc::new(bytes.clone()),
                                },
                            );
                        }
                    }
                    Attachment::MarkdownArticle {
                        id,
                        title,
                        markdown,
                        ..
                    } => {
                        let mut map = self.md_docs.borrow_mut();
                        if !map.contains_key(id) {
                            map.insert(
                                id.clone(),
                                OpenMarkdownDoc {
                                    id: id.clone(),
                                    title: title.clone(),
                                    markdown: markdown.clone(),
                                },
                            );
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// Selects a specific open Code/PDF/Markdown document (used by Mobile/Tablet studio switchers).
    pub fn select_code_doc(&self, id: String) {
        self.active_code_id.set(id);
        self.bump();
    }

    pub fn select_pdf_doc(&self, id: String) {
        self.active_pdf_id.set(id);
        self.bump();
    }

    pub fn select_md_doc(&self, id: String) {
        self.active_md_id.set(id);
        self.bump();
    }

    /// Copies real extracted PDF page text to the clipboard and notifies the user.
    pub fn handle_pdf_extract(&self, text: String, page_num: usize) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            self.notify(format!("No selectable text on page {page_num}"));
        } else {
            platform_copy_text(trimmed);
            self.notify(format!(
                "Copied page {page_num} text ({} chars)",
                trimmed.chars().count()
            ));
        }
    }

    /// Persists per-chat unsent composer draft text cleanly without disrupting live typing.
    pub fn set_chat_draft(&self, chat_id: ChatId, draft: String) {
        let changed_emptiness = {
            let mut ws = self.workspace.borrow_mut();
            let was_empty = ws.chat(chat_id).map(|c| c.draft.is_empty()).unwrap_or(true);
            let now_empty = draft.is_empty();
            ws.set_draft(chat_id, draft);
            was_empty != now_empty
        };
        if changed_emptiness {
            self.bump();
        }
    }

    /// Returns merged local workspace search results + cached live Telegram cloud search hits.
    pub fn search_merged(&self, query: &str) -> Vec<SearchResult> {
        let mut results = self.workspace.borrow().search_all(query);
        if !self.demo_mode.get() && self.telegram.is_authorized() && query.trim().len() >= 2 {
            let mut seen: HashSet<(ChatId, MessageId)> =
                results.iter().map(|r| (r.chat_id, r.message_id)).collect();
            for hit in self.telegram.live_search_results() {
                if seen.insert((hit.chat_id, hit.message_id)) {
                    results.push(hit);
                }
            }
        }
        results
    }

    /// Toggles Demo Mode strictly via the Settings switch (or test helper).
    /// When enabled, loads the full offline showcase workspace (`TelegramWorkspace::new()`);
    /// when disabled, returns to the live Telegram workspace (or Login screen if signed out).
    pub fn set_demo_mode(&self, enabled: bool) {
        if self.demo_mode.get() == enabled {
            return;
        }
        self.demo_mode.set(enabled);
        self.show_settings_on_login.set(false);
        self.mobile_detail.set(MobileDetail::None);

        if enabled {
            let ws = TelegramWorkspace::new();
            let (code_docs, pdf_docs, md_docs) = index_workspace_attachments(&ws);
            *self.workspace.borrow_mut() = ws;
            *self.code_docs.borrow_mut() = code_docs;
            *self.pdf_docs.borrow_mut() = pdf_docs;
            *self.md_docs.borrow_mut() = md_docs;
            self.active_code_id.set(DEFAULT_CODE_DOC_ID.to_string());
            self.active_pdf_id.set(DEFAULT_PDF_DOC_ID.to_string());
            self.active_md_id.set(DEFAULT_MD_DOC_ID.to_string());
            if let Some(dock) = self.dock.borrow().as_ref() {
                dock.apply_preset(self.layout_preset.get());
            }
            self.notify("Demo Mode ON — showcasing offline workspace");
        } else {
            self.active_nav.set(NavDestination::Chats);
            let ws = TelegramWorkspace::new_live_empty();
            *self.workspace.borrow_mut() = ws;
            self.code_docs.borrow_mut().clear();
            self.pdf_docs.borrow_mut().clear();
            self.md_docs.borrow_mut().clear();
            if self.telegram.is_authorized() {
                self.telegram.sync_full_workspace();
                self.notify("Demo Mode OFF — syncing live Telegram");
            } else {
                self.notify("Demo Mode OFF — sign in to real Telegram");
            }
        }
        self.persist_settings();
        self.bump();
    }

    /// Navigates to a top-level `NavigationView` destination across Desktop, Tablet, and Mobile.
    pub fn navigate(&self, dest: NavDestination) {
        self.active_nav.set(dest);
        self.mobile_detail.set(MobileDetail::None);

        // On Desktop wide mode, map tool destinations onto FerroDock tabs when leaving Settings
        if self.viewport_mode() == ViewportMode::Desktop {
            if let Some(dock) = self.dock.borrow().as_ref() {
                match dest {
                    NavDestination::Chats => dock.focus_tool(PANE_CHATS),
                    NavDestination::Contacts => dock.focus_tool(PANE_CONTACTS),
                    NavDestination::Search => dock.focus_tool(PANE_SEARCH),
                    NavDestination::FerroText => {
                        let key = self.active_code_id.get();
                        let pane_id = if self.code_docs.borrow().contains_key(&key) {
                            format!("code:{key}")
                        } else {
                            DOC_INITIAL_CODE.to_string()
                        };
                        dock.open_or_focus_document(&pane_id, "FerroText IDE");
                    }
                    NavDestination::PdfViewer => {
                        let key = self.active_pdf_id.get();
                        let pane_id = if self.pdf_docs.borrow().contains_key(&key) {
                            format!("pdf:{key}")
                        } else {
                            DOC_INITIAL_PDF.to_string()
                        };
                        dock.open_or_focus_document(&pane_id, "PDF Viewer");
                    }
                    NavDestination::MarkdownStudio => {
                        let key = self.active_md_id.get();
                        let pane_id = if self.md_docs.borrow().contains_key(&key) {
                            format!("md:{key}")
                        } else {
                            DOC_INITIAL_MARKDOWN.to_string()
                        };
                        dock.open_or_focus_document(&pane_id, "Markdown Studio");
                    }
                    NavDestination::VoiceStage => dock.focus_tool(PANE_VOICE_STAGE),
                    NavDestination::Telemetry => dock.focus_tool(PANE_TELEMETRY),
                    NavDestination::Settings => {}
                }
            }
        }
        self.bump();
    }

    /// Pops one level back on mobile detail stack or returns from Settings.
    pub fn navigate_back(&self) {
        if !self.is_workspace_unlocked() && self.show_settings_on_login.get() {
            self.show_settings_on_login.set(false);
            self.bump();
            return;
        }
        match self.mobile_detail.get() {
            MobileDetail::SharedFiles(_)
            | MobileDetail::Code(_)
            | MobileDetail::Pdf(_)
            | MobileDetail::Markdown(_) => {
                if self.active_nav.get() == NavDestination::Chats {
                    let active_cid = self.workspace.borrow().active_chat_id;
                    if matches!(self.mobile_detail.get(), MobileDetail::SharedFiles(_)) {
                        self.mobile_detail.set(MobileDetail::Chat(active_cid));
                    } else {
                        self.mobile_detail.set(MobileDetail::None);
                    }
                } else {
                    self.mobile_detail.set(MobileDetail::None);
                }
            }
            MobileDetail::Chat(_) => {
                self.mobile_detail.set(MobileDetail::None);
            }
            MobileDetail::None => {
                if self.active_nav.get() != NavDestination::Chats {
                    self.active_nav.set(NavDestination::Chats);
                }
            }
        }
        self.bump();
    }

    /// Switches the WinUI 3 custom theme preset dynamically across the whole app.
    pub fn set_theme(&self, preset: ThemePreset) {
        self.theme_preset.set(preset);
        let compact = self.compact_density.get();
        if let Some(app) = Application::current() {
            FerroGramTheme::apply(&app, preset, compact);
        }
        self.workspace.borrow_mut().push_event(
            "WinUI 3",
            "Theme",
            format!("Switched palette to {}", preset.label()),
            2,
            "OK",
        );
        self.persist_settings();
        self.notify(format!("Theme: {}", preset.label()));
        self.bump();
    }

    /// Sets WinUI 3 Normal vs Compact density explicitly.
    pub fn set_compact_density(&self, compact: bool) {
        if self.compact_density.get() == compact {
            return;
        }
        self.compact_density.set(compact);
        let preset = self.theme_preset.get();
        if let Some(app) = Application::current() {
            FerroGramTheme::apply(&app, preset, compact);
        }
        self.persist_settings();
        self.notify(if compact {
            "Density: WinUI 3 Compact"
        } else {
            "Density: WinUI 3 Normal"
        });
        self.bump();
    }

    /// Toggles between WinUI 3 Normal and Compact density modes.
    pub fn toggle_density(&self) {
        self.set_compact_density(!self.compact_density.get());
    }

    /// Applies one of the 4 FerroDock workspace presets (used on Desktop wide mode).
    pub fn set_layout_preset(&self, preset: WorkspacePreset) {
        self.layout_preset.set(preset);
        if let Some(dock) = self.dock.borrow().as_ref() {
            dock.apply_preset(preset);
        }
        self.workspace.borrow_mut().push_event(
            "FerroDock",
            "Layout",
            format!("Switched workspace to {}", preset.label()),
            4,
            "OK",
        );
        self.persist_settings();
        self.notify(format!("Layout: {}", preset.label()));
        self.bump();
    }

    /// Selects a chat folder in the Chats list.
    pub fn select_folder(&self, folder_id: FolderId) {
        self.workspace.borrow_mut().active_folder_id = folder_id;
        self.bump();
    }

    /// Selects a chat (and optional forum topic), pushes detail view on Mobile, opens dock tab on Desktop,
    /// and fetches real Telegram history when connected live!
    pub fn open_chat(&self, chat_id: ChatId, topic_id: Option<TopicId>) {
        let title = {
            let mut ws = self.workspace.borrow_mut();
            ws.select_chat(chat_id, topic_id);
            ws.chat(chat_id)
                .map(|c| c.title.clone())
                .unwrap_or_else(|| format!("Chat {}", chat_id.0))
        };
        if self.active_nav.get() == NavDestination::Settings
            || self.active_nav.get() == NavDestination::Contacts
            || self.active_nav.get() == NavDestination::Search
        {
            self.active_nav.set(NavDestination::Chats);
        }
        if self.viewport_mode() == ViewportMode::Mobile {
            self.mobile_detail.set(MobileDetail::Chat(chat_id));
        } else if let Some(dock) = self.dock.borrow().as_ref() {
            dock.open_or_focus_document(&format!("chat:{}", chat_id.0), &title);
        }
        // Fetch live Telegram message history if signed into real Telegram
        if !self.demo_mode.get() && self.telegram.is_authorized() {
            self.telegram.load_chat_history(chat_id);
        }
        self.bump();
    }

    /// Opens or creates a direct chat with a contact from the Contacts TreeDataGrid.
    pub fn open_contact(&self, user_id: UserId) {
        let chat_id = self.workspace.borrow_mut().open_or_create_direct_chat(user_id);
        self.open_chat(chat_id, None);
    }

    /// Opens a Code Snippet (FerroText), PDF Document (PDF Viewer), or Markdown Article (Markdown Studio).
    /// If the attachment is a real Telegram cloud document not yet downloaded, initiates live `upload.getFile`!
    pub fn open_artifact(&self, req: OpenArtifactRequest) {
        match req {
            OpenArtifactRequest::Code {
                id,
                filename,
                language,
                code,
            } => {
                if !self.demo_mode.get()
                    && code.starts_with("// Tap 'Open in FerroText' to download")
                    && self.telegram.download_document(&id)
                {
                    return;
                }
                let tab_title = format!("FerroText: {filename}");
                let pane_id = format!("code:{id}");
                self.active_code_id.set(id.clone());
                self.code_docs.borrow_mut().insert(
                    id.clone(),
                    OpenCodeDoc {
                        id: id.clone(),
                        filename,
                        language,
                        code,
                    },
                );
                match self.viewport_mode() {
                    ViewportMode::Mobile => self.mobile_detail.set(MobileDetail::Code(id)),
                    ViewportMode::Tablet => self.active_nav.set(NavDestination::FerroText),
                    ViewportMode::Desktop => {
                        if self.active_nav.get() == NavDestination::Settings {
                            self.active_nav.set(NavDestination::Chats);
                        }
                        if let Some(dock) = self.dock.borrow().as_ref() {
                            dock.open_or_focus_document(&pane_id, &tab_title);
                        }
                    }
                }
                self.notify(format!("Opened {tab_title}"));
            }
            OpenArtifactRequest::Pdf {
                id,
                title,
                filename,
                bytes,
            } => {
                if !self.demo_mode.get() && bytes.is_empty() && self.telegram.download_document(&id) {
                    return;
                }
                let tab_title = format!("PDF: {title}");
                let pane_id = format!("pdf:{id}");
                self.active_pdf_id.set(id.clone());
                self.pdf_docs.borrow_mut().insert(
                    id.clone(),
                    OpenPdfDoc {
                        id: id.clone(),
                        title,
                        filename,
                        bytes,
                    },
                );
                match self.viewport_mode() {
                    ViewportMode::Mobile => self.mobile_detail.set(MobileDetail::Pdf(id)),
                    ViewportMode::Tablet => self.active_nav.set(NavDestination::PdfViewer),
                    ViewportMode::Desktop => {
                        if self.active_nav.get() == NavDestination::Settings {
                            self.active_nav.set(NavDestination::Chats);
                        }
                        if let Some(dock) = self.dock.borrow().as_ref() {
                            dock.open_or_focus_document(&pane_id, &tab_title);
                        }
                    }
                }
                self.notify(format!("Opened {tab_title}"));
            }
            OpenArtifactRequest::Markdown {
                id,
                title,
                markdown,
            } => {
                if !self.demo_mode.get()
                    && markdown.is_empty()
                    && self.telegram.download_document(&id)
                {
                    return;
                }
                let tab_title = format!("MD: {title}");
                let pane_id = format!("md:{id}");
                self.active_md_id.set(id.clone());
                self.md_docs.borrow_mut().insert(
                    id.clone(),
                    OpenMarkdownDoc {
                        id: id.clone(),
                        title,
                        markdown,
                    },
                );
                match self.viewport_mode() {
                    ViewportMode::Mobile => self.mobile_detail.set(MobileDetail::Markdown(id)),
                    ViewportMode::Tablet => self.active_nav.set(NavDestination::MarkdownStudio),
                    ViewportMode::Desktop => {
                        if self.active_nav.get() == NavDestination::Settings {
                            self.active_nav.set(NavDestination::Chats);
                        }
                        if let Some(dock) = self.dock.borrow().as_ref() {
                            dock.open_or_focus_document(&pane_id, &tab_title);
                        }
                    }
                }
                self.notify(format!("Opened {tab_title}"));
            }
        }
        self.bump();
    }

    /// Handles all message-level actions (copy, react, pin, forward, delete, poll vote, bot callback).
    pub fn handle_message_action(&self, chat_id: ChatId, action: MessageAction) {
        let live_tg = !self.demo_mode.get() && self.telegram.is_authorized();
        let mut ws = self.workspace.borrow_mut();
        match action {
            MessageAction::CopyText(text) => {
                drop(ws);
                platform_copy_text(&text);
                self.notify("Copied message to clipboard");
                return;
            }
            MessageAction::TogglePin(mid) => {
                let pinned = ws.toggle_pin_message(chat_id, mid);
                drop(ws);
                if live_tg {
                    self.telegram.toggle_pin_message(chat_id, mid, !pinned);
                }
                self.notify(if pinned {
                    "Pinned message"
                } else {
                    "Unpinned message"
                });
            }
            MessageAction::ForwardToSaved(mid) => {
                let saved_id = ws
                    .chats
                    .iter()
                    .find(|c| matches!(c.kind, ChatKind::SavedMessages))
                    .map(|c| c.id)
                    .unwrap_or(ChatId(1005));
                let _ = ws.forward_message(chat_id, mid, saved_id);
                drop(ws);
                if live_tg {
                    self.telegram.forward_to_saved(chat_id, mid);
                }
                self.notify("Forwarded to Saved Messages");
            }
            MessageAction::Delete(mid) => {
                ws.delete_message(chat_id, mid);
                drop(ws);
                if live_tg {
                    self.telegram.delete_message(mid);
                }
                self.notify("Deleted message");
            }
            MessageAction::ToggleReaction(mid, emoji) => {
                ws.toggle_reaction(chat_id, mid, &emoji);
                drop(ws);
                if live_tg {
                    self.telegram.send_reaction(chat_id, mid, Some(&emoji));
                }
            }
            MessageAction::VotePoll(mid, idx) => {
                ws.vote_poll(chat_id, mid, idx);
                drop(ws);
                if live_tg {
                    self.telegram.send_poll_vote(chat_id, mid, idx);
                }
            }
            MessageAction::BotCallback(data) => {
                ws.handle_bot_command(chat_id, &data);
                drop(ws);
                self.index_chat_attachments(chat_id);
            }
            MessageAction::Reply(_) | MessageAction::StartEdit(_, _) => {}
        }
        self.bump();
    }

    /// Handles sending or editing a message from the composer (dispatches live via MTProto 2.0 or Bot API).
    pub fn handle_composer_submit(self: &Rc<Self>, chat_id: ChatId, submit: ComposerSubmit) {
        let live_tg = !self.demo_mode.get() && self.telegram.is_authorized();
        match submit {
            ComposerSubmit::Send {
                text,
                reply_to,
                attachment,
                scheduled,
            } => {
                if let Some(att) = &attachment {
                    match att {
                        Attachment::CodeSnippet { id, filename, language, code, .. } => {
                            self.code_docs.borrow_mut().insert(
                                id.clone(),
                                OpenCodeDoc {
                                    id: id.clone(),
                                    filename: filename.clone(),
                                    language: language.clone(),
                                    code: code.clone(),
                                },
                            );
                        }
                        Attachment::PdfDocument { id, title, filename, bytes, .. } => {
                            self.pdf_docs.borrow_mut().insert(
                                id.clone(),
                                OpenPdfDoc {
                                    id: id.clone(),
                                    title: title.clone(),
                                    filename: filename.clone(),
                                    bytes: Rc::new(bytes.clone()),
                                },
                            );
                        }
                        Attachment::MarkdownArticle { id, title, markdown, .. } => {
                            self.md_docs.borrow_mut().insert(
                                id.clone(),
                                OpenMarkdownDoc {
                                    id: id.clone(),
                                    title: title.clone(),
                                    markdown: markdown.clone(),
                                },
                            );
                        }
                        _ => {}
                    }
                }
                let mirror_text = text.clone();
                let reply_to_id = reply_to.as_ref().map(|r| r.message_id);
                let local_mid = self.workspace.borrow_mut().send_message(
                    chat_id,
                    text,
                    reply_to,
                    attachment,
                    scheduled,
                );
                // Index any attachment auto-generated by @FerroBot slash commands (/code, /pdf)
                self.index_chat_attachments(chat_id);
                self.bump();

                if live_tg && !mirror_text.trim().is_empty() {
                    if let Some(mid) = local_mid {
                        self.telegram
                            .send_text_message(chat_id, mid, &mirror_text, reply_to_id);
                    }
                    return;
                }

                // Optional Bot API HTTP mirroring if signed in via Bot API HTTP
                let live_cfg = match &self.workspace.borrow().connection_mode {
                    ConnectionMode::TelegramBotApi {
                        bot_token,
                        api_base,
                        default_chat_id,
                        connected: true,
                        ..
                    } if !bot_token.is_empty() && !default_chat_id.is_empty() => {
                        Some((api_base.clone(), bot_token.clone(), default_chat_id.clone()))
                    }
                    _ => None,
                };
                if let Some((base, token, target_id)) = live_cfg {
                    if !mirror_text.trim().is_empty() {
                        let client = BotApiClient::new(base, token);
                        let req = client.send_message_request(target_id, mirror_text);
                        let this = self.clone();
                        HTTP_FETCHER.with(|slot| {
                            if let Some(fetch) = slot.borrow().as_ref() {
                                (fetch)(
                                    req,
                                    Box::new(move |res| {
                                        match res {
                                            Ok(resp) if resp.status < 300 => {
                                                this.workspace.borrow_mut().push_event(
                                                    "BotAPI",
                                                    "Send",
                                                    "Delivered live message via api.telegram.org",
                                                    65,
                                                    "LIVE",
                                                );
                                            }
                                            Ok(resp) => {
                                                this.notify(format!(
                                                    "Bot API HTTP {}: check token/chat_id",
                                                    resp.status
                                                ));
                                            }
                                            Err(err) => {
                                                this.notify(format!("Bot API network error: {err}"));
                                            }
                                        }
                                        this.bump();
                                    }),
                                );
                            }
                        });
                    }
                }
            }
            ComposerSubmit::Edit {
                message_id,
                new_text,
            } => {
                let edit_copy = new_text.clone();
                self.workspace
                    .borrow_mut()
                    .edit_message(chat_id, message_id, new_text);
                if live_tg {
                    self.telegram.edit_message(chat_id, message_id, &edit_copy);
                }
                self.notify("Message edited");
                self.bump();
            }
        }
    }

    /// Sends code edited inside FerroText straight into the currently active Telegram chat.
    pub fn send_code_from_workbench(&self, filename: String, language: String, code: String) {
        let active_chat = self.workspace.borrow().active_chat_id;
        let id = format!("code-wb-{}", self.revision.get());
        self.code_docs.borrow_mut().insert(
            id.clone(),
            OpenCodeDoc {
                id: id.clone(),
                filename: filename.clone(),
                language: language.clone(),
                code: code.clone(),
            },
        );
        let msg_text = format!("Shared `{filename}` from **FerroText** (`{language}`):\n```{language}\n{code}\n```");
        let mid = self.workspace.borrow_mut().send_message(
            active_chat,
            format!("Shared `{filename}` from **FerroText** (`{language}`):"),
            None,
            Some(Attachment::CodeSnippet {
                id,
                filename: filename.clone(),
                language,
                code,
                description: "Edited in FerroText Code Workbench".to_string(),
            }),
            None,
        );
        if !self.demo_mode.get() && self.telegram.is_authorized() {
            if let Some(mid) = mid {
                self.telegram
                    .send_text_message(active_chat, mid, &msg_text, None);
            }
        }
        self.notify(format!("Sent {filename} to active chat"));
        self.bump();
    }

    /// Posts Markdown authored in Markdown Studio straight into the currently active Telegram chat.
    pub fn publish_markdown_from_studio(&self, title: String, markdown: String) {
        let active_chat = self.workspace.borrow().active_chat_id;
        let id = format!("md-wb-{}", self.revision.get());
        let plain_copy = format!("{title}\n\n{markdown}");
        self.md_docs.borrow_mut().insert(
            id.clone(),
            OpenMarkdownDoc {
                id: id.clone(),
                title: title.clone(),
                markdown: markdown.clone(),
            },
        );
        let mid = self.workspace.borrow_mut().send_message(
            active_chat,
            format!("Published **Markdown Studio** note: *{title}*"),
            None,
            Some(Attachment::MarkdownArticle {
                id,
                title: title.clone(),
                subtitle: "Authored live in FerroGram Markdown Studio".to_string(),
                author: self.workspace.borrow().current_user.full_name(),
                read_minutes: 2,
                markdown,
            }),
            None,
        );
        if !self.demo_mode.get() && self.telegram.is_authorized() {
            if let Some(mid) = mid {
                self.telegram
                    .send_text_message(active_chat, mid, &plain_copy, None);
            }
        }
        self.notify(format!("Posted \"{title}\" to active chat"));
        self.bump();
    }

    /// Handles chat header quick toggles (back / pin / mute / archive / call / info).
    pub fn handle_chat_toggle(&self, chat_id: ChatId, action: &'static str) {
        let live_tg = !self.demo_mode.get() && self.telegram.is_authorized();
        match action {
            "back" => {
                self.navigate_back();
                return;
            }
            "pin" => {
                let is_pinned = {
                    let mut ws = self.workspace.borrow_mut();
                    ws.toggle_pin_chat(chat_id);
                    ws.chat(chat_id).map(|c| c.is_pinned).unwrap_or(false)
                };
                if live_tg {
                    self.telegram.toggle_pin_chat(chat_id, is_pinned);
                }
                self.notify(if is_pinned { "Pinned chat" } else { "Unpinned chat" });
            }
            "mute" => {
                let is_muted = {
                    let mut ws = self.workspace.borrow_mut();
                    ws.toggle_mute_chat(chat_id);
                    ws.chat(chat_id).map(|c| c.is_muted).unwrap_or(false)
                };
                if live_tg {
                    self.telegram.toggle_mute_chat(chat_id, is_muted);
                }
                self.notify(if is_muted { "Muted notifications" } else { "Unmuted notifications" });
            }
            "archive" => {
                let is_archived = {
                    let mut ws = self.workspace.borrow_mut();
                    ws.toggle_archive_chat(chat_id);
                    ws.chat(chat_id).map(|c| c.is_archived).unwrap_or(false)
                };
                if live_tg {
                    self.telegram.toggle_archive_chat(chat_id, is_archived);
                }
                self.notify(if is_archived { "Archived chat" } else { "Unarchived chat" });
            }
            "info" => match self.viewport_mode() {
                ViewportMode::Mobile => {
                    self.mobile_detail.set(MobileDetail::SharedFiles(chat_id));
                }
                ViewportMode::Tablet => {
                    self.tablet_show_inspector.update(|v| *v = !*v);
                }
                ViewportMode::Desktop => {
                    if let Some(dock) = self.dock.borrow().as_ref() {
                        dock.focus_tool(ferrogram_dock::PANE_SHARED_FILES);
                    }
                }
            },
            "call" => {
                {
                    let mut ws = self.workspace.borrow_mut();
                    let title = ws
                        .chat(chat_id)
                        .map(|c| format!("{} · Voice Stage", c.title))
                        .unwrap_or_else(|| "Voice Stage".to_string());
                    ws.voice_call.active = true;
                    ws.voice_call.chat_id = chat_id;
                    ws.voice_call.title = title;
                }
                if self.viewport_mode() == ViewportMode::Desktop {
                    if let Some(dock) = self.dock.borrow().as_ref() {
                        dock.focus_tool(PANE_VOICE_STAGE);
                    }
                } else {
                    self.active_nav.set(NavDestination::VoiceStage);
                    self.mobile_detail.set(MobileDetail::None);
                }
                self.notify("Joined Voice Stage");
            }
            _ => {}
        }
        self.bump();
    }

    /// Handles Voice Stage panel controls and keeps the local speaker card synchronized in real time.
    pub fn handle_voice_control(&self, action: &'static str) {
        let mut toast_msg: Option<&'static str> = None;
        {
            let mut ws = self.workspace.borrow_mut();
            let my_id = ws.current_user.id;
            match action {
                "mute" => {
                    ws.voice_call.self_muted = !ws.voice_call.self_muted;
                    let muted = ws.voice_call.self_muted;
                    let active = ws.voice_call.active;
                    let deaf = ws.voice_call.self_deafened;
                    if let Some(me) = ws
                        .voice_call
                        .participants
                        .iter_mut()
                        .find(|pt| pt.user_id == my_id || pt.name.contains("(You)"))
                    {
                        me.is_muted = muted;
                        me.is_speaking = active && !muted && !deaf;
                    }
                    toast_msg = Some(if muted { "Microphone muted" } else { "Microphone live" });
                }
                "deafen" => {
                    ws.voice_call.self_deafened = !ws.voice_call.self_deafened;
                    let deaf = ws.voice_call.self_deafened;
                    if deaf {
                        ws.voice_call.self_muted = true;
                    }
                    let muted = ws.voice_call.self_muted;
                    let active = ws.voice_call.active;
                    if let Some(me) = ws
                        .voice_call
                        .participants
                        .iter_mut()
                        .find(|pt| pt.user_id == my_id || pt.name.contains("(You)"))
                    {
                        me.is_muted = muted;
                        me.is_speaking = active && !muted && !deaf;
                    }
                    toast_msg = Some(if deaf { "Audio deafened" } else { "Audio active" });
                }
                "hand" => {
                    if let Some(me) = ws
                        .voice_call
                        .participants
                        .iter_mut()
                        .find(|pt| pt.user_id == my_id || pt.name.contains("(You)"))
                    {
                        me.hand_raised = !me.hand_raised;
                        toast_msg = Some(if me.hand_raised {
                            "Raised hand on Voice Stage"
                        } else {
                            "Lowered hand"
                        });
                    }
                }
                "screen" => {
                    ws.voice_call.screen_sharing = !ws.voice_call.screen_sharing;
                    toast_msg = Some(if ws.voice_call.screen_sharing {
                        "Screen sharing started"
                    } else {
                        "Screen sharing stopped"
                    });
                }
                "toggle_join" => {
                    ws.voice_call.active = !ws.voice_call.active;
                    let active = ws.voice_call.active;
                    let muted = ws.voice_call.self_muted;
                    let deaf = ws.voice_call.self_deafened;
                    if let Some(me) = ws
                        .voice_call
                        .participants
                        .iter_mut()
                        .find(|pt| pt.user_id == my_id || pt.name.contains("(You)"))
                    {
                        me.is_speaking = active && !muted && !deaf;
                    }
                    toast_msg = Some(if active {
                        "Joined Voice Stage"
                    } else {
                        "Left Voice Stage"
                    });
                }
                _ => {}
            }
        }
        if let Some(msg) = toast_msg {
            self.notify(msg);
        }
        self.bump();
    }

    /// Connects live to Telegram Bot API (`getMe`) through the registered platform HTTP bridge.
    pub fn connect_bot_api(
        self: &Rc<Self>,
        api_base: String,
        token: String,
        default_chat_id: String,
    ) {
        let trimmed_token = token.trim().to_string();
        if trimmed_token.is_empty() || !trimmed_token.contains(':') {
            self.notify("Enter a valid @BotFather token (e.g. 123456789:AAH...).");
            return;
        }
        let client = BotApiClient::new(api_base.clone(), trimmed_token.clone());
        let req = client.get_me_request();
        let this = self.clone();
        let has_fetcher = HTTP_FETCHER.with(|slot| slot.borrow().is_some());
        if !has_fetcher {
            self.notify("No platform HTTP bridge registered in this environment.");
            return;
        }
        self.notify("Verifying Bot API token with api.telegram.org...");
        HTTP_FETCHER.with(|slot| {
            if let Some(fetch) = slot.borrow().as_ref() {
                (fetch)(
                    req,
                    Box::new(move |res| {
                        match res {
                            Ok(resp) if resp.status < 300 => {
                                match BotApiClient::parse_get_me(&resp.body) {
                                    Ok(bot_user) => {
                                        let uname = bot_user
                                            .username
                                            .unwrap_or_else(|| bot_user.first_name.clone());
                                        let clean_chat = default_chat_id.trim().to_string();
                                        if this.demo_mode.get() {
                                            this.demo_mode.set(false);
                                        }
                                        {
                                            let mut ws = this.workspace.borrow_mut();
                                            ws.connection_mode = ConnectionMode::TelegramBotApi {
                                                bot_token: trimmed_token,
                                                bot_username: uname.clone(),
                                                api_base,
                                                default_chat_id: clean_chat.clone(),
                                                connected: true,
                                                last_update_id: 0,
                                            };
                                            if ws.chats.is_empty() {
                                                let cid = ChatId(9001);
                                                let console_desc = if clean_chat.is_empty() {
                                                    "Connected via Telegram Bot API HTTPS. Send a message to your bot on Telegram to receive live updates.".to_string()
                                                } else {
                                                    format!("Connected via Telegram Bot API HTTPS · Target chat_id {clean_chat}")
                                                };
                                                let console_chat = Chat {
                                                    id: cid,
                                                    kind: ChatKind::Bot,
                                                    title: format!("@{uname} · Bot API"),
                                                    username: format!("@{uname}"),
                                                    description: console_desc,
                                                    avatar_color: 0xFF2AABEE,
                                                    initials: "BT".to_string(),
                                                    member_count: 1,
                                                    online_count: 1,
                                                    is_verified: true,
                                                    is_pinned: true,
                                                    is_muted: false,
                                                    is_archived: false,
                                                    unread_count: 0,
                                                    unread_mentions: 0,
                                                    draft: String::new(),
                                                    folder_ids: vec![FolderId(0)],
                                                    topics: vec![],
                                                    active_topic_id: None,
                                                    members: vec![],
                                                    pinned_message_id: None,
                                                    messages: vec![Message {
                                                        id: MessageId(1),
                                                        chat_id: cid,
                                                        topic_id: None,
                                                        sender_id: UserId(9001),
                                                        sender_name: format!("@{uname}"),
                                                        sender_color: 0xFF2AABEE,
                                                        is_outgoing: false,
                                                        timestamp: "Now".to_string(),
                                                        text: if clean_chat.is_empty() {
                                                            format!("Connected live as **@{uname}** via Telegram Bot API. Send a message to your bot from Telegram or specify a target `chat_id` to reply directly.")
                                                        } else {
                                                            format!("Connected live as **@{uname}** targeting chat `{clean_chat}`. Messages sent here deliver directly via `api.telegram.org`.")
                                                        },
                                                        reply_to: None,
                                                        forwarded_from: None,
                                                        attachment: None,
                                                        reactions: vec![],
                                                        inline_keyboard: vec![],
                                                        status: DeliveryStatus::Read,
                                                        edited: false,
                                                        pinned: false,
                                                        views: None,
                                                    }],
                                                };
                                                ws.chats.push(console_chat);
                                                ws.active_chat_id = cid;
                                            }
                                            ws.push_event(
                                                "BotAPI",
                                                "Auth",
                                                format!("Connected live as @{uname}"),
                                                78,
                                                "LIVE",
                                            );
                                        }
                                        this.notify(format!("Connected live to @{uname}!"));
                                        this.poll_bot_api_updates();
                                    }
                                    Err(err) => {
                                        this.notify(format!("Bot API error: {err}"));
                                    }
                                }
                            }
                            Ok(resp) => {
                                this.notify(format!("Bot API HTTP {} — verify token", resp.status));
                            }
                            Err(err) => {
                                this.notify(format!("Connection failed: {err}"));
                            }
                        }
                        this.bump();
                    }),
                );
            }
        });
    }

    /// Polls live incoming updates (`getUpdates`) when connected via Telegram Bot API.
    pub fn poll_bot_api_updates(self: &Rc<Self>) {
        let cfg = match &self.workspace.borrow().connection_mode {
            ConnectionMode::TelegramBotApi {
                bot_token,
                api_base,
                connected: true,
                last_update_id,
                ..
            } => Some((api_base.clone(), bot_token.clone(), *last_update_id)),
            _ => None,
        };
        let Some((base, token, offset)) = cfg else {
            self.notify("Connect a Bot API token first.");
            return;
        };
        let req = BotApiClient::new(base, token).get_updates_request(offset);
        let this = self.clone();
        HTTP_FETCHER.with(|slot| {
            if let Some(fetch) = slot.borrow().as_ref() {
                (fetch)(
                    req,
                    Box::new(move |res| {
                        match res {
                            Ok(resp) if resp.status < 300 => {
                                match BotApiClient::parse_updates(&resp.body) {
                                    Ok(updates) => {
                                        let count = this
                                            .workspace
                                            .borrow_mut()
                                            .ingest_bot_api_updates(updates);
                                        this.notify(format!(
                                            "Synced {count} new Telegram update(s)"
                                        ));
                                    }
                                    Err(err) => this.notify(format!("Sync parse error: {err}")),
                                }
                            }
                            Ok(resp) => this.notify(format!("Sync HTTP {}", resp.status)),
                            Err(err) => this.notify(format!("Sync error: {err}")),
                        }
                        this.bump();
                    }),
                );
            }
        });
    }

    /// Sends a plain text message to the currently active chat through the full composer pipeline.
    pub fn send_quick_text(self: &Rc<Self>, text: String) {
        let active_chat = self.workspace.borrow().active_chat_id;
        self.handle_composer_submit(
            active_chat,
            ComposerSubmit::Send {
                text,
                reply_to: None,
                attachment: None,
                scheduled: None,
            },
        );
    }

    /// Extracts plain text from page 1 of the active PDF document and dispatches clipboard + toast feedback.
    pub fn extract_active_pdf_page_1(&self) {
        let key = self.active_pdf_id.get();
        let extracted = {
            let docs = self.pdf_docs.borrow();
            docs.get(&key)
                .or_else(|| docs.values().next())
                .and_then(|d| ferrogram_pdf::ParsedPdfDocument::parse(&d.bytes).ok())
                .and_then(|parsed| parsed.pages.first().map(|p| p.plain_text()))
                .unwrap_or_default()
        };
        self.handle_pdf_extract(extracted, 1);
    }

    /// Creates a brand new local/demo conversation and opens it.
    pub fn create_new_chat(&self, title: String, kind: ChatKind, description: String) {
        let clean = title.trim().to_string();
        if clean.is_empty() {
            return;
        }
        let id = self
            .workspace
            .borrow_mut()
            .create_chat(clean.clone(), kind, description);
        self.active_modal.set(ModalKind::None);
        self.open_chat(id, None);
        self.notify(format!("Created \"{clean}\""));
    }

    /// Returns a structured JSON diagnostic snapshot for browser & desktop verification tests.
    pub fn diagnostic_json(&self) -> String {
        let ws = self.workspace.borrow();
        let tab_count = self
            .dock
            .borrow()
            .as_ref()
            .map(|d| d.document_tab_count())
            .unwrap_or(0);
        let auth_badge = self.telegram.auth_state.borrow().status_badge();
        let active_chat = ws.chat(ws.active_chat_id);
        let my_id = ws.current_user.id;
        let my_voice = ws
            .voice_call
            .participants
            .iter()
            .find(|pt| pt.user_id == my_id || pt.name.contains("(You)"));
        serde_json::json!({
            "app": "FerroGram",
            "renderer": self.renderer_label.borrow().clone(),
            "demoMode": self.demo_mode.get(),
            "workspaceUnlocked": self.is_workspace_unlocked(),
            "isAuthorized": self.telegram.is_authorized(),
            "mtprotoStatus": auth_badge,
            "showSettingsOnLogin": self.show_settings_on_login.get(),
            "viewportWidth": self.viewport_width.get(),
            "viewportHeight": self.viewport_height.get(),
            "viewportMode": self.viewport_mode().label(),
            "activeNav": self.active_nav.get().tag(),
            "mobileDetail": format!("{:?}", self.mobile_detail.get()),
            "activeModal": format!("{:?}", self.active_modal.get()),
            "theme": self.theme_preset.get().label(),
            "compactDensity": self.compact_density.get(),
            "layoutPreset": self.layout_preset.get().label(),
            "chatCount": ws.chats.len(),
            "activeChatId": ws.active_chat_id.0,
            "activeChatTitle": active_chat.map(|c| c.title.clone()).unwrap_or_default(),
            "activeChatDraft": active_chat.map(|c| c.draft.clone()).unwrap_or_default(),
            "activeChatPreview": active_chat.map(|c| c.last_preview()).unwrap_or_default(),
            "totalUnread": ws.total_unread(),
            "openDocumentTabs": tab_count,
            "codeDocs": self.code_docs.borrow().len(),
            "pdfDocs": self.pdf_docs.borrow().len(),
            "markdownDocs": self.md_docs.borrow().len(),
            "activeCodeId": self.active_code_id.get(),
            "activePdfId": self.active_pdf_id.get(),
            "activeMdId": self.active_md_id.get(),
            "toast": self.toast.get(),
            "voiceActive": ws.voice_call.active,
            "voiceMuted": ws.voice_call.self_muted,
            "voiceHandRaised": my_voice.map(|p| p.hand_raised).unwrap_or(false),
            "voiceSpeaking": my_voice.map(|p| p.is_speaking).unwrap_or(false),
            "connectionMode": ws.connection_mode.short_label(),
        })
        .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram_service::validate_api_credentials;

    #[test]
    fn validate_api_credentials_rejects_bad_inputs_and_accepts_valid_32_hex() {
        assert!(validate_api_credentials("", "a".repeat(32).as_str()).is_err());
        assert!(validate_api_credentials("0", "a".repeat(32).as_str()).is_err());
        assert!(validate_api_credentials("12345", "short").is_err());
        assert!(validate_api_credentials("12345", "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz").is_err());
        let ok = validate_api_credentials(" 2040 ", "0123456789abcdef0123456789ABCDEF")
            .expect("valid credentials");
        assert_eq!(ok.0, 2040);
        assert_eq!(ok.1, "0123456789abcdef0123456789abcdef");
    }

    #[test]
    fn demo_mode_deterministic_docs_drafts_voice_sync_and_toast_expiry() {
        let state = AppState::new();
        assert!(!state.demo_mode.get());
        assert!(!state.is_workspace_unlocked());

        state.set_demo_mode(true);
        assert!(state.demo_mode.get());
        assert!(state.is_workspace_unlocked());
        assert_eq!(state.active_code_id.get(), DEFAULT_CODE_DOC_ID);
        assert_eq!(state.active_pdf_id.get(), DEFAULT_PDF_DOC_ID);
        assert_eq!(state.active_md_id.get(), DEFAULT_MD_DOC_ID);
        assert!(state.code_docs.borrow().contains_key(DEFAULT_CODE_DOC_ID));
        assert!(state.pdf_docs.borrow().contains_key(DEFAULT_PDF_DOC_ID));
        assert!(state.md_docs.borrow().contains_key(DEFAULT_MD_DOC_ID));

        // Draft persistence updates Chat::last_preview() cleanly
        let cid = state.workspace.borrow().active_chat_id;
        state.set_chat_draft(cid, "Ship ProGPU v0.8".to_string());
        let preview = state
            .workspace
            .borrow()
            .chat(cid)
            .expect("active chat")
            .last_preview();
        assert_eq!(preview, "Draft: Ship ProGPU v0.8");

        // Voice Stage controls keep local speaker card synchronized
        state.handle_voice_control("hand");
        {
            let ws = state.workspace.borrow();
            let me = ws
                .voice_call
                .participants
                .iter()
                .find(|pt| pt.user_id == ws.current_user.id || pt.name.contains("(You)"))
                .expect("local participant");
            assert!(me.hand_raised);
        }
        state.handle_voice_control("mute");
        {
            let ws = state.workspace.borrow();
            let me = ws
                .voice_call
                .participants
                .iter()
                .find(|pt| pt.user_id == ws.current_user.id || pt.name.contains("(You)"))
                .expect("local participant");
            assert_eq!(me.is_muted, ws.voice_call.self_muted);
            assert_eq!(
                me.is_speaking,
                ws.voice_call.active && !ws.voice_call.self_muted && !ws.voice_call.self_deafened
            );
        }

        // Toast auto-dismisses after 7 seconds of ticks
        state.notify("Temporary status");
        assert_eq!(state.toast.get().as_deref(), Some("Temporary status"));
        for _ in 0..7 {
            state.tick_toast_1s();
        }
        assert_eq!(state.toast.get(), None);

        // Turning Demo Mode OFF resets active_nav back to Chats
        state.navigate(NavDestination::Settings);
        state.set_demo_mode(false);
        assert_eq!(state.active_nav.get(), NavDestination::Chats);
        assert!(!state.is_workspace_unlocked());
    }
}
