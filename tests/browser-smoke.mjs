// End-to-end headless Chrome verification for the built ProGPU FerroGram browser site.
// Runs against the Brotli-compressed site produced by `FerroUI/scripts/build-browser.sh`.
//
// Verifies:
// 1. Default launch shows Real Telegram Sign-In (`demoMode === false`, `workspaceUnlocked === false`)
//    in both Cobalt Dark and Daylight Mica, plus Mobile Portrait Login (390x844)
// 2. Opening Settings from Login & flipping Demo Mode ON unlocks the spacious Telegram Classic workspace
// 3. Desktop Wide (1440x900) Telegram Classic, Split IDE, PDF Viewer, Daylight Mica & Docs Studio
// 4. Responsive Mobile Portrait (390x844), Mobile Chat Thread, and Mobile Landscape (844x390)
// 5. Demo Mode OFF cleanly returns to Real Telegram Sign-In with zero page/console errors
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
        await page.screenshot(path.join(shotDir, "01-login-desktop-dark.png"));

        // Capture Daylight Mica Login & Mobile Portrait Login too when capturing visual QA shots
        await page.evaluate("globalThis.ferrogram.ferrogramSetTheme('daylight')");
        await sleep(350);
        await page.screenshot(path.join(shotDir, "01b-login-desktop-light.png"));

        await page.evaluate("globalThis.ferrogram.ferrogramSetTheme('cobalt')");
        await page.send("Emulation.setDeviceMetricsOverride", {
            width: 390,
            height: 844,
            deviceScaleFactor: 2,
            mobile: true,
        });
        await page.evaluate("globalThis.ferrogram.ferrogramSetViewport(390, 844)");
        await sleep(450);
        await page.screenshot(path.join(shotDir, "01c-login-mobile.png"));

        await page.send("Emulation.setDeviceMetricsOverride", {
            width: 1440,
            height: 900,
            deviceScaleFactor: 1,
            mobile: false,
        });
        await page.evaluate("globalThis.ferrogram.ferrogramSetViewport(1440, 900)");
        await sleep(400);
    }

    // 2. Open Settings directly from Login screen (where the Demo Mode ToggleSwitch lives)
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenSettingsOnLogin(true)"), true);
    await sleep(400);
    const stateSettings = JSON.parse(await page.evaluate("globalThis.ferrogram.ferrogramState()"));
    assert.equal(stateSettings.showSettingsOnLogin, true);
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "02-settings-from-login.png"));
    }

    // 3. Flip Demo Mode ON via the Settings switch handler -> unlocks spacious Telegram Classic workspace!
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetDemoMode(true)"), true);
    await sleep(900);

    const stateDemo = JSON.parse(await page.evaluate("globalThis.ferrogram.ferrogramState()"));
    console.log("Demo Mode Desktop state:", JSON.stringify(stateDemo));
    assert.equal(stateDemo.demoMode, true);
    assert.equal(stateDemo.workspaceUnlocked, true);
    assert.equal(stateDemo.layoutPreset, "Telegram Classic");
    assert(stateDemo.chatCount >= 8, `expected >=8 demo chats, got ${stateDemo.chatCount}`);
    assert(stateDemo.pdfDocs >= 3, `expected >=3 PDFs, got ${stateDemo.pdfDocs}`);
    assert(stateDemo.codeDocs >= 3, `expected >=3 code docs, got ${stateDemo.codeDocs}`);
    assert(stateDemo.openDocumentTabs >= 3, `expected >=3 dock tabs, got ${stateDemo.openDocumentTabs}`);
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "03-demo-desktop-classic.png"));
    }

    // 4. Verify Split IDE, PDF Viewer, Daylight Mica Classic, and Docs Studio
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetLayout('ide')"), true);
    await sleep(500);
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "03b-demo-desktop-split-ide.png"));
    }

    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('pdf')"), true);
    await sleep(500);
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "04-demo-pdf-viewer.png"));
    }

    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetTheme('daylight')"), true);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetLayout('classic')"), true);
    await sleep(550);
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "05-daylight-classic.png"));
    }

    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetLayout('docs')"), true);
    await sleep(550);
    const stateDaylight = JSON.parse(await page.evaluate("globalThis.ferrogram.ferrogramState()"));
    assert.equal(stateDaylight.theme, "Daylight Mica");
    assert.equal(stateDaylight.layoutPreset, "PDF & Docs Studio");
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "05b-daylight-docs-studio.png"));
    }

    // 5. Switch back to Cobalt Dark & send `/stats` to @FerroBot
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetTheme('cobalt')"), true);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetLayout('classic')"), true);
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
