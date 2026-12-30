// End-to-end headless Chrome verification for the built ProGPU FerroGram browser site.
// Runs against the Brotli-compressed site produced by `FerroUI/scripts/build-browser.sh`.
//
//   node tests/browser-smoke.mjs <site-dir> [screenshot-dir]

import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { open, sleep } from "../FerroUI/scripts/browser/harness.mjs";

const site = process.argv[2];
const shotDir = process.argv[3] || "";
if (!site) {
    console.error("usage: node tests/browser-smoke.mjs <site-dir> [screenshot-dir]");
    process.exit(2);
}

if (shotDir) {
    fs.mkdirSync(shotDir, { recursive: true });
}

const page = await open(site, { width: 1440, height: 900, network: true });
try {
    const httpFailures = [];
    page.on("Network.responseReceived", (p) => {
        if (p.response.status >= 400) {
            httpFailures.push(`[http ${p.response.status}] ${p.response.url}`);
        }
    });

    // 1. Wait for ProGPU first frame & splash close
    await page.waitFor(
        "typeof globalThis.ferrogram === 'object' && document.querySelector('canvas') && " +
            "(document.querySelector('.ferroui-splash') === null || document.querySelector('.ferroui-splash').classList.contains('splash-close'))",
        180000
    );
    await sleep(1500);

    const state0 = JSON.parse(await page.evaluate("globalThis.ferrogram.ferrogramState()"));
    const rendering = await page.evaluate("globalThis.ferrogram.ferrogramRendering()");
    const wasmInfo = await page.evaluate("globalThis.ferrouiModule?.wasm ?? null");

    console.log("Initial state:", JSON.stringify(state0));
    console.log("Rendering:", rendering, "WASM:", JSON.stringify(wasmInfo));

    assert.equal(httpFailures.length, 0, `HTTP failures: ${httpFailures.join("; ")}`);
    assert.equal(state0.app, "FerroGram");
    assert(state0.chatCount >= 10, `expected >=10 chats, got ${state0.chatCount}`);
    assert(state0.pdfDocs >= 3, `expected >=3 PDFs, got ${state0.pdfDocs}`);
    assert(state0.codeDocs >= 3, `expected >=3 code docs, got ${state0.codeDocs}`);
    assert(state0.openDocumentTabs >= 3, `expected >=3 dock tabs, got ${state0.openDocumentTabs}`);
    assert(rendering.includes("renderer=ProGPU"), `expected ProGPU rendering, got ${rendering}`);
    if (wasmInfo) {
        assert.equal(wasmInfo.encoding, "br", `expected Brotli (.wasm.br), got ${JSON.stringify(wasmInfo)}`);
    }

    if (shotDir) {
        await page.screenshot(path.join(shotDir, "01-cobalt-ide.png"));
    }

    // 2. Open PDF Viewer tab & verify pure-Rust ProGPU PDF canvas renders cleanly
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('pdf')"), true);
    await sleep(600);
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "02-pdf-viewer.png"));
    }

    // 3. Open Markdown Studio split tab
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('markdown')"), true);
    await sleep(600);
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "03-markdown-studio.png"));
    }

    // 4. Switch to Daylight Mica light WinUI 3 custom theme & Docs Studio preset
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetTheme('daylight')"), true);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetLayout('docs')"), true);
    await sleep(700);
    const state1 = JSON.parse(await page.evaluate("globalThis.ferrogram.ferrogramState()"));
    assert.equal(state1.theme, "Daylight Mica");
    assert.equal(state1.layoutPreset, "PDF & Docs Studio");
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "04-daylight-docs-studio.png"));
    }

    // 5. Switch back to Cobalt Dark & send a live message to @FerroBot (`/stats`)
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetTheme('cobalt')"), true);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetLayout('classic')"), true);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('chat:1004')"), true);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSendMessage('/stats')"), true);
    await sleep(700);
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "05-classic-bot.png"));
    }

    assert.equal(page.errors.length, 0, `Page errors: ${page.errors.join("; ")}`);
    console.log("ok    FerroGram ProGPU browser suite passed with zero errors!");
} finally {
    await page.close();
}
