//! FerroGram for macOS, Linux and Windows, drawn by ProGPU.
//!
//! `--demo` opens the demo. `--shot <file.png> [--size=WxH] [--go=<place>]...` draws the window
//! without a screen, after it went to each place of `ferrogram_app::tour`.

mod host;

use ferrogram_app::{configure_ferrogram_fonts, tour, FerroGramApp};
use ferroui_base::logging::LogEventLevel;
use ferroui_base::threading::Dispatcher;
use ferroui_controls::AppBuilder;
use ferroui_fonts_inter::AppBuilderExtension;
use ferroui_progpu_integration::ProGpuApplicationExtensions;
use std::process::ExitCode;
use std::rc::Rc;

fn base_builder() -> AppBuilder {
    configure_ferrogram_fonts(AppBuilder::configure::<FerroGramApp>().with_inter_font()).log_to_text_writer(
        std::io::stdout(),
        LogEventLevel::Warning,
        &[],
    )
}

#[cfg(target_os = "macos")]
fn with_platform(builder: AppBuilder, software: bool) -> AppBuilder {
    use ferroui_native::{FerroNativePlatformOptions, FerroNativeRenderingMode};
    use ferroui_platform_integration::FerroNativePlatformExtensions;
    let mut rendering_mode = vec![FerroNativeRenderingMode::Software];
    if !software {
        rendering_mode.insert(0, FerroNativeRenderingMode::Metal);
    }
    builder
        .with(Rc::new(FerroNativePlatformOptions { rendering_mode, ..FerroNativePlatformOptions::default() }))
        .use_ferro_native()
}

#[cfg(target_os = "linux")]
fn with_platform(builder: AppBuilder, software: bool) -> AppBuilder {
    use ferroui_platform_integration::FerroX11PlatformExtensions;
    use ferroui_x11::{X11PlatformOptions, X11RenderingMode};
    let mut rendering_mode = vec![X11RenderingMode::Software];
    if !software {
        rendering_mode.insert(0, X11RenderingMode::Glx);
    }
    builder
        .with(Rc::new(X11PlatformOptions {
            rendering_mode,
            wm_class: Some("FerroGram".to_owned()),
            use_retained_framebuffer: Some(true),
            use_x_shm_framebuffer: Some(true),
            ..X11PlatformOptions::default()
        }))
        .use_x11()
}

#[cfg(windows)]
fn with_platform(builder: AppBuilder, software: bool) -> AppBuilder {
    use ferroui_platform_integration::Win32ApplicationExtensions;
    use ferroui_win32::{Win32PlatformOptions, Win32RenderingMode};
    let mut rendering_mode = vec![Win32RenderingMode::Software];
    if !software {
        rendering_mode.insert(0, Win32RenderingMode::Wgl);
    }
    builder.with(Rc::new(Win32PlatformOptions { rendering_mode, ..Win32PlatformOptions::default() })).use_win32()
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn with_platform(_builder: AppBuilder, _software: bool) -> AppBuilder {
    panic!("FerroGram runs on macOS, Linux and Windows");
}

/// Draws the window without a screen.
fn shot(path: &str, size: (f64, f64), places: &[&str]) -> Result<(), Box<dyn std::error::Error>> {
    use ferroui_base::media::imaging::{BitmapEncoderOptions, PngBitmapEncoderOptions};
    use ferroui_headless::{FerroHeadlessPlatform, FerroHeadlessPlatformOptions};
    use ferroui_platform_integration::{FerroHeadlessPlatformExtensions, HeadlessWindowExtensions};

    let options = FerroHeadlessPlatformOptions { use_headless_drawing: false, ..FerroHeadlessPlatformOptions::default() };
    let builder = base_builder().use_progpu().use_headless(options).setup_with_classic_desktop_lifetime(&[]);
    let app = builder.instance().ok_or("there is no application")?;
    let lifetime = app.application_lifetime().ok_or("the application has no lifetime")?;
    let desktop = lifetime.as_classic_desktop_style_application_lifetime().ok_or("the lifetime has no windows")?;
    let window = desktop.main_window().ok_or("there is no main window")?;
    window.set_width(size.0);
    window.set_height(size.1);
    window.show();
    // Timers run while the dispatcher is given time.
    let settle = |milliseconds: u64| {
        let end = std::time::Instant::now() + std::time::Duration::from_millis(milliseconds);
        while std::time::Instant::now() < end {
            Dispatcher::ui_thread().run_jobs(None);
            FerroHeadlessPlatform::force_render_timer_tick(1);
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
    };
    settle(200);
    for place in places {
        if !tour::go(place) {
            return Err(format!("there is no place {place}").into());
        }
        settle(450);
        if std::env::var_os("FERROGRAM_STEPS").is_some() {
            println!("{place}: {}", tour::state());
        }
    }
    settle(500);
    let frame = window.capture_rendered_frame().ok_or("nothing was drawn")?;
    frame.save(&mut std::fs::File::create(path)?, &BitmapEncoderOptions::Png(PngBitmapEncoderOptions::default()))?;
    println!("{}", tour::state());
    window.close();
    Ok(())
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if let Some(at) = arguments.iter().position(|argument| argument == "--shot") {
        let Some(path) = arguments.get(at + 1) else {
            eprintln!("--shot needs the name of a file");
            return ExitCode::from(2);
        };
        let size = arguments
            .iter()
            .find_map(|argument| argument.strip_prefix("--size=")?.split_once('x'))
            .and_then(|(width, height)| Some((width.parse().ok()?, height.parse().ok()?)))
            .unwrap_or((1320.0, 860.0));
        let places: Vec<&str> = arguments.iter().filter_map(|argument| argument.strip_prefix("--go=")).collect();
        return match shot(path, size, &places) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("The window was not drawn: {error}");
                ExitCode::FAILURE
            }
        };
    }

    ferrogram_client::host::set_host(Rc::new(host::Desktop::new()));
    if arguments.iter().any(|argument| argument == "--demo") {
        ferrogram_client::client().open_demo();
    }
    let software = arguments.iter().any(|argument| argument == "--software");
    let builder = with_platform(base_builder().use_progpu(), software);
    ExitCode::from(builder.start_with_classic_desktop_lifetime(&arguments) as u8)
}
