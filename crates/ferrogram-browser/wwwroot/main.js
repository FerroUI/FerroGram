import { FerroExports } from "./ferroui.js";
import { loadModule } from "./ferroui-loader.js";

if (typeof window === "undefined") {
    throw new Error("Expected to be running in a browser");
}

// Browser fetch bridge used only when the user explicitly connects a live Telegram Bot API token.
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

// `loadModule` handles Brotli streaming decompression (`ferrogram_browser.wasm.br`) and
// parallel fetching/registration of separate Inter font assets (`<meta name="ferroui-assets">`)
// before `createRuntime()` resolves.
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
}
