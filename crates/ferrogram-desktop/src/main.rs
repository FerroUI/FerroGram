//! Native ProGPU-only desktop host for FerroGram.
//!
//! Uses FerroUI's platform windowing backends (`ferroui-x11`, `ferroui-native`, `ferroui-win32`)
//! paired directly with `ferroui-progpu` (zero Skia, zero Vello), plus `--render-smoke <out.png>`
//! for headless ProGPU framebuffer verification.

use ferrogram_app::{
    configure_ferrogram_fonts, set_initial_preset, set_initial_theme, set_renderer_label,
    FerroGramApp, ThemePreset, WorkspacePreset,
};
use ferroui_base::logging::LogEventLevel;
use ferroui_controls::AppBuilder;
use ferroui_fonts_inter::AppBuilderExtension;
use ferroui_progpu_integration::ProGpuApplicationExtensions;
use std::rc::Rc;

fn base_builder() -> AppBuilder {
    configure_ferrogram_fonts(
        AppBuilder::configure::<FerroGramApp>().with_inter_font(),
    )
    .log_to_text_writer(std::io::stdout(), LogEventLevel::Warning, &[])
}

fn configure_desktop(builder: AppBuilder, software: bool) -> AppBuilder {
    let builder = builder.use_progpu();

    #[cfg(target_os = "macos")]
    {
        use ferroui_native::{FerroNativePlatformOptions, FerroNativeRenderingMode};
        use ferroui_platform_integration::FerroNativePlatformExtensions;
        let modes = if software {
            vec![FerroNativeRenderingMode::Software]
        } else {
            vec![
                FerroNativeRenderingMode::Metal,
                FerroNativeRenderingMode::Software,
            ]
        };
        builder
            .with(Rc::new(FerroNativePlatformOptions {
                rendering_mode: modes,
                ..FerroNativePlatformOptions::default()
            }))
            .use_ferro_native()
    }

    #[cfg(target_os = "linux")]
    {
        use ferroui_platform_integration::FerroX11PlatformExtensions;
        use ferroui_x11::{X11PlatformOptions, X11RenderingMode};
        let modes = if software {
            vec![X11RenderingMode::Software]
        } else {
            vec![X11RenderingMode::Glx, X11RenderingMode::Software]
        };
        builder
            .with(Rc::new(X11PlatformOptions {
                rendering_mode: modes,
                wm_class: Some("FerroGram".to_owned()),
                use_retained_framebuffer: Some(true),
                use_x_shm_framebuffer: Some(true),
                ..X11PlatformOptions::default()
            }))
            .use_x11()
    }

    #[cfg(windows)]
    {
        use ferroui_platform_integration::Win32ApplicationExtensions;
        use ferroui_win32::{Win32PlatformOptions, Win32RenderingMode};
        let modes = if software {
            vec![Win32RenderingMode::Software]
        } else {
            vec![Win32RenderingMode::Wgl, Win32RenderingMode::Software]
        };
        builder
            .with(Rc::new(Win32PlatformOptions {
                rendering_mode: modes,
                ..Win32PlatformOptions::default()
            }))
            .use_win32()
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = (builder, software);
        panic!("FerroGram desktop supports Linux/X11, macOS, and Windows");
    }
}

fn render_smoke(path: &std::path::Path) -> Result<(), Box<dyn std::error::Error>> {
    use ferroui_base::media::imaging::{BitmapEncoderOptions, PngBitmapEncoderOptions};
    use ferroui_headless::FerroHeadlessPlatformOptions;
    use ferroui_platform_integration::{FerroHeadlessPlatformExtensions, HeadlessWindowExtensions};

    let builder = base_builder()
        .use_progpu()
        .use_headless(FerroHeadlessPlatformOptions {
            use_headless_drawing: false,
            ..FerroHeadlessPlatformOptions::default()
        })
        .setup_with_classic_desktop_lifetime(&[]);

    let app = builder
        .instance()
        .ok_or_else(|| std::io::Error::other("FerroGramApp was not initialized"))?;
    let lifetime = app
        .application_lifetime()
        .ok_or_else(|| std::io::Error::other("Application has no lifetime"))?;
    let desktop = lifetime
        .as_classic_desktop_style_application_lifetime()
        .ok_or_else(|| std::io::Error::other("Application has no desktop lifetime"))?;
    let window = desktop
        .main_window()
        .ok_or_else(|| std::io::Error::other("Application has no main window"))?;

    window.set_width(1460.0);
    window.set_height(920.0);
    window.show();
    let frame = window
        .capture_rendered_frame()
        .ok_or_else(|| std::io::Error::other("ProGPU produced no frame"))?;
    let mut file = std::fs::File::create(path)?;
    frame.save(
        &mut file,
        &BitmapEncoderOptions::Png(PngBitmapEncoderOptions::default()),
    )?;
    window.close();
    Ok(())
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    for arg in &args {
        if let Some(theme_name) = arg.strip_prefix("--theme=") {
            if let Some(preset) = ThemePreset::from_name(theme_name) {
                set_initial_theme(preset);
            }
        } else if let Some(layout_name) = arg.strip_prefix("--layout=") {
            match layout_name.to_ascii_lowercase().as_str() {
                "classic" => set_initial_preset(WorkspacePreset::TelegramClassic),
                "ide" | "dev" => set_initial_preset(WorkspacePreset::DeveloperIde),
                "docs" | "pdf" => set_initial_preset(WorkspacePreset::DocumentStudio),
                "focus" => set_initial_preset(WorkspacePreset::FocusChat),
                _ => {}
            }
        }
    }
    set_renderer_label("ProGPU Desktop");

    if let Some(index) = args.iter().position(|arg| arg == "--render-smoke") {
        let Some(path) = args.get(index + 1) else {
            eprintln!("Usage: ferrogram-desktop --render-smoke <output.png>");
            return std::process::ExitCode::from(2);
        };
        return match render_smoke(std::path::Path::new(path)) {
            Ok(()) => {
                println!("Rendered FerroGram with ProGPU: {path}");
                std::process::ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("FerroGram render smoke failed: {err}");
                std::process::ExitCode::FAILURE
            }
        };
    }

    let software = args.iter().any(|arg| arg == "--software");
    let builder = configure_desktop(base_builder(), software);
    let code = builder.start_with_classic_desktop_lifetime(&args);
    std::process::ExitCode::from(code as u8)
}
