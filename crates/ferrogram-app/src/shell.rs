//! Main declarative `MainShell` composition root uniting the WinUI 3 Command Bar,
//! multi-pane `FerroDock` workspace, all 5 `TreeDataGrid` views, `FerroText`, `PDF Viewer`,
//! `Markdown Studio`, `Voice Stage`, Status Bar, and Modal Overlays.

use crate::modals::ModalLayer;
use crate::state::{AppState, ModalKind};
use ferrogram_code::{CodeActionCallback, CodeWorkbenchView};
use ferrogram_controls::search_tree_grid::SearchQueryProvider;
use ferrogram_controls::{
    ActivityTelemetryGrid, ChatSelectCallback, ChatThreadView, ChatToggleCallback, ChatTreeGrid,
    ComposerSubmitCallback, ContactSelectCallback, ContactsTreeGrid, FolderSelectCallback,
    GlobalSearchTreeGrid, MessageActionCallback, OpenArtifactCallback, SharedFilesTreeGrid,
    VoiceControlCallback, VoiceStagePanel,
};
use ferrogram_core::ChatId;
use ferrogram_dock::{
    FerroGramDockController, WorkspacePreset, DOC_INITIAL_CODE, DOC_INITIAL_MARKDOWN,
    DOC_INITIAL_PDF, PANE_CHATS, PANE_CONTACTS, PANE_SEARCH, PANE_SHARED_FILES, PANE_TELEMETRY,
    PANE_VOICE_STAGE,
};
use ferrogram_markdown::{MarkdownPublishCallback, MarkdownStudioView};
use ferrogram_pdf::PdfDocumentViewer;
use ferrogram_theme::ThemePalette;
use ferroui_base::layout::{HorizontalAlignment, Orientation, VerticalAlignment};
use ferroui_base::media::FontWeight;
use ferroui_view::prelude::*;
use std::rc::Rc;

/// Renders a single FerroDock pane reactively inside a `ComponentHost`.
#[component(rerender)]
fn DockPaneView(state: Rc<AppState>, pane_id: String) -> Element {
    // Subscribe to reactive signals so every dock pane updates cleanly on mutations/theme switches
    let _rev = state.revision.get();
    let theme = state.theme_preset.get();
    let p = theme.palette();

    match pane_id.as_str() {
        PANE_CHATS => {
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
                    on_select_folder: FolderSelectCallback::new(move |fid| st_f.select_folder(fid)),
                    on_select_chat: ChatSelectCallback::new(move |cid, tid| st_c.open_chat(cid, tid)),
                }
            }
        }
        PANE_CONTACTS => {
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
        PANE_SHARED_FILES => {
            let (chat_opt, artifacts) = {
                let ws = state.workspace.borrow();
                let cid = ws.active_chat_id;
                (
                    ws.chat(cid).cloned(),
                    ws.collect_shared_artifacts(cid),
                )
            };
            if let Some(chat) = chat_opt {
                let st = state.clone();
                rsx! {
                    SharedFilesTreeGrid {
                        chat: chat,
                        artifacts: artifacts,
                        theme: theme,
                        on_open_artifact: OpenArtifactCallback::new(move |req| st.open_artifact(req)),
                    }
                }
            } else {
                rsx! { Border { padding: 14.0, TextBlock { text: "Select a chat to inspect shared files.", foreground: ThemePalette::color(p.text_secondary) } } }
            }
        }
        PANE_SEARCH => {
            let st_provider = state.clone();
            let st_jump = state.clone();
            rsx! {
                GlobalSearchTreeGrid {
                    initial_query: String::new(),
                    theme: theme,
                    search_provider: SearchQueryProvider(Rc::new(move |q| {
                        st_provider.workspace.borrow().search_all(q)
                    })),
                    on_jump_to_chat: ChatSelectCallback::new(move |cid, tid| st_jump.open_chat(cid, tid)),
                }
            }
        }
        PANE_TELEMETRY => {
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
        PANE_VOICE_STAGE => {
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
        id if id.starts_with("chat:") => {
            let raw_id = id.trim_start_matches("chat:").parse::<u64>().unwrap_or(1001);
            let chat_opt = state.workspace.borrow().chat(ChatId(raw_id)).cloned();
            if let Some(chat) = chat_opt {
                let st_topic = state.clone();
                let st_msg = state.clone();
                let st_comp = state.clone();
                let st_art = state.clone();
                let st_tog = state.clone();
                rsx! {
                    ChatThreadView {
                        chat: chat,
                        theme: theme,
                        on_select_topic: ChatSelectCallback::new(move |cid, tid| st_topic.open_chat(cid, tid)),
                        on_message_action: MessageActionCallback::new(move |cid, act| st_msg.handle_message_action(cid, act)),
                        on_composer_submit: ComposerSubmitCallback::new(move |cid, sub| st_comp.handle_composer_submit(cid, sub)),
                        on_open_artifact: OpenArtifactCallback::new(move |req| st_art.open_artifact(req)),
                        on_chat_toggle: ChatToggleCallback::new(move |cid, act| st_tog.handle_chat_toggle(cid, act)),
                    }
                }
            } else {
                rsx! { Border { padding: 20.0, TextBlock { text: "Conversation not found.", foreground: ThemePalette::color(p.text_secondary) } } }
            }
        }
        id if id.starts_with("code:") => {
            let key = id.trim_start_matches("code:");
            let doc_opt = state.code_docs.borrow().get(key).cloned();
            if let Some(doc) = doc_opt {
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
                rsx! { Border { padding: 20.0, TextBlock { text: "Code document unavailable.", foreground: ThemePalette::color(p.text_secondary) } } }
            }
        }
        id if id.starts_with("pdf:") => {
            let key = id.trim_start_matches("pdf:");
            let doc_opt = state.pdf_docs.borrow().get(key).cloned();
            if let Some(doc) = doc_opt {
                rsx! {
                    PdfDocumentViewer {
                        doc_id: doc.id,
                        title: doc.title,
                        filename: doc.filename,
                        bytes: doc.bytes,
                        theme: theme,
                    }
                }
            } else {
                rsx! { Border { padding: 20.0, TextBlock { text: "PDF document unavailable.", foreground: ThemePalette::color(p.text_secondary) } } }
            }
        }
        id if id.starts_with("md:") => {
            let key = id.trim_start_matches("md:");
            let doc_opt = state.md_docs.borrow().get(key).cloned();
            if let Some(doc) = doc_opt {
                let st = state.clone();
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
                rsx! { Border { padding: 20.0, TextBlock { text: "Markdown document unavailable.", foreground: ThemePalette::color(p.text_secondary) } } }
            }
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

/// Top-level FerroGram shell mounted inside the desktop `Window` or browser `MainView`.
#[component(rerender)]
pub fn MainShell(state: Rc<AppState>) -> Element {
    let _rev = state.revision.get();
    let theme = state.theme_preset.get();
    let p = theme.palette();
    let active_layout = state.layout_preset.get();
    let compact = state.compact_density.get();
    let toast = state.toast.get();

    // Instantiate FerroDock once and retain it across rerenders via use_hook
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

    let (unread_total, active_title, conn_label) = {
        let ws = state.workspace.borrow();
        let title = ws
            .chat(ws.active_chat_id)
            .map(|c| c.title.clone())
            .unwrap_or_else(|| "FerroGram".to_string());
        (ws.total_unread(), title, ws.connection_mode.short_label())
    };
    let open_tabs = dock_controller.document_tab_count();
    let renderer_name = state.renderer_label.borrow().clone();

    rsx! {
        Grid {
            background: ThemePalette::color(p.window_bg),

            // ── Primary Shell Grid (Command Bar + FerroDock + Status Bar) ────────────────────
            Grid {
                row_definitions: [auto(), star(1.0), auto()],

                // 1. WinUI 3 Top Command & Navigation Bar
                Border {
                    Grid.row: 0,
                    background: ThemePalette::color(p.header_bg),
                    border_brush: ThemePalette::color(p.border_subtle),
                    border_thickness: (0.0, 0.0, 0.0, 1.0),
                    padding: if compact { (10.0, 4.0) } else { (14.0, 7.0) },
                    Grid {
                        column_definitions: [star(1.0), auto()],
                        // Left: Brand + FerroDock Workspace Presets
                        StackPanel {
                            Grid.column: 0,
                            orientation: Orientation::Horizontal,
                            spacing: 10.0,
                            vertical_alignment: VerticalAlignment::Center,

                            // Telegram × FerroUI Brand Emblem
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 7.0,
                                vertical_alignment: VerticalAlignment::Center,
                                Border {
                                    width: 28.0,
                                    height: 28.0,
                                    corner_radius: 8.0,
                                    background: ThemePalette::color(p.accent),
                                    TextBlock {
                                        text: "►",
                                        foreground: ThemePalette::color(p.text_on_accent),
                                        font_weight: FontWeight::Bold,
                                        font_size: 13.5,
                                        horizontal_alignment: HorizontalAlignment::Center,
                                        vertical_alignment: VerticalAlignment::Center,
                                    }
                                }
                                TextBlock {
                                    text: "FerroGram",
                                    foreground: ThemePalette::color(p.text_primary),
                                    font_weight: FontWeight::Bold,
                                    font_size: 15.0,
                                    vertical_alignment: VerticalAlignment::Center,
                                }
                                Border {
                                    background: ThemePalette::color(p.accent_subtle),
                                    border_brush: ThemePalette::color(p.accent),
                                    border_thickness: 1.0,
                                    corner_radius: 5.0,
                                    padding: (5.0, 1.5),
                                    vertical_alignment: VerticalAlignment::Center,
                                    TextBlock {
                                        text: "ProGPU",
                                        foreground: ThemePalette::color(p.accent_light),
                                        font_weight: FontWeight::Bold,
                                        font_size: 10.0,
                                    }
                                }
                            }

                            Border {
                                width: 1.0,
                                height: 20.0,
                                background: ThemePalette::color(p.divider),
                            }

                            // FerroDock Layout Preset Selector
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 4.0,
                                vertical_alignment: VerticalAlignment::Center,
                                for preset in WorkspacePreset::ALL {
                                    Button {
                                        key: preset.short_label(),
                                        class: if preset == active_layout { "fg-pill-active" } else { "fg-ghost" },
                                        padding: (8.0, 3.0),
                                        font_size: 11.5,
                                        on_click: {
                                            let st = state.clone();
                                            move |_| st.set_layout_preset(preset)
                                        },
                                        { preset.short_label() }
                                    }
                                }
                            }
                        }

                        // Right: Workbench Launchers + Theme + New Chat + Connect Telegram
                        StackPanel {
                            Grid.column: 1,
                            orientation: Orientation::Horizontal,
                            spacing: 6.0,
                            margin: (10.0, 0.0, 0.0, 0.0),
                            vertical_alignment: VerticalAlignment::Center,

                            Button {
                                class: "fg-ghost",
                                padding: (8.0, 4.0),
                                font_size: 11.5,
                                on_click: {
                                    let ctrl = dock_controller.clone();
                                    move |_| ctrl.open_or_focus_document(DOC_INITIAL_CODE, "FerroText: browser_progpu.rs")
                                },
                                "</> FerroText"
                            }
                            Button {
                                class: "fg-ghost",
                                padding: (8.0, 4.0),
                                font_size: 11.5,
                                on_click: {
                                    let ctrl = dock_controller.clone();
                                    move |_| ctrl.open_or_focus_document(DOC_INITIAL_PDF, "PDF: ProGPU Architecture")
                                },
                                "⬒ PDF"
                            }
                            Button {
                                class: "fg-ghost",
                                padding: (8.0, 4.0),
                                font_size: 11.5,
                                on_click: {
                                    let ctrl = dock_controller.clone();
                                    move |_| ctrl.open_or_focus_document(DOC_INITIAL_MARKDOWN, "Markdown Studio")
                                },
                                "◆ Markdown"
                            }
                            Button {
                                class: "fg-ghost",
                                padding: (8.0, 4.0),
                                font_size: 11.5,
                                on_click: {
                                    let ctrl = dock_controller.clone();
                                    move |_| ctrl.focus_tool(PANE_SEARCH)
                                },
                                "⌘ Search"
                            }

                            Border {
                                width: 1.0,
                                height: 20.0,
                                background: ThemePalette::color(p.divider),
                            }

                            Button {
                                class: "fg-pill",
                                padding: (8.0, 4.0),
                                font_size: 11.5,
                                on_click: {
                                    let st = state.clone();
                                    move |_| st.set_theme(theme.next())
                                },
                                { format!("❖ {}", theme.short_name()) }
                            }
                            Button {
                                class: "fg-ghost",
                                padding: (8.0, 4.0),
                                font_size: 11.5,
                                on_click: {
                                    let st = state.clone();
                                    move |_| st.active_modal.set(ModalKind::NewChat)
                                },
                                "+ Chat"
                            }
                            Button {
                                class: "fg-ghost",
                                padding: (8.0, 4.0),
                                font_size: 11.5,
                                on_click: {
                                    let st = state.clone();
                                    move |_| st.active_modal.set(ModalKind::Settings)
                                },
                                "Prefs"
                            }
                            Button {
                                class: "fg-accent",
                                padding: (10.0, 4.0),
                                font_size: 11.5,
                                font_weight: FontWeight::SemiBold,
                                on_click: {
                                    let st = state.clone();
                                    move |_| st.active_modal.set(ModalKind::ConnectTelegram)
                                },
                                "Connect"
                            }
                        }
                    }
                }

                // 2. Main Multi-Pane FerroDock Control
                Border {
                    Grid.row: 1,
                    background: ThemePalette::color(p.window_bg),
                    padding: (4.0, 2.0, 4.0, 2.0),
                    { Element::Existing(dock_controller.dock_control().upcast()) }
                }

                // 3. WinUI 3 Bottom Telemetry & Status Bar
                Border {
                    Grid.row: 2,
                    background: ThemePalette::color(p.header_bg),
                    border_brush: ThemePalette::color(p.border_subtle),
                    border_thickness: (0.0, 1.0, 0.0, 0.0),
                    padding: (12.0, 4.0),
                    Grid {
                        column_definitions: [star(1.0), auto()],
                        StackPanel {
                            Grid.column: 0,
                            orientation: Orientation::Horizontal,
                            spacing: 14.0,
                            vertical_alignment: VerticalAlignment::Center,
                            StackPanel {
                                orientation: Orientation::Horizontal,
                                spacing: 5.0,
                                vertical_alignment: VerticalAlignment::Center,
                                Border {
                                    width: 7.0,
                                    height: 7.0,
                                    corner_radius: 3.5,
                                    background: ThemePalette::color(p.online_green),
                                }
                                TextBlock {
                                    text: conn_label,
                                    foreground: ThemePalette::color(p.text_primary),
                                    font_size: 11.0,
                                    font_weight: FontWeight::SemiBold,
                                }
                            }
                            TextBlock {
                                text: format!("Active: {active_title}"),
                                foreground: ThemePalette::color(p.text_secondary),
                                font_size: 11.0,
                            }
                            TextBlock {
                                text: format!("Unread: {unread_total} · Dock Tabs: {open_tabs}"),
                                foreground: ThemePalette::color(p.text_tertiary),
                                font_size: 11.0,
                            }
                            if let Some(msg) = toast {
                                Border {
                                    background: ThemePalette::color(p.accent_subtle),
                                    corner_radius: 4.0,
                                    padding: (7.0, 1.0),
                                    TextBlock {
                                        text: msg,
                                        foreground: ThemePalette::color(p.accent_light),
                                        font_size: 11.0,
                                        font_weight: FontWeight::SemiBold,
                                    }
                                }
                            }
                        }

                        StackPanel {
                            Grid.column: 1,
                            orientation: Orientation::Horizontal,
                            spacing: 14.0,
                            margin: (14.0, 0.0, 0.0, 0.0),
                            vertical_alignment: VerticalAlignment::Center,
                            TextBlock {
                                text: format!(
                                    "WinUI 3 ({} · {})",
                                    theme.label(),
                                    if compact { "Compact" } else { "Normal" }
                                ),
                                foreground: ThemePalette::color(p.text_secondary),
                                font_size: 11.0,
                            }
                            TextBlock {
                                text: format!("Renderer: {renderer_name}"),
                                foreground: ThemePalette::color(p.accent_light),
                                font_weight: FontWeight::SemiBold,
                                font_size: 11.0,
                            }
                        }
                    }
                }
            }

            // ── Modal Dialog Layer ───────────────────────────────────────────────────────────
            ModalLayer { state: state }
        }
    }
}
