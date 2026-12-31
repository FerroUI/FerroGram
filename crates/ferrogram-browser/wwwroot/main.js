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

globalThis.ferrogramWsOpen = (connId, wsUrl, fallbackUrl, onOpen, onBytes, onError, onClose) => {
    const urls = fallbackUrl && fallbackUrl !== wsUrl ? [wsUrl, fallbackUrl] : [wsUrl];
    let attempt = 0;

    const connectNext = () => {
        const currentUrl = urls[attempt];
        try {
            const ws = new WebSocket(currentUrl, "binary");
            ws.binaryType = "arraybuffer";
            let opened = false;
            let settled = false;

            const timer = setTimeout(() => {
                if (opened || settled) return;
                settled = true;
                try {
                    ws.close();
                } catch (_) {}
                if (wsRegistry.get(connId)?.ws !== ws) return;
                if (attempt + 1 < urls.length) {
                    attempt += 1;
                    connectNext();
                } else {
                    wsRegistry.delete(connId);
                    onError(`Connection timed out (${currentUrl})`);
                }
            }, 10000);

            wsRegistry.set(connId, { ws, timer });

            ws.addEventListener("open", () => {
                clearTimeout(timer);
                if (wsRegistry.get(connId)?.ws === ws) {
                    opened = true;
                    onOpen();
                }
            });
            ws.addEventListener("message", (event) => {
                if (wsRegistry.get(connId)?.ws !== ws) return;
                if (event.data instanceof ArrayBuffer) {
                    onBytes(new Uint8Array(event.data));
                } else if (event.data instanceof Blob) {
                    event.data.arrayBuffer().then((buf) => {
                        if (wsRegistry.get(connId)?.ws === ws) {
                            onBytes(new Uint8Array(buf));
                        }
                    });
                }
            });
            ws.addEventListener("error", () => {
                clearTimeout(timer);
                if (wsRegistry.get(connId)?.ws !== ws || settled) return;
                if (!opened && attempt + 1 < urls.length) {
                    settled = true;
                    attempt += 1;
                    try {
                        ws.close();
                    } catch (_) {}
                    connectNext();
                    return;
                }
                settled = true;
                onError(`WebSocket error connecting to ${currentUrl}`);
            });
            ws.addEventListener("close", (event) => {
                clearTimeout(timer);
                if (wsRegistry.get(connId)?.ws !== ws) return;
                if (!opened && !settled && attempt + 1 < urls.length) {
                    settled = true;
                    attempt += 1;
                    connectNext();
                    return;
                }
                wsRegistry.delete(connId);
                onClose(event.reason || `closed (${event.code})`);
            });
        } catch (err) {
            if (attempt + 1 < urls.length) {
                attempt += 1;
                connectNext();
            } else {
                onError(String(err && err.message ? err.message : err));
            }
        }
    };

    connectNext();
};

globalThis.ferrogramWsSend = (connId, bytes) => {
    const entry = wsRegistry.get(connId);
    const ws = entry && entry.ws;
    if (ws && ws.readyState === WebSocket.OPEN) {
        // Copy out of WASM linear/shared memory into a standalone Uint8Array before sending
        ws.send(new Uint8Array(bytes));
    }
};

globalThis.ferrogramWsClose = (connId) => {
    const entry = wsRegistry.get(connId);
    if (entry) {
        clearTimeout(entry.timer);
        wsRegistry.delete(connId);
        try {
            entry.ws.close();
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
    const fallbackCopy = () => {
        try {
            const ta = document.createElement("textarea");
            ta.value = text;
            ta.setAttribute("readonly", "");
            ta.style.position = "fixed";
            ta.style.left = "-9999px";
            document.body.appendChild(ta);
            ta.select();
            document.execCommand("copy");
            document.body.removeChild(ta);
        } catch (_) {}
    };
    try {
        if (navigator.clipboard && navigator.clipboard.writeText) {
            navigator.clipboard.writeText(text).catch(fallbackCopy);
        } else {
            fallbackCopy();
        }
    } catch (_) {
        fallbackCopy();
    }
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
