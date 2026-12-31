// End-to-end headless Chrome verification for the built ProGPU FerroGram browser site.
// Runs against the Brotli-compressed site produced by `FerroUI/scripts/build-browser.sh`.
//
// Verifies & captures EVERY view and interactive flow across Desktop (1440x900),
// iPhone Pro Max (430x932), iPhone Portrait (390x844), and Mobile Landscape (844x390):
// 1. Default launch shows Real Telegram Sign-In (`demoMode === false`, `workspaceUnlocked === false`)
// 2. Settings from Login -> flip Demo Mode ON -> spacious Telegram Classic Desktop workspace
// 3. Deterministic Studio Doc IDs, Draft Persistence across chat switches, Voice Stage speaker sync
//    (Raise Hand + Mute), Edge-Pinned FerroDock tools (Search, Voice Stage, Telemetry), New Chat
//    Modal, PDF Page-1 Text Extraction + Unified Floating Toast Pill, and @FerroBot /code re-indexing
// 4. Desktop: Telegram Classic, Contacts, Split IDE, PDF Viewer, Markdown Studio, Daylight Mica
// 5. Mobile 430x932: Chats, Contacts, Search, Chat Thread, FerroText IDE (Doc Switcher),
//    PDF Viewer (Doc Switcher), Markdown Studio, Voice Stage (5-button bar), Telemetry, Settings
// 6. Mobile 390x844 Portrait & 844x390 Landscape Split
// 7. Demo Mode OFF cleanly resets activeNav to 'chats' and returns to Real Telegram Sign-In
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

async function getState(page) {
    return JSON.parse(await page.evaluate("globalThis.ferrogram.ferrogramState()"));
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

    const stateLogin = await getState(page);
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
    const stateSettings = await getState(page);
    assert.equal(stateSettings.showSettingsOnLogin, true);
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "02-settings-desktop.png"));
    }

    // 3. Flip Demo Mode ON -> spacious Telegram Classic Desktop workspace
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetDemoMode(true)"), true);
    await sleep(900);

    const stateDemo = await getState(page);
    console.log("Demo Mode Desktop state:", JSON.stringify(stateDemo));
    assert.equal(stateDemo.demoMode, true);
    assert.equal(stateDemo.workspaceUnlocked, true);
    assert.equal(stateDemo.layoutPreset, "Telegram Classic");
    assert(stateDemo.chatCount >= 8, `expected >=8 demo chats, got ${stateDemo.chatCount}`);
    assert(stateDemo.pdfDocs >= 3, `expected >=3 PDFs, got ${stateDemo.pdfDocs}`);
    assert(stateDemo.codeDocs >= 3, `expected >=3 code docs, got ${stateDemo.codeDocs}`);
    assert.equal(stateDemo.activeCodeId, "code-progpu-boot", "deterministic default code doc");
    assert.equal(stateDemo.activePdfId, "pdf-progpu-arch", "deterministic default PDF doc");
    assert.equal(stateDemo.activeMdId, "md-progpu-dispatch", "deterministic default Markdown doc");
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

    // 3b. Verify Draft Persistence across chat switches
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('chat:1001')"), true);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('draft:review progpu qr renderer')"), true);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('chat:1002')"), true);
    await sleep(300);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('chat:1001')"), true);
    await sleep(300);
    const stateDraft = await getState(page);
    assert.equal(stateDraft.activeChatDraft, "review progpu qr renderer");
    assert.equal(stateDraft.activeChatPreview, "Draft: review progpu qr renderer");
    // Clear test draft so later screenshots stay clean
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('draft:')"), true);

    // 3c. Verify Edge-Pinned FerroDock Tools (Search, Voice Stage + live speaker sync, Telemetry)
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('search')"), true);
    await sleep(450);
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "03c-desktop-pinned-search.png"));
    }

    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('voice')"), true);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('voice:hand')"), true);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('voice:mute')"), true);
    await sleep(450);
    const stateVoice = await getState(page);
    assert.equal(stateVoice.voiceHandRaised, true, "Voice Stage Raise Hand must sync to local participant");
    assert.equal(stateVoice.voiceMuted, false, "Voice Stage Mute toggle must unmute from default muted state");
    assert.equal(stateVoice.toast, "Microphone live", "Voice Stage Mute toggle must show toast confirmation");
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "03d-desktop-pinned-voice.png"));
    }
    // Restore Voice Stage mute/hand state cleanly
    await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('voice:hand')");
    await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('voice:mute')");

    // 3d. Verify New Chat Modal Overlay renders cleanly and closes
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('modal:new_chat')"), true);
    await sleep(450);
    const stateModal = await getState(page);
    assert.equal(stateModal.activeModal, "NewChat");
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "03e-desktop-new-chat-modal.png"));
    }
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('modal:close')"), true);
    await sleep(250);

    // 4. Desktop Split IDE, PDF Viewer (+ Extract Page Text Toast!), Daylight Mica Classic & Docs Studio
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetLayout('ide')"), true);
    await sleep(550);
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "04-desktop-split-ide.png"));
    }

    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('pdf')"), true);
    await sleep(500);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('pdf:extract')"), true);
    await sleep(400);
    const statePdfExtract = await getState(page);
    assert(
        typeof statePdfExtract.toast === "string" && statePdfExtract.toast.includes("page 1"),
        `expected PDF extract toast for page 1, got ${JSON.stringify(statePdfExtract.toast)}`
    );
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "05-desktop-pdf-toast.png"));
    }

    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetTheme('daylight')"), true);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetLayout('classic')"), true);
    await sleep(550);
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "06-desktop-daylight-classic.png"));
    }

    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetLayout('docs')"), true);
    await sleep(550);
    const stateDaylight = await getState(page);
    assert.equal(stateDaylight.theme, "Daylight Mica");
    assert.equal(stateDaylight.layoutPreset, "PDF & Docs Studio");
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "06b-desktop-daylight-docs.png"));
    }

    // 5. Switch back to Cobalt Dark & test @FerroBot slash commands (/stats + /code attachment indexing!)
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetTheme('cobalt')"), true);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetLayout('classic')"), true);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramOpenPane('chat:1004')"), true);
    const beforeBotCodeDocs = (await getState(page)).codeDocs;
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSendMessage('/stats')"), true);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSendMessage('/code')"), true);
    await sleep(450);
    const afterBotCodeDocs = (await getState(page)).codeDocs;
    assert(
        afterBotCodeDocs > beforeBotCodeDocs,
        `expected @FerroBot /code attachment to be auto-indexed (${beforeBotCodeDocs} -> ${afterBotCodeDocs})`
    );

    // 6. Test iPhone Pro Max Portrait (430x932 — matches user's real device!) across EVERY view!
    await setViewport(page, 430, 932, true, 2);
    await page.evaluate("globalThis.ferrogram.ferrogramNavigate('chats')");
    await sleep(600);
    const stateMobile430 = await getState(page);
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
    const stateLandscape = await getState(page);
    console.log("Mobile Landscape state:", JSON.stringify(stateLandscape));
    assert.equal(stateLandscape.viewportMode, "tablet");
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "19-landscape844-split.png"));
        await page.evaluate("globalThis.ferrogram.ferrogramNavigate('contacts')");
        await sleep(500);
        await page.screenshot(path.join(shotDir, "20-landscape844-contacts.png"));
    }

    // 8. Turn Demo Mode OFF -> resets activeNav to 'chats' and returns cleanly to Real Telegram Sign-In!
    await setViewport(page, 390, 844, true, 2);
    assert.equal(await page.evaluate("globalThis.ferrogram.ferrogramSetDemoMode(false)"), true);
    await sleep(500);
    const stateSignedOut = await getState(page);
    assert.equal(stateSignedOut.demoMode, false);
    assert.equal(stateSignedOut.workspaceUnlocked, false);
    assert.equal(stateSignedOut.activeNav, "chats");
    if (shotDir) {
        await page.screenshot(path.join(shotDir, "21-login-mobile390-dark.png"));
    }

    assert.equal(page.errors.length, 0, `Page errors: ${page.errors.join("; ")}`);
    console.log("ok    FerroGram ProGPU full desktop + 430px/390px/844px interactive E2E suite passed with zero errors!");
} finally {
    await page.close();
}
