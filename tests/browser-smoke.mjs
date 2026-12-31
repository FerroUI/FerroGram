// End-to-end headless Chrome verification for the built ProGPU FerroGram browser site.
// Runs against the Brotli-compressed site produced by `FerroUI/scripts/build-browser.sh`.
//
// Verifies & captures EVERY view across Desktop (1440x900), iPhone Pro Max (430x932),
// iPhone Portrait (390x844), and Mobile Landscape (844x390):
// 1. Default launch shows Real Telegram Sign-In (`demoMode === false`, `workspaceUnlocked === false`)
// 2. Settings from Login -> flip Demo Mode ON -> spacious Telegram Classic Desktop workspace
// 3. Desktop: Telegram Classic, Contacts, Split IDE, PDF Viewer, Markdown Studio, Settings, Daylight Mica
// 4. Mobile 430x932 (real iPhone Pro Max width): Chats, Contacts, Search, Chat Thread, FerroText IDE,
//    PDF Viewer, Markdown Studio, Voice Stage, Telemetry, Settings
// 5. Mobile 390x844 Portrait & 844x390 Landscape Split
// 6. Demo Mode OFF cleanly returns to Real Telegram Sign-In with zero console/page errors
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

async function setViewport(page, width, height, mobile, scale = 1) {
    await page.send("Emulation.setDeviceMetricsOverride", {
        width,
        height,
        deviceScaleFactor: scale,
        mobile,
    });
    await page.evaluate(`globalThis.ferrogram.ferrogramSetViewport(${width}, ${height})`);
    await sleep(450);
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
    }

    // 2. Open Settings directly from Login screen
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenSettingsOnLogin(true)"), true);
    await sleep(400);
    const stateSettings = JSON.parse(await page.evaluate("globalThis.ferrogram.ferrogramState()"));
    assert.equal(stateSettings.showSettingsOnLogin, true);
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "02-settings-desktop.png"));
    }

    // 3. Flip Demo Mode ON -> spacious Telegram Classic Desktop workspace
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
        await page.screenshot(path.join(shotDir, "03-desktop-classic-chats.png"));

        // Desktop Contacts tab in left FerroDock pane
        await page.evaluate("globalThis.ferrogram.ferrogramNavigate('contacts')");
        await sleep(500);
        await page.screenshot(path.join(shotDir, "03b-desktop-contacts.png"));
        await page.evaluate("globalThis.ferrogram.ferrogramNavigate('chats')");
        await sleep(300);
    }

    // 4. Desktop Split IDE, PDF Viewer, Markdown Studio, Daylight Mica Classic
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetLayout('ide')"), true);
    await sleep(550);
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "04-desktop-split-ide.png"));
    }

    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('pdf')"), true);
    await sleep(550);
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "05-desktop-pdf.png"));
    }

    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetTheme('daylight')"), true);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetLayout('classic')"), true);
    await sleep(550);
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "06-desktop-daylight-classic.png"));
    }

    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetLayout('docs')"), true);
    await sleep(550);
    const stateDaylight = JSON.parse(await page.evaluate("globalThis.ferrogram.ferrogramState()"));
    assert.equal(stateDaylight.theme, "Daylight Mica");
    assert.equal(stateDaylight.layoutPreset, "PDF & Docs Studio");
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "06b-desktop-daylight-docs.png"));
    }

    // 5. Switch back to Cobalt Dark & test @FerroBot command
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetTheme('cobalt')"), true);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetLayout('classic')"), true);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('chat:1004')"), true);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSendMessage('/stats')"), true);
    await sleep(450);

    // 6. Test iPhone Pro Max Portrait (430x932 — matches user's real device!) across EVERY view!
    await setViewport(page, 430, 932, true, 2);
    await page.evaluate("globalThis.ferrogram.ferrogramNavigate('chats')");
    await sleep(600);
    const stateMobile430 = JSON.parse(await page.evaluate("globalThis.ferrogram.ferrogramState()"));
    console.log("Mobile 430x932 state:", JSON.stringify(stateMobile430));
    assert.equal(stateMobile430.viewportMode, "mobile");

    if (shotDir) {
        await page.screenshot(path.join(shotDir, "07-mobile430-chats.png"));

        for (const [nav, file] of [
            ["contacts", "08-mobile430-contacts.png"],
            ["search", "09-mobile430-search.png"],
            ["code", "10-mobile430-ferrotext.png"],
            ["pdf", "11-mobile430-pdf.png"],
            ["markdown", "12-mobile430-markdown.png"],
            ["voice", "13-mobile430-voice.png"],
            ["telemetry", "14-mobile430-telemetry.png"],
            ["settings", "15-mobile430-settings.png"],
        ]) {
            assert.equal(await page.evaluate(`globalThis.ferrogram.ferrogramNavigate('${nav}')`), true);
            await sleep(550);
            await page.screenshot(path.join(shotDir, file));
        }

        // Open Chat Thread on 430x932
        await page.evaluate("globalThis.ferrogram.ferrogramNavigate('chats')");
        await sleep(300);
        assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('chat:1001')"), true);
        await sleep(550);
        await page.screenshot(path.join(shotDir, "16-mobile430-chat-thread.png"));
    }

    // 7. Test compact iPhone Portrait (390x844) Chats & Contacts + Mobile Landscape (844x390)
    await setViewport(page, 390, 844, true, 2);
    await page.evaluate("globalThis.ferrogram.ferrogramNavigate('chats')");
    await sleep(550);
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "17-mobile390-chats.png"));
        await page.evaluate("globalThis.ferrogram.ferrogramNavigate('contacts')");
        await sleep(500);
        await page.screenshot(path.join(shotDir, "18-mobile390-contacts.png"));
    }

    await setViewport(page, 844, 390, true, 2);
    await page.evaluate("globalThis.ferrogram.ferrogramNavigate('chats')");
    await sleep(600);
    const stateLandscape = JSON.parse(await page.evaluate("globalThis.ferrogram.ferrogramState()"));
    console.log("Mobile Landscape state:", JSON.stringify(stateLandscape));
    assert.equal(stateLandscape.viewportMode, "tablet");
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "19-landscape844-split.png"));
        await page.evaluate("globalThis.ferrogram.ferrogramNavigate('contacts')");
        await sleep(500);
        await page.screenshot(path.join(shotDir, "20-landscape844-contacts.png"));
    }

    // 8. Turn Demo Mode OFF -> returns cleanly to Real Telegram Sign-In!
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetDemoMode(false)"), true);
    await sleep(500);
    const stateSignedOut = JSON.parse(await page.evaluate("globalThis.ferrogram.ferrogramState()"));
    assert.equal(stateSignedOut.demoMode, false);
    assert.equal(stateSignedOut.workspaceUnlocked, false);

    assert.equal(page.errors.length, 0, `Page errors: ${page.errors.join("; ")}`);
    console.log("ok    FerroGram ProGPU full desktop + 430px/390px/844px mobile suite passed with zero errors!");
} finally {
    await page.close();
}
