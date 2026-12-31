//! ProGPU WebGPU WebAssembly browser host for FerroGram.
//!
//! Renders the full mobile & desktop Telegram client (pure-Rust MTProto 2.0 over
//! `wss://*.web.telegram.org/apiws`, WinUI 3 `NavigationView`, custom theme, `FerroDock`,
//! 5 `TreeDataGrid` panels, `FerroText`, Markdown Studio, Pure-Rust PDF Viewer, Voice Stage)
//! onto WebGPU via FerroUI ProGPU with zero Skia/Vello/HarfBuzz/wgpu.

#![cfg_attr(target_os = "emscripten", no_main)]

#[cfg(target_os = "emscripten")]
mod browser_entry {
    use ferrogram_app::{
        active_state, configure_ferrogram_fonts, set_auto_connect_mtproto, set_http_fetcher,
        set_initial_api_credentials, set_initial_demo_mode, set_initial_preset, set_initial_theme,
        set_initial_viewport, set_platform_actions, set_renderer_label, set_socket_bridge,
        set_storage_bridge, FerroGramApp, NavDestination, PlatformActions, SocketBridge,
        SocketCallbacks, StorageBridge, ThemePreset, WorkspacePreset,
    };
    use ferrogram_core::{ChatId, HttpMethod, HttpRequest, HttpResponse};
    use ferrogram_dock::{
        DOC_INITIAL_CODE, DOC_INITIAL_MARKDOWN, DOC_INITIAL_PDF, PANE_SEARCH,
    };
    use ferrogram_mtproto::dc_endpoint;
    use ferrodock::settings::DockSettings;
    use ferroui_base::ferro_thread_local;
    use ferroui_base::logging::LogEventLevel;
    use ferroui_browser::interop::canvas_helper::{
        RENDER_TARGET_KIND_SOFTWARE, RENDER_TARGET_KIND_WEB_GL, RENDER_TARGET_KIND_WEB_GPU,
    };
    use ferroui_browser::rendering::RenderStatistics;
    use ferroui_browser::{
        BrowserPlatformOptions, BrowserRenderer, BrowserRenderingMode,
        BrowserWindowFallbackPolicy,
    };
    use ferroui_controls::AppBuilder;
    use ferroui_fonts_inter::AppBuilderExtension as InterFontExtension;
    use ferroui_platform_integration::browser::{register_progpu_renderer, BrowserAppBuilder};
    use ferroui_progpu_integration::ProGpuApplicationExtensions;
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace = globalThis, js_name = ferrogramFetch)]
        fn js_fetch(method: &str, url: &str, body_json: Option<&str>, on_done: &JsValue);

        #[wasm_bindgen(js_namespace = globalThis, js_name = ferrogramWsOpen)]
        fn js_ws_open(
            conn_id: f64,
            ws_url: &str,
            fallback_url: &str,
            on_open: &JsValue,
            on_bytes: &JsValue,
            on_error: &JsValue,
            on_close: &JsValue,
        );

        #[wasm_bindgen(js_namespace = globalThis, js_name = ferrogramWsSend)]
        fn js_ws_send(conn_id: f64, bytes: &[u8]);

        #[wasm_bindgen(js_namespace = globalThis, js_name = ferrogramWsClose)]
        fn js_ws_close(conn_id: f64);

        #[wasm_bindgen(js_namespace = globalThis, js_name = ferrogramStorageGet)]
        fn js_storage_get(key: &str) -> String;

        #[wasm_bindgen(js_namespace = globalThis, js_name = ferrogramStorageHas)]
        fn js_storage_has(key: &str) -> bool;

        #[wasm_bindgen(js_namespace = globalThis, js_name = ferrogramStorageSet)]
        fn js_storage_set(key: &str, value: &str);

        #[wasm_bindgen(js_namespace = globalThis, js_name = ferrogramStorageRemove)]
        fn js_storage_remove(key: &str);

        #[wasm_bindgen(js_namespace = globalThis, js_name = ferrogramCopyText)]
        fn js_copy_text(text: &str);

        #[wasm_bindgen(js_namespace = globalThis, js_name = ferrogramOpenUrl)]
        fn js_open_url(url: &str);

        #[wasm_bindgen(js_namespace = globalThis, js_name = ferrogramViewportWidth)]
        fn js_viewport_width() -> f64;

        #[wasm_bindgen(js_namespace = globalThis, js_name = ferrogramViewportHeight)]
        fn js_viewport_height() -> f64;
    }

    struct JsWsClosures {
        _on_open: Closure<dyn FnMut()>,
        _on_bytes: Closure<dyn FnMut(Vec<u8>)>,
        _on_error: Closure<dyn FnMut(String)>,
        _on_close: Closure<dyn FnMut(String)>,
    }

    ferro_thread_local! {
        static WS_CLOSURES: RefCell<HashMap<u64, JsWsClosures>> = RefCell::new(HashMap::new());
    }

    struct BrowserSocketBridge;

    impl SocketBridge for BrowserSocketBridge {
        fn open(&self, conn_id: u64, dc_id: i32, callbacks: SocketCallbacks) {
            let ep = dc_endpoint(dc_id);
            let ws_url = ep.ws_url;
            let fallback_url = ep.ws_fallback_url;
            let on_open_cb = callbacks.on_open;
            let on_bytes_cb = callbacks.on_bytes;
            let on_error_cb = callbacks.on_error;
            let on_close_cb = callbacks.on_close;

            let c_open = Closure::wrap(Box::new(move || {
                (on_open_cb)();
            }) as Box<dyn FnMut()>);

            let c_bytes = Closure::wrap(Box::new(move |data: Vec<u8>| {
                (on_bytes_cb)(data);
            }) as Box<dyn FnMut(Vec<u8>)>);

            let c_err = Closure::wrap(Box::new(move |err: String| {
                (on_error_cb)(err);
            }) as Box<dyn FnMut(String)>);

            let c_close = Closure::wrap(Box::new(move |reason: String| {
                (on_close_cb)(reason);
                WS_CLOSURES.with(|map| {
                    map.borrow_mut().remove(&conn_id);
                });
            }) as Box<dyn FnMut(String)>);

            js_ws_open(
                conn_id as f64,
                ws_url,
                fallback_url,
                c_open.as_ref(),
                c_bytes.as_ref(),
                c_err.as_ref(),
                c_close.as_ref(),
            );

            WS_CLOSURES.with(|map| {
                map.borrow_mut().insert(
                    conn_id,
                    JsWsClosures {
                        _on_open: c_open,
                        _on_bytes: c_bytes,
                        _on_error: c_err,
                        _on_close: c_close,
                    },
                );
            });
        }

        fn send(&self, conn_id: u64, bytes: Vec<u8>) {
            js_ws_send(conn_id as f64, &bytes);
        }

        fn close(&self, conn_id: u64) {
            js_ws_close(conn_id as f64);
            WS_CLOSURES.with(|map| {
                map.borrow_mut().remove(&conn_id);
            });
        }
    }

    struct BrowserStorageBridge;

    impl StorageBridge for BrowserStorageBridge {
        fn get(&self, key: &str) -> Option<String> {
            if js_storage_has(key) {
                Some(js_storage_get(key))
            } else {
                None
            }
        }

        fn set(&self, key: &str, value: &str) {
            js_storage_set(key, value);
        }

        fn remove(&self, key: &str) {
            js_storage_remove(key);
        }
    }

    struct BrowserPlatformActions;

    impl PlatformActions for BrowserPlatformActions {
        fn copy_text(&self, text: &str) {
            js_copy_text(text);
        }

        fn open_url(&self, url: &str) {
            js_open_url(url);
        }
    }

    fn install_browser_bridges() {
        set_socket_bridge(Rc::new(BrowserSocketBridge));
        set_storage_bridge(Rc::new(BrowserStorageBridge));
        set_platform_actions(Rc::new(BrowserPlatformActions));
        set_http_fetcher(Rc::new(|req: HttpRequest, callback| {
            let method = match req.method {
                HttpMethod::Get => "GET",
                HttpMethod::Post => "POST",
            };
            let cb = std::panic::AssertUnwindSafe(callback);
            let on_done = Closure::once_into_js(move |status: u16, body: String, err: String| {
                let callback = cb;
                if !err.is_empty() {
                    (callback.0)(Err(err));
                } else {
                    (callback.0)(Ok(HttpResponse { status, body }));
                }
            });
            js_fetch(method, &req.url, req.body_json.as_deref(), &on_done);
        }));
    }

    fn parse_query(href: &str) -> (BrowserPlatformOptions, bool) {
        let mut options = BrowserPlatformOptions {
            renderer: BrowserRenderer::ProGpu,
            rendering_mode: vec![
                BrowserRenderingMode::WebGPU,
                BrowserRenderingMode::WebGL2,
                BrowserRenderingMode::Software2D,
            ],
            enable_browser_windows: true,
            browser_window_fallback: BrowserWindowFallbackPolicy::InPageOverlay,
            ..BrowserPlatformOptions::default()
        };
        let mut managed_windows = false;

        let mut query_api_id: i32 = 0;
        let mut query_api_hash = String::new();

        if let Some((_, query)) = href.split_once('?') {
            let query = query.split('#').next().unwrap_or(query);
            for pair in query.split('&') {
                let Some((k, v)) = pair.split_once('=') else {
                    continue;
                };
                let key = k.trim().to_ascii_lowercase();
                let val = v.trim();
                match key.as_str() {
                    "demo" => {
                        let enabled = val.eq_ignore_ascii_case("true") || val == "1";
                        set_initial_demo_mode(enabled);
                    }
                    "api_id" | "apiid" => {
                        if let Ok(id) = val.parse::<i32>() {
                            query_api_id = id;
                        }
                    }
                    "api_hash" | "apihash" => {
                        query_api_hash = val.to_string();
                    }
                    "theme" | "themevariant" => {
                        if let Some(preset) = ThemePreset::from_name(val) {
                            set_initial_theme(preset);
                        }
                    }
                    "layout" | "preset" => match val.to_ascii_lowercase().as_str() {
                        "classic" => set_initial_preset(WorkspacePreset::TelegramClassic),
                        "ide" | "dev" => set_initial_preset(WorkspacePreset::DeveloperIde),
                        "docs" | "pdf" => set_initial_preset(WorkspacePreset::DocumentStudio),
                        "focus" => set_initial_preset(WorkspacePreset::FocusChat),
                        _ => {}
                    },
                    "managedwindows" => {
                        managed_windows = val.eq_ignore_ascii_case("true") || val == "1";
                    }
                    "renderingmode" => {
                        if val.eq_ignore_ascii_case("Software2D") {
                            options.rendering_mode = vec![BrowserRenderingMode::Software2D];
                        } else if val.eq_ignore_ascii_case("WebGPU") {
                            options.rendering_mode = vec![BrowserRenderingMode::WebGPU];
                        }
                    }
                    _ => {}
                }
            }
        }
        if query_api_id > 0 && !query_api_hash.is_empty() {
            set_initial_api_credentials(query_api_id, query_api_hash);
        }
        // Auto-negotiate encrypted MTProto 2.0 DH handshake on live https:// origins (GitHub Pages),
        // while keeping local http://127.0.0.1 headless CI smoke runs 100% deterministic & offline-safe.
        if href.starts_with("https://") {
            set_auto_connect_mtproto(true);
        }
        (options, managed_windows)
    }

    /// Initializes the TextMate Oniguruma WASM scanner before `runMain` starts the UI so
    /// FerroText and Markdown syntax highlighting run at full speed with zero fallbacks.
    #[wasm_bindgen(js_name = initializeScanner)]
    pub async fn initialize_scanner() -> Result<(), JsValue> {
        ferroui_textmate::initialize_browser_oniguruma()
            .await
            .map_err(|error| JsValue::from_str(&error.to_string()))
    }

    /// Entry point invoked by `wwwroot/main.js` after Brotli WASM decode, scanner init,
    /// and Inter font preload.
    #[wasm_bindgen(js_name = runMain)]
    pub fn run_main(href: &str) {
        register_progpu_renderer(|builder| builder.use_progpu());
        install_browser_bridges();
        set_renderer_label("ProGPU WebGPU");
        set_initial_viewport(js_viewport_width(), js_viewport_height());

        let (options, managed_windows) = parse_query(href);
        DockSettings::set_use_managed_windows(managed_windows);

        configure_ferrogram_fonts(AppBuilder::configure::<FerroGramApp>().with_inter_font())
            .log_to_text_writer(std::io::stdout(), LogEventLevel::Warning, &[])
            .start_browser_app_with_classic_desktop_lifetime("out", &[], Some(options));
    }

    /// Returns JSON workspace diagnostics for automated browser smoke verification.
    #[wasm_bindgen(js_name = ferrogramState)]
    pub fn ferrogram_state() -> String {
        active_state()
            .map(|st| st.diagnostic_json())
            .unwrap_or_else(|| "{\"ready\":false}".to_string())
    }

    /// Returns ProGPU rendering statistics (`frames`, `kind`, `size`).
    #[wasm_bindgen(js_name = ferrogramRendering)]
    pub fn ferrogram_rendering() -> String {
        let stats = RenderStatistics::current();
        let kind = match stats.frame_kind {
            RENDER_TARGET_KIND_WEB_GPU => "webgpu",
            RENDER_TARGET_KIND_WEB_GL => "webgl",
            RENDER_TARGET_KIND_SOFTWARE => "software",
            _ => "none",
        };
        format!(
            "renderer=ProGPU;frames={};kind={kind};size={}x{};",
            stats.frames, stats.frame_width, stats.frame_height
        )
    }

    /// Updates FerroGram's responsive viewport dimensions from JS resize / orientation events.
    #[wasm_bindgen(js_name = ferrogramSetViewport)]
    pub fn ferrogram_set_viewport(width: f64, height: f64) -> bool {
        let Some(st) = active_state() else {
            return false;
        };
        st.update_viewport(width, height);
        true
    }

    /// Toggles Demo Mode ON/OFF (mirrors the Settings ToggleSwitch).
    #[wasm_bindgen(js_name = ferrogramSetDemoMode)]
    pub fn ferrogram_set_demo_mode(enabled: bool) -> bool {
        let Some(st) = active_state() else {
            return false;
        };
        st.set_demo_mode(enabled);
        true
    }

    /// Opens or closes Settings directly from the Real Telegram Login screen.
    #[wasm_bindgen(js_name = ferrogramOpenSettingsOnLogin)]
    pub fn ferrogram_open_settings_on_login(open: bool) -> bool {
        let Some(st) = active_state() else {
            return false;
        };
        st.show_settings_on_login.set(open);
        st.bump();
        true
    }

    /// Navigates the WinUI 3 NavigationView to a destination tag (`chats`, `contacts`, `search`,
    /// `code`, `pdf`, `markdown`, `voice`, `telemetry`, `settings`).
    #[wasm_bindgen(js_name = ferrogramNavigate)]
    pub fn ferrogram_navigate(tag: &str) -> bool {
        let Some(st) = active_state() else {
            return false;
        };
        let Some(dest) = NavDestination::from_tag(tag) else {
            return false;
        };
        st.navigate(dest);
        true
    }

    /// Switches the WinUI 3 custom theme preset from JS / automated tests.
    #[wasm_bindgen(js_name = ferrogramSetTheme)]
    pub fn ferrogram_set_theme(name: &str) -> bool {
        let Some(preset) = ThemePreset::from_name(name) else {
            return false;
        };
        let Some(st) = active_state() else {
            return false;
        };
        st.set_theme(preset);
        true
    }

    /// Switches the FerroDock workspace layout preset from JS / automated tests.
    #[wasm_bindgen(js_name = ferrogramSetLayout)]
    pub fn ferrogram_set_layout(name: &str) -> bool {
        let preset = match name.to_ascii_lowercase().as_str() {
            "classic" => WorkspacePreset::TelegramClassic,
            "ide" | "dev" => WorkspacePreset::DeveloperIde,
            "docs" | "pdf" => WorkspacePreset::DocumentStudio,
            "focus" => WorkspacePreset::FocusChat,
            _ => return false,
        };
        let Some(st) = active_state() else {
            return false;
        };
        st.set_layout_preset(preset);
        true
    }

    /// Opens a well-known workbench tab (`code`, `pdf`, `markdown`, `search`, `settings`, or `chat:<id>`).
    #[wasm_bindgen(js_name = ferrogramOpenPane)]
    pub fn ferrogram_open_pane(target: &str) -> bool {
        let Some(st) = active_state() else {
            return false;
        };
        use ferrogram_app::ModalKind;
        use ferrogram_dock::{PANE_SHARED_FILES, PANE_TELEMETRY, PANE_VOICE_STAGE};
        if let Some(draft_text) = target.strip_prefix("draft:") {
            let active_chat = st.workspace.borrow().active_chat_id;
            st.set_chat_draft(active_chat, draft_text.to_string());
            st.bump();
            return true;
        }
        match target.to_ascii_lowercase().as_str() {
            "code" | "ferrotext" => {
                if let Some(d) = st.dock.borrow().as_ref() {
                    d.open_or_focus_document(DOC_INITIAL_CODE, "FerroText: browser_progpu.rs");
                }
                st.navigate(NavDestination::FerroText);
                true
            }
            "pdf" => {
                if let Some(d) = st.dock.borrow().as_ref() {
                    d.open_or_focus_document(DOC_INITIAL_PDF, "PDF: ProGPU Architecture");
                }
                st.navigate(NavDestination::PdfViewer);
                true
            }
            "markdown" | "md" => {
                if let Some(d) = st.dock.borrow().as_ref() {
                    d.open_or_focus_document(DOC_INITIAL_MARKDOWN, "Markdown Studio");
                }
                st.navigate(NavDestination::MarkdownStudio);
                true
            }
            "search" => {
                if let Some(d) = st.dock.borrow().as_ref() {
                    d.focus_tool(PANE_SEARCH);
                }
                st.navigate(NavDestination::Search);
                true
            }
            "voice" => {
                if let Some(d) = st.dock.borrow().as_ref() {
                    d.focus_tool(PANE_VOICE_STAGE);
                }
                st.navigate(NavDestination::VoiceStage);
                true
            }
            "telemetry" => {
                if let Some(d) = st.dock.borrow().as_ref() {
                    d.focus_tool(PANE_TELEMETRY);
                }
                st.navigate(NavDestination::Telemetry);
                true
            }
            "shared" => {
                if let Some(d) = st.dock.borrow().as_ref() {
                    d.focus_tool(PANE_SHARED_FILES);
                }
                true
            }
            "settings" => {
                st.navigate(NavDestination::Settings);
                true
            }
            "modal:new_chat" => {
                st.active_modal.set(ModalKind::NewChat);
                st.bump();
                true
            }
            "modal:close" => {
                st.active_modal.set(ModalKind::None);
                st.bump();
                true
            }
            other if other.starts_with("chat:") => {
                if let Ok(id) = other.trim_start_matches("chat:").parse::<u64>() {
                    st.open_chat(ChatId(id), None);
                    return true;
                }
                false
            }
            other if other.starts_with("voice:") => {
                let act = match other.trim_start_matches("voice:") {
                    "mute" => "mute",
                    "deafen" => "deafen",
                    "hand" => "hand",
                    "screen" => "screen",
                    "toggle_join" => "toggle_join",
                    _ => return false,
                };
                st.handle_voice_control(act);
                true
            }
            other if other.starts_with("draft:") => {
                let active_chat = st.workspace.borrow().active_chat_id;
                st.set_chat_draft(active_chat, other.trim_start_matches("draft:").to_string());
                st.bump();
                true
            }
            "pdf:extract" => {
                st.extract_active_pdf_page_1();
                true
            }
            _ => false,
        }
    }

    /// Sends a text message to the active chat via the full composer submit pipeline.
    #[wasm_bindgen(js_name = ferrogramSendMessage)]
    pub fn ferrogram_send_message(text: &str) -> bool {
        let Some(st) = active_state() else {
            return false;
        };
        st.send_quick_text(text.to_string());
        true
    }
}

#[cfg(not(target_os = "emscripten"))]
fn main() {
    println!("Build FerroGram for the browser with: FERROUI_BROWSER_WORKSPACE=$PWD FerroUI/scripts/build-browser.sh ferrogram-browser --brotli");
}
