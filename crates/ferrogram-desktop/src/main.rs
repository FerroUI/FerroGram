//! Native ProGPU-only desktop host for FerroGram.
//!
//! Uses FerroUI's platform windowing backends (`ferroui-x11`, `ferroui-native`, `ferroui-win32`)
//! paired directly with `ferroui-progpu` (zero Skia, zero Vello), live native TCP MTProto 2.0
//! connections to Telegram DC1–DC5 (`*:443`), persistent `~/.config/ferrogram/` session storage,
//! and `--render-smoke <out.png>` (with `--size=WxH`, `--demo`, `--nav=...`, `--open-chat=...`,
//! `--settings-on-login`) for headless ProGPU framebuffer verification.

use ferrogram_app::{
    active_state, configure_ferrogram_fonts, set_initial_demo_mode, set_initial_preset,
    set_initial_theme, set_initial_viewport, set_platform_actions, set_renderer_label,
    set_socket_bridge, set_storage_bridge, FerroGramApp, NavDestination, PlatformActions,
    SocketBridge, SocketCallbacks, StorageBridge, ThemePreset, WorkspacePreset,
};
use ferrogram_core::ChatId;
use ferrogram_mtproto::dc_endpoint;
use ferroui_base::ferro_thread_local;
use ferroui_base::logging::LogEventLevel;
use ferroui_base::threading::{Dispatcher, DispatcherPriority};
use ferroui_controls::AppBuilder;
use ferroui_fonts_inter::AppBuilderExtension;
use ferroui_progpu_integration::ProGpuApplicationExtensions;
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

// ── Desktop MTProto 2.0 TCP Socket Bridge ───────────────────────────────────

struct DesktopConnEntry {
    tx: Sender<Vec<u8>>,
    callbacks: SocketCallbacks,
}

ferro_thread_local! {
    static DESKTOP_SOCKETS: RefCell<HashMap<u64, DesktopConnEntry>> = RefCell::new(HashMap::new());
}

struct DesktopSocketBridge;

impl SocketBridge for DesktopSocketBridge {
    fn open(&self, conn_id: u64, dc_id: i32, callbacks: SocketCallbacks) {
        let addr = dc_endpoint(dc_id).tcp_addr.to_string();
        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        DESKTOP_SOCKETS.with(|map| {
            map.borrow_mut()
                .insert(conn_id, DesktopConnEntry { tx, callbacks });
        });

        let dispatcher = Dispatcher::ui_thread();
        let _ = std::thread::Builder::new()
            .name(format!("ferrogram-mtproto-dc{dc_id}"))
            .spawn(move || {
                let stream = match TcpStream::connect(&addr) {
                    Ok(s) => s,
                    Err(err) => {
                        let msg = format!("TCP connect {addr}: {err}");
                        dispatcher.post(
                            move || {
                                DESKTOP_SOCKETS.with(|map| {
                                    if let Some(entry) = map.borrow().get(&conn_id) {
                                        (entry.callbacks.on_error)(msg);
                                    }
                                });
                            },
                            DispatcherPriority::NORMAL,
                        );
                        return;
                    }
                };
                let _ = stream.set_nodelay(true);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(90)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));

                // Notify UI thread socket is open
                let d_open = dispatcher.clone();
                d_open.post(
                    move || {
                        DESKTOP_SOCKETS.with(|map| {
                            if let Some(entry) = map.borrow().get(&conn_id) {
                                (entry.callbacks.on_open)();
                            }
                        });
                    },
                    DispatcherPriority::NORMAL,
                );

                // Spawn dedicated writer thread for non-blocking sends
                if let Ok(mut writer) = stream.try_clone() {
                    let _ = std::thread::Builder::new()
                        .name(format!("ferrogram-mtproto-tx-{conn_id}"))
                        .spawn(move || {
                            while let Ok(frame) = rx.recv() {
                                if frame.is_empty() {
                                    let _ = writer.shutdown(std::net::Shutdown::Both);
                                    break;
                                }
                                if writer.write_all(&frame).is_err() || writer.flush().is_err() {
                                    break;
                                }
                            }
                        });
                }

                // Blocking read loop dispatching frames onto the UI thread
                let mut reader = stream;
                let mut buf = [0u8; 16_384];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => {
                            dispatcher.post(
                                move || {
                                    DESKTOP_SOCKETS.with(|map| {
                                        if let Some(entry) = map.borrow_mut().remove(&conn_id) {
                                            (entry.callbacks.on_close)("TCP closed".to_string());
                                        }
                                    });
                                },
                                DispatcherPriority::NORMAL,
                            );
                            break;
                        }
                        Ok(n) => {
                            let bytes = buf[..n].to_vec();
                            dispatcher.post(
                                move || {
                                    DESKTOP_SOCKETS.with(|map| {
                                        if let Some(entry) = map.borrow().get(&conn_id) {
                                            (entry.callbacks.on_bytes)(bytes);
                                        }
                                    });
                                },
                                DispatcherPriority::NORMAL,
                            );
                        }
                        Err(e)
                            if e.kind() == std::io::ErrorKind::WouldBlock
                                || e.kind() == std::io::ErrorKind::TimedOut =>
                        {
                            continue;
                        }
                        Err(err) => {
                            let msg = format!("TCP read error: {err}");
                            dispatcher.post(
                                move || {
                                    DESKTOP_SOCKETS.with(|map| {
                                        if let Some(entry) = map.borrow_mut().remove(&conn_id) {
                                            (entry.callbacks.on_error)(msg);
                                        }
                                    });
                                },
                                DispatcherPriority::NORMAL,
                            );
                            break;
                        }
                    }
                }
            });
    }

    fn send(&self, conn_id: u64, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        DESKTOP_SOCKETS.with(|map| {
            if let Some(entry) = map.borrow().get(&conn_id) {
                let _ = entry.tx.send(bytes);
            }
        });
    }

    fn close(&self, conn_id: u64) {
        DESKTOP_SOCKETS.with(|map| {
            if let Some(entry) = map.borrow_mut().remove(&conn_id) {
                let _ = entry.tx.send(Vec::new());
            }
        });
    }
}

// ── Desktop Disk Session & Settings Storage ─────────────────────────────────

struct DesktopStorageBridge {
    dir: PathBuf,
}

impl DesktopStorageBridge {
    fn new() -> Self {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."));
        let dir = base.join("ferrogram");
        let _ = std::fs::create_dir_all(&dir);
        Self { dir }
    }

    fn file_for(&self, key: &str) -> PathBuf {
        let safe: String = key
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
            .collect();
        self.dir.join(format!("{safe}.json"))
    }
}

impl StorageBridge for DesktopStorageBridge {
    fn get(&self, key: &str) -> Option<String> {
        std::fs::read_to_string(self.file_for(key)).ok()
    }

    fn set(&self, key: &str, value: &str) {
        let _ = std::fs::create_dir_all(&self.dir);
        let _ = std::fs::write(self.file_for(key), value);
    }

    fn remove(&self, key: &str) {
        let _ = std::fs::remove_file(self.file_for(key));
    }
}

struct DesktopPlatformActions;

impl PlatformActions for DesktopPlatformActions {
    fn copy_text(&self, text: &str) {
        use std::process::{Command, Stdio};
        let pipe = |prog: &str, args: &[&str]| -> bool {
            let Ok(mut child) = Command::new(prog)
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            else {
                return false;
            };
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            child.wait().map(|s| s.success()).unwrap_or(false)
        };
        #[cfg(target_os = "macos")]
        {
            let _ = pipe("pbcopy", &[]);
        }
        #[cfg(target_os = "linux")]
        {
            if !pipe("wl-copy", &[])
                && !pipe("xclip", &["-selection", "clipboard"])
                && !pipe("xsel", &["--clipboard", "--input"])
            {
                let _ = text;
            }
        }
        #[cfg(windows)]
        {
            let _ = pipe("clip", &[]);
        }
    }

    fn open_url(&self, url: &str) {
        #[cfg(target_os = "macos")]
        let _ = std::process::Command::new("open").arg(url).spawn();
        #[cfg(target_os = "linux")]
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
        #[cfg(windows)]
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn();
    }
}

// ── Desktop App Builder & Headless ProGPU Render Smoke ──────────────────────

fn base_builder() -> AppBuilder {
    configure_ferrogram_fonts(AppBuilder::configure::<FerroGramApp>().with_inter_font())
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

struct SmokeOpts {
    width: f64,
    height: f64,
    nav: Option<String>,
    open_chat: Option<u64>,
    settings_on_login: bool,
}

fn render_smoke(
    path: &std::path::Path,
    opts: &SmokeOpts,
) -> Result<(), Box<dyn std::error::Error>> {
    use ferroui_base::media::imaging::{BitmapEncoderOptions, PngBitmapEncoderOptions};
    use ferroui_headless::FerroHeadlessPlatformOptions;
    use ferroui_platform_integration::{FerroHeadlessPlatformExtensions, HeadlessWindowExtensions};

    set_initial_viewport(opts.width, opts.height);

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

    window.set_min_width(320.0);
    window.set_min_height(320.0);
    window.set_width(opts.width);
    window.set_height(opts.height);

    if let Some(st) = active_state() {
        st.update_viewport(opts.width, opts.height);
        if opts.settings_on_login {
            st.show_settings_on_login.set(true);
            st.bump();
        }
        if let Some(nav) = &opts.nav {
            if let Some(dest) = NavDestination::from_tag(nav) {
                st.navigate(dest);
            }
        }
        if let Some(cid) = opts.open_chat {
            st.open_chat(ChatId(cid), None);
        }
    }

    window.show();
    Dispatcher::ui_thread().run_jobs(None);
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

fn parse_size(s: &str) -> Option<(f64, f64)> {
    let (w, h) = s.split_once('x').or_else(|| s.split_once('X'))?;
    let wf = w.trim().parse::<f64>().ok()?;
    let hf = h.trim().parse::<f64>().ok()?;
    Some((wf.clamp(320.0, 3840.0), hf.clamp(320.0, 2160.0)))
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let is_smoke = args.iter().any(|a| a == "--render-smoke");
    let mut smoke_opts = SmokeOpts {
        width: 1460.0,
        height: 920.0,
        nav: None,
        open_chat: None,
        settings_on_login: false,
    };

    for arg in &args {
        if arg == "--demo" {
            set_initial_demo_mode(true);
        } else if arg == "--no-demo" {
            set_initial_demo_mode(false);
        } else if arg == "--settings-on-login" {
            smoke_opts.settings_on_login = true;
        } else if let Some(size_s) = arg.strip_prefix("--size=") {
            if let Some((w, h)) = parse_size(size_s) {
                smoke_opts.width = w;
                smoke_opts.height = h;
                set_initial_viewport(w, h);
            }
        } else if let Some(nav_s) = arg.strip_prefix("--nav=") {
            smoke_opts.nav = Some(nav_s.to_string());
        } else if let Some(cid_s) = arg.strip_prefix("--open-chat=") {
            smoke_opts.open_chat = cid_s.parse::<u64>().ok();
        } else if let Some(theme_name) = arg.strip_prefix("--theme=") {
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
    set_platform_actions(Rc::new(DesktopPlatformActions));
    if !is_smoke {
        set_socket_bridge(Rc::new(DesktopSocketBridge));
        set_storage_bridge(Rc::new(DesktopStorageBridge::new()));
    }

    if let Some(index) = args.iter().position(|arg| arg == "--render-smoke") {
        let Some(path) = args.get(index + 1) else {
            eprintln!("Usage: ferrogram-desktop --render-smoke <output.png>");
            return std::process::ExitCode::from(2);
        };
        return match render_smoke(std::path::Path::new(path), &smoke_opts) {
            Ok(()) => {
                println!(
                    "Rendered FerroGram ({}x{}) with ProGPU: {path}",
                    smoke_opts.width as u32, smoke_opts.height as u32
                );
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
