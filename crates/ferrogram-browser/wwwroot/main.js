import { FerroExports } from "./ferroui.js";
import { loadModule } from "./ferroui-loader.js";

if (typeof window === "undefined") {
    throw new Error("Expected to be running in a browser");
}

// ── 1. Browser Fetch Bridge (optional Bot API HTTP fallback) ────────────────
globalThis.ferrogramFetch = async (method, url, bodyJson, onDone) => {
    try {
        const init = {
            method,
            headers: bodyJson ? { "Content-Type": "application/json" } : {},
            body: bodyJson || undefined,
        };
        const response = await fetch(url, init);
        const text = await response.text();
        onDone(response.status, text, "");
    } catch (err) {
        onDone(0, "", String(err && err.message ? err.message : err));
    }
};

// ── 2. Native Browser MTProto 2.0 WebSocket Bridge (wss://*.web.telegram.org/apiws) ──
const wsRegistry = new Map();

globalThis.ferrogramWsOpen = (connId, wsUrl, onOpen, onBytes, onError, onClose) => {
    try {
        const ws = new WebSocket(wsUrl, "binary");
        ws.binaryType = "arraybuffer";
        wsRegistry.set(connId, ws);

        ws.addEventListener("open", () => {
            if (wsRegistry.get(connId) === ws) {
                onOpen();
            }
        });
        ws.addEventListener("message", (event) => {
            if (wsRegistry.get(connId) !== ws) return;
            if (event.data instanceof ArrayBuffer) {
                onBytes(new Uint8Array(event.data));
            } else if (event.data instanceof Blob) {
                event.data.arrayBuffer().then((buf) => {
                    if (wsRegistry.get(connId) === ws) {
                        onBytes(new Uint8Array(buf));
                    }
                });
            }
        });
        ws.addEventListener("error", () => {
            if (wsRegistry.get(connId) === ws) {
                onError(`WebSocket error connecting to ${wsUrl}`);
            }
        });
        ws.addEventListener("close", (event) => {
            if (wsRegistry.get(connId) === ws) {
                wsRegistry.delete(connId);
                onClose(event.reason || `closed (${event.code})`);
            }
        });
    } catch (err) {
        onError(String(err && err.message ? err.message : err));
    }
};

globalThis.ferrogramWsSend = (connId, bytes) => {
    const ws = wsRegistry.get(connId);
    if (ws && ws.readyState === WebSocket.OPEN) {
        ws.send(bytes);
    }
};

globalThis.ferrogramWsClose = (connId) => {
    const ws = wsRegistry.get(connId);
    if (ws) {
        wsRegistry.delete(connId);
        try {
            ws.close();
        } catch (_) {}
    }
};

// ── 3. Persistent localStorage & Platform Helpers ───────────────────────────
globalThis.ferrogramStorageGet = (key) => {
    try {
        const v = window.localStorage.getItem(key);
        return v === null ? "" : v;
    } catch (_) {
        return "";
    }
};

globalThis.ferrogramStorageHas = (key) => {
    try {
        return window.localStorage.getItem(key) !== null;
    } catch (_) {
        return false;
    }
};

globalThis.ferrogramStorageSet = (key, value) => {
    try {
        window.localStorage.setItem(key, value);
    } catch (_) {}
};

globalThis.ferrogramStorageRemove = (key) => {
    try {
        window.localStorage.removeItem(key);
    } catch (_) {}
};

globalThis.ferrogramCopyText = (text) => {
    try {
        if (navigator.clipboard && navigator.clipboard.writeText) {
            navigator.clipboard.writeText(text).catch(() => {});
        }
    } catch (_) {}
};

globalThis.ferrogramOpenUrl = (url) => {
    try {
        window.open(url, "_blank", "noopener,noreferrer");
    } catch (_) {}
};

globalThis.ferrogramViewportWidth = () => {
    const out = document.getElementById("out");
    if (out && out.clientWidth > 0) return out.clientWidth;
    return window.visualViewport ? window.visualViewport.width : window.innerWidth;
};

globalThis.ferrogramViewportHeight = () => {
    const out = document.getElementById("out");
    if (out && out.clientHeight > 0) return out.clientHeight;
    return window.visualViewport ? window.visualViewport.height : window.innerHeight;
};

// ── 4. Boot ProGPU WebGPU FerroGram WASM Runtime ────────────────────────────
const loaded = await loadModule({
    script: "./ferrogram-browser.js",
    element: document.getElementById("out"),
});

if (loaded) {
    const runtime = await loaded.createRuntime();
    performance.mark("module instantiated");

    FerroExports.attach(runtime);
    await runtime.initializeScanner();
    globalThis.ferrogram = runtime;

    performance.mark("runMain start");
    runtime.runMain(globalThis.location.href);
    performance.mark("runMain end");

    // Synchronize browser resize & iOS orientation / visualViewport keyboard changes live
    const syncViewport = () => {
        const w = globalThis.ferrogramViewportWidth();
        const h = globalThis.ferrogramViewportHeight();
        if (typeof runtime.ferrogramSetViewport === "function") {
            runtime.ferrogramSetViewport(w, h);
        }
    };
    window.addEventListener("resize", syncViewport, { passive: true });
    window.addEventListener("orientationchange", syncViewport, { passive: true });
    if (window.visualViewport) {
        window.visualViewport.addEventListener("resize", syncViewport, { passive: true });
    }
    syncViewport();
}
