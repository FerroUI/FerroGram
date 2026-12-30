//! ProGPU WebGPU WebAssembly browser host for FerroGram.
//!
//! Renders the entire Telegram client (WinUI 3 custom theme, FerroDock multi-pane workspace,
//! 5 TreeDataGrid panels, FerroText code workbench, Markdown Studio, Pure-Rust PDF Viewer,
//! Voice Stage) onto WebGPU via FerroUI ProGPU with zero Skia/Vello/HarfBuzz/wgpu.

#![cfg_attr(target_os = "emscripten", no_main)]

#[cfg(target_os = "emscripten")]
mod browser_entry {
    use ferrogram_app::{
        active_state, configure_ferrogram_fonts, set_http_fetcher, set_initial_preset,
        set_initial_theme, set_renderer_label, FerroGramApp, ThemePreset, WorkspacePreset,
    };
    use ferrogram_core::{ChatId, HttpMethod, HttpRequest, HttpResponse};
    use ferrogram_dock::{
        DOC_INITIAL_CODE, DOC_INITIAL_MARKDOWN, DOC_INITIAL_PDF, PANE_SEARCH,
    };
    use ferrodock::settings::DockSettings;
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
    use std::rc::Rc;
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen]
    extern "C" {
        #[wasm_bindgen(js_namespace = globalThis, js_name = ferrogramFetch)]
        fn js_fetch(method: &str, url: &str, body_json: Option<&str>, on_done: &JsValue);
    }

    fn install_browser_http_bridge() {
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

        if let Some((_, query)) = href.split_once('?') {
            let query = query.split('#').next().unwrap_or(query);
            for pair in query.split('&') {
                let Some((k, v)) = pair.split_once('=') else {
                    continue;
                };
                let key = k.trim().to_ascii_lowercase();
                let val = v.trim();
                match key.as_str() {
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
        install_browser_http_bridge();
        set_renderer_label("ProGPU WebGPU");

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

    /// Opens a well-known workbench tab (`code`, `pdf`, `markdown`, `search`, or `chat:<id>`).
    #[wasm_bindgen(js_name = ferrogramOpenPane)]
    pub fn ferrogram_open_pane(target: &str) -> bool {
        let Some(st) = active_state() else {
            return false;
        };
        match target.to_ascii_lowercase().as_str() {
            "code" | "ferrotext" => {
                if let Some(d) = st.dock.borrow().as_ref() {
                    d.open_or_focus_document(DOC_INITIAL_CODE, "FerroText: browser_progpu.rs");
                }
                true
            }
            "pdf" => {
                if let Some(d) = st.dock.borrow().as_ref() {
                    d.open_or_focus_document(DOC_INITIAL_PDF, "PDF: ProGPU Architecture");
                }
                true
            }
            "markdown" | "md" => {
                if let Some(d) = st.dock.borrow().as_ref() {
                    d.open_or_focus_document(DOC_INITIAL_MARKDOWN, "Markdown Studio");
                }
                true
            }
            "search" => {
                if let Some(d) = st.dock.borrow().as_ref() {
                    d.focus_tool(PANE_SEARCH);
                }
                true
            }
            other if other.starts_with("chat:") => {
                if let Ok(id) = other.trim_start_matches("chat:").parse::<u64>() {
                    st.open_chat(ChatId(id), None);
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    /// Sends a text message to the active chat (for end-to-end browser verification).
    #[wasm_bindgen(js_name = ferrogramSendMessage)]
    pub fn ferrogram_send_message(text: &str) -> bool {
        let Some(st) = active_state() else {
            return false;
        };
        let active_chat = st.workspace.borrow().active_chat_id;
        st.workspace
            .borrow_mut()
            .send_message(active_chat, text.to_string(), None, None, None);
        st.bump();
        true
    }
}

#[cfg(not(target_os = "emscripten"))]
fn main() {
    println!("Build FerroGram for the browser with: FERROUI_BROWSER_WORKSPACE=$PWD FerroUI/scripts/build-browser.sh ferrogram-browser --brotli");
}
