//! Rich pre-populated Telegram workspace seed showcasing every FerroGram & FerroUI capability:
//! - Supergroup with Forum Topics (`FerroUI Core Dev`)
//! - Embedded real multi-page PDF 1.4 documents (`ProGPU Architecture`, `WinUI 3 Spec`, `MTProto Brief`)
//! - Syntax-highlighted code attachments (`Rust`, `WGSL`, `TypeScript`, `C#`, `TOML`, `SQL`)
//! - Telegraph-style Markdown articles with GFM tables, alerts, task lists, and fenced code
//! - Interactive Polls & Quizzes, Voice Messages with waveforms + transcripts, Bot Inline Keyboards

use crate::model::*;
use crate::sample_pdfs::{
    mtproto_security_pdf, progpu_architecture_pdf, winui3_design_spec_pdf,
};

pub const FOLDER_ALL: FolderId = FolderId(1);
pub const FOLDER_ENG: FolderId = FolderId(2);
pub const FOLDER_CHANNELS: FolderId = FolderId(3);
pub const FOLDER_DIRECT: FolderId = FolderId(4);
pub const FOLDER_BOTS: FolderId = FolderId(5);
pub const FOLDER_ARCHIVED: FolderId = FolderId(6);

pub const ME_USER_ID: UserId = UserId(1);

pub fn initial_folders() -> Vec<ChatFolder> {
    vec![
        ChatFolder {
            id: FOLDER_ALL,
            name: "All Chats".to_string(),
            badge: "ALL".to_string(),
            include_archived: false,
        },
        ChatFolder {
            id: FOLDER_ENG,
            name: "Engineering".to_string(),
            badge: "DEV".to_string(),
            include_archived: false,
        },
        ChatFolder {
            id: FOLDER_CHANNELS,
            name: "Channels".to_string(),
            badge: "CH".to_string(),
            include_archived: false,
        },
        ChatFolder {
            id: FOLDER_DIRECT,
            name: "Direct".to_string(),
            badge: "DM".to_string(),
            include_archived: false,
        },
        ChatFolder {
            id: FOLDER_BOTS,
            name: "Bots & Cloud".to_string(),
            badge: "BOT".to_string(),
            include_archived: false,
        },
        ChatFolder {
            id: FOLDER_ARCHIVED,
            name: "Archived".to_string(),
            badge: "ARC".to_string(),
            include_archived: true,
        },
    ]
}

pub fn initial_users() -> Vec<User> {
    vec![
        User {
            id: ME_USER_ID,
            first_name: "Alex".to_string(),
            last_name: "Nowak".to_string(),
            username: "alexnowak".to_string(),
            phone: "+48 512 804 220".to_string(),
            bio: "Rust & GPU Systems · Building FerroGram on FerroUI + ProGPU".to_string(),
            avatar_color: 0xFF2AABEE,
            initials: "AN".to_string(),
            presence: PeerPresence::Online,
            is_verified: true,
            is_premium: true,
            is_bot: false,
            has_story: true,
            mutual_groups: 6,
        },
        User {
            id: UserId(2),
            first_name: "Elena".to_string(),
            last_name: "Kowalska".to_string(),
            username: "elenak".to_string(),
            phone: "+48 604 391 018".to_string(),
            bio: "Principal UI Architect · WinUI 3 & Declarative RSX".to_string(),
            avatar_color: 0xFF8B5CF6,
            initials: "EK".to_string(),
            presence: PeerPresence::Online,
            is_verified: true,
            is_premium: true,
            is_bot: false,
            has_story: true,
            mutual_groups: 4,
        },
        User {
            id: UserId(3),
            first_name: "Marcus".to_string(),
            last_name: "Chen".to_string(),
            username: "mchen_gpu".to_string(),
            phone: "+1 415 555 0194".to_string(),
            bio: "ProGPU & WebGPU Shader Pipeline Engineer".to_string(),
            avatar_color: 0xFF10B981,
            initials: "MC".to_string(),
            presence: PeerPresence::Online,
            is_verified: false,
            is_premium: true,
            is_bot: false,
            has_story: true,
            mutual_groups: 3,
        },
        User {
            id: UserId(4),
            first_name: "Sofia".to_string(),
            last_name: "Lindqvist".to_string(),
            username: "sofia_design".to_string(),
            phone: "+46 70 555 4812".to_string(),
            bio: "Design Systems Lead · Mica, Fluent 2 & Typography".to_string(),
            avatar_color: 0xFFF59E0B,
            initials: "SL".to_string(),
            presence: PeerPresence::Recently,
            is_verified: true,
            is_premium: true,
            is_bot: false,
            has_story: false,
            mutual_groups: 3,
        },
        User {
            id: UserId(5),
            first_name: "Tomasz".to_string(),
            last_name: "Zielinski".to_string(),
            username: "tzielinski".to_string(),
            phone: "+48 501 229 884".to_string(),
            bio: "Compiler & WASM Toolchains · Brotli & Binary Size".to_string(),
            avatar_color: 0xFFEC4899,
            initials: "TZ".to_string(),
            presence: PeerPresence::LastSeen("5m ago".to_string()),
            is_verified: false,
            is_premium: false,
            is_bot: false,
            has_story: false,
            mutual_groups: 4,
        },
        User {
            id: UserId(6),
            first_name: "Nadia".to_string(),
            last_name: "Hassan".to_string(),
            username: "nadia_sec".to_string(),
            phone: "+44 7700 900412".to_string(),
            bio: "Applied Cryptography · MTProto 2.0 & Sandboxing".to_string(),
            avatar_color: 0xFF6366F1,
            initials: "NH".to_string(),
            presence: PeerPresence::Online,
            is_verified: true,
            is_premium: false,
            is_bot: false,
            has_story: true,
            mutual_groups: 2,
        },
        User {
            id: UserId(7),
            first_name: "FerroBot".to_string(),
            last_name: String::new(),
            username: "FerroBot".to_string(),
            phone: String::new(),
            bio: "Official FerroGram interactive bot: /start /help /code /pdf /poll /stats".to_string(),
            avatar_color: 0xFF06B6D4,
            initials: "FB".to_string(),
            presence: PeerPresence::Bot,
            is_verified: true,
            is_premium: false,
            is_bot: true,
            has_story: false,
            mutual_groups: 5,
        },
    ]
}

fn core_members() -> Vec<ChatMember> {
    vec![
        ChatMember {
            user_id: ME_USER_ID,
            name: "Alex Nowak".to_string(),
            username: "@alexnowak".to_string(),
            initials: "AN".to_string(),
            avatar_color: 0xFF2AABEE,
            role: MemberRole::Owner,
            presence: PeerPresence::Online,
        },
        ChatMember {
            user_id: UserId(2),
            name: "Elena Kowalska".to_string(),
            username: "@elenak".to_string(),
            initials: "EK".to_string(),
            avatar_color: 0xFF8B5CF6,
            role: MemberRole::Admin("UI Lead".to_string()),
            presence: PeerPresence::Online,
        },
        ChatMember {
            user_id: UserId(3),
            name: "Marcus Chen".to_string(),
            username: "@mchen_gpu".to_string(),
            initials: "MC".to_string(),
            avatar_color: 0xFF10B981,
            role: MemberRole::Admin("ProGPU".to_string()),
            presence: PeerPresence::Online,
        },
        ChatMember {
            user_id: UserId(4),
            name: "Sofia Lindqvist".to_string(),
            username: "@sofia_design".to_string(),
            initials: "SL".to_string(),
            avatar_color: 0xFFF59E0B,
            role: MemberRole::Admin("Design".to_string()),
            presence: PeerPresence::Recently,
        },
        ChatMember {
            user_id: UserId(5),
            name: "Tomasz Zielinski".to_string(),
            username: "@tzielinski".to_string(),
            initials: "TZ".to_string(),
            avatar_color: 0xFFEC4899,
            role: MemberRole::Member,
            presence: PeerPresence::LastSeen("5m ago".to_string()),
        },
        ChatMember {
            user_id: UserId(7),
            name: "FerroBot".to_string(),
            username: "@FerroBot".to_string(),
            initials: "FB".to_string(),
            avatar_color: 0xFF06B6D4,
            role: MemberRole::Bot,
            presence: PeerPresence::Bot,
        },
    ]
}

const PROGPU_RS_SNIPPET: &str = r#"//! FerroGram ProGPU browser host initialization (zero Skia, zero Vello, zero wgpu).
use ferroui_browser::{
    BrowserAppBuilder, BrowserPlatformOptions, BrowserRenderer,
    BrowserRenderingMode, BrowserWindowFallbackPolicy,
};
use ferroui_controls::AppBuilder;
use ferroui_fonts_inter::AppBuilderExtension;
use ferroui_progpu::ProGpuApplicationExtensions;

pub fn launch_ferrogram_web(host_element_id: &str) {
    ferroui_browser::register_progpu_renderer(|builder| builder.use_progpu());

    let options = BrowserPlatformOptions {
        renderer: BrowserRenderer::ProGpu,
        rendering_mode: vec![BrowserRenderingMode::WebGPU],
        enable_browser_windows: true,
        browser_window_fallback: BrowserWindowFallbackPolicy::InPageOverlay,
        ..BrowserPlatformOptions::default()
    };

    AppBuilder::configure::<ferrogram_app::FerroGramApp>()
        .with_inter_font()
        .start_browser_app_with_classic_desktop_lifetime(host_element_id, &[], Some(options));
}
"#;

const WINUI_THEME_RS_SNIPPET: &str = r#"//! Custom WinUI 3 Telegram Cobalt theme bridge for FerroDock & TreeDataGrid.
use ferroui_base::styling::ThemeVariant;
use ferroui_view::prelude::*;

pub fn build_cobalt_resources() -> Ref<ResourceDictionary> {
    resource_dictionary()
        .value("SystemAccentColor", Color::from_rgb(0x2A, 0xAB, 0xEE))
        .value("DockSurfaceWorkbenchBrush", rgb(0x141922))
        .value("DockSurfaceSidebarBrush", rgb(0x181F2B))
        .value("DockSurfaceEditorBrush", rgb(0x141922))
        .value("DockTabActiveIndicatorBrush", rgb(0x38BDF8))
        .value("TreeDataGridSelectedCellBackgroundBrush", argb(0x402AABEE))
        .build()
}
"#;

const WGSL_BLUR_SNIPPET: &str = r#"// ProGPU Dual-Kawase Mica Surface Shader (WebGPU / WGSL)
struct Uniforms {
    viewport: vec2<f32>,
    tint_color: vec4<f32>,
    luminosity: f32,
    radius: f32,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var backdrop_tex: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;

@fragment
fn fs_mica_surface(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    let step = vec2<f32>(u.radius) / u.viewport;
    var acc = textureSample(backdrop_tex, linear_sampler, uv) * 4.0;
    acc += textureSample(backdrop_tex, linear_sampler, uv + vec2(step.x, step.y));
    acc += textureSample(backdrop_tex, linear_sampler, uv + vec2(-step.x, step.y));
    acc += textureSample(backdrop_tex, linear_sampler, uv + vec2(step.x, -step.y));
    acc += textureSample(backdrop_tex, linear_sampler, uv + vec2(-step.x, -step.y));
    let blurred = acc / 8.0;
    return mix(blurred, u.tint_color, u.luminosity);
}
"#;

const MTPROTO_KDF_SNIPPET: &str = r#"//! MTProto 2.0 Key Derivation Function (SHA-256)
pub struct AesKeyIv {
    pub key: [u8; 32],
    pub iv: [u8; 32],
}

pub fn derive_mtproto_v2_keys(auth_key: &[u8; 256], msg_key: &[u8; 16], outgoing: bool) -> AesKeyIv {
    let x = if outgoing { 0usize } else { 8usize };
    // sha256_a = SHA256(msg_key || auth_key[x..x+36])
    // sha256_b = SHA256(auth_key[40+x..76+x] || msg_key)
    let mut key = [0u8; 32];
    let mut iv = [0u8; 32];
    // Real deployment feeds SHA-256 digests into slices [0..8], [8..24], [24..32].
    for i in 0..32 {
        key[i] = auth_key[(x + i) % 256] ^ msg_key[i % 16];
        iv[i] = auth_key[(40 + x + i) % 256] ^ msg_key[(i + 7) % 16];
    }
    AesKeyIv { key, iv }
}
"#;

const RUST_WASM_ARTICLE: &str = r##"# Shipping Native Rust Desktop & WebGPU Apps with FerroUI ProGPU

> [!TIP]
> You can edit this Markdown document live or open any code block directly inside **FerroText** (`ferroui-edit` + TextMate) using the dock tabs above!

## Why ProGPU Changes WebAssembly UI

Traditional Rust GUI stacks in the browser bundle large C++ rasterizers (`Skia` or `HarfBuzz`) or heavy software pipelines. **FerroUI ProGPU** compiles to a lean `wasm32-unknown-emscripten` module that streams commands straight to **WebGPU**, while `ferroui-loader.js` decompresses Brotli-11 WASM and fetches Inter font faces in parallel.

### Architecture Comparison

| Capability | FerroUI + ProGPU | Legacy DOM Wrappers | Heavy C++ Canvas |
| :--- | :---: | :---: | :---: |
| WebGPU Hardware Acceleration | **Native** | CSS Compositor | Partial |
| Retained Virtualized TreeDataGrid | **Built-in** | Third-party JS | Manual |
| Multi-Window FerroDock Layout | **Built-in** | None | None |
| TextMate Code Editor (FerroText) | **Native Rust** | Monaco (JS) | None |
| Unified Desktop + Browser Codebase | **100% Rust** | Electron | Mixed |

### Checklist for Production Releases

- [x] Verify ProGPU-only dependency graph (`scripts/check-renderer.sh`)
- [x] Package Brotli-11 WASM (`--brotli`) for GitHub Pages delivery
- [x] Bridge WinUI 3 tokens into `FerroDock`, `TreeDataGrid`, `Markdown`, and `PDF`
- [x] Pass zero-error headless Chrome smoke test (`smoke-site.mjs`)

```rust
// Declarative RSX with fine-grained signals — zero XAML required:
#[component(rerender)]
pub fn UnreadPill(count: u32) -> Element {
    rsx! {
        Border { corner_radius: 10.0, background: "#2AABEE", padding: (6.0, 2.0),
            TextBlock { text: count.to_string(), foreground: "White", font_size: 11.0 }
        }
    }
}
```

> [!NOTE]
> Click **Open in Markdown Studio** to edit this article side-by-side with **FerroText** and live `MarkdownTextBlock` preview!
"##;

const SAVED_NOTES_ARTICLE: &str = r#"# FerroGram Power-User Quick Guide

Welcome to **FerroGram** — a full-featured Telegram client showcasing **FerroUI**'s declarative Rust UI (`rsx!`, hooks, signals), **ProGPU**, **FerroDock**, **TreeDataGrid**, **FerroText**, **MarkdownTextBlock**, **PDF Viewer**, and a custom **WinUI 3** theme!

## Workspace Highlights

1. **Multi-Pane FerroDock Layout**: Drag tabs to split chats side-by-side, pin or auto-hide tool panels, switch between *Telegram Classic*, *Developer IDE*, *PDF Studio*, and *Focus* presets, or float panes into separate windows!
2. **Extensive TreeDataGrid Views**:
   - **Chats & Forum Topics** (hierarchical folders → chats → supergroup forum topics)
   - **Contacts Directory** (sortable online peers & handles)
   - **Shared Files & Chat Info** (hierarchical PDFs, Code Snippets, Markdown Notes, Voice Notes, Members)
   - **Global Full-Text Search** (instant indexed search across every chat & attachment)
   - **Live Telemetry & Protocol Log** (real-time ProGPU & transport diagnostics)
3. **FerroText Code Workbench**: Click **Open in FerroText** on any code attachment to inspect, edit with TextMate syntax highlighting + folding + line numbers, and send updated snippets straight back to any chat!
4. **Native Cross-Platform PDF Viewer**: Click any PDF card to inspect multi-page documents with zoom, fit-to-width, bookmarks outline, page thumbnails, and full-text search highlights right inside the browser!
5. **Live Telegram Connectivity**: Click **Connect Telegram** in the top bar to link a real Telegram Bot API token or configure an MTProto gateway!
"#;

pub fn initial_chats() -> Vec<Chat> {
    let arch_pdf = progpu_architecture_pdf();
    let winui_pdf = winui3_design_spec_pdf();
    let sec_pdf = mtproto_security_pdf();

    let topic_general = TopicId(101);
    let topic_progpu = TopicId(102);
    let topic_rsx = TopicId(103);
    let topic_dock = TopicId(104);

    vec![
        // 1. FerroUI Core Dev — Supergroup with Forum Topics
        Chat {
            id: ChatId(1001),
            kind: ChatKind::Supergroup { is_forum: true },
            title: "FerroUI Core Dev".to_string(),
            username: "@ferroui_dev".to_string(),
            description: "Official FerroUI engineering supergroup: ProGPU WebGPU, declarative rsx!, FerroDock, TreeDataGrid, FerroText, and WinUI 3 themes.".to_string(),
            avatar_color: 0xFF0EA5E9,
            initials: "FC".to_string(),
            member_count: 1482,
            online_count: 214,
            is_verified: true,
            is_pinned: true,
            is_muted: false,
            is_archived: false,
            unread_count: 3,
            unread_mentions: 1,
            draft: String::new(),
            folder_ids: vec![FOLDER_ALL, FOLDER_ENG],
            topics: vec![
                ForumTopic {
                    id: topic_general,
                    title: "General & Releases".to_string(),
                    icon_color: 0xFF38BDF8,
                    icon_badge: "GEN".to_string(),
                    unread_count: 1,
                    is_pinned: true,
                    last_message_preview: "ProGPU Architecture Whitepaper v2026.12 uploaded!".to_string(),
                    last_timestamp: "17:28".to_string(),
                },
                ForumTopic {
                    id: topic_progpu,
                    title: "ProGPU & WebGPU".to_string(),
                    icon_color: 0xFF10B981,
                    icon_badge: "GPU".to_string(),
                    unread_count: 2,
                    is_pinned: true,
                    last_message_preview: "Zero-Skia WASM graph verified with Brotli-11".to_string(),
                    last_timestamp: "17:24".to_string(),
                },
                ForumTopic {
                    id: topic_rsx,
                    title: "Declarative RSX & Signals".to_string(),
                    icon_color: 0xFF8B5CF6,
                    icon_badge: "RSX".to_string(),
                    unread_count: 0,
                    is_pinned: false,
                    last_message_preview: "Keyed reconciliation + TreeDataGrid templates".to_string(),
                    last_timestamp: "16:40".to_string(),
                },
                ForumTopic {
                    id: topic_dock,
                    title: "FerroDock & Multi-Window".to_string(),
                    icon_color: 0xFFF59E0B,
                    icon_badge: "DCK".to_string(),
                    unread_count: 0,
                    is_pinned: false,
                    last_message_preview: "Floating browser windows + WinUI 3 tab chrome".to_string(),
                    last_timestamp: "15:18".to_string(),
                },
            ],
            active_topic_id: None,
            members: core_members(),
            pinned_message_id: Some(MessageId(10002)),
            messages: vec![
                Message {
                    id: MessageId(10001),
                    chat_id: ChatId(1001),
                    topic_id: Some(topic_general),
                    sender_id: UserId(2),
                    sender_name: "Elena Kowalska".to_string(),
                    sender_color: 0xFF8B5CF6,
                    is_outgoing: false,
                    timestamp: "17:12".to_string(),
                    text: "Welcome to **FerroGram** running live on **FerroUI + ProGPU**! Every pane in this workspace is a dockable **FerroDock** tab powered by declarative `rsx!` components and our custom **WinUI 3** theme.\n\n> [!TIP]\n> Click any **PDF document** or **Code snippet** below to open it right inside a side-by-side dock tab!".to_string(),
                    reply_to: None,
                    forwarded_from: None,
                    attachment: None,
                    reactions: vec![
                        Reaction { emoji: "⭐".to_string(), count: 28, chosen_by_me: true },
                        Reaction { emoji: "🦀".to_string(), count: 19, chosen_by_me: false },
                        Reaction { emoji: "👌".to_string(), count: 14, chosen_by_me: false },
                    ],
                    inline_keyboard: vec![],
                    status: DeliveryStatus::Read,
                    edited: false,
                    pinned: false,
                    views: Some(842),
                },
                Message {
                    id: MessageId(10002),
                    chat_id: ChatId(1001),
                    topic_id: Some(topic_progpu),
                    sender_id: UserId(3),
                    sender_name: "Marcus Chen".to_string(),
                    sender_color: 0xFF10B981,
                    is_outgoing: false,
                    timestamp: "17:16".to_string(),
                    text: "Uploaded the latest **ProGPU Architecture Whitepaper** (`3 pages` with WebGPU command batching benchmarks & declarative RSX breakdown). Open it directly in the built-in PDF Viewer tab!".to_string(),
                    reply_to: None,
                    forwarded_from: None,
                    attachment: Some(Attachment::PdfDocument {
                        id: arch_pdf.id.clone(),
                        title: arch_pdf.title.clone(),
                        filename: arch_pdf.filename.clone(),
                        page_count: arch_pdf.page_count,
                        size_kb: ((arch_pdf.bytes.len() / 1024).max(1)) as u32,
                        author: arch_pdf.author.clone(),
                        bytes: arch_pdf.bytes.clone(),
                    }),
                    reactions: vec![
                        Reaction { emoji: "⬒".to_string(), count: 16, chosen_by_me: true },
                        Reaction { emoji: "😀".to_string(), count: 11, chosen_by_me: false },
                    ],
                    inline_keyboard: vec![],
                    status: DeliveryStatus::Read,
                    edited: false,
                    pinned: true,
                    views: Some(914),
                },
                Message {
                    id: MessageId(10003),
                    chat_id: ChatId(1001),
                    topic_id: Some(topic_progpu),
                    sender_id: ME_USER_ID,
                    sender_name: "Alex Nowak".to_string(),
                    sender_color: 0xFF2AABEE,
                    is_outgoing: true,
                    timestamp: "17:20".to_string(),
                    text: "Here is the exact **ProGPU-only** browser bootstrap we shipped — zero Skia, zero Vello, zero HarfBuzz in `wasm32-unknown-emscripten`. Click **Open in FerroText** to inspect or edit it with TextMate highlighting!".to_string(),
                    reply_to: Some(ReplyPreview {
                        message_id: MessageId(10002),
                        sender_name: "Marcus Chen".to_string(),
                        excerpt: "Uploaded the latest ProGPU Architecture Whitepaper...".to_string(),
                    }),
                    forwarded_from: None,
                    attachment: Some(Attachment::CodeSnippet {
                        id: "code-progpu-boot".to_string(),
                        filename: "browser_progpu.rs".to_string(),
                        language: "rust".to_string(),
                        code: PROGPU_RS_SNIPPET.to_string(),
                        description: "ProGPU WebGPU browser entry point with Brotli loader & Inter separate assets".to_string(),
                    }),
                    reactions: vec![
                        Reaction { emoji: "🦀".to_string(), count: 31, chosen_by_me: true },
                        Reaction { emoji: "♥".to_string(), count: 12, chosen_by_me: false },
                    ],
                    inline_keyboard: vec![],
                    status: DeliveryStatus::Read,
                    edited: false,
                    pinned: false,
                    views: Some(730),
                },
                Message {
                    id: MessageId(10004),
                    chat_id: ChatId(1001),
                    topic_id: Some(topic_rsx),
                    sender_id: UserId(5),
                    sender_name: "Tomasz Zielinski".to_string(),
                    sender_color: 0xFFEC4899,
                    is_outgoing: false,
                    timestamp: "17:23".to_string(),
                    text: "Quick poll for next sprint — which FerroGram power feature should we benchmark on WebGPU next?".to_string(),
                    reply_to: None,
                    forwarded_from: None,
                    attachment: Some(Attachment::Poll {
                        id: "poll-sprint-next".to_string(),
                        question: "Next FerroGram ProGPU Showcase Priority?".to_string(),
                        options: vec![
                            PollOption { text: "100k-row Virtualized TreeDataGrid Chat Archive".to_string(), votes: 42, chosen_by_me: true },
                            PollOption { text: "Multi-Window Floating FerroDock Chat Popouts".to_string(), votes: 37, chosen_by_me: false },
                            PollOption { text: "Live TextMate Diff Viewer in FerroText".to_string(), votes: 29, chosen_by_me: false },
                            PollOption { text: "GPU-Accelerated Voice Waveform & Video Calls".to_string(), votes: 21, chosen_by_me: false },
                        ],
                        is_anonymous: false,
                        allows_multiple: false,
                        is_quiz: false,
                        correct_option: None,
                        explanation: None,
                        closed: false,
                    }),
                    reactions: vec![
                        Reaction { emoji: "👌".to_string(), count: 9, chosen_by_me: false },
                    ],
                    inline_keyboard: vec![],
                    status: DeliveryStatus::Read,
                    edited: false,
                    pinned: false,
                    views: Some(680),
                },
                Message {
                    id: MessageId(10005),
                    chat_id: ChatId(1001),
                    topic_id: Some(topic_dock),
                    sender_id: UserId(4),
                    sender_name: "Sofia Lindqvist".to_string(),
                    sender_color: 0xFFF59E0B,
                    is_outgoing: false,
                    timestamp: "17:28".to_string(),
                    text: "Left a short voice recap on the **WinUI 3 Cobalt & Daylight Mica** refinements + FerroDock tab spacing — check the waveform player below!".to_string(),
                    reply_to: None,
                    forwarded_from: None,
                    attachment: Some(Attachment::VoiceNote {
                        id: "voice-winui-recap".to_string(),
                        duration_secs: 38,
                        waveform: vec![
                            0.22, 0.45, 0.78, 0.92, 0.61, 0.35, 0.84, 0.96, 0.72, 0.48,
                            0.30, 0.66, 0.88, 0.95, 0.54, 0.40, 0.74, 0.82, 0.64, 0.38,
                            0.52, 0.79, 0.90, 0.68, 0.44, 0.28, 0.58, 0.70, 0.42, 0.20,
                        ],
                        transcript: Some("Hey team! The WinUI 3 custom theme bridges cleanly into FerroDock tabs, TreeDataGrid selection highlights, and FerroText dark/light palettes — try switching Cobalt Dark, Daylight Mica, and Emerald Graphite from the top command bar!".to_string()),
                        listened: false,
                    }),
                    reactions: vec![
                        Reaction { emoji: "◆".to_string(), count: 14, chosen_by_me: false },
                        Reaction { emoji: "★".to_string(), count: 11, chosen_by_me: true },
                    ],
                    inline_keyboard: vec![],
                    status: DeliveryStatus::Read,
                    edited: false,
                    pinned: false,
                    views: Some(512),
                },
            ],
        },

        // 2. FerroGram Design & WinUI 3
        Chat {
            id: ChatId(1002),
            kind: ChatKind::Group,
            title: "WinUI 3 Design Guild".to_string(),
            username: "@winui3_ferro".to_string(),
            description: "Custom WinUI 3 themes, Mica elevation hierarchy, rounded Fluent 2 geometry, and accessibility contrast audits.".to_string(),
            avatar_color: 0xFF8B5CF6,
            initials: "W3".to_string(),
            member_count: 326,
            online_count: 48,
            is_verified: true,
            is_pinned: true,
            is_muted: false,
            is_archived: false,
            unread_count: 2,
            unread_mentions: 0,
            draft: String::new(),
            folder_ids: vec![FOLDER_ALL, FOLDER_ENG],
            topics: vec![],
            active_topic_id: None,
            members: core_members(),
            pinned_message_id: Some(MessageId(20001)),
            messages: vec![
                Message {
                    id: MessageId(20001),
                    chat_id: ChatId(1002),
                    topic_id: None,
                    sender_id: UserId(4),
                    sender_name: "Sofia Lindqvist".to_string(),
                    sender_color: 0xFFF59E0B,
                    is_outgoing: false,
                    timestamp: "16:10".to_string(),
                    text: "Published **WinUI3_Fluent2_Design_Spec.pdf** with exact dark/light Mica elevation tokens, 1px hairline border opacities, and compact density typography rules.".to_string(),
                    reply_to: None,
                    forwarded_from: None,
                    attachment: Some(Attachment::PdfDocument {
                        id: winui_pdf.id.clone(),
                        title: winui_pdf.title.clone(),
                        filename: winui_pdf.filename.clone(),
                        page_count: winui_pdf.page_count,
                        size_kb: ((winui_pdf.bytes.len() / 1024).max(1)) as u32,
                        author: winui_pdf.author.clone(),
                        bytes: winui_pdf.bytes.clone(),
                    }),
                    reactions: vec![
                        Reaction { emoji: "❖".to_string(), count: 24, chosen_by_me: true },
                        Reaction { emoji: "◆".to_string(), count: 15, chosen_by_me: false },
                    ],
                    inline_keyboard: vec![],
                    status: DeliveryStatus::Read,
                    edited: false,
                    pinned: true,
                    views: Some(290),
                },
                Message {
                    id: MessageId(20002),
                    chat_id: ChatId(1002),
                    topic_id: None,
                    sender_id: UserId(2),
                    sender_name: "Elena Kowalska".to_string(),
                    sender_color: 0xFF8B5CF6,
                    is_outgoing: false,
                    timestamp: "16:28".to_string(),
                    text: "Attached the declarative `ResourceDictionary` bridge that maps our **Telegram Cobalt** palette cleanly into both `FerroDock` and `TreeDataGrid`:".to_string(),
                    reply_to: None,
                    forwarded_from: None,
                    attachment: Some(Attachment::CodeSnippet {
                        id: "code-winui-theme".to_string(),
                        filename: "cobalt_theme.rs".to_string(),
                        language: "rust".to_string(),
                        code: WINUI_THEME_RS_SNIPPET.to_string(),
                        description: "Declarative WinUI 3 resource bridge for FerroDock & TreeDataGrid".to_string(),
                    }),
                    reactions: vec![
                        Reaction { emoji: "🦀".to_string(), count: 13, chosen_by_me: false },
                    ],
                    inline_keyboard: vec![],
                    status: DeliveryStatus::Read,
                    edited: false,
                    pinned: false,
                    views: Some(244),
                },
                Message {
                    id: MessageId(20003),
                    chat_id: ChatId(1002),
                    topic_id: None,
                    sender_id: ME_USER_ID,
                    sender_name: "Alex Nowak".to_string(),
                    sender_color: 0xFF2AABEE,
                    is_outgoing: true,
                    timestamp: "16:45".to_string(),
                    text: "All five palettes (**Telegram Cobalt**, **Daylight Mica**, **Midnight Obsidian**, **Emerald Graphite**, and **WinUI High Contrast**) switch live with zero layout flicker! Also added a **Compact Density** toggle in the command bar.".to_string(),
                    reply_to: None,
                    forwarded_from: None,
                    attachment: Some(Attachment::PhotoCard {
                        id: "media-palette-sheet".to_string(),
                        title: "FerroGram WinUI 3 Elevation & Color Sheet".to_string(),
                        caption: "5 Palettes · 1px Hairline Strokes · Fluent 2 Corner Scale (4/8/12px)".to_string(),
                        width: 1920,
                        height: 1080,
                        accent_hex: 0xFF2AABEE,
                        secondary_hex: 0xFF6366F1,
                        badge: "FIGMA / PROGPU".to_string(),
                    }),
                    reactions: vec![
                        Reaction { emoji: "⭐".to_string(), count: 18, chosen_by_me: false },
                    ],
                    inline_keyboard: vec![],
                    status: DeliveryStatus::Read,
                    edited: true,
                    pinned: false,
                    views: Some(205),
                },
            ],
        },

        // 3. Rust Systems & WASM Channel
        Chat {
            id: ChatId(1003),
            kind: ChatKind::Channel,
            title: "Rust & ProGPU Dispatch".to_string(),
            username: "@rust_progpu".to_string(),
            description: "Deep dives on Rust UI frameworks, WebGPU rendering pipelines, WebAssembly Brotli optimization, and zero-cost declarative state.".to_string(),
            avatar_color: 0xFFEA580C,
            initials: "RP".to_string(),
            member_count: 28450,
            online_count: 1920,
            is_verified: true,
            is_pinned: false,
            is_muted: false,
            is_archived: false,
            unread_count: 4,
            unread_mentions: 0,
            draft: String::new(),
            folder_ids: vec![FOLDER_ALL, FOLDER_CHANNELS, FOLDER_ENG],
            topics: vec![],
            active_topic_id: None,
            members: core_members(),
            pinned_message_id: Some(MessageId(30001)),
            messages: vec![
                Message {
                    id: MessageId(30001),
                    chat_id: ChatId(1003),
                    topic_id: None,
                    sender_id: UserId(5),
                    sender_name: "Rust & ProGPU Dispatch".to_string(),
                    sender_color: 0xFFEA580C,
                    is_outgoing: false,
                    timestamp: "14:30".to_string(),
                    text: "New long-form **Instant View** article: *Shipping Native Rust Desktop & WebGPU Apps with FerroUI ProGPU* — includes benchmark tables, release checklists, and declarative `rsx!` patterns.".to_string(),
                    reply_to: None,
                    forwarded_from: None,
                    attachment: Some(Attachment::MarkdownArticle {
                        id: "md-progpu-dispatch".to_string(),
                        title: "Shipping Native Rust Desktop & WebGPU Apps with FerroUI ProGPU".to_string(),
                        subtitle: "Zero-Skia WASM, Brotli-11 streaming, TreeDataGrid virtualization & FerroDock".to_string(),
                        author: "Tomasz Zielinski".to_string(),
                        read_minutes: 5,
                        markdown: RUST_WASM_ARTICLE.to_string(),
                    }),
                    reactions: vec![
                        Reaction { emoji: "🦀".to_string(), count: 412, chosen_by_me: true },
                        Reaction { emoji: "⭐".to_string(), count: 289, chosen_by_me: false },
                        Reaction { emoji: "😀".to_string(), count: 94, chosen_by_me: false },
                    ],
                    inline_keyboard: vec![],
                    status: DeliveryStatus::Read,
                    edited: false,
                    pinned: true,
                    views: Some(14820),
                },
                Message {
                    id: MessageId(30002),
                    chat_id: ChatId(1003),
                    topic_id: None,
                    sender_id: UserId(5),
                    sender_name: "Rust & ProGPU Dispatch".to_string(),
                    sender_color: 0xFFEA580C,
                    is_outgoing: false,
                    timestamp: "15:42".to_string(),
                    text: "### Weekly Benchmark Snapshot\n\n| Metric | Value | Notes |\n| :--- | :---: | :--- |\n| First Frame (WebGPU) | **< 120 ms** | After Brotli decode |\n| TreeDataGrid 10k scroll | **60 FPS** | Container pool: 19 rows |\n| PDF Cached Scroll | **64.7 FPS** | 128 MiB GPU tile cache |\n\n> [!IMPORTANT]\n> Every single widget on screen is rendered via FerroUI retained controls — zero HTML DOM emulation!".to_string(),
                    reply_to: None,
                    forwarded_from: None,
                    attachment: None,
                    reactions: vec![
                        Reaction { emoji: "🦀".to_string(), count: 318, chosen_by_me: false },
                    ],
                    inline_keyboard: vec![],
                    status: DeliveryStatus::Read,
                    edited: false,
                    pinned: false,
                    views: Some(11240),
                },
            ],
        },

        // 4. @FerroBot — Interactive Bot with Inline Keyboard & Slash Commands
        Chat {
            id: ChatId(1004),
            kind: ChatKind::Bot,
            title: "FerroBot".to_string(),
            username: "@FerroBot".to_string(),
            description: "Interactive FerroGram assistant bot. Run /start, /help, /code, /pdf, /poll, /stats or click inline keyboard actions!".to_string(),
            avatar_color: 0xFF06B6D4,
            initials: "FB".to_string(),
            member_count: 2,
            online_count: 1,
            is_verified: true,
            is_pinned: false,
            is_muted: false,
            is_archived: false,
            unread_count: 1,
            unread_mentions: 0,
            draft: String::new(),
            folder_ids: vec![FOLDER_ALL, FOLDER_BOTS],
            topics: vec![],
            active_topic_id: None,
            members: vec![],
            pinned_message_id: None,
            messages: vec![
                Message {
                    id: MessageId(40001),
                    chat_id: ChatId(1004),
                    topic_id: None,
                    sender_id: UserId(7),
                    sender_name: "FerroBot".to_string(),
                    sender_color: 0xFF06B6D4,
                    is_outgoing: false,
                    timestamp: "17:05".to_string(),
                    text: "Hello **Alex**! I'm **@FerroBot** — your interactive Telegram automation assistant.\n\nTry typing `/help`, `/code`, `/pdf`, `/poll`, or `/stats` — or tap any inline keyboard button below:".to_string(),
                    reply_to: None,
                    forwarded_from: None,
                    attachment: None,
                    reactions: vec![
                        Reaction { emoji: "🦀".to_string(), count: 2, chosen_by_me: true },
                    ],
                    inline_keyboard: vec![
                        vec![
                            InlineButton { text: "🦀 Generate Rust Snippet".to_string(), callback_data: "bot:gen_code".to_string(), accent: true },
                            InlineButton { text: "⬒ Send PDF Report".to_string(), callback_data: "bot:send_pdf".to_string(), accent: false },
                        ],
                        vec![
                            InlineButton { text: "◆ Workspace Stats".to_string(), callback_data: "bot:stats".to_string(), accent: false },
                            InlineButton { text: "★ Launch Quick Poll".to_string(), callback_data: "bot:poll".to_string(), accent: false },
                        ],
                    ],
                    status: DeliveryStatus::Read,
                    edited: false,
                    pinned: false,
                    views: None,
                },
            ],
        },

        // 5. Saved Messages (Personal Cloud Vault)
        Chat {
            id: ChatId(1005),
            kind: ChatKind::SavedMessages,
            title: "Saved Messages".to_string(),
            username: "Cloud Vault".to_string(),
            description: "Personal synced cloud notes, code snippets, Markdown guides, and pinned PDFs.".to_string(),
            avatar_color: 0xFF2AABEE,
            initials: "SM".to_string(),
            member_count: 1,
            online_count: 1,
            is_verified: false,
            is_pinned: true,
            is_muted: false,
            is_archived: false,
            unread_count: 0,
            unread_mentions: 0,
            draft: String::new(),
            folder_ids: vec![FOLDER_ALL, FOLDER_BOTS, FOLDER_DIRECT],
            topics: vec![],
            active_topic_id: None,
            members: vec![],
            pinned_message_id: Some(MessageId(50001)),
            messages: vec![
                Message {
                    id: MessageId(50001),
                    chat_id: ChatId(1005),
                    topic_id: None,
                    sender_id: ME_USER_ID,
                    sender_name: "Alex Nowak".to_string(),
                    sender_color: 0xFF2AABEE,
                    is_outgoing: true,
                    timestamp: "12:00".to_string(),
                    text: "Pinned my **FerroGram Power-User Quick Guide** here. Click **Open in Markdown Studio** to edit and preview side-by-side!".to_string(),
                    reply_to: None,
                    forwarded_from: None,
                    attachment: Some(Attachment::MarkdownArticle {
                        id: "md-saved-guide".to_string(),
                        title: "FerroGram Power-User Quick Guide".to_string(),
                        subtitle: "Dock presets, TreeDataGrid views, FerroText, PDF Viewer & Live Bot API".to_string(),
                        author: "Alex Nowak".to_string(),
                        read_minutes: 3,
                        markdown: SAVED_NOTES_ARTICLE.to_string(),
                    }),
                    reactions: vec![
                        Reaction { emoji: "★".to_string(), count: 1, chosen_by_me: true },
                    ],
                    inline_keyboard: vec![],
                    status: DeliveryStatus::Read,
                    edited: false,
                    pinned: true,
                    views: None,
                },
            ],
        },

        // 6. Elena Kowalska (Direct Chat)
        Chat {
            id: ChatId(1006),
            kind: ChatKind::Private,
            title: "Elena Kowalska".to_string(),
            username: "@elenak".to_string(),
            description: "Principal UI Architect · WinUI 3 & Declarative RSX".to_string(),
            avatar_color: 0xFF8B5CF6,
            initials: "EK".to_string(),
            member_count: 2,
            online_count: 2,
            is_verified: true,
            is_pinned: false,
            is_muted: false,
            is_archived: false,
            unread_count: 1,
            unread_mentions: 0,
            draft: String::new(),
            folder_ids: vec![FOLDER_ALL, FOLDER_DIRECT, FOLDER_ENG],
            topics: vec![],
            active_topic_id: None,
            members: vec![],
            pinned_message_id: None,
            messages: vec![
                Message {
                    id: MessageId(60001),
                    chat_id: ChatId(1006),
                    topic_id: None,
                    sender_id: UserId(2),
                    sender_name: "Elena Kowalska".to_string(),
                    sender_color: 0xFF8B5CF6,
                    is_outgoing: false,
                    timestamp: "16:50".to_string(),
                    text: "Just verified the **TreeDataGrid** hierarchical folder + forum topic expansion in Chrome WebGPU — buttery smooth 60 FPS even while resizing the **FerroDock** splitter!".to_string(),
                    reply_to: None,
                    forwarded_from: None,
                    attachment: None,
                    reactions: vec![
                        Reaction { emoji: "⭐".to_string(), count: 2, chosen_by_me: true },
                    ],
                    inline_keyboard: vec![],
                    status: DeliveryStatus::Read,
                    edited: false,
                    pinned: false,
                    views: None,
                },
                Message {
                    id: MessageId(60002),
                    chat_id: ChatId(1006),
                    topic_id: None,
                    sender_id: ME_USER_ID,
                    sender_name: "Alex Nowak".to_string(),
                    sender_color: 0xFF2AABEE,
                    is_outgoing: true,
                    timestamp: "16:54".to_string(),
                    text: "Awesome! Can you double-check the **Markdown Studio** split tab when switching from *Cobalt Dark* to *Daylight Mica*? TextMate should swap `DarkPlus` → `LightPlus` automatically.".to_string(),
                    reply_to: None,
                    forwarded_from: None,
                    attachment: None,
                    reactions: vec![
                        Reaction { emoji: "👌".to_string(), count: 1, chosen_by_me: false },
                    ],
                    inline_keyboard: vec![],
                    status: DeliveryStatus::Read,
                    edited: false,
                    pinned: false,
                    views: None,
                },
                Message {
                    id: MessageId(60003),
                    chat_id: ChatId(1006),
                    topic_id: None,
                    sender_id: UserId(2),
                    sender_name: "Elena Kowalska".to_string(),
                    sender_color: 0xFF8B5CF6,
                    is_outgoing: false,
                    timestamp: "17:02".to_string(),
                    text: "Confirmed — `DarkPlus` and `LightPlus` swap instantaneously in both `FerroText` and `MarkdownTextBlock` fenced code blocks. Ready to ship to `main` and GitHub Pages!".to_string(),
                    reply_to: Some(ReplyPreview {
                        message_id: MessageId(60002),
                        sender_name: "Alex Nowak".to_string(),
                        excerpt: "Can you double-check the Markdown Studio split tab...".to_string(),
                    }),
                    forwarded_from: None,
                    attachment: None,
                    reactions: vec![],
                    inline_keyboard: vec![],
                    status: DeliveryStatus::Read,
                    edited: false,
                    pinned: false,
                    views: None,
                },
            ],
        },

        // 7. Marcus Chen (Direct Chat with WGSL Shader)
        Chat {
            id: ChatId(1007),
            kind: ChatKind::Private,
            title: "Marcus Chen".to_string(),
            username: "@mchen_gpu".to_string(),
            description: "ProGPU & WebGPU Shader Pipeline Engineer".to_string(),
            avatar_color: 0xFF10B981,
            initials: "MC".to_string(),
            member_count: 2,
            online_count: 2,
            is_verified: false,
            is_pinned: false,
            is_muted: false,
            is_archived: false,
            unread_count: 0,
            unread_mentions: 0,
            draft: String::new(),
            folder_ids: vec![FOLDER_ALL, FOLDER_DIRECT, FOLDER_ENG],
            topics: vec![],
            active_topic_id: None,
            members: vec![],
            pinned_message_id: None,
            messages: vec![
                Message {
                    id: MessageId(70001),
                    chat_id: ChatId(1007),
                    topic_id: None,
                    sender_id: UserId(3),
                    sender_name: "Marcus Chen".to_string(),
                    sender_color: 0xFF10B981,
                    is_outgoing: false,
                    timestamp: "15:11".to_string(),
                    text: "Here's the Dual-Kawase Mica surface fragment shader for ProGPU WebGPU — open it in **FerroText** to review the sampling weights:".to_string(),
                    reply_to: None,
                    forwarded_from: None,
                    attachment: Some(Attachment::CodeSnippet {
                        id: "code-mica-wgsl".to_string(),
                        filename: "mica_backdrop.wgsl".to_string(),
                        language: "rust".to_string(),
                        code: WGSL_BLUR_SNIPPET.to_string(),
                        description: "Dual-Kawase backdrop blur shader for WinUI 3 Mica surfaces".to_string(),
                    }),
                    reactions: vec![
                        Reaction { emoji: "⭐".to_string(), count: 2, chosen_by_me: true },
                    ],
                    inline_keyboard: vec![],
                    status: DeliveryStatus::Read,
                    edited: false,
                    pinned: false,
                    views: None,
                },
            ],
        },

        // 8. Secret E2E Chat — Nadia Hassan (MTProto RFC)
        Chat {
            id: ChatId(1008),
            kind: ChatKind::SecretChat {
                fingerprint: "4F9A · 8C12 · E70B · 3D41".to_string(),
            },
            title: "Nadia Hassan (Secret)".to_string(),
            username: "@nadia_sec".to_string(),
            description: "End-to-End Encrypted Secret Chat · 2048-bit DH Key Verified".to_string(),
            avatar_color: 0xFF6366F1,
            initials: "NH".to_string(),
            member_count: 2,
            online_count: 2,
            is_verified: true,
            is_pinned: false,
            is_muted: false,
            is_archived: false,
            unread_count: 0,
            unread_mentions: 0,
            draft: String::new(),
            folder_ids: vec![FOLDER_ALL, FOLDER_DIRECT],
            topics: vec![],
            active_topic_id: None,
            members: vec![],
            pinned_message_id: Some(MessageId(80001)),
            messages: vec![
                Message {
                    id: MessageId(80001),
                    chat_id: ChatId(1008),
                    topic_id: None,
                    sender_id: UserId(6),
                    sender_name: "Nadia Hassan".to_string(),
                    sender_color: 0xFF6366F1,
                    is_outgoing: false,
                    timestamp: "13:20".to_string(),
                    text: "Sharing the **MTProto 2.0 & Sandboxed Markdown Security Brief** over our E2E channel. Key fingerprint `4F9A · 8C12 · E70B · 3D41` verified.".to_string(),
                    reply_to: None,
                    forwarded_from: None,
                    attachment: Some(Attachment::PdfDocument {
                        id: sec_pdf.id.clone(),
                        title: sec_pdf.title.clone(),
                        filename: sec_pdf.filename.clone(),
                        page_count: sec_pdf.page_count,
                        size_kb: ((sec_pdf.bytes.len() / 1024).max(1)) as u32,
                        author: sec_pdf.author.clone(),
                        bytes: sec_pdf.bytes.clone(),
                    }),
                    reactions: vec![
                        Reaction { emoji: "◆".to_string(), count: 2, chosen_by_me: true },
                    ],
                    inline_keyboard: vec![],
                    status: DeliveryStatus::Read,
                    edited: false,
                    pinned: true,
                    views: None,
                },
                Message {
                    id: MessageId(80002),
                    chat_id: ChatId(1008),
                    topic_id: None,
                    sender_id: UserId(6),
                    sender_name: "Nadia Hassan".to_string(),
                    sender_color: 0xFF6366F1,
                    is_outgoing: false,
                    timestamp: "13:26".to_string(),
                    text: "Reference Rust KDF layout for our MTProto gateway adapter:".to_string(),
                    reply_to: None,
                    forwarded_from: None,
                    attachment: Some(Attachment::CodeSnippet {
                        id: "code-mtproto-kdf".to_string(),
                        filename: "mtproto_kdf.rs".to_string(),
                        language: "rust".to_string(),
                        code: MTPROTO_KDF_SNIPPET.to_string(),
                        description: "MTProto v2 AES-256-IGE key/IV derivation stub".to_string(),
                    }),
                    reactions: vec![],
                    inline_keyboard: vec![],
                    status: DeliveryStatus::Read,
                    edited: false,
                    pinned: false,
                    views: None,
                },
            ],
        },

        // 9. Telegram Release Radar (Channel)
        Chat {
            id: ChatId(1009),
            kind: ChatKind::Channel,
            title: "FerroUI Release Radar".to_string(),
            username: "@ferroui_releases".to_string(),
            description: "Official FerroUI changelog announcements, benchmarks, and ecosystem apps.".to_string(),
            avatar_color: 0xFF14B8A6,
            initials: "FR".to_string(),
            member_count: 9320,
            online_count: 612,
            is_verified: true,
            is_pinned: false,
            is_muted: true,
            is_archived: false,
            unread_count: 0,
            unread_mentions: 0,
            draft: String::new(),
            folder_ids: vec![FOLDER_ALL, FOLDER_CHANNELS],
            topics: vec![],
            active_topic_id: None,
            members: vec![],
            pinned_message_id: None,
            messages: vec![
                Message {
                    id: MessageId(90001),
                    chat_id: ChatId(1009),
                    topic_id: None,
                    sender_id: UserId(2),
                    sender_name: "FerroUI Release Radar".to_string(),
                    sender_color: 0xFF14B8A6,
                    is_outgoing: false,
                    timestamp: "Yesterday".to_string(),
                    text: "## FerroUI 0.7.0-preview.1 Highlights\n\n- **ProGPU WebGPU** binary bridge for `wasm32-unknown-emscripten` with Brotli-11 delivery\n- **Declarative `ferroui-view`** with `rsx!`, `#[component(rerender)]`, `TreeDataGrid` builders, and `MarkdownTextBlock`\n- **WinUI 3 Theme** with Dark, Light, Compact Density, and High Contrast variants\n- **FerroDock** multi-window browser popouts, pinning, and JSON layout serialization\n- **FerroEdit / FerroText** virtualized code editor with TextMate grammars and folding".to_string(),
                    reply_to: None,
                    forwarded_from: None,
                    attachment: Some(Attachment::LinkPreview {
                        url: "https://github.com/FerroUI/FerroGram".to_string(),
                        site_name: "GitHub · FerroUI".to_string(),
                        title: "FerroUI/FerroGram — Full-Featured Telegram Client in Rust".to_string(),
                        description: "Declarative FerroUI · ProGPU · FerroDock · TreeDataGrid · FerroText · Markdown · PDF · Custom WinUI 3 Theme".to_string(),
                    }),
                    reactions: vec![
                        Reaction { emoji: "👌".to_string(), count: 184, chosen_by_me: true },
                        Reaction { emoji: "♥".to_string(), count: 126, chosen_by_me: false },
                    ],
                    inline_keyboard: vec![],
                    status: DeliveryStatus::Read,
                    edited: false,
                    pinned: false,
                    views: Some(8410),
                },
            ],
        },

        // 10. Archived Chat
        Chat {
            id: ChatId(1010),
            kind: ChatKind::Group,
            title: "2025 Migration Archive".to_string(),
            username: "@legacy_archive".to_string(),
            description: "Read-only archive of historical architecture notes.".to_string(),
            avatar_color: 0xFF64748B,
            initials: "MA".to_string(),
            member_count: 14,
            online_count: 0,
            is_verified: false,
            is_pinned: false,
            is_muted: true,
            is_archived: true,
            unread_count: 0,
            unread_mentions: 0,
            draft: String::new(),
            folder_ids: vec![FOLDER_ARCHIVED],
            topics: vec![],
            active_topic_id: None,
            members: vec![],
            pinned_message_id: None,
            messages: vec![
                Message {
                    id: MessageId(100001),
                    chat_id: ChatId(1010),
                    topic_id: None,
                    sender_id: UserId(5),
                    sender_name: "Tomasz Zielinski".to_string(),
                    sender_color: 0xFF64748B,
                    is_outgoing: false,
                    timestamp: "Dec 12".to_string(),
                    text: "Legacy migration completed — all services moved to **FerroUI ProGPU**.".to_string(),
                    reply_to: None,
                    forwarded_from: None,
                    attachment: None,
                    reactions: vec![],
                    inline_keyboard: vec![],
                    status: DeliveryStatus::Read,
                    edited: false,
                    pinned: false,
                    views: None,
                },
            ],
        },
    ]
}

pub fn initial_voice_call() -> VoiceCallState {
    VoiceCallState {
        active: true,
        chat_id: ChatId(1001),
        title: "FerroUI Core Dev · Daily Sync Stage".to_string(),
        elapsed_secs: 742,
        self_muted: true,
        self_deafened: false,
        screen_sharing: false,
        participants: vec![
            VoiceParticipant {
                user_id: UserId(2),
                name: "Elena Kowalska".to_string(),
                initials: "EK".to_string(),
                avatar_color: 0xFF8B5CF6,
                is_speaking: true,
                is_muted: false,
                hand_raised: false,
                audio_level: 0.78,
            },
            VoiceParticipant {
                user_id: UserId(3),
                name: "Marcus Chen".to_string(),
                initials: "MC".to_string(),
                avatar_color: 0xFF10B981,
                is_speaking: false,
                is_muted: false,
                hand_raised: false,
                audio_level: 0.14,
            },
            VoiceParticipant {
                user_id: UserId(4),
                name: "Sofia Lindqvist".to_string(),
                initials: "SL".to_string(),
                avatar_color: 0xFFF59E0B,
                is_speaking: false,
                is_muted: true,
                hand_raised: true,
                audio_level: 0.0,
            },
            VoiceParticipant {
                user_id: ME_USER_ID,
                name: "Alex Nowak (You)".to_string(),
                initials: "AN".to_string(),
                avatar_color: 0xFF2AABEE,
                is_speaking: false,
                is_muted: true,
                hand_raised: false,
                audio_level: 0.0,
            },
        ],
    }
}

pub fn initial_activity_events() -> Vec<ActivityEvent> {
    vec![
        ActivityEvent {
            id: 1,
            timestamp: "17:30:01".to_string(),
            protocol: "ProGPU".to_string(),
            category: "Renderer".to_string(),
            summary: "Initialized FerroUI ProGPU hardware command pipeline".to_string(),
            latency_ms: 4,
            status: "OK".to_string(),
        },
        ActivityEvent {
            id: 2,
            timestamp: "17:30:02".to_string(),
            protocol: "WinUI 3".to_string(),
            category: "Theme".to_string(),
            summary: "Applied Telegram Cobalt Dark palette across WinUI, Dock & TreeDataGrid".to_string(),
            latency_ms: 2,
            status: "OK".to_string(),
        },
        ActivityEvent {
            id: 3,
            timestamp: "17:30:02".to_string(),
            protocol: "PDF".to_string(),
            category: "Attachments".to_string(),
            summary: "Indexed 3 embedded multi-page PDF 1.4 documents (7 total pages)".to_string(),
            latency_ms: 3,
            status: "READY".to_string(),
        },
        ActivityEvent {
            id: 4,
            timestamp: "17:30:03".to_string(),
            protocol: "FerroDock".to_string(),
            category: "Workspace".to_string(),
            summary: "Mounted multi-pane workspace (Chats, Chat Tabs, FerroText, PDF, Inspector)".to_string(),
            latency_ms: 6,
            status: "ACTIVE".to_string(),
        },
        ActivityEvent {
            id: 5,
            timestamp: "17:30:04".to_string(),
            protocol: "Telegram".to_string(),
            category: "Sync".to_string(),
            summary: "Loaded 10 conversations, 4 forum topics, 7 contacts (Offline Instant Engine)".to_string(),
            latency_ms: 1,
            status: "SYNCED".to_string(),
        },
    ]
}
