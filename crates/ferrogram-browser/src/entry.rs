//! The start of the application and what the page and the checks may ask it.

use crate::{camera, host};
use ferrodock::settings::DockSettings;
use ferrogram_app::{configure_ferrogram_fonts, configure_sight, tour, FerroGramApp};
use ferrogram_client::{client, ThemeChoice};
use ferrogram_controls::device_fonts;
use ferroui_base::logging::LogEventLevel;
use ferroui_browser::interop::canvas_helper::{
    RENDER_TARGET_KIND_SOFTWARE, RENDER_TARGET_KIND_WEB_GL, RENDER_TARGET_KIND_WEB_GPU,
};
use ferroui_browser::rendering::RenderStatistics;
use ferroui_browser::{BrowserPlatformOptions, BrowserRenderer, BrowserRenderingMode, BrowserWindowFallbackPolicy};
use ferroui_controls::AppBuilder;
use ferroui_fonts_inter::AppBuilderExtension;
use ferroui_media_browser::{BrowserTextureImporter, WebGlFrameProducer};
use ferroui_media_video_browser::BrowserVideoProvider;
use ferroui_platform_integration::browser::{register_progpu_renderer, BrowserAppBuilder};
use ferroui_progpu_integration::ProGpuApplicationExtensions;
use std::collections::HashMap;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// Prepares the scanner of the code previews.
#[wasm_bindgen(js_name = initializeScanner)]
pub async fn initialize_scanner() -> Result<(), JsValue> {
    ferroui_textmate::initialize_browser_oniguruma().await.map_err(|error| JsValue::from_str(&error.to_string()))
}

/// The parameters of an address, with their names in small letters.
fn parameters(address: &str) -> HashMap<String, String> {
    let query = address.split('#').next().and_then(|address| address.split_once('?')).map_or("", |(_, query)| query);
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
        .collect()
}

fn platform_options(mode: Option<&String>) -> BrowserPlatformOptions {
    use BrowserRenderingMode::{Software2D, WebGL2, WebGPU};
    BrowserPlatformOptions {
        renderer: BrowserRenderer::ProGpu,
        rendering_mode: match mode.map(|mode| mode.to_ascii_lowercase()).as_deref() {
            Some("webgpu") => vec![WebGPU],
            Some("webgl2") => vec![WebGL2],
            Some("software2d") => vec![Software2D],
            _ => vec![WebGPU, WebGL2, Software2D],
        },
        enable_browser_windows: true,
        browser_window_fallback: BrowserWindowFallbackPolicy::InPageOverlay,
        // It takes the clicks on notifications, also after the page is closed.
        register_ferro_service_worker: true,
        ..BrowserPlatformOptions::default()
    }
}

#[wasm_bindgen(js_name = runMain)]
pub fn run_main(address: &str) {
    let given = parameters(address);
    host::install();
    device_fonts::install(host::drawer());
    // The way back of the browser closes what is open, and leaves the page when nothing is.
    ferroui_browser::interop::navigation_helper::add_back_handler();
    ferrogram_app::player::set_decoders(|interop, budget| {
        let frames = WebGlFrameProducer::from_interop(interop, budget)?;
        Ok((Rc::new(BrowserVideoProvider { frames }), Rc::new(BrowserTextureImporter)))
    });
    if camera::can_film() {
        ferrogram_app::round::set_cameras(|interop, budget| {
            let frames = WebGlFrameProducer::from_interop(interop, budget)?;
            Ok((Rc::new(camera::PageCamera { frames }), Rc::new(BrowserTextureImporter)))
        });
    }
    register_progpu_renderer(|builder| {
        builder.use_progpu().use_text_shaping_subsystem(
            || {
                ferroui_progpu::initialize_text_shaping();
                device_fonts::add_shaper();
            },
            "ProGPU",
        )
    });
    if let (Some(id), Some(hash)) = (given.get("api_id"), given.get("api_hash")) {
        client().suggest_credentials(id, hash);
    }
    match given.get("theme").map(String::as_str) {
        Some("dark") => client().set(|settings| settings.theme = ThemeChoice::Dark),
        Some("light") => client().set(|settings| settings.theme = ThemeChoice::Light),
        _ => {}
    }
    if given.get("demo").is_some_and(|demo| demo == "1" || demo == "true") {
        client().open_demo();
    }
    DockSettings::set_use_managed_windows(true);
    let builder = configure_ferrogram_fonts(AppBuilder::configure::<FerroGramApp>().with_inter_font())
        .log_to_text_writer(std::io::stdout(), LogEventLevel::Error, &[])
        .use_platform_app_notifications()
        .use_platform_badge_notifications()
        .with_accessibility_settings();
    configure_sight(builder).start_browser_app_with_classic_desktop_lifetime("out", &[], Some(platform_options(given.get("renderingmode"))));
}

/// Goes to a place of the interface, for the checks.
#[wasm_bindgen(js_name = ferrogramGo)]
pub fn go(place: &str) -> bool {
    tour::go(place)
}

/// The place of a text on the screen as JSON, or `null`, for the checks.
#[wasm_bindgen(js_name = ferrogramPlace)]
pub fn place(text: &str) -> String {
    tour::place_of(text).map_or("null".into(), |(x, y)| format!("[{x:.1},{y:.1}]"))
}

/// The places of buttons without words and without a name, for the checks.
#[wasm_bindgen(js_name = ferrogramNameless)]
pub fn nameless() -> String {
    tour::nameless()
}

/// What the interface shows, as JSON, for the checks.
#[wasm_bindgen(js_name = ferrogramState)]
pub fn state() -> String {
    tour::state()
}

/// What was drawn and with what, as JSON, for the checks.
#[wasm_bindgen(js_name = ferrogramRendering)]
pub fn rendering() -> String {
    let drawn = RenderStatistics::current();
    let kind = match drawn.frame_kind {
        RENDER_TARGET_KIND_WEB_GPU => "webgpu",
        RENDER_TARGET_KIND_WEB_GL => "webgl",
        RENDER_TARGET_KIND_SOFTWARE => "software",
        _ => "none",
    };
    format!(
        r#"{{"renderer":"ProGPU","kind":"{kind}","frames":{},"width":{},"height":{}}}"#,
        drawn.frames, drawn.frame_width, drawn.frame_height
    )
}
