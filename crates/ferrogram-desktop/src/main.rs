//! FerroGram for macOS, Linux and Windows, drawn by ProGPU.
//!
//! `--demo` opens the demo. `--shot <file.png> [--size=WxH] [--go=<place>]...` draws the window
//! without a screen, after it went to each place of `ferrogram_app::tour`.

mod host;
mod media;
mod sound;

use ferrogram_app::{configure_ferrogram_fonts, configure_sight, tour, FerroGramApp};
use ferrogram_client::host::after;
use ferroui_base::logging::LogEventLevel;
use ferroui_base::threading::{CancellationToken, Dispatcher};
use ferroui_controls::AppBuilder;
use ferroui_fonts_inter::AppBuilderExtension;
use ferroui_progpu_integration::ProGpuApplicationExtensions;
use std::process::ExitCode;
use std::rc::Rc;
use std::time::{Duration, Instant};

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
        // The frames of videos and pages are taken over by EGL only.
        rendering_mode.splice(0..0, [X11RenderingMode::Egl, X11RenderingMode::Glx]);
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

/// The notifications and the badge of the system. Where it has none, the settings say so.
fn with_notifications(builder: AppBuilder) -> AppBuilder {
    builder.after_platform_services_setup(|_| {
        #[cfg(target_os = "macos")]
        {
            ferroui_native::MacOSAppNotificationManager::register();
            ferroui_native::MacOSBadgeNotificationManager::register();
        }
        #[cfg(windows)]
        {
            ferroui_win32::Win32AppNotificationManager::register();
            ferroui_win32::Win32BadgeNotificationManager::register();
        }
        #[cfg(target_os = "linux")]
        {
            ferroui_freedesktop::DBusAppNotificationManager::register();
            ferroui_freedesktop::DBusBadgeNotificationManager::register();
        }
    })
}

/// The contrast and the size of text that the system is set to, where it tells them.
fn with_sight(builder: AppBuilder) -> AppBuilder {
    configure_sight(builder.after_platform_services_setup(|_| {
        #[cfg(target_os = "macos")]
        ferroui_native::register_accessibility_settings();
        #[cfg(windows)]
        ferroui_win32::register_accessibility_settings();
    }))
}

/// Draws the window without a screen.
fn shot(path: &str, size: (f64, f64), places: &[&str]) -> Result<(), Box<dyn std::error::Error>> {
    use ferroui_base::media::imaging::{BitmapEncoderOptions, PngBitmapEncoderOptions};
    use ferroui_headless::{FerroHeadlessPlatform, FerroHeadlessPlatformOptions};
    use ferroui_platform_integration::{FerroHeadlessPlatformExtensions, HeadlessWindowExtensions};

    let options = FerroHeadlessPlatformOptions { use_headless_drawing: false, ..FerroHeadlessPlatformOptions::default() };
    let builder = configure_sight(base_builder().use_progpu().use_headless(options)).setup_with_classic_desktop_lifetime(&[]);
    let app = builder.instance().ok_or("there is no application")?;
    let lifetime = app.application_lifetime().ok_or("the application has no lifetime")?;
    let desktop = lifetime.as_classic_desktop_style_application_lifetime().ok_or("the lifetime has no windows")?;
    let window = desktop.main_window().ok_or("there is no main window")?;
    window.set_width(size.0);
    window.set_height(size.1);
    window.show();
    // The event loop runs in slices, with a frame after each: that is what fires the timers.
    let settle = |milliseconds: u64| {
        let end = Instant::now() + Duration::from_millis(milliseconds);
        while Instant::now() < end {
            let slice = CancellationToken::new();
            let over = slice.clone();
            after(Duration::from_millis(8), move || over.cancel());
            Dispatcher::ui_thread().main_loop(&slice);
            FerroHeadlessPlatform::force_render_timer_tick(1);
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

    let desktop = Rc::new(host::Desktop::new());
    desktop.clean_up_at_the_end();
    ferrogram_client::host::set_host(desktop);
    media::install();
    if arguments.iter().any(|argument| argument == "--demo") {
        ferrogram_client::client().open_demo();
    }
    let software = arguments.iter().any(|argument| argument == "--software");
    let builder = with_sight(with_notifications(with_platform(base_builder().use_progpu(), software)));
    ExitCode::from(builder.start_with_classic_desktop_lifetime(&arguments) as u8)
}

#[cfg(test)]
mod tests {
    use ferrogram_controls::font_file::{font_file, FontFace, FontGlyph, GlyphPicture};
    use ferroui_base::media::{FontSimulations, GlyphTypeface};

    /// The renderer reads the fonts that are made of drawn glyphs.
    #[test]
    fn a_font_of_drawn_glyphs_is_read() {
        let square = vec![(100, 0), (100, 900), (1000, 900), (1000, 0)];
        let hole = vec![(300, 200), (800, 200), (800, 600), (300, 600)];
        let glyphs = [
            FontGlyph { advance: 1024, ..FontGlyph::default() },
            FontGlyph { advance: 1100, outline: vec![square, hole], picture: None },
            FontGlyph {
                advance: 2400,
                outline: Vec::new(),
                picture: Some(GlyphPicture { left: 2, bottom: -10, png: vec![1, 2, 3] }),
            },
        ];
        let face = FontFace { family: "Drawn", bold: false, characters: &[(0x4E00, 0x9FFF), (0x1F600, 0x1F63F)], pixels: 96 };
        let file = font_file(&face, &glyphs);
        let (_, fonts, _) = ferroui_progpu::create_standalone();
        let typeface =
            fonts.try_create_glyph_typeface_from_stream(&mut file.as_slice(), FontSimulations::None).expect("a typeface");
        let face = GlyphTypeface::try_create(typeface, FontSimulations::None).expect("its tables are complete");
        assert_eq!(face.family_name(), "Drawn");
        assert_eq!(face.glyph_count(), 3);
        assert_eq!(face.character_to_glyph_map().try_get_glyph(0x4E2D), Some(1));
        assert_eq!(face.character_to_glyph_map().try_get_glyph(0x1F602), Some(1));
        assert_eq!(face.character_to_glyph_map().try_get_glyph(0x41), None);
        assert_eq!(face.try_get_horizontal_glyph_advance(2), Some(2400));
        assert_eq!(face.metrics().design_em_height, 2048);
    }
}
