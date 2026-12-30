#!/usr/bin/env bash
# Verify the resolved FerroGram graph uses ProGPU without Skia, Vello, HarfBuzz, or wgpu.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
if [ "$#" -eq 0 ]; then
    set -- wasm32-unknown-emscripten
fi

for TARGET in "$@"; do
    PKG="ferrogram-browser"
    if [ "$TARGET" != "wasm32-unknown-emscripten" ]; then
        PKG="ferrogram-desktop"
    fi
    GRAPH="$(cd "$ROOT" && cargo tree --locked --target "$TARGET" -p "$PKG" -e normal,build)"
    if [[ "$GRAPH" =~ ferroui-skia|skia-safe|skia-bindings ]]; then
        printf 'Skia entered the active %s graph for %s.\n' "$PKG" "$TARGET" >&2
        exit 1
    fi
    if [[ "$GRAPH" =~ ferroui-vello ]]; then
        printf 'Vello entered the active %s graph for %s.\n' "$PKG" "$TARGET" >&2
        exit 1
    fi
    if [[ "$TARGET" == "wasm32-unknown-emscripten" && "$GRAPH" =~ ferroui-harfbuzz|harfbuzz-sys|wgpu-core|wgpu-hal|wgpu-native ]]; then
        printf 'HarfBuzz or wgpu entered the active browser graph for %s.\n' "$TARGET" >&2
        exit 1
    fi
    if [[ ! "$GRAPH" =~ ferroui-progpu ]]; then
        printf 'FerroUI ProGPU is missing from the %s graph for %s.\n' "$PKG" "$TARGET" >&2
        exit 1
    fi
    printf 'Verified FerroUI ProGPU without Skia/Vello for %s (%s)\n' "$PKG" "$TARGET"
done
