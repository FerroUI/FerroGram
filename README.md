# FerroGram

**FerroGram** is a full-featured Telegram workstation built 100% in Rust with [**FerroUI**](https://github.com/wieslawsoltes/FerroUI) declarative UI (`rsx!`, `#[component(rerender)]`, fine-grained signals, hooks), **ProGPU** (WebGPU in the browser, native GPU on desktop), and a custom modern theme layered over **WinUI 3** (`ferroui-themes-winui`).

**Live Browser Version (GitHub Pages · ProGPU WebGPU + Brotli WASM):** https://ferroui.com/FerroGram/

## Showcase Highlights

- **Declarative FerroUI (`ferroui-view`)**: Built end-to-end with `rsx!`, `#[component(rerender)]`, signals, hooks, and typed styles — zero XAML files required in application code.
- **ProGPU-Only Rendering**: Strictly verified (`scripts/check-renderer.sh`) to link **ProGPU** with zero Skia, Vello, HarfBuzz, or wgpu in WebAssembly browser builds.
- **Custom WinUI 3 Theme (`ferrogram-theme`)**: Five curated WinUI 3 palettes (*Cobalt Dark*, *Daylight Mica*, *AMOLED Obsidian*, *Emerald Graphite*, *High Contrast*) + *Normal/Compact* density bridging WinUI 3, FerroDock, TreeDataGrid, MarkdownTextBlock, PdfView, and FerroText dynamically.
- **Multi-Pane `FerroDock` Workspace (`ferrogram-dock`)**: Drag-and-drop split docking, tabbed chats/documents, edge-pinned auto-hide tools, floating windows, and 4 one-click layout presets (*Telegram Classic*, *Developer IDE*, *PDF & Docs Studio*, *Focus Mode*).
- **5 Extensive `TreeDataGrid` Views (`ferrogram-controls`)**:
  1. Hierarchical **Chats & Supergroup Forum Topics** (`HierarchicalTreeDataGridSource` + custom WinUI avatar/badge templates + folder filters)
  2. Sortable **Contacts Directory**
  3. Hierarchical **Chat Inspector & Shared Files / PDFs / Code / Members**
  4. **Global Full-Text Message & Artifact Search**
  5. **Live ProGPU & Telegram Protocol Telemetry Log**
- **FerroText Code Workbench (`ferrogram-code`)**: Declarative wrapper over `ferroui-edit::TextEditor` + bundled `ferroui-textmate` grammars (50+ languages), line numbers, word wrap, folding, theme sync, and direct **Send to Chat** publishing.
- **Cross-Platform PDF Viewer (`ferrogram-pdf`)**: Uses native PDFium GPU (`ferroui-controls-pdf`) on desktop and a pure-Rust PDF 1.4 vector/text engine rendered natively via ProGPU `DrawingContext` in the browser — with zoom, outline bookmarks, page list, and full-text search highlights.
- **Telegram Markdown & Live Split Studio (`ferrogram-markdown`)**: `MarkdownTextBlock` with GFM tables, alerts, task lists, spoilers, and TextMate code highlighting, plus a live side-by-side **FerroText ↔ MarkdownTextBlock** studio.
- **Full Telegram Client UX + Live Bot API / MTProto Gateway (`ferrogram-core`)**: Instant zero-network workspace with interactive `@FerroBot` slash commands (`/help`, `/code`, `/pdf`, `/poll`, `/stats`), inline keyboards, polls, reactions, replies, editing, pinning, forwarding, scheduled messages, ProGPU voice waveforms & Voice Stage, plus live **Telegram Bot API** HTTPS connectivity (`getMe`, `getUpdates`, `sendMessage`).

## Workspace Crates

| Crate | Purpose |
| :--- | :--- |
| `crates/ferrogram-core` | Pure-Rust Telegram domain model, reactive store, search engine, PDF 1.4 generator, live Bot API transport |
| `crates/ferrogram-theme` | Custom WinUI 3 design system (5 palettes, Compact density, Dock/TreeDataGrid/Markdown/PDF resource bridge) |
| `crates/ferrogram-pdf` | Cross-platform declarative PDF viewer (PDFium + pure-Rust ProGPU vector canvas) |
| `crates/ferrogram-code` | Declarative FerroText (`ferroui-edit` + `ferroui-textmate`) code workbench control |
| `crates/ferrogram-markdown` | Declarative Telegram Markdown viewer & live FerroText split studio |
| `crates/ferrogram-controls` | Reusable WinUI 3 Telegram controls (`AvatarBadge`, `AudioWaveformControl`, `MessageBubble`, `MessageComposer`, `ChatThreadView`, `PollCard`, `VoiceStagePanel`, and 5 `TreeDataGrid` panels) |
| `crates/ferrogram-dock` | Reusable declarative `FerroDock` orchestrator bridging `DockControl` with `ComponentHost` panes |
| `crates/ferrogram-app` | Main `FerroGramApp` composition root, WinUI 3 command bar, modals, and status bar |
| `crates/ferrogram-desktop` | Native ProGPU desktop executable |
| `crates/ferrogram-browser` | ProGPU WebGPU WebAssembly host packaged with Brotli-11 for GitHub Pages |

## Building & Running

```bash
# Run unit & component tests
cargo test --workspace --exclude ferrogram-browser

# Run native ProGPU desktop app
cargo run --profile fast-release -p ferrogram-desktop

# Build ProGPU WebGPU browser bundle (with Brotli for GitHub Pages)
source ~/browser-tools/env.sh
FERROUI_BROWSER_WORKSPACE=$PWD FerroUI/scripts/build-browser.sh ferrogram-browser --brotli

# Verify strictly ProGPU-only dependency graph
bash scripts/check-renderer.sh wasm32-unknown-emscripten

# Run headless Chrome browser smoke test
node tests/browser-smoke.mjs target/browser/ferrogram-browser
```
