// Loads the module, connects it with the page and starts FerroGram.

import { FerroExports } from "./ferroui.js";
import { loadModule } from "./ferroui-loader.js";
import { attachHost } from "./host.js";

/** Says on the splash why nothing opens, and offers to try again. */
function tell(error) {
    const line = document.getElementById("progress");
    if (!line) { return; }
    const reason = String(error?.message ?? error);
    const away = !navigator.onLine || /fetch|network|load failed/i.test(reason);
    line.hidden = false;
    line.textContent = away
        ? "FerroGram could not be loaded. Check your connection and try again."
        : "FerroGram could not start. It needs a current version of Chrome, Edge, Safari or Firefox.";
    const again = document.createElement("button");
    again.type = "button";
    again.textContent = "Try again";
    again.addEventListener("click", () => globalThis.location.reload());
    const detail = document.createElement("small");
    detail.textContent = reason.slice(0, 200);
    line.after(again, detail);
    line.parentElement.classList.add("failed");
}

try {
    const loaded = await loadModule({
        script: "./ferrogram-browser.js",
        element: document.getElementById("out"),
    });
    // Without a module the page is about to load again.
    if (loaded) {
        const runtime = await loaded.createRuntime();
        performance.mark("module instantiated");
        FerroExports.attach(runtime);
        attachHost(runtime);
        await runtime.initializeScanner();
        globalThis.ferrogram = runtime;
        runtime.runMain(globalThis.location.href);
        performance.mark("application started");
    }
} catch (error) {
    tell(error);
    throw error;
}
