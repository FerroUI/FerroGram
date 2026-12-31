//! Main declarative `MainShell` uniting:
//! - Real Telegram Sign-In Gate (`LoginView`) when signed out and Demo Mode is OFF
//! - Real WinUI 3 `ferroui_controls::NavigationView` with pure-ProGPU `PathIcon` vector items & live `InfoBadge`
//! - 3 Responsive Viewport Layouts driven live by `on_size_changed` & browser resize events:
//!   - **Mobile Portrait (`< 760px`, e.g. 390×844)**: `NavigationView` overlay drawer (`LeftMinimal`),
//!     full-screen Master→Detail stack (zero multi-pane crush!), and authentic 4-tab bottom touch bar
//!   - **Tablet / Mobile Landscape (`760px..1140px`, e.g. 844×390)**: Compact `NavigationView` icon rail
//!     (`LeftCompact`) + clean 2-pane split (Chats + Active Conversation / Studio)
//!   - **Desktop Wide (`>= 1140px`, e.g. 1440×900)**: `NavigationView` rail + full `FerroDock` power
//!     workspace (`5 TreeDataGrid` views, `FerroText`, `PDF Viewer`, `Markdown Studio`, `Voice Stage`)

use crate::icons::{
    make_nav_icon, vector_icon, ICON_BACK, ICON_CHATS, ICON_CLOSE, ICON_CODE, ICON_CONTACTS,
    ICON_MARKDOWN, ICON_PALETTE, ICON_PDF, ICON_PLUS, ICON_SEARCH, ICON_SETTINGS, ICON_STUDIO,
    ICON_TELEGRAM, ICON_TELEMETRY, ICON_VOICE,
};
use crate::login::LoginView;
use crate::modals::ModalLayer;
use crate::settings::SettingsView;
use crate::state::{AppState, MobileDetail, ModalKind, NavDestination, ViewportMode};
use ferrogram_code::{CodeActionCallback, CodeWorkbenchView};
use ferrogram_controls::search_tree_grid::SearchQueryProvider;
use ferrogram_controls::{
    ActivityTelemetryGrid, ChatSelectCallback, ChatThreadView, ChatToggleCallback, ChatTreeGrid,
    ComposerSubmitCallback, ContactSelectCallback, ContactsTreeGrid, DraftChangedCallback,
    FolderSelectCallback, GlobalSearchTreeGrid, MessageActionCallback, OpenArtifactCallback,
    SearchQueryChangedCallback, SharedFilesTreeGrid, VoiceControlCallback, VoiceStagePanel,
};
use ferrogram_core::ChatId;
use ferrogram_dock::{
    FerroGramDockController, WorkspacePreset, PANE_CHATS, PANE_CONTACTS, PANE_SEARCH,
    PANE_SHARED_FILES, PANE_TELEMETRY, PANE_VOICE_STAGE,
};
use ferrogram_markdown::{MarkdownPublishCallback, MarkdownStudioView};
use ferrogram_pdf::{PdfDocumentViewer, PdfExtractCallback};
use ferrogram_theme::{Radius, ThemePalette};
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::media::FontWeight;
use ferroui_base::{BoxedValue, Ref};
use ferroui_controls::{
    InfoBadge, NavigationView, NavigationViewBackButtonVisible, NavigationViewItem,
    NavigationViewItemSeparator, NavigationViewPaneDisplayMode,
};
use ferroui_view::prelude::*;
use std::rc::Rc;

/// Renders a single FerroDock pane reactively inside a `ComponentHost` (Desktop Wide mode).
#[component(rerender)]
fn DockPaneView(state: Rc<AppState>, pane_id: String) -> Element {
    let _rev = state.revision.get();
    let theme = state.theme_preset.get();
    let p = theme.palette();

    match pane_id.as_str() {
        PANE_CHATS => render_chats_grid(&state, false),
        PANE_CONTACTS => render_contacts_grid(&state),
        PANE_SHARED_FILES => render_shared_files(&state, None),
        PANE_SEARCH => render_search_grid(&state),
        PANE_TELEMETRY => render_telemetry_grid(&state),
        PANE_VOICE_STAGE => render_voice_stage(&state),
        id if id.starts_with("chat:") => {
            let raw_id = id.trim_start_matches("chat:").parse::<u64>().unwrap_or(1001);
            render_chat_thread(&state, ChatId(raw_id), false, false)
        }
        id if id.starts_with("code:") => {
            let key = id.trim_start_matches("code:");
            render_code_workbench(&state, Some(key), false)
        }
        id if id.starts_with("pdf:") => {
            let key = id.trim_start_matches("pdf:");
            render_pdf_viewer(&state, Some(key), false)
        }
        id if id.starts_with("md:") => {
            let key = id.trim_start_matches("md:");
            render_markdown_studio(&state, Some(key), false)
        }
        other => rsx! {
            Border { padding: 16.0,
                TextBlock {
                    text: format!("Unknown dock pane: {other}"),
                    foreground: ThemePalette::color(p.text_secondary),
                }
            }
        },
    }
}

fn render_chats_grid(state: &Rc<AppState>, touch_friendly: bool) -> Element {
    let theme = state.theme_preset.get();
    let (folders, active_folder, chats, active_chat_id) = {
        let ws = state.workspace.borrow();
        let list = ws
            .filtered_chats(ws.active_folder_id, "")
            .into_iter()
            .cloned()
            .collect::<Vec<_>>();
        (ws.folders.clone(), ws.active_folder_id, list, ws.active_chat_id)
    };
    let st_f = state.clone();
    let st_c = state.clone();
    rsx! {
        ChatTreeGrid {
            folders: folders,
            active_folder: active_folder,
            chats: chats,
            active_chat_id: active_chat_id,
            theme: theme,
            touch_friendly: touch_friendly,
            on_select_folder: FolderSelectCallback::new(move |fid| st_f.select_folder(fid)),
            on_select_chat: ChatSelectCallback::new(move |cid, tid| st_c.open_chat(cid, tid)),
        }
    }
}

fn render_contacts_grid(state: &Rc<AppState>) -> Element {
    let theme = state.theme_preset.get();
    let users = state.workspace.borrow().users.clone();
    let st = state.clone();
    rsx! {
        ContactsTreeGrid {
            users: users,
            theme: theme,
            on_open_contact: ContactSelectCallback::new(move |uid| st.open_contact(uid)),
        }
    }
}

fn render_shared_files(state: &Rc<AppState>, override_chat: Option<ChatId>) -> Element {
    let theme = state.theme_preset.get();
    let p = theme.palette();
    let (chat_opt, artifacts) = {
        let ws = state.workspace.borrow();
        let cid = override_chat.unwrap_or(ws.active_chat_id);
        (ws.chat(cid).cloned(), ws.collect_shared_artifacts(cid))
    };
    if let Some(chat) = chat_opt {
        let st_art = state.clone();
        let st_contact = state.clone();
        let st_jump = state.clone();
        rsx! {
            SharedFilesTreeGrid {
                chat: chat,
                artifacts: artifacts,
                theme: theme,
                on_open_artifact: OpenArtifactCallback::new(move |req| st_art.open_artifact(req)),
                on_open_contact: Some(ContactSelectCallback::new(move |uid| st_contact.open_contact(uid))),
                on_jump_to_chat: Some(ChatSelectCallback::new(move |cid, tid| st_jump.open_chat(cid, tid))),
            }
        }
    } else {
        rsx! {
            Border {
                padding: 16.0,
                TextBlock {
                    text: "Select a conversation to inspect shared files & members.",
                    foreground: ThemePalette::color(p.text_secondary),
                }
            }
        }
    }
}

fn render_search_grid(state: &Rc<AppState>) -> Element {
    let theme = state.theme_preset.get();
    let st_provider = state.clone();
    let st_query = state.clone();
    let st_jump = state.clone();
    rsx! {
        GlobalSearchTreeGrid {
            initial_query: String::new(),
            theme: theme,
            search_provider: SearchQueryProvider(Rc::new(move |q| st_provider.search_merged(q))),
            on_jump_to_chat: ChatSelectCallback::new(move |cid, tid| st_jump.open_chat(cid, tid)),
            on_query_changed: Some(SearchQueryChangedCallback::new(move |q| {
                if !st_query.demo_mode.get() && st_query.telegram.is_authorized() {
                    st_query.telegram.search_global_debounced(&q);
                }
            })),
        }
    }
}

fn render_telemetry_grid(state: &Rc<AppState>) -> Element {
    let theme = state.theme_preset.get();
    let (events, conn) = {
        let ws = state.workspace.borrow();
        (ws.activity_log.clone(), ws.connection_mode.clone())
    };
    rsx! {
        ActivityTelemetryGrid {
            events: events,
            connection: conn,
            theme: theme,
        }
    }
}

fn render_voice_stage(state: &Rc<AppState>) -> Element {
    let theme = state.theme_preset.get();
    let call = state.workspace.borrow().voice_call.clone();
    let st = state.clone();
    rsx! {
        VoiceStagePanel {
            call: call,
            theme: theme,
            on_control: VoiceControlCallback::new(move |act| st.handle_voice_control(act)),
        }
    }
}

fn render_chat_thread(
    state: &Rc<AppState>,
    chat_id: ChatId,
    show_back_button: bool,
    compact_mode: bool,
) -> Element {
    let theme = state.theme_preset.get();
    let p = theme.palette();
    let chat_opt = {
        let ws = state.workspace.borrow();
        ws.chat(chat_id)
            .or_else(|| ws.chats.first())
            .cloned()
    };
    if let Some(chat) = chat_opt {
        let st_topic = state.clone();
        let st_msg = state.clone();
        let st_comp = state.clone();
        let st_art = state.clone();
        let st_tog = state.clone();
        let st_draft = state.clone();
        rsx! {
            ChatThreadView {
                chat: chat,
                theme: theme,
                show_back_button: show_back_button,
                compact_mode: compact_mode,
                on_select_topic: ChatSelectCallback::new(move |cid, tid| st_topic.open_chat(cid, tid)),
                on_message_action: MessageActionCallback::new(move |cid, act| st_msg.handle_message_action(cid, act)),
                on_composer_submit: ComposerSubmitCallback::new(move |cid, sub| st_comp.handle_composer_submit(cid, sub)),
                on_open_artifact: OpenArtifactCallback::new(move |req| st_art.open_artifact(req)),
                on_chat_toggle: ChatToggleCallback::new(move |cid, act| st_tog.handle_chat_toggle(cid, act)),
                on_draft_changed: Some(DraftChangedCallback::new(move |cid, text| st_draft.set_chat_draft(cid, text))),
            }
        }
    } else {
        rsx! {
            Border {
                background: ThemePalette::color(p.window_bg),
                padding: 24.0,
                StackPanel {
                    horizontal_alignment: HorizontalAlignment::Center,
                    vertical_alignment: VerticalAlignment::Center,
                    spacing: 8.0,
                    { vector_icon(ICON_CHATS, 36.0, p.text_tertiary) }
                    TextBlock {
                        text: "Select a conversation",
                        foreground: ThemePalette::color(p.text_primary),
                        font_size: 15.0,
                        font_weight: FontWeight::SemiBold,
                    }
                    TextBlock {
                        text: "Choose a chat from the sidebar or start a new one.",
                        foreground: ThemePalette::color(p.text_secondary),
                        font_size: 12.0,
                    }
                }
            }
        }
    }
}

fn render_code_workbench(
    state: &Rc<AppState>,
    key_override: Option<&str>,
    show_doc_switcher: bool,
) -> Element {
    let theme = state.theme_preset.get();
    let p = theme.palette();
    let key = key_override
        .map(str::to_string)
        .unwrap_or_else(|| state.active_code_id.get());
    let (doc_opt, all_docs): (Option<_>, Vec<(String, String)>) = {
        let map = state.code_docs.borrow();
        let chosen = map.get(&key).or_else(|| map.values().next()).cloned();
        let list = map
            .values()
            .map(|d| (d.id.clone(), d.filename.clone()))
            .collect();
        (chosen, list)
    };
    let active_id = doc_opt.as_ref().map(|d| d.id.clone()).unwrap_or_default();
    let body: Element = if let Some(doc) = doc_opt {
        let st = state.clone();
        rsx! {
            CodeWorkbenchView {
                doc_id: doc.id,
                filename: doc.filename,
                initial_language: doc.language,
                initial_code: doc.code,
                theme: theme,
                on_send_to_chat: Some(CodeActionCallback(Rc::new(move |fname, lang, code| {
                    st.send_code_from_workbench(fname, lang, code);
                }))),
            }
        }
    } else {
        let st = state.clone();
        rsx! {
            CodeWorkbenchView {
                doc_id: "scratch-rs".to_string(),
                filename: "scratch.rs".to_string(),
                initial_language: "rust".to_string(),
                initial_code: "// Write or paste Rust, TypeScript, JSON, WGSL, or Python code here\nfn main() {\n    println!(\"Hello from FerroGram FerroText!\");\n}\n".to_string(),
                theme: theme,
                on_send_to_chat: Some(CodeActionCallback(Rc::new(move |fname, lang, code| {
                    st.send_code_from_workbench(fname, lang, code);
                }))),
            }
        }
    };

    if show_doc_switcher && all_docs.len() > 1 {
        rsx! {
            Grid {
                row_definitions: [auto(), star(1.0)],
                Border {
                    Grid.row: 0,
                    background: ThemePalette::color(p.sidebar_bg),
                    border_brush: ThemePalette::color(p.divider),
                    border_thickness: (0.0, 0.0, 0.0, 1.0),
                    padding: (10.0, 5.0),
                    WrapPanel {
                        orientation: Orientation::Horizontal,
                        for entry in all_docs {
                            Button {
                                key: entry.0.clone(),
                                class: if entry.0 == active_id { "fg-pill-active" } else { "fg-ghost" },
                                min_height: 28.0,
                                padding: (9.0, 3.0),
                                margin: (0.0, 0.0, 5.0, 2.0),
                                font_size: 11.0,
                                on_click: {
                                    let st = state.clone();
                                    let did = entry.0.clone();
                                    move |_| st.select_code_doc(did.clone())
                                },
                                TextBlock {
                                    text: entry.1,
                                    foreground: ThemePalette::color(p.text_primary),
                                    font_size: 11.0,
                                }
                            }
                        }
                    }
                }
                Border { Grid.row: 1, { body } }
            }
        }
    } else {
        body
    }
}

fn render_pdf_viewer(
    state: &Rc<AppState>,
    key_override: Option<&str>,
    show_doc_switcher: bool,
) -> Element {
    let theme = state.theme_preset.get();
    let p = theme.palette();
    let key = key_override
        .map(str::to_string)
        .unwrap_or_else(|| state.active_pdf_id.get());
    let (doc_opt, all_docs): (Option<_>, Vec<(String, String)>) = {
        let map = state.pdf_docs.borrow();
        let chosen = map.get(&key).or_else(|| map.values().next()).cloned();
        let list = map
            .values()
            .map(|d| (d.id.clone(), d.title.clone()))
            .collect();
        (chosen, list)
    };
    let active_id = doc_opt.as_ref().map(|d| d.id.clone()).unwrap_or_default();
    let body: Element = if let Some(doc) = doc_opt {
        let st_ext = state.clone();
        rsx! {
            PdfDocumentViewer {
                doc_id: doc.id,
                title: doc.title,
                filename: doc.filename,
                bytes: doc.bytes,
                theme: theme,
                on_extract_text: Some(PdfExtractCallback(Rc::new(move |text, page| {
                    st_ext.handle_pdf_extract(text, page);
                }))),
            }
        }
    } else {
        rsx! {
            Border {
                padding: 24.0,
                StackPanel {
                    spacing: 8.0,
                    horizontal_alignment: HorizontalAlignment::Center,
                    vertical_alignment: VerticalAlignment::Center,
                    { vector_icon(ICON_PDF, 36.0, p.text_tertiary) }
                    TextBlock {
                        text: "No PDF document open",
                        foreground: ThemePalette::color(p.text_primary),
                        font_size: 15.0,
                        font_weight: FontWeight::SemiBold,
                    }
                    TextBlock {
                        text: "Tap any PDF attachment inside a Telegram conversation to view it with the pure-Rust ProGPU PDF renderer.",
                        foreground: ThemePalette::color(p.text_secondary),
                        font_size: 12.0,
                    }
                }
            }
        }
    };

    if show_doc_switcher && all_docs.len() > 1 {
        rsx! {
            Grid {
                row_definitions: [auto(), star(1.0)],
                Border {
                    Grid.row: 0,
                    background: ThemePalette::color(p.sidebar_bg),
                    border_brush: ThemePalette::color(p.divider),
                    border_thickness: (0.0, 0.0, 0.0, 1.0),
                    padding: (10.0, 5.0),
                    WrapPanel {
                        orientation: Orientation::Horizontal,
                        for entry in all_docs {
                            Button {
                                key: entry.0.clone(),
                                class: if entry.0 == active_id { "fg-pill-active" } else { "fg-ghost" },
                                min_height: 28.0,
                                padding: (9.0, 3.0),
                                margin: (0.0, 0.0, 5.0, 2.0),
                                font_size: 11.0,
                                on_click: {
                                    let st = state.clone();
                                    let did = entry.0.clone();
                                    move |_| st.select_pdf_doc(did.clone())
                                },
                                TextBlock {
                                    text: entry.1,
                                    foreground: ThemePalette::color(p.text_primary),
                                    font_size: 11.0,
                                }
                            }
                        }
                    }
                }
                Border { Grid.row: 1, { body } }
            }
        }
    } else {
        body
    }
}

fn render_markdown_studio(
    state: &Rc<AppState>,
    key_override: Option<&str>,
    show_doc_switcher: bool,
) -> Element {
    let theme = state.theme_preset.get();
    let p = theme.palette();
    let key = key_override
        .map(str::to_string)
        .unwrap_or_else(|| state.active_md_id.get());
    let (doc_opt, all_docs): (Option<_>, Vec<(String, String)>) = {
        let map = state.md_docs.borrow();
        let chosen = map.get(&key).or_else(|| map.values().next()).cloned();
        let list = map
            .values()
            .map(|d| (d.id.clone(), d.title.clone()))
            .collect();
        (chosen, list)
    };
    let active_id = doc_opt.as_ref().map(|d| d.id.clone()).unwrap_or_default();
    let st = state.clone();
    let body: Element = if let Some(doc) = doc_opt {
        rsx! {
            MarkdownStudioView {
                doc_id: doc.id,
                title: doc.title,
                initial_markdown: doc.markdown,
                theme: theme,
                on_publish_to_chat: Some(MarkdownPublishCallback(Rc::new(move |title, md| {
                    st.publish_markdown_from_studio(title, md);
                }))),
            }
        }
    } else {
        rsx! {
            MarkdownStudioView {
                doc_id: "note-new".to_string(),
                title: "Telegram Note".to_string(),
                initial_markdown: "# FerroGram Note\n\nWrite formatted **Markdown** notes and publish directly into your active Telegram chat.\n".to_string(),
                theme: theme,
                on_publish_to_chat: Some(MarkdownPublishCallback(Rc::new(move |title, md| {
                    st.publish_markdown_from_studio(title, md);
                }))),
            }
        }
    };

    if show_doc_switcher && all_docs.len() > 1 {
        rsx! {
            Grid {
                row_definitions: [auto(), star(1.0)],
                Border {
                    Grid.row: 0,
                    background: ThemePalette::color(p.sidebar_bg),
                    border_brush: ThemePalette::color(p.divider),
                    border_thickness: (0.0, 0.0, 0.0, 1.0),
                    padding: (10.0, 5.0),
                    WrapPanel {
                        orientation: Orientation::Horizontal,
                        for entry in all_docs {
                            Button {
                                key: entry.0.clone(),
                                class: if entry.0 == active_id { "fg-pill-active" } else { "fg-ghost" },
                                min_height: 28.0,
                                padding: (9.0, 3.0),
                                margin: (0.0, 0.0, 5.0, 2.0),
                                font_size: 11.0,
                                on_click: {
                                    let st = state.clone();
                                    let did = entry.0.clone();
                                    move |_| st.select_md_doc(did.clone())
                                },
                                TextBlock {
                                    text: entry.1,
                                    foreground: ThemePalette::color(p.text_primary),
                                    font_size: 11.0,
                                }
                            }
                        }
                    }
                }
                Border { Grid.row: 1, { body } }
            }
        }
    } else {
        body
    }
}

/// Mobile detail top bar with crisp Back arrow & title.
#[component(rerender)]
fn MobileDetailHeader(state: Rc<AppState>, title: String) -> Element {
    let theme = state.theme_preset.get();
    let p = theme.palette();
    rsx! {
        Border {
            background: ThemePalette::color(p.header_bg),
            border_brush: ThemePalette::color(p.divider),
            border_thickness: (0.0, 0.0, 0.0, 1.0),
            padding: (8.0, 6.0),
            StackPanel {
                orientation: Orientation::Horizontal,
                spacing: 8.0,
                vertical_alignment: VerticalAlignment::Center,
                Button {
                    class: "fg-ghost",
                    min_width: 40.0,
                    min_height: 40.0,
                    padding: (8.0, 6.0),
                    on_click: {
                        let st = state.clone();
                        move |_| st.navigate_back()
                    },
                    { vector_icon(ICON_BACK, 18.0, p.text_primary) }
                }
                TextBlock {
                    text: title,
                    foreground: ThemePalette::color(p.text_primary),
                    font_size: 15.0,
                    font_weight: FontWeight::SemiBold,
                    vertical_alignment: VerticalAlignment::Center,
                }
            }
        }
    }
}

/// Authentic mobile Telegram 4-tab bottom touch navigation bar (`Chats`, `Contacts`, `Studio`, `Settings`).
#[component(rerender)]
fn MobileBottomTabBar(state: Rc<AppState>, unread_total: u32) -> Element {
    let theme = state.theme_preset.get();
    let p = theme.palette();
    let nav = state.active_nav.get();

    let is_studio = matches!(
        nav,
        NavDestination::FerroText
            | NavDestination::PdfViewer
            | NavDestination::MarkdownStudio
            | NavDestination::VoiceStage
            | NavDestination::Telemetry
    );

    let tabs: [(&'static str, &'static str, bool, NavDestination); 4] = [
        ("Chats", ICON_CHATS, nav == NavDestination::Chats, NavDestination::Chats),
        (
            "Contacts",
            ICON_CONTACTS,
            nav == NavDestination::Contacts,
            NavDestination::Contacts,
        ),
        ("Studio", ICON_STUDIO, is_studio, NavDestination::FerroText),
        (
            "Settings",
            ICON_SETTINGS,
            nav == NavDestination::Settings,
            NavDestination::Settings,
        ),
    ];

    rsx! {
        Border {
            background: ThemePalette::color(p.header_bg),
            border_brush: ThemePalette::color(p.divider),
            border_thickness: (0.0, 1.0, 0.0, 0.0),
            padding: (6.0, 5.0, 6.0, 6.0),
            Grid {
                column_definitions: [star(1.0), star(1.0), star(1.0), star(1.0)],
                for entry in tabs.into_iter().enumerate() {
                    Button {
                        key: entry.1.0,
                        Grid.column: entry.0 as i32,
                        class: "fg-ghost",
                        min_height: 50.0,
                        padding: (4.0, 3.0),
                        horizontal_alignment: HorizontalAlignment::Stretch,
                        on_click: {
                            let st = state.clone();
                            let dest = entry.1.3;
                            move |_| st.navigate(dest)
                        },
                        StackPanel {
                            spacing: 3.0,
                            horizontal_alignment: HorizontalAlignment::Center,
                            vertical_alignment: VerticalAlignment::Center,
                            Border {
                                background: if entry.1.2 {
                                    ThemePalette::color(p.accent_subtle)
                                } else {
                                    ThemePalette::color(0x00000000)
                                },
                                corner_radius: Radius::CONTROL,
                                padding: (14.0, 4.0),
                                horizontal_alignment: HorizontalAlignment::Center,
                                StackPanel {
                                    orientation: Orientation::Horizontal,
                                    spacing: 4.0,
                                    horizontal_alignment: HorizontalAlignment::Center,
                                    { vector_icon(entry.1.1, 18.5, if entry.1.2 { p.accent_light } else { p.text_secondary }) }
                                    if entry.1.3 == NavDestination::Chats && unread_total > 0 {
                                        Border {
                                            background: ThemePalette::color(p.badge_unread_bg),
                                            corner_radius: Radius::MICRO,
                                            padding: (5.0, 1.0),
                                            vertical_alignment: VerticalAlignment::Center,
                                            TextBlock {
                                                text: unread_total.to_string(),
                                                foreground: ThemePalette::color(p.text_on_accent),
                                                font_size: 9.5,
                                                font_weight: FontWeight::Bold,
                                            }
                                        }
                                    }
                                }
                            }
                            TextBlock {
                                text: entry.1.0,
                                foreground: ThemePalette::color(if entry.1.2 { p.accent_light } else { p.text_secondary }),
                                font_size: 10.5,
                                font_weight: if entry.1.2 { FontWeight::SemiBold } else { FontWeight::Medium },
                                horizontal_alignment: HorizontalAlignment::Center,
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Reactive content area hosted INSIDE the WinUI 3 `NavigationView` so the `NavigationView`
/// stays mounted with smooth WinUI drawer transitions while adapting to Mobile / Tablet / Desktop!
#[component(rerender)]
fn NavigationContentHost(
    state: Rc<AppState>,
    dock_controller: Rc<FerroGramDockController>,
) -> Element {
    let _rev = state.revision.get();
    let theme = state.theme_preset.get();
    let p = theme.palette();
    let vp_mode = state.viewport_mode();
    let nav = state.active_nav.get();
    let detail = state.mobile_detail.get();
    let compact = state.compact_density.get();
    let active_layout = state.layout_preset.get();
    let demo_on = state.demo_mode.get();

    let (unread_total, active_chat_id, conn_label) = {
        let ws = state.workspace.borrow();
        (
            ws.total_unread(),
            ws.active_chat_id,
            ws.connection_mode.short_label(),
        )
    };

    let inner: Element = match vp_mode {
        // ══════════════════════════════════════════════════════════════════════════════════
        // 1. MOBILE PORTRAIT (< 760px, e.g. iPhone 390×844) — Master→Detail Stack + Tab Bar
        // ══════════════════════════════════════════════════════════════════════════════════
        ViewportMode::Mobile => {
            if detail != MobileDetail::None {
                match detail {
                    MobileDetail::Chat(cid) => render_chat_thread(&state, cid, true, true),
                    MobileDetail::SharedFiles(cid) => rsx! {
                        Grid {
                            row_definitions: [auto(), star(1.0)],
                            Border { Grid.row: 0, MobileDetailHeader { state: state.clone(), title: "Shared Files & Media".to_string() } }
                            Border { Grid.row: 1, { render_shared_files(&state, Some(cid)) } }
                        }
                    },
                    MobileDetail::Code(id) => rsx! {
                        Grid {
                            row_definitions: [auto(), star(1.0)],
                            Border { Grid.row: 0, MobileDetailHeader { state: state.clone(), title: "FerroText Code IDE".to_string() } }
                            Border { Grid.row: 1, { render_code_workbench(&state, Some(&id), false) } }
                        }
                    },
                    MobileDetail::Pdf(id) => rsx! {
                        Grid {
                            row_definitions: [auto(), star(1.0)],
                            Border { Grid.row: 0, MobileDetailHeader { state: state.clone(), title: "ProGPU PDF Viewer".to_string() } }
                            Border { Grid.row: 1, { render_pdf_viewer(&state, Some(&id), false) } }
                        }
                    },
                    MobileDetail::Markdown(id) => rsx! {
                        Grid {
                            row_definitions: [auto(), star(1.0)],
                            Border { Grid.row: 0, MobileDetailHeader { state: state.clone(), title: "Markdown Studio".to_string() } }
                            Border { Grid.row: 1, { render_markdown_studio(&state, Some(&id), false) } }
                        }
                    },
                    MobileDetail::None => Element::Empty,
                }
            } else {

            // Root mobile screen: Top bar (padded 48px left to clear NavigationView hamburger) + Page + Bottom Tab Bar
            let is_studio_tab = matches!(
                nav,
                NavDestination::FerroText
                    | NavDestination::PdfViewer
                    | NavDestination::MarkdownStudio
                    | NavDestination::VoiceStage
                    | NavDestination::Telemetry
            );

            let body: Element = match nav {
                NavDestination::Chats => render_chats_grid(&state, true),
                NavDestination::Contacts => render_contacts_grid(&state),
                NavDestination::Search => render_search_grid(&state),
                NavDestination::FerroText => render_code_workbench(&state, None, true),
                NavDestination::PdfViewer => render_pdf_viewer(&state, None, true),
                NavDestination::MarkdownStudio => render_markdown_studio(&state, None, true),
                NavDestination::VoiceStage => render_voice_stage(&state),
                NavDestination::Telemetry => render_telemetry_grid(&state),
                NavDestination::Settings => rsx! { SettingsView { state: state.clone(), show_back_to_login: false, show_header: false } },
            };

            rsx! {
                Grid {
                    row_definitions: [auto(), auto(), star(1.0), auto()],
                    background: ThemePalette::color(p.window_bg),

                    // Mobile Top Header (48px left margin clears NavigationView LeftMinimal hamburger!)
                    Border {
                        Grid.row: 0,
                        background: ThemePalette::color(p.header_bg),
                        border_brush: ThemePalette::color(p.divider),
                        border_thickness: (0.0, 0.0, 0.0, 1.0),
                        padding: (50.0, 7.0, 10.0, 7.0),
                        min_height: 46.0,
                        Grid {
                            column_definitions: [star(1.0), auto()],
                            StackPanel {
                                Grid.column: 0,
                                orientation: Orientation::Horizontal,
                                spacing: 7.0,
                                vertical_alignment: VerticalAlignment::Center,
                                TextBlock {
                                    text: if nav == NavDestination::Chats { "FerroGram" } else { nav.title() },
                                    foreground: ThemePalette::color(p.text_primary),
                                    font_size: 16.5,
                                    font_weight: FontWeight::Bold,
                                }
                                if demo_on {
                                    Border {
                                        background: ThemePalette::color(p.accent_subtle),
                                        corner_radius: Radius::MICRO,
                                        padding: (6.0, 2.0),
                                        vertical_alignment: VerticalAlignment::Center,
                                        TextBlock {
                                            text: "DEMO",
                                            foreground: ThemePalette::color(p.accent_light),
                                            font_size: 9.5,
                                            font_weight: FontWeight::Bold,
                                        }
                                    }
                                }
                            }
                            StackPanel {
                                Grid.column: 1,
                                orientation: Orientation::Horizontal,
                                spacing: 4.0,
                                vertical_alignment: VerticalAlignment::Center,
                                Button {
                                    class: "fg-ghost",
                                    min_width: 34.0,
                                    min_height: 34.0,
                                    padding: (7.0, 6.0),
                                    on_click: {
                                        let st = state.clone();
                                        move |_| st.navigate(NavDestination::Search)
                                    },
                                    { vector_icon(ICON_SEARCH, 16.5, p.text_primary) }
                                }
                                Button {
                                    class: "fg-ghost",
                                    min_width: 34.0,
                                    min_height: 34.0,
                                    padding: (7.0, 6.0),
                                    on_click: {
                                        let st = state.clone();
                                        move |_| st.set_theme(theme.next())
                                    },
                                    { vector_icon(ICON_PALETTE, 16.5, p.accent_light) }
                                }
                                Button {
                                    class: "fg-accent",
                                    width: 32.0,
                                    height: 32.0,
                                    min_width: 32.0,
                                    min_height: 32.0,
                                    corner_radius: Radius::CONTROL,
                                    padding: 0.0,
                                    on_click: {
                                        let st = state.clone();
                                        move |_| st.active_modal.set(ModalKind::NewChat)
                                    },
                                    { vector_icon(ICON_PLUS, 16.0, p.text_on_accent) }
                                }
                            }
                        }
                    }

                    // Studio tool switcher strip when on Studio tab (FerroText / PDF / Markdown / Voice / Telemetry)
                    if is_studio_tab {
                        Border {
                            Grid.row: 1,
                            background: ThemePalette::color(p.sidebar_bg),
                            border_brush: ThemePalette::color(p.divider),
                            border_thickness: (0.0, 0.0, 0.0, 1.0),
                            padding: (10.0, 6.0),
                            WrapPanel {
                                orientation: Orientation::Horizontal,
                                for entry in [
                                    ("FerroText", NavDestination::FerroText),
                                    ("PDF", NavDestination::PdfViewer),
                                    ("Markdown", NavDestination::MarkdownStudio),
                                    ("Voice", NavDestination::VoiceStage),
                                    ("Telemetry", NavDestination::Telemetry),
                                ] {
                                    Button {
                                        key: entry.0,
                                        class: if nav == entry.1 { "fg-pill-active" } else { "fg-pill" },
                                        min_height: 30.0,
                                        padding: (10.0, 3.5),
                                        margin: (0.0, 0.0, 5.0, 3.0),
                                        font_size: 11.5,
                                        on_click: {
                                            let st = state.clone();
                                            let dest = entry.1;
                                            move |_| st.navigate(dest)
                                        },
                                        { entry.0 }
                                    }
                                }
                            }
                        }
                    }

                    // Main full-width content
                    Border {
                        Grid.row: 2,
                        { body }
                    }

                    // Touch Bottom Tab Bar
                    Border {
                        Grid.row: 3,
                        MobileBottomTabBar { state: state.clone(), unread_total: unread_total }
                    }
                }
            }
            }
        }

        // ══════════════════════════════════════════════════════════════════════════════════
        // 2. TABLET / MOBILE LANDSCAPE (760..1140px, e.g. iPhone 844×390) — Clean 2-Pane Split
        // ══════════════════════════════════════════════════════════════════════════════════
        ViewportMode::Tablet => {
            let show_inspector = state.tablet_show_inspector.get();
            let main_body: Element = match nav {
                NavDestination::Chats => {
                    if show_inspector {
                        rsx! {
                            Grid {
                                column_definitions: [px(250.0), star(1.0), px(230.0)],
                                Border {
                                    Grid.column: 0,
                                    border_brush: ThemePalette::color(p.divider),
                                    border_thickness: (0.0, 0.0, 1.0, 0.0),
                                    { render_chats_grid(&state, false) }
                                }
                                Border {
                                    Grid.column: 1,
                                    { render_chat_thread(&state, active_chat_id, false, true) }
                                }
                                Border {
                                    Grid.column: 2,
                                    border_brush: ThemePalette::color(p.divider),
                                    border_thickness: (1.0, 0.0, 0.0, 0.0),
                                    { render_shared_files(&state, None) }
                                }
                            }
                        }
                    } else {
                        rsx! {
                            Grid {
                                column_definitions: [px(305.0), star(1.0)],
                                Border {
                                    Grid.column: 0,
                                    border_brush: ThemePalette::color(p.divider),
                                    border_thickness: (0.0, 0.0, 1.0, 0.0),
                                    { render_chats_grid(&state, false) }
                                }
                                Border {
                                    Grid.column: 1,
                                    { render_chat_thread(&state, active_chat_id, false, true) }
                                }
                            }
                        }
                    }
                }
                NavDestination::Contacts => render_contacts_grid(&state),
                NavDestination::Search => render_search_grid(&state),
                NavDestination::FerroText => render_code_workbench(&state, None, true),
                NavDestination::PdfViewer => render_pdf_viewer(&state, None, true),
                NavDestination::MarkdownStudio => render_markdown_studio(&state, None, true),
                NavDestination::VoiceStage => render_voice_stage(&state),
                NavDestination::Telemetry => render_telemetry_grid(&state),
                NavDestination::Settings => rsx! { SettingsView { state: state.clone(), show_back_to_login: false, show_header: false } },
            };

            rsx! {
                Grid {
                    row_definitions: [auto(), star(1.0)],
                    background: ThemePalette::color(p.window_bg),

                    // Compact height-conscious Landscape / Tablet Top Bar (ZERO overlapping controls!)
                    Border {
                        Grid.row: 0,
                        background: ThemePalette::color(p.header_bg),
                        border_brush: ThemePalette::color(p.divider),
                        border_thickness: (0.0, 0.0, 0.0, 1.0),
                        padding: (12.0, 6.0),
                        Grid {
                            column_definitions: [star(1.0), auto()],
                            StackPanel {
                                Grid.column: 0,
                                orientation: Orientation::Horizontal,
                                spacing: 8.0,
                                vertical_alignment: VerticalAlignment::Center,
                                Border {
                                    width: 24.0,
                                    height: 24.0,
                                    corner_radius: Radius::CONTROL,
                                    background: ThemePalette::color(p.accent),
                                    Grid {
                                        Border {
                                            horizontal_alignment: HorizontalAlignment::Center,
                                            vertical_alignment: VerticalAlignment::Center,
                                            { vector_icon(ICON_TELEGRAM, 13.5, p.text_on_accent) }
                                        }
                                    }
                                }
                                TextBlock {
                                    text: format!("FerroGram · {}", nav.title()),
                                    foreground: ThemePalette::color(p.text_primary),
                                    font_weight: FontWeight::SemiBold,
                                    font_size: 13.5,
                                    vertical_alignment: VerticalAlignment::Center,
                                }
                                Border {
                                    background: ThemePalette::color(p.accent_subtle),
                                    corner_radius: Radius::MICRO,
                                    padding: (7.0, 2.0),
                                    vertical_alignment: VerticalAlignment::Center,
                                    TextBlock {
                                        text: if demo_on { "Demo".to_string() } else { conn_label },
                                        foreground: ThemePalette::color(p.accent_light),
                                        font_size: 10.5,
                                        font_weight: FontWeight::SemiBold,
                                    }
                                }
                            }
                            StackPanel {
                                Grid.column: 1,
                                orientation: Orientation::Horizontal,
                                spacing: 6.0,
                                vertical_alignment: VerticalAlignment::Center,
                                Button {
                                    class: "fg-pill",
                                    min_height: 28.0,
                                    padding: (10.0, 4.0),
                                    font_size: 11.5,
                                    on_click: {
                                        let st = state.clone();
                                        move |_| st.set_theme(theme.next())
                                    },
                                    StackPanel {
                                        orientation: Orientation::Horizontal,
                                        spacing: 6.0,
                                        vertical_alignment: VerticalAlignment::Center,
                                        Border {
                                            width: 8.0,
                                            height: 8.0,
                                            corner_radius: 4.0,
                                            background: ThemePalette::color(p.accent),
                                        }
                                        TextBlock {
                                            text: theme.short_name(),
                                            font_size: 11.5,
                                            font_weight: FontWeight::Medium,
                                            foreground: ThemePalette::color(p.text_primary),
                                        }
                                    }
                                }
                                Button {
                                    class: "fg-accent",
                                    min_height: 28.0,
                                    padding: (11.0, 4.0),
                                    font_size: 11.5,
                                    font_weight: FontWeight::SemiBold,
                                    on_click: {
                                        let st = state.clone();
                                        move |_| st.active_modal.set(ModalKind::NewChat)
                                    },
                                    "+ Chat"
                                }
                            }
                        }
                    }

                    Border {
                        Grid.row: 1,
                        { main_body }
                    }
                }
            }
        }

        // ══════════════════════════════════════════════════════════════════════════════════
        // 3. DESKTOP WIDE (>= 1140px) — WinUI 3 NavigationView Rail + Spacious FerroDock
        // ══════════════════════════════════════════════════════════════════════════════════
        ViewportMode::Desktop => {
            if nav == NavDestination::Settings {
                rsx! { SettingsView { state: state.clone(), show_back_to_login: false } }
            } else {
                let brand_grad = linear_gradient(&[
                    (0.0, ThemePalette::color(p.accent_light)),
                    (1.0, ThemePalette::color(p.accent_dark)),
                ]);
                rsx! {
                    Grid {
                        row_definitions: [auto(), star(1.0)],
                        background: ThemePalette::color(p.window_bg),

                        // 1. Sleek Minimal Telegram × WinUI 3 Top Bar
                        Border {
                            Grid.row: 0,
                            background: ThemePalette::color(p.header_bg),
                            border_brush: ThemePalette::color(p.divider),
                            border_thickness: (0.0, 0.0, 0.0, 1.0),
                            padding: if compact { (14.0, 5.0) } else { (16.0, 7.0) },
                            Grid {
                                column_definitions: [star(1.0), auto()],
                                StackPanel {
                                    Grid.column: 0,
                                    orientation: Orientation::Horizontal,
                                    spacing: 12.0,
                                    vertical_alignment: VerticalAlignment::Center,

                                    // Brand emblem + title + subtle status tag
                                    StackPanel {
                                        orientation: Orientation::Horizontal,
                                        spacing: 9.0,
                                        vertical_alignment: VerticalAlignment::Center,
                                        Border {
                                            width: 26.0,
                                            height: 26.0,
                                            corner_radius: Radius::CONTROL,
                                            background: brand_grad,
                                            Grid {
                                                Border {
                                                    horizontal_alignment: HorizontalAlignment::Center,
                                                    vertical_alignment: VerticalAlignment::Center,
                                                    margin: (0.0, 0.0, 1.0, 0.0),
                                                    { vector_icon(ICON_TELEGRAM, 14.5, 0xFFFFFFFF) }
                                                }
                                            }
                                        }
                                        TextBlock {
                                            text: "FerroGram",
                                            foreground: ThemePalette::color(p.text_primary),
                                            font_weight: FontWeight::Bold,
                                            font_size: 14.5,
                                            vertical_alignment: VerticalAlignment::Center,
                                        }
                                        Border {
                                            background: ThemePalette::color(if demo_on { p.accent_subtle } else { p.card_bg }),
                                            corner_radius: Radius::MICRO,
                                            padding: (7.0, 2.5),
                                            vertical_alignment: VerticalAlignment::Center,
                                            StackPanel {
                                                orientation: Orientation::Horizontal,
                                                spacing: 5.0,
                                                vertical_alignment: VerticalAlignment::Center,
                                                Border {
                                                    width: 6.0,
                                                    height: 6.0,
                                                    corner_radius: 3.0,
                                                    background: ThemePalette::color(if demo_on { p.accent_light } else { p.online_green }),
                                                    vertical_alignment: VerticalAlignment::Center,
                                                }
                                                TextBlock {
                                                    text: if demo_on { "Demo".to_string() } else { conn_label },
                                                    foreground: ThemePalette::color(if demo_on { p.accent_light } else { p.text_secondary }),
                                                    font_weight: FontWeight::SemiBold,
                                                    font_size: 10.5,
                                                }
                                            }
                                        }
                                    }

                                    // Concentric WinUI 3 Segmented Layout Strip (8px outer / 2px pad / 6px inner)
                                    Border {
                                        background: ThemePalette::color(p.surface_bg),
                                        border_brush: ThemePalette::color(p.divider),
                                        border_thickness: 1.0,
                                        corner_radius: Radius::SURFACE,
                                        padding: (2.0, 2.0),
                                        vertical_alignment: VerticalAlignment::Center,
                                        StackPanel {
                                            orientation: Orientation::Horizontal,
                                            spacing: 2.0,
                                            for preset in WorkspacePreset::ALL {
                                                Button {
                                                    key: preset.short_label(),
                                                    class: if preset == active_layout { "fg-pill-active" } else { "fg-ghost" },
                                                    min_height: 26.0,
                                                    corner_radius: Radius::CONTROL,
                                                    padding: (10.0, 3.0),
                                                    font_size: 11.5,
                                                    font_weight: if preset == active_layout {
                                                        FontWeight::SemiBold
                                                    } else {
                                                        FontWeight::Medium
                                                    },
                                                    on_click: {
                                                        let st = state.clone();
                                                        move |_| st.set_layout_preset(preset)
                                                    },
                                                    { preset.short_label() }
                                                }
                                            }
                                        }
                                    }
                                }

                                // Right Minimal Quick Actions (Theme Swatch + Crisp WinUI 3 New Chat)
                                StackPanel {
                                    Grid.column: 1,
                                    orientation: Orientation::Horizontal,
                                    spacing: 7.0,
                                    margin: (10.0, 0.0, 0.0, 0.0),
                                    vertical_alignment: VerticalAlignment::Center,

                                    Button {
                                        class: "fg-pill",
                                        min_height: 30.0,
                                        padding: (10.0, 4.0),
                                        font_size: 11.5,
                                        on_click: {
                                            let st = state.clone();
                                            move |_| st.set_theme(theme.next())
                                        },
                                        StackPanel {
                                            orientation: Orientation::Horizontal,
                                            spacing: 6.0,
                                            vertical_alignment: VerticalAlignment::Center,
                                            Border {
                                                width: 9.0,
                                                height: 9.0,
                                                corner_radius: 4.5,
                                                background: ThemePalette::color(p.accent),
                                            }
                                            TextBlock {
                                                text: theme.short_name(),
                                                font_size: 11.5,
                                                font_weight: FontWeight::Medium,
                                                foreground: ThemePalette::color(p.text_primary),
                                            }
                                        }
                                    }
                                    Button {
                                        class: "fg-accent",
                                        min_height: 30.0,
                                        padding: (12.0, 4.0),
                                        font_size: 11.5,
                                        font_weight: FontWeight::SemiBold,
                                        on_click: {
                                            let st = state.clone();
                                            move |_| st.active_modal.set(ModalKind::NewChat)
                                        },
                                        StackPanel {
                                            orientation: Orientation::Horizontal,
                                            spacing: 5.0,
                                            vertical_alignment: VerticalAlignment::Center,
                                            { vector_icon(ICON_PLUS, 13.0, p.text_on_accent) }
                                            TextBlock {
                                                text: "New Chat",
                                                foreground: ThemePalette::color(p.text_on_accent),
                                                font_size: 11.5,
                                                font_weight: FontWeight::SemiBold,
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        // 2. Full-Height Spacious FerroDock Workspace (zero overlapping overlays!)
                        Border {
                            Grid.row: 1,
                            background: ThemePalette::color(p.window_bg),
                            { Element::Existing(dock_controller.dock_control().upcast()) }
                        }
                    }
                }
            }
        }
    };

    rsx! {
        Grid {
            background: ThemePalette::color(p.window_bg),
            { inner }
        }
    }
}

struct NavShellHandles {
    nav_view: Ref<NavigationView>,
    chats_item: Ref<NavigationViewItem>,
    unread_badge: Ref<InfoBadge>,
    items_by_dest: Vec<(NavDestination, Ref<NavigationViewItem>)>,
    last_mode: std::cell::Cell<ViewportMode>,
}

fn bv<T: ferroui_base::AnyValue + 'static>(val: T) -> BoxedValue {
    Rc::new(val) as BoxedValue
}

fn make_nav_item(dest: NavDestination, label: &str, icon_svg: &str) -> Ref<NavigationViewItem> {
    let item = NavigationViewItem::new();
    item.set_content(Some(bv(label.to_string())));
    item.set_tag(Some(bv(dest.tag().to_string())));
    item.set_icon(make_nav_icon(icon_svg));
    item
}

/// Authenticated / Demo workspace wrapped in a genuine WinUI 3 `NavigationView` control.
#[component(rerender)]
fn NavigationWorkspaceShell(state: Rc<AppState>) -> Element {
    let _rev = state.revision.get();
    let vp_mode = state.viewport_mode();
    let active_nav = state.active_nav.get();
    let detail = state.mobile_detail.get();
    let unread_total = state.workspace.borrow().total_unread();

    // Instantiate FerroDock once (retained across viewport mode transitions!)
    let dock_controller: Rc<FerroGramDockController> = use_hook(|| {
        let st_for_pane = state.clone();
        let ctrl = FerroGramDockController::new(
            state.layout_preset.get(),
            Rc::new(move |pane_id: &str| {
                rsx! {
                    DockPaneView {
                        state: st_for_pane.clone(),
                        pane_id: pane_id.to_string(),
                    }
                }
            }),
        );
        *state.dock.borrow_mut() = Some(ctrl.clone());
        ctrl
    });

    // Instantiate native WinUI 3 NavigationView once and populate crisp PathIcon vector items
    let nav_handles: Rc<NavShellHandles> = use_hook(|| {
        let nav = NavigationView::new();
        nav.set_is_settings_visible(false); // Custom crisp PathIcon Settings item in footer!
        nav.set_always_show_header(false);
        nav.set_is_back_button_visible(NavigationViewBackButtonVisible::Collapsed);
        nav.set_compact_pane_length(48.0);
        nav.set_open_pane_length(250.0);
        nav.set_pane_title("FerroGram".to_string());
        nav.set_is_pane_open(false);

        let badge = InfoBadge::new();
        let chats_item = make_nav_item(NavDestination::Chats, "Chats", ICON_CHATS);
        let contacts_item = make_nav_item(NavDestination::Contacts, "Contacts", ICON_CONTACTS);
        let search_item = make_nav_item(NavDestination::Search, "Search", ICON_SEARCH);
        let code_item = make_nav_item(NavDestination::FerroText, "FerroText IDE", ICON_CODE);
        let pdf_item = make_nav_item(NavDestination::PdfViewer, "PDF Viewer", ICON_PDF);
        let md_item = make_nav_item(NavDestination::MarkdownStudio, "Markdown", ICON_MARKDOWN);
        let voice_item = make_nav_item(NavDestination::VoiceStage, "Voice Stage", ICON_VOICE);
        let telem_item = make_nav_item(NavDestination::Telemetry, "Telemetry", ICON_TELEMETRY);
        let settings_item = make_nav_item(NavDestination::Settings, "Settings", ICON_SETTINGS);

        let menu = nav.menu_items();
        menu.add(Some(bv(chats_item.clone())));
        menu.add(Some(bv(contacts_item.clone())));
        menu.add(Some(bv(search_item.clone())));
        menu.add(Some(bv(NavigationViewItemSeparator::new())));
        menu.add(Some(bv(code_item.clone())));
        menu.add(Some(bv(pdf_item.clone())));
        menu.add(Some(bv(md_item.clone())));
        menu.add(Some(bv(voice_item.clone())));
        menu.add(Some(bv(telem_item.clone())));

        nav.footer_menu_items()
            .add(Some(bv(settings_item.clone())));

        // Mount reactive WorkspaceContent ONCE inside NavigationView
        let content_ctrl = rsx! {
            NavigationContentHost {
                state: state.clone(),
                dock_controller: dock_controller.clone(),
            }
        }
        .mount();
        nav.set_content(Some(bv(content_ctrl)));

        // Wire NavigationView item invocation -> AppState::navigate (auto-closes drawer on Mobile/Compact)
        let st_nav = state.clone();
        let nav_for_close = nav.clone();
        nav.item_invoked(move |args| {
            if let Some(container) = args.invoked_item_container() {
                if let Some(tag) = container
                    .tag()
                    .and_then(|b| b.downcast_ref::<String>().cloned())
                {
                    if let Some(dest) = NavDestination::from_tag(&tag) {
                        st_nav.navigate(dest);
                        if nav_for_close.is_pane_open() {
                            nav_for_close.set_is_pane_open(false);
                        }
                    }
                }
            }
        })
        .detach();

        let st_back = state.clone();
        nav.back_requested(move |_| {
            st_back.navigate_back();
        })
        .detach();

        let items_by_dest = vec![
            (NavDestination::Chats, chats_item.clone()),
            (NavDestination::Contacts, contacts_item),
            (NavDestination::Search, search_item),
            (NavDestination::FerroText, code_item),
            (NavDestination::PdfViewer, pdf_item),
            (NavDestination::MarkdownStudio, md_item),
            (NavDestination::VoiceStage, voice_item),
            (NavDestination::Telemetry, telem_item),
            (NavDestination::Settings, settings_item),
        ];

        let initial_mode = state.viewport_mode();
        apply_nav_viewport_mode(&nav, initial_mode, state.mobile_detail.get() != MobileDetail::None);

        Rc::new(NavShellHandles {
            nav_view: nav,
            chats_item,
            unread_badge: badge,
            items_by_dest,
            last_mode: std::cell::Cell::new(initial_mode),
        })
    });

    // Keep NavigationView mode, pane toggle visibility, InfoBadge, and selected item in sync!
    let in_mobile_detail = vp_mode == ViewportMode::Mobile && detail != MobileDetail::None;
    if nav_handles.last_mode.get() != vp_mode {
        nav_handles.last_mode.set(vp_mode);
        nav_handles.nav_view.set_is_pane_open(false);
    }
    apply_nav_viewport_mode(&nav_handles.nav_view, vp_mode, in_mobile_detail);

    if unread_total > 0 {
        nav_handles.unread_badge.set_numeric_value(unread_total as i32);
        nav_handles
            .chats_item
            .set_info_badge(Some(nav_handles.unread_badge.clone()));
    } else {
        nav_handles.chats_item.set_info_badge(None);
    }

    if let Some((_, active_item)) = nav_handles
        .items_by_dest
        .iter()
        .find(|(d, _)| *d == active_nav)
    {
        nav_handles
            .nav_view
            .set_selected_item(Some(bv(active_item.clone())));
    }

    Element::Existing(nav_handles.nav_view.clone().upcast())
}

fn apply_nav_viewport_mode(nav: &NavigationView, mode: ViewportMode, in_mobile_detail: bool) {
    match mode {
        ViewportMode::Mobile => {
            nav.set_pane_display_mode(NavigationViewPaneDisplayMode::LeftMinimal);
            // Hide NavigationView hamburger on pushed full-screen detail pages so Back arrow sits cleanly top-left!
            nav.set_is_pane_toggle_button_visible(!in_mobile_detail);
        }
        ViewportMode::Tablet | ViewportMode::Desktop => {
            nav.set_pane_display_mode(NavigationViewPaneDisplayMode::LeftCompact);
            nav.set_is_pane_toggle_button_visible(true);
        }
    }
}

/// Top-level FerroGram shell mounted inside the desktop `Window` or browser `MainView`.
#[component(rerender)]
pub fn MainShell(state: Rc<AppState>) -> Element {
    let _rev = state.revision.get();
    let theme = state.theme_preset.get();
    let p = theme.palette();
    let unlocked = state.is_workspace_unlocked();
    let show_login_settings = state.show_settings_on_login.get();
    let toast_msg = state.toast.get();
    let is_mobile = state.viewport_mode() == ViewportMode::Mobile;

    let st_resize = state.clone();

    rsx! {
        Grid {
            background: ThemePalette::color(p.window_bg),
            on_size_changed: move |args| {
                let sz = args.new_size();
                st_resize.update_viewport(sz.width, sz.height);
            },

            if !unlocked {
                if show_login_settings {
                    SettingsView { state: state.clone(), show_back_to_login: true }
                } else {
                    LoginView { state: state.clone() }
                }
            } else {
                NavigationWorkspaceShell { state: state.clone() }
            }

            // Unified Fluent 2 Floating Toast Pill anchored top-center clear of composer & nav bars
            if let Some(msg) = toast_msg {
                Border {
                    horizontal_alignment: HorizontalAlignment::Center,
                    vertical_alignment: VerticalAlignment::Top,
                    margin: (16.0, if !unlocked { 64.0 } else if is_mobile { 60.0 } else { 54.0 }, 16.0, 0.0),
                    background: ThemePalette::color(p.surface_elevated),
                    border_brush: ThemePalette::color(p.accent),
                    border_thickness: 1.0,
                    corner_radius: Radius::SURFACE,
                    padding: (14.0, 7.0),
                    StackPanel {
                        orientation: Orientation::Horizontal,
                        spacing: 10.0,
                        vertical_alignment: VerticalAlignment::Center,
                        TextBlock {
                            text: msg,
                            foreground: ThemePalette::color(p.text_primary),
                            font_size: 12.0,
                            font_weight: FontWeight::Medium,
                            vertical_alignment: VerticalAlignment::Center,
                        }
                        Button {
                            class: "fg-ghost",
                            min_width: 24.0,
                            min_height: 24.0,
                            padding: (3.0, 3.0),
                            on_click: {
                                let st = state.clone();
                                move |_| st.clear_toast()
                            },
                            { vector_icon(ICON_CLOSE, 13.0, p.text_secondary) }
                        }
                    }
                }
            }

            // Responsive Modal Overlay (New Chat dialog)
            ModalLayer { state: state }
        }
    }
}
