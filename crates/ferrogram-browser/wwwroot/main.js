// Loads the module, connects it with the page and starts FerroGram.

import { FerroExports } from "./ferroui.js";
import { loadModule } from "./ferroui-loader.js";
import { attachHost } from "./host.js";

function tell(text) {
    const line = document.getElementById("progress");
    if (line) {
        line.hidden = false;
        line.textContent = text;
        line.parentElement.classList.add("failed");
    }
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
    tell(`FerroGram could not start. ${error?.message ?? error}`);
    throw error;
}
