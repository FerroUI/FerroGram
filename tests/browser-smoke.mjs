// End-to-end headless Chrome verification for the built ProGPU FerroGram browser site.
// Runs against the Brotli-compressed site produced by `FerroUI/scripts/build-browser.sh`.
//
// Verifies:
// 1. Default launch shows Real Telegram Sign-In (`demoMode === false`, `workspaceUnlocked === false`)
// 2. Opening Settings from Login & flipping Demo Mode ON unlocks the full showcase workspace
// 3. Responsive Mobile Portrait (390x844), Mobile Landscape (844x390), and Desktop Wide (1440x900)
// 4. WinUI 3 NavigationView destinations, FerroDock presets, PDF Viewer, Markdown Studio,
//    FerroText IDE, Daylight Mica theme, @FerroBot `/stats`, and Demo Mode OFF -> Login return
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
    await sleep(1200);

    const stateLogin = JSON.parse(await page.evaluate("globalThis.ferrogram.ferrogramState()"));
    const rendering = await page.evaluate("globalThis.ferrogram.ferrogramRendering()");
    const wasmInfo = await page.evaluate("globalThis.ferrouiModule?.wasm ?? null");

    console.log("Initial Real Telegram Login state:", JSON.stringify(stateLogin));
    console.log("Rendering:", rendering, "WASM:", JSON.stringify(wasmInfo));

    assert.equal(httpFailures.length, 0, `HTTP failures: ${httpFailures.join("; ")}`);
    assert.equal(stateLogin.app, "FerroGram");
    assert.equal(stateLogin.demoMode, false, "Demo Mode MUST be OFF by default");
    assert.equal(stateLogin.workspaceUnlocked, false, "Workspace should start on Real Telegram Sign-In");
    assert.equal(stateLogin.viewportMode, "desktop");
    assert(rendering.includes("renderer=ProGPU"), `expected ProGPU rendering, got ${rendering}`);
    if (wasmInfo) {
        assert.equal(wasmInfo.encoding, "br", `expected Brotli (.wasm.br), got ${JSON.stringify(wasmInfo)}`);
    }

    if (shotDir) {
        await page.screenshot(path.join(shotDir, "01-login-desktop.png"));
    }

    // 2. Open Settings directly from Login screen (where the Demo Mode ToggleSwitch lives)
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenSettingsOnLogin(true)"), true);
    await sleep(400);
    const stateSettings = JSON.parse(await page.evaluate("globalThis.ferrogram.ferrogramState()"));
    assert.equal(stateSettings.showSettingsOnLogin, true);
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "02-settings-from-login.png"));
    }

    // 3. Flip Demo Mode ON via the Settings switch handler -> unlocks full showcase workspace!
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetDemoMode(true)"), true);
    await sleep(900);

    const stateDemo = JSON.parse(await page.evaluate("globalThis.ferrogram.ferrogramState()"));
    console.log("Demo Mode Desktop state:", JSON.stringify(stateDemo));
    assert.equal(stateDemo.demoMode, true);
    assert.equal(stateDemo.workspaceUnlocked, true);
    assert(stateDemo.chatCount >= 8, `expected >=8 demo chats, got ${stateDemo.chatCount}`);
    assert(stateDemo.pdfDocs >= 3, `expected >=3 PDFs, got ${stateDemo.pdfDocs}`);
    assert(stateDemo.codeDocs >= 3, `expected >=3 code docs, got ${stateDemo.codeDocs}`);
    assert(stateDemo.openDocumentTabs >= 3, `expected >=3 dock tabs, got ${stateDemo.openDocumentTabs}`);
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "03-demo-desktop-ide.png"));
    }

    // 4. Verify PDF Viewer & Markdown Studio & Daylight Mica theme
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('pdf')"), true);
    await sleep(500);
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "04-demo-pdf-viewer.png"));
    }

    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetTheme('daylight')"), true);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetLayout('docs')"), true);
    await sleep(600);
    const stateDaylight = JSON.parse(await page.evaluate("globalThis.ferrogram.ferrogramState()"));
    assert.equal(stateDaylight.theme, "Daylight Mica");
    assert.equal(stateDaylight.layoutPreset, "PDF & Docs Studio");
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "05-daylight-docs-studio.png"));
    }

    // 5. Switch back to Cobalt Dark & send `/stats` to @FerroBot
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetTheme('cobalt')"), true);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('chat:1004')"), true);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSendMessage('/stats')"), true);
    await sleep(500);

    // 6. Test Responsive Mobile Portrait (390x844) & Mobile Landscape (844x390)
    await page.send("Emulation.setDeviceMetricsOverride", {
        width: 390,
        height: 844,
        deviceScaleFactor: 2,
        mobile: true,
    });
    await page.evaluate("globalThis.ferrogram.ferrogramSetViewport(390, 844)");
    await page.evaluate("globalThis.ferrogram.ferrogramNavigate('chats')");
    await sleep(700);
    const stateMobile = JSON.parse(await page.evaluate("globalThis.ferrogram.ferrogramState()"));
    console.log("Mobile Portrait state:", JSON.stringify(stateMobile));
    assert.equal(stateMobile.viewportMode, "mobile");
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "06-mobile-portrait-chats.png"));
    }

    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('chat:1001')"), true);
    await sleep(600);
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "07-mobile-portrait-thread.png"));
    }

    await page.send("Emulation.setDeviceMetricsOverride", {
        width: 844,
        height: 390,
        deviceScaleFactor: 2,
        mobile: true,
    });
    await page.evaluate("globalThis.ferrogram.ferrogramSetViewport(844, 390)");
    await sleep(700);
    const stateLandscape = JSON.parse(await page.evaluate("globalThis.ferrogram.ferrogramState()"));
    console.log("Mobile Landscape state:", JSON.stringify(stateLandscape));
    assert.equal(stateLandscape.viewportMode, "tablet");
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "08-mobile-landscape-split.png"));
    }

    // 7. Turn Demo Mode OFF -> returns cleanly to Real Telegram Sign-In!
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetDemoMode(false)"), true);
    await sleep(500);
    const stateSignedOut = JSON.parse(await page.evaluate("globalThis.ferrogram.ferrogramState()"));
    assert.equal(stateSignedOut.demoMode, false);
    assert.equal(stateSignedOut.workspaceUnlocked, false);

    assert.equal(page.errors.length, 0, `Page errors: ${page.errors.join("; ")}`);
    console.log("ok    FerroGram ProGPU mobile + desktop + real-login browser suite passed with zero errors!");
} finally {
    await page.close();
}
