// Checks the built site in a headless Chrome: that it starts on the sign-in without an error, and that
// every part of the interface works with the demo workspace, on a desktop, a tablet and a phone.
//
//   node tests/browser-smoke.mjs <site directory> [directory for screenshots]
//
// FERROGRAM_ONLY="a sticker,the shortcuts" runs only the parts with these words in their names, and
// FERROGRAM_SLOW=4 slows the processor down.
// --part=2/4 runs the second quarter of the parts, for machines that take a share each.

import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { headlessClipboardKey, open, sleep } from "../FerroUI/scripts/browser/harness.mjs";

const [site, pictures] = process.argv.slice(2).filter((argument) => !argument.startsWith("--"));
if (!site) {
    console.error("usage: node tests/browser-smoke.mjs <site directory> [directory for screenshots]");
    process.exit(2);
}
if (pictures) { fs.mkdirSync(pictures, { recursive: true }); }

const page = await open(site, {
    width: 1440,
    height: 900,
    network: true,
    // A Mac has one graphics card for both WebGPU and WebGL. With the WebGL of software, which is the
    // usual one here, Chrome could not hand the frames of a video to WebGPU.
    angle: process.env.FERROUI_BROWSER_ANGLE ?? (process.platform === "darwin" ? "metal" : undefined),
    // A microphone that beeps, and sound without a click.
    chromeArgs: ["--use-fake-device-for-media-stream", "--use-fake-ui-for-media-stream", "--autoplay-policy=no-user-gesture-required"],
});
// As slow as that many times this machine, to find what only works on a fast one.
if (process.env.FERROGRAM_SLOW) {
    await page.send("Emulation.setCPUThrottlingRate", { rate: Number(process.env.FERROGRAM_SLOW) });
}
// The machines of the CI draw without a graphics card: what has to come gets more time there.
const patience = Number(process.env.FERROGRAM_PATIENCE ?? (process.env.CI ? 4 : 1));
const waitFor = page.waitFor;
page.waitFor = (expression, limit = 120000) => waitFor(expression, limit * patience);
const failed = [];
page.on("Network.responseReceived", ({ response }) => {
    if (response.status >= 400) { failed.push(`${response.status} ${response.url}`); }
});

const state = async () => JSON.parse(await page.evaluate("ferrogram.ferrogramState()"));
const go = async (place, wait = 250) => {
    assert.equal(await page.evaluate(`ferrogram.ferrogramGo(${JSON.stringify(place)})`), true, `no place ${place}`);
    await sleep(wait);
    return state();
};
/** Waits until what was asked for is on the screen: a press reaches what was drawn last, also on a slow machine. */
const drawn = () => page.evaluate(`new Promise((done) => {
    let left = 5;
    const next = () => { left -= 1; if (left > 0) { requestAnimationFrame(next); } else { done(true); } };
    next();
})`);
/** Waits until the state has what is expected, and reports the last one when it does not come. */
const until = async (what, holds, limit = 15000) => {
    const end = Date.now() + limit * patience;
    let last;
    do {
        last = await state();
        if (holds(last)) { return last; }
        await sleep(100);
    } while (Date.now() < end);
    assert.fail(`${what}: ${JSON.stringify(last)}`);
};
/** Waits until a text is on the screen. */
const untilSeen = (text) => page.waitFor(`ferrogram.ferrogramPlace(${JSON.stringify(text)}) !== "null"`, 15000);
/** How many frames were drawn so far. */
const frames = async () => JSON.parse(await page.evaluate("ferrogram.ferrogramRendering()")).frames;
/** Waits until a text was drawn as well: a slow machine draws it long after it is there, and what is not drawn takes no pointer. */
const untilDrawn = async (text) => {
    await untilSeen(text);
    const before = await frames();
    for (const end = Date.now() + 8000 * patience; Date.now() < end && await frames() < before + 3;) { await sleep(100); }
};
/** Presses on a text, wherever it stands. */
const pressOn = async (text) => {
    const end = Date.now() + 15000 * patience;
    let place;
    // It may still be on its way to where it stays.
    for (let last; Date.now() < end; last = place) {
        place = JSON.parse(await page.evaluate(`ferrogram.ferrogramPlace(${JSON.stringify(text)})`));
        if (place && last && place.every((at, axis) => Math.abs(at - last[axis]) < 0.5)) {
            await drawn();
            return page.click(...place);
        }
        await sleep(120);
    }
    assert.fail(`no text to press: ${text}, ${JSON.stringify(place)}`);
};
const shoot = async (name) => {
    if (pictures) { await page.screenshot(path.join(pictures, `${name}.png`)); }
};
/** A part of the page as a picture, to see whether something changes there. */
const look = async (x, y, width, height) =>
    (await page.send("Page.captureScreenshot", { format: "png", clip: { x, y, width, height, scale: 1 } })).data;
/** Presses the mouse at one place, moves it to another and lets it go, with something to do before that. */
const drag = async (from, to, held = async () => {}) => {
    const mouse = (type, [x, y], buttons) =>
        page.send("Input.dispatchMouseEvent", { type, x, y, button: type === "mouseMoved" ? "none" : "left", buttons, clickCount: 1 });
    await drawn();
    await mouse("mouseMoved", from, 0);
    await mouse("mousePressed", from, 1);
    for (let step = 1; step <= 8; step += 1) {
        await mouse("mouseMoved", from.map((start, axis) => start + (to[axis] - start) * step / 8), 1);
        await sleep(40);
    }
    // A hand is never quite still.
    for (const more of [1, 0]) {
        await sleep(150);
        await mouse("mouseMoved", [to[0] + more, to[1]], 1);
    }
    await held();
    await mouse("mouseReleased", to, 0);
    await sleep(600);
    await drawn();
};
const resize = async (width, height, mobile = false) => {
    await page.send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: mobile ? 2 : 1, mobile });
    return until("the new size", ({ size }) => Math.abs(size[0] - width) < 2 && Math.abs(size[1] - height) < 2);
};
/** The notifications of the page that the system shows now. */
const notices = () => page.evaluate(`navigator.serviceWorker.getRegistration()
    .then((worker) => worker.getNotifications())
    .then((all) => all.map(({ title, body, tag, icon, silent, actions }) =>
        ({ title, body, tag, icon: icon.slice(0, 22), silent, actions: actions.map(({ title }) => title) })))`);
/** Chrome does not end while one is open. */
const closeNotices = () => page.evaluate(`navigator.serviceWorker.getRegistration()
    .then((worker) => worker?.getNotifications())
    .then((all) => all?.forEach((notification) => notification.close()))`);
const untilNotices = async (what, holds) => {
    const end = Date.now() + 15000 * patience;
    let last;
    do {
        last = (await notices()).sort((one, other) => one.tag.localeCompare(other.tag));
        if (holds(last)) { return last; }
        await sleep(100);
    } while (Date.now() < end);
    assert.fail(`${what}: ${JSON.stringify(last)}`);
};
/** Puts the window behind another one, or in front again. */
const inFront = (front) => page.evaluate(`document.hasFocus = () => ${front}; window.dispatchEvent(new Event("${front ? "focus" : "blur"}")); true`);
/** What the browser does for a press on a notification: no test can press on what the system draws. */
const presser = async () => {
    // The browser wakes the worker for it, which sleeps when it has nothing to do.
    await page.send("ServiceWorker.enable");
    await page.send("ServiceWorker.startWorker", { scopeURL: new URL("./", page.url).href });
    let worker;
    for (let wait = 0; !worker && wait < 100; wait += 1) {
        await sleep(100);
        const { targetInfos } = await page.browserSend("Target.getTargets");
        worker = targetInfos.find(({ type, url }) => type === "service_worker" && url.includes("ferroui-sw.js"));
    }
    assert(worker, "the service worker runs");
    const { sessionId } = await page.browserSend("Target.attachToTarget", { targetId: worker.targetId, flatten: false });
    return (title, action) => page.browserSend("Target.sendMessageToTarget", { sessionId, message: JSON.stringify({
        id: 1,
        method: "Runtime.evaluate",
        params: { expression: `(async () => {
            // Only a real press lets a worker bring a page to the front or open one.
            WindowClient.prototype.focus = async function () { return this; };
            clients.openWindow = async (address) => (await caches.open("smoke")).put("opened", new Response(address));
            const notification = (await registration.getNotifications()).find(({ title }) => title === ${JSON.stringify(title)});
            self.dispatchEvent(new NotificationEvent("notificationclick", { notification, action: ${JSON.stringify(action)} }));
        })()` },
    }) });
};
// Only the parts with one of these words in their names, and what every part needs.
const only = process.env.FERROGRAM_ONLY?.split(",");
const always = ["starts on the sign-in, drawn by ProGPU", "the demo workspace"];
// Or one share of them, in their order.
const [share, shares] = (process.argv.find((argument) => argument.startsWith("--part="))?.slice(7) ?? "1/1").split("/").map(Number);
assert(share >= 1 && share <= shares, "--part=<which>/<of how many>");
const count = fs.readFileSync(new URL(import.meta.url), "utf8").match(/^ {4}await check\(/gm).length;
let seen = 0;
const check = async (name, run) => {
    const mine = Math.floor(seen++ * shares / count) === share - 1;
    if (!always.includes(name) && !(only?.some((part) => name.includes(part)) ?? mine)) { return; }
    const started = Date.now();
    try {
        await run();
    } catch (error) {
        // What the page reported tells more than what did not come.
        page.errors.forEach((line) => console.error(`the page reported: ${line}`));
        throw error;
    }
    // A page that stopped still answers, so what it reported is looked at after each part.
    assert.deepEqual(page.errors, [], `the page reported errors: ${name}`);
    console.log(`ok    ${name} (${((Date.now() - started) / 1000).toFixed(1)} s)`);
};

try {
    if (process.env.FERROGRAM_LIVE) {
        // Not a part of the usual run: it needs the servers of Telegram. Without an API id they refuse
        // the first request, after the keys were exchanged and with an encrypted answer.
        await check("the servers of Telegram answer", async () => {
            await page.waitFor("typeof globalThis.ferrogram === 'object'", 180000);
            await go("connect");
            const answer = await until("the answer", ({ loginError }) => loginError !== "", 40000);
            console.log(`      ${answer.link}: ${answer.loginError}`);
            await go("login:id");
        });
    }

    await check("starts on the sign-in, drawn by ProGPU", async () => {
        await page.waitFor(
            "typeof globalThis.ferrogram === 'object' && document.querySelector('canvas') && "
            + "(document.querySelector('.ferroui-splash')?.classList.contains('splash-close') ?? true)", 180000);
        assert.equal(await page.evaluate("getComputedStyle(document.querySelector('.ferroui-splash')).display"), "none");
        const first = await until("the sign-in", ({ mode }) => mode === "Login");
        assert.equal(first.login, "Credentials");
        const drawn = JSON.parse(await page.evaluate("ferrogram.ferrogramRendering()"));
        assert.equal(drawn.renderer, "ProGPU");
        assert(drawn.frames > 0, "no frame was drawn");
        console.log(`      ${JSON.stringify(drawn)}`);
        const module = await page.evaluate("globalThis.ferrouiModule?.wasm ?? null");
        if (fs.readdirSync(site).some((name) => name.endsWith(".wasm.br"))) {
            assert.equal(module?.encoding, "br", `the module was not loaded with brotli: ${JSON.stringify(module)}`);
        }
        await shoot("01-sign-in");
    });

    await check("every step of the sign-in", async () => {
        for (const step of ["qr", "phone", "code", "password", "recovery", "name", "bot", "id"]) { await go(`login:${step}`, 120); }
    });

    await check("the demo workspace", async () => {
        const demo = await go("demo", 600);
        assert.equal(demo.mode, "Demo");
        assert(demo.chats >= 8 && demo.folders >= 2, JSON.stringify(demo));
        const chat = await go("chat:0", 500);
        assert(chat.chat && chat.messages > 0, JSON.stringify(chat));
        await shoot("02-chat");
    });

    await check("a sticker moves", async () => {
        const looks = new Set();
        for (let at = 0; at < 4; at += 1) {
            await sleep(450);
            // Only the place of the sticker: elsewhere the cursor of the input blinks.
            const data = await look(470, 450, 170, 170);
            looks.add(data);
            if (pictures) { fs.writeFileSync(path.join(pictures, `02-sticker-${at}.png`), Buffer.from(data, "base64")); }
        }
        assert(looks.size > 1, "nothing moved in the chat");
    });

    await check("a button leads to what others reacted to", async () => {
        assert.equal((await state()).unseen, 1, "an old message of the user has a new reaction");
        await drag([1400, 797], [1400, 797]);
        await until("the old message, and nothing more to see", ({ unseen, aim }) => unseen === 0 && aim.startsWith("Middle"));
        await shoot("02-reaction");
    });

    await check("every folder shows its own chats", async () => {
        const looks = new Map();
        for (const folder of [2, 3, 4]) {
            await go(`folder:${folder}`, 500);
            // Only the rows: the name of the folder is above them.
            looks.set(await look(72, 120, 300, 560), folder);
            await shoot(`02-folder-${folder}`);
        }
        assert.equal(looks.size, 3, "the list stays as it is when the folder changes");
        await go("folder:0");
    });

    await check("a message is sent, and the chat follows it", async () => {
        await go("send:Hello from the check");
        const sent = await until("the message", ({ messages, newest }) => messages > 0 && newest.length > 0);
        assert(sent.messages > 0);
        await until("the end of the chat", ({ scroll: [offset, extent, viewport] }) => offset + viewport >= extent - 30);
    });

    await check("typing and the return key", async () => {
        await go("chat:0");
        // Nothing has the focus: what is typed goes into the writing box of the chat in front.
        await page.type("typed");
        await page.press("Enter");
        await until("the typed message", ({ newest }) => newest === "typed");
    });

    await check("the first paste, of a text and of a picture", async () => {
        const command = (name, command) => page.press(name, [process.platform === "darwin" ? "meta" : "ctrl"], { commands: [command], ...headlessClipboardKey });
        await page.type("moved");
        await command("a", "selectAll");
        await command("x", "cut");
        await until("the cut", ({ writing }) => writing === "");
        // On the messages, which take no text.
        await page.click(900, 300);
        await command("v", "paste");
        await until("the paste", ({ writing }) => writing === "moved");
        await command("a", "selectAll");
        await page.press("Backspace");
        const allow = async (setting, ...permissions) => {
            for (const permission of permissions) {
                const { error } = await page.browserSend("Browser.setPermission", { permission, setting, origin: new URL(page.url).origin });
                assert.equal(error?.message, undefined, JSON.stringify(permission));
            }
        };
        // Each kind of it: a browser without a window grants none by itself.
        const write = { name: "clipboard-write" };
        await allow("granted", write, { ...write, allowWithoutSanitization: true }, { ...write, allowWithoutGesture: true });
        // A page may write a picture only for some seconds after a press, which a slow machine misses.
        const { exceptionDetails } = await page.send("Runtime.evaluate", { awaitPromise: true, userGesture: true, expression: `(async () => {
            const canvas = new OffscreenCanvas(64, 48);
            canvas.getContext("2d").fillRect(8, 8, 32, 32);
            await navigator.clipboard.write([new ClipboardItem({ "image/png": await canvas.convertToBlob() })]);
            const read = navigator.clipboard.read;
            globalThis.reads = 0;
            navigator.clipboard.read = function () { globalThis.reads += 1; return read.call(this); };
        })()` });
        assert.equal(exceptionDetails?.exception?.description, undefined);
        // Whether the page may read the clipboard is not asked when the user pastes.
        const { allowed } = await page.evaluate(`navigator.permissions.query({ name: "clipboard-read" }).then(({ state }) => ({ allowed: state }))`);
        await command("v", "paste");
        await until("what to do with the picture", ({ dialog }) => dialog);
        await shoot("01-pasted-picture");
        assert.equal(await page.evaluate("globalThis.reads"), allowed === "granted" ? 1 : 0, allowed);
        await page.press("Escape");
        await until("the dialog closes", ({ dialog }) => !dialog);
        await allow("granted", { name: "clipboard-read" });
        await sleep(300);
        await command("v", "paste");
        await until("the picture where the clipboard may be read", ({ dialog }) => dialog);
        await page.press("Escape");
        await until("the dialog closes again", ({ dialog }) => !dialog);
    });

    await check("files are dropped on a chat", async () => {
        const folder = fs.mkdtempSync(path.join(os.tmpdir(), "ferrogram-drop-"));
        try {
            const files = ["one.png", "two.txt"].map((name) => path.join(folder, name));
            const { data } = await page.send("Page.captureScreenshot", { format: "png", clip: { x: 0, y: 0, width: 320, height: 240, scale: 1 } });
            fs.writeFileSync(files[0], Buffer.from(data, "base64"));
            fs.writeFileSync(files[1], "Two");
            const drag = (type, x, y) =>
                page.send("Input.dispatchDragEvent", { type, x, y, data: { items: [], files, dragOperationsMask: 1 } });
            const { messages } = await state();
            await drag("dragEnter", 900, 300);
            await drag("dragOver", 900, 300);
            await until("the place for files", ({ held }) => held === "files");
            await drag("dragOver", 900, 700);
            await until("the place for pictures", ({ held }) => held === "pictures");
            await sleep(400);
            await shoot("01-held-files");
            // A chat of the list opens when they rest on it.
            await drag("dragOver", 200, 380);
            await until("no place", ({ held }) => held === "");
            await until("the other chat", ({ chat }) => chat !== "FerroUI Team");
            await go("chat:0", 400);
            await drag("dragOver", 900, 300);
            await drag("drop", 900, 300);
            await until("the files in the dialog", ({ dialog, held }) => dialog && held === "");
            // The dialog takes more of them.
            await untilDrawn("Send 2 files");
            await drag("dragEnter", 720, 450);
            await drag("dragOver", 720, 450);
            await drag("drop", 720, 450);
            await untilSeen("Send 4 files");
            await shoot("01-dropped-files");
            await page.press("Enter");
            await until("the files are sent", (now) => !now.dialog && now.messages >= messages + 4);
        } finally {
            fs.rmSync(folder, { recursive: true });
        }
    });

    await check("the shortcuts", async () => {
        await go("chat:0", 400);
        const { scroll: [low] } = await state();
        await page.press("PageUp");
        await until("the messages above", ({ scroll: [offset] }) => offset < low - 200);
        await page.press("End");
        await until("the newest message", ({ aim, scroll: [offset, extent, viewport] }) => aim === "End" && offset + viewport >= extent - 30);
        await page.press("ArrowUp", ["ctrl"]);
        await until("an answer to the newest message", ({ replying }) => replying);
        await page.press("ArrowDown", ["ctrl"]);
        await until("no answer", ({ replying }) => !replying);
        const { chat } = await state();
        // From an empty input and from one with text, which stays.
        for (const text of ["", "a"]) {
            await page.type(text);
            await page.press("ArrowDown", ["alt"]);
            await until("the next chat", (now) => now.chat !== chat && now.writing === "");
            await page.press("ArrowUp", ["alt"]);
            await until("the chat before it", (now) => now.chat === chat && now.writing === text);
        }
        await page.press("Backspace");
        await until("an empty input", ({ writing }) => writing === "");
        // A browser may keep Control and Tab for its own tabs. Where the page gets them, they do the same.
        await page.evaluate(`addEventListener("keydown", ({ key }) => { globalThis.tabCame ||= key === "Tab"; }, true)`);
        await page.press("Tab", ["ctrl"]);
        const came = await page.evaluate("globalThis.tabCame === true");
        console.log(`      the page ${came ? "gets" : "does not get"} Control and Tab`);
        if (came) {
            await until("the next chat with Control and Tab", (now) => now.chat !== chat);
            await page.press("Tab", ["ctrl", "shift"]);
            await until("the chat before it with Control, Shift and Tab", (now) => now.chat === chat);
        }
        await page.press("2", ["ctrl"]);
        await until("the first folder", ({ folder }) => folder !== 0);
        await page.press("1", ["ctrl"]);
        await until("all chats", ({ folder }) => folder === 0);
        await page.press("0", ["ctrl"]);
        await until("the saved messages", (now) => now.chat === "Saved Messages");
        await go("settings:Shortcuts", 400);
        await shoot("01-shortcuts");
        await go("chats");
        await go("chat:0", 400);
    });

    await check("a dialog has the keys while it is open", async () => {
        await page.type("draft");
        await go("dialog:mute", 400);
        await page.type("x");
        await page.press("Escape");
        await until("the dialog closes", ({ dialog, writing }) => !dialog && writing === "draft");
        await page.type("s");
        await until("the writing box has them again", ({ writing }) => writing === "drafts");
        for (let left = 6; left > 0; left -= 1) { await page.press("Backspace"); }
        await until("an empty box", ({ writing }) => writing === "");
    });

    // The page inside the window that can be seen: a document, a mini app or a video.
    const embedded = `[...document.querySelectorAll(".ferroui-native-host iframe")].find((page) => page.checkVisibility() && page.getBoundingClientRect().width > 1)`;

    /** Whether the frames of a video reach the renderer here. */
    let framesArrive = false;
    await check("a video, a voice message and a document", async () => {
        await go("chat:Maya Chen", 400);
        await go("view:video");
        // A renderer that takes no frames leaves the video to the player of the browser, in a page of its own.
        await page.waitFor(`JSON.parse(ferrogram.ferrogramState()).video > 0.2 || ${embedded}`, 20000);
        framesArrive = (await state()).video > 0.2;
        await shoot("02-video");
        await sleep(600);
        await shoot("02-video-later");
        await go("back");
        await page.waitFor(`!${embedded}`, 5000);
        await go("play:voice");
        await until("the voice message", ({ playing }) => playing);
        await until("the end of the voice message", ({ playing }) => !playing);
        await go("chat:Saved Messages", 400);
        await go("open:pdf");
        await page.waitFor(`${embedded}?.src.startsWith("blob:")`, 20000);
        // Its tab splits the space at an edge, and goes back to the other one in the middle.
        const place = async () => JSON.parse(await page.evaluate(`JSON.stringify(${embedded}.getBoundingClientRect())`));
        const whole = await place();
        const [tab, right] = [[whole.left + 190, 19], [whole.right - 60, 500]];
        // The places to drop it lie over the document.
        await drag(tab, right, () => shoot("02-tab-dragged"));
        await page.waitFor(`${embedded}`, 20000);
        const half = await place();
        assert.ok(half.width < whole.width * 0.6 && half.left > whole.left + 200, JSON.stringify({ whole, half }));
        await shoot("02-tabs-side-by-side");
        await drag([half.left - 2, 500], [half.left + 120, 500]);
        const narrow = await place();
        assert.ok(narrow.left > half.left + 80, `the line between them: ${narrow.left} after ${half.left}`);
        await drag([narrow.left + 60, 19], [whole.left + (narrow.left - whole.left) / 2, 500]);
        await page.waitFor(`${embedded}`, 20000);
        assert.ok(Math.abs((await place()).width - whole.width) < 2, "one group again");
        await go("chat:0", 300);
        await page.waitFor(`!${embedded}`, 5000);
    });

    await check("a sticker made of video moves over the chat", async () => {
        await go("chat:Maya Chen", 600);
        // Just outside of the corner of the sticker and just within it.
        const [corner, size] = [{ x: 1239, y: 640 }, 176];
        const grounds = async () => page.evaluate(`(async () => {
            const picture = await createImageBitmap(await (await fetch("data:image/png;base64,${await look(corner.x - 8, corner.y - 8, 16, 16)}")).blob());
            const pen = new OffscreenCanvas(16, 16).getContext("2d");
            pen.drawImage(picture, 0, 0);
            return [[2, 2], [13, 13]].map(([x, y]) => [...pen.getImageData(x, y, 1, 1).data]);
        })()`);
        const looks = new Set();
        for (let at = 0; at < 4; at += 1) {
            await sleep(300);
            looks.add(await look(corner.x, corner.y, size, size));
        }
        await shoot("02-sticker-of-video");
        const [outside, within] = await grounds();
        assert(outside.every((part, index) => Math.abs(part - within[index]) <= 8), `the chat behind the sticker: ${outside} and ${within}`);
        if (framesArrive && await page.evaluate("ferrogramHost.playsClearVideos()")) {
            assert(looks.size > 1, "the sticker stands still");
        } else {
            console.log("      its still picture is shown here");
        }
        await go("chat:0", 300);
    });

    await check("a page of a bot", async () => {
        await go("chat:Build Bot", 400);
        assert.equal((await go("app", 400)).app, true);
        await page.waitFor(`${embedded}`, 20000);
        await sleep(600);
        await shoot("02-mini-app");
        await go("back");
        await until("the page closes", ({ app }) => !app);
        await page.waitFor(`!${embedded}`, 5000);
    });

    await check("the app of a bot in the menus", async () => {
        const closed = async () => {
            await go("back");
            await until("the page closes", ({ app }) => !app);
            await page.waitFor(`!${embedded}`, 5000);
        };
        await go("chat:0", 400);
        await pressOn("Attach");
        await until("the menu", ({ menuOpen }) => menuOpen);
        await untilSeen("Build Bot");
        await shoot("02-attach-menu");
        await pressOn("Build Bot");
        // It asks the first time.
        await until("the question", ({ dialog }) => dialog);
        await shoot("02-menu-app-question");
        await pressOn("Open");
        await until("the page", ({ app }) => app);
        await closed();
        // A link that lets a chat be chosen: only groups here.
        await go("follow:https://t.me/ferro_build_bot?startattach=main&choose=groups", 500);
        await untilSeen("Open Build Bot in");
        await shoot("02-menu-app-place");
        await pressOn("Tatra weekend");
        await until("the page in the chosen chat", ({ app, chat }) => app && chat === "Tatra weekend");
        await closed();
        // Out of the menus, and back into them by a link.
        await go("chat:Build Bot", 400);
        await go("info", 400);
        await pressOn("App in the menu");
        await until("it is out", ({ menuApps }) => menuApps === 0);
        await go("follow:https://t.me/ferro_build_bot?startattach", 500);
        await untilSeen("Add Build Bot to the menu?");
        await pressOn("Add");
        await until("it is back", ({ menuApps, app }) => menuApps === 1 && app);
        await closed();
        await go("close", 300);
    });

    await check("every button says what it does", async () => {
        const silent = {};
        for (const place of ["chat:0", "info", "settings:Main", "settings:Profile", "settings:Notifications", "settings:Privacy", "settings:Passcode", "settings:Data", "settings:Appearance", "settings:Folders", "settings:Stories", "settings:Sessions", "settings:Stickers", "settings:Keyboard", "settings:Shortcuts", "settings:About", "contacts", "chat:FerroUI News", "chat:Maya Chen", "story:0", "story:1"]) {
            await go(place, 600);
            const found = await page.evaluate("ferrogram.ferrogramNameless()");
            if (found) { silent[place] = found; }
            if (place.startsWith("story")) { await go("back"); }
        }
        await go("chat:0", 300);
        await go("view", 600);
        const found = await page.evaluate("ferrogram.ferrogramNameless()");
        if (found) { silent.viewer = found; }
        await go("back");
        await go("close", 300);
        for (const kind of ["emoji", "stickers", "gifs"]) {
            await go(`picker:${kind}`, 900);
            const silentThere = await page.evaluate("ferrogram.ferrogramNameless()");
            if (silentThere) { silent[kind] = silentThere; }
        }
        await go("picker:off", 300);
        assert.equal(JSON.stringify(silent), "{}");
    });

    await check("a message with an effect", async () => {
        await resize(1440, 900);
        await go("chat:Ada Lovett", 500);
        // The one that is there stands still until it is pressed.
        const still = await look(620, 90, 400, 200);
        await pressOn("Play the effect \u{1F389}");
        await sleep(700);
        assert.notEqual(await look(620, 90, 400, 200), still, "the effect plays");
        await shoot("02-effect");
        await page.type("See you at the party!");
        await go("dialog:effect");
        await until("the dialog", ({ dialog }) => dialog);
        await pressOn("Effect \u{2764}\u{FE0F}");
        await sleep(900);
        await shoot("02-effect-dialog");
        await pressOn("Send");
        await until("it is sent", (now) => !now.dialog && now.writing === "");
        await untilSeen("Play the effect \u{2764}\u{FE0F}");
        await sleep(900);
        await shoot("02-effect-sent");
    });

    await check("a background and a theme of one chat", async () => {
        await resize(1440, 900);
        await go("chat:Ines Duarte", 400);
        await untilSeen("Ines Duarte changed the background of the chat");
        await pressOn("Use it too");
        await untilSeen("You use the same background");
        await page.waitFor("ferrogram.ferrogramPlace('Use it too') === 'null'", 15000);
        await sleep(600);
        await shoot("02-background");
        await go("dialog:background");
        await until("the dialog", ({ dialog }) => dialog);
        await pressOn("Theme \u{1F331}");
        await untilSeen("You and Ines both see the theme.");
        await sleep(600);
        await shoot("02-background-dialog");
        await pressOn("Use it");
        await until("it is chosen", ({ dialog }) => !dialog);
        await untilSeen("You changed the theme of the chat to \u{1F331}");
        await sleep(600);
        await shoot("02-theme");
        await go("dialog:background");
        await pressOn("The usual look");
        await pressOn("Use it");
        await untilSeen("You took the theme of the chat away");

        // A picture from a file, which is no JPEG and becomes one.
        const folder = fs.mkdtempSync(path.join(os.tmpdir(), "ferrogram-background-"));
        try {
            const file = path.join(folder, "lake.png");
            await page.screenshot(file);
            await page.send("Page.setInterceptFileChooserDialog", { enabled: true });
            page.on("Page.fileChooserOpened", ({ backendNodeId }) => page.send("DOM.setFileInputFiles", { files: [file], backendNodeId }));
            await go("dialog:background");
            await pressOn("Choose a picture");
            await untilSeen("Ines is asked whether to use the background too.");
            await pressOn("Blurred");
            await pressOn("Use it");
            await until("it is chosen", ({ dialog }) => !dialog);
            await untilSeen("You changed the background of the chat");
            await sleep(900);
            await shoot("02-background-picture");
        } finally {
            await page.send("Page.setInterceptFileChooserDialog", { enabled: false });
            fs.rmSync(folder, { recursive: true, force: true });
        }
        await go("dialog:background");
        await pressOn("The usual look");
        await pressOn("Use it");
        await until("the usual look", ({ dialog }) => !dialog);
    });

    await check("a game of a bot", async () => {
        await go("chat:Build Bot", 400);
        await pressOn("Play Sixteen Steps");
        // Asked once for each bot, and the check before this one opened a page of the same bot.
        await sleep(400);
        if (!(await state()).app) { await pressOn("Open"); }
        await until("the game opens", ({ app }) => app);
        await page.waitFor(`${embedded}`, 20000);
        await sleep(600);
        await shoot("02-game");
        await go("back");
        await until("the game closes", ({ app }) => !app);
        await page.waitFor(`!${embedded}`, 5000);
    });

    await check("the keyboard of the application", async () => {
        await go("chat:Noah Berg", 400);
        await go("keyboard:on");
        await resize(1280, 820);
        const press = async (x, y) => {
            await page.click(x, y);
            await sleep(120);
        };
        await press(640, 790);
        await until("the keyboard opens", ({ keyboard }) => keyboard);
        await sleep(500);
        await drawn();
        await shoot("02-keyboard");
        // H and I, and the key that sends.
        await press(749, 681);
        await press(915, 628);
        await press(1104, 789);
        await until("what the keys wrote", ({ newest }) => newest.toLowerCase().includes("hi"));
        // It floats, and has the edge again on a phone, while it is open.
        await go("keyboard:floating", 500);
        await shoot("02-keyboard-floating");
        await resize(390, 844);
        await shoot("02-keyboard-phone");
        await resize(1440, 900);
        await go("keyboard:docked", 300);
        await go("keyboard:off", 300);
        await until("it closes", ({ keyboard }) => !keyboard);
    });

    await check("a window where nothing moves rests", async () => {
        await go("chat:Rust Graphics", 1500);
        // Who was written to before may still be typing an answer, which moves in the list of the chats.
        let drawn;
        for (let tries = 0; tries < 8 && !(drawn <= 6); tries += 1) {
            const before = await frames();
            await sleep(1500);
            drawn = await frames() - before;
        }
        assert(drawn <= 6, `${drawn} frames of a window that stands still`);
    });

    await check("a voice message is recorded and sent", async () => {
        const before = await go("chat:Maya Chen", 400);
        await go("record:start", 1600);
        await shoot("02-recording");
        await go("record:send");
        await until("the recording", ({ messages }) => messages === before.messages + 1);
        await shoot("02-recorded");
    });

    await check("a video message is made and sent", async () => {
        // What the camera was given for, and what became of it.
        await page.evaluate(`{
            const { film } = ferrogramHost;
            ferrogramHost.film = (...given) => {
                const made = film(...given);
                const finish = made.finish.bind(made);
                made.finish = async () => (globalThis.filmed = await finish());
                return (globalThis.camera = made);
            };
        } true`);
        const off = () => page.evaluate("camera.stream.getTracks().every((track) => track.readyState === 'ended')");
        const running = ({ filming }) => /^Running:[1-9]/.test(filming);
        // Nobody answers there.
        const before = await go("chat:Saved Messages", 400);
        await go("record:video");
        await until("the camera", running);
        await sleep(600);
        await shoot("02-filming");
        await go("record:send");
        await until("the video message", ({ messages, filming }) => messages === before.messages + 1 && filming === "");
        await sleep(1200);
        await shoot("02-filmed");
        assert(await off(), "the camera and the microphone are off after it");
        const made = await page.evaluate(`(async () => {
            const video = document.createElement("video");
            video.src = URL.createObjectURL(new Blob([filmed.bytes], { type: filmed.mime }));
            await new Promise((done, failed) => Object.assign(video, { onloadeddata: done, onerror: failed }));
            const sound = await new AudioContext().decodeAudioData(filmed.bytes.slice().buffer);
            const square = video.videoWidth === video.videoHeight && video.videoWidth >= 384;
            return [filmed.mime, square, video.videoWidth === filmed.width, filmed.seconds > 1, sound.duration > 0.5];
        })()`);
        assert.deepEqual(made, ["video/mp4", true, true, true, true]);
        await go("record:video");
        await until("the camera again", running);
        await go("record:cancel");
        await until("nothing was sent", ({ messages, filming }) => messages === before.messages + 1 && filming === "");
        await sleep(300);
        assert(await off(), "the camera and the microphone are off when nobody wants it");
    });

    await check("every chat", async () => {
        const { chats } = await state();
        for (let at = 0; at < Math.min(chats, 14); at += 1) {
            if (!await page.evaluate(`ferrogram.ferrogramGo("chat:${at}")`)) { break; }
            await sleep(200);
        }
        await shoot("03-last-chat");
    });

    await check("the comments of a post", async () => {
        await go("chat:FerroUI News", 400);
        const opened = await go("comments", 500);
        assert.equal(opened.chat, "FerroUI Talk");
        assert.equal(opened.messages, 6, "the post and its comments");
        await go("send:Good to know!", 500);
        await until("the comment", ({ messages }) => messages >= 7);
        await shoot("03-comments");
    });

    await check("what is pressed in a text", async () => {
        await go("chat:0", 600);
        await go("message:#flaky", 600);
        await pressOn("#flaky");
        await until("the search for the topic", ({ finding }) => finding === "#flaky");
        await go("back");
        await pressOn("@alex_morgan");
        // That is the user.
        await until("the chat of the name", ({ chat }) => chat === "Saved Messages");
        await go("chat:0", 600);
    });

    await check("an article is read", async () => {
        const before = await go("message:The site is live", 600);
        await pressOn("Instant View");
        const opened = await until("the article", ({ document, documents }) => document === "article:https://ferroui.com" && documents === before.documents + 1);
        assert.equal(opened.chat, "", "it is a document of its own");
        await shoot("03-article");
        // A link to a part of the same article goes there, and one to another article opens that.
        await pressOn("the short version");
        await pressOn("FerroGram from the inside");
        await until("the next article", ({ document, documents }) => document.startsWith("article:https://github.com/") && documents === before.documents + 2);
        await shoot("03-article-next");
        // On a phone it is a page, and the way back leads through the articles.
        await resize(390, 844, true);
        await go("chat:0", 600);
        await go("article:https://ferroui.com", 600);
        await pressOn("a chat client");
        await until("the next one on a phone", ({ file }) => file.startsWith("article:https://github.com/"));
        await shoot("03-article-phone");
        await go("back");
        await until("the first one again", ({ file }) => file === "article:https://ferroui.com");
        await go("back");
        await until("the chat", ({ file, chat }) => file === "" && chat === "FerroUI Team");
        // The second time it is there from the start.
        await go("article:https://ferroui.com", 600);
        await go("theme:dark", 400);
        await pressOn("One interface for every screen");
        await go("theme:light", 400);
        await go("back");
        await resize(1440, 900);
    });

    await check("what is there for a short time", async () => {
        await resize(1280, 820);
        const opened = await go("chat:Noah Berg", 600);
        assert.deepEqual([opened.covered, opened.gone], [2, 0]);
        await shoot("03-covered");
        await go("view:once");
        // Opened once it has no time that runs: it goes when it is closed.
        await until("the photo", ({ viewing, passing }) => viewing && passing === 0);
        await sleep(600);
        await shoot("03-once");
        await go("close");
        await until("it is gone after it was closed", ({ viewing, gone }) => !viewing && gone === 1);
        await go("view:seconds");
        // That it closes by itself shows that it runs. A slow machine may look at it only once until then.
        await until("its time", ({ viewing, passing }) => viewing && passing > 0);
        await shoot("03-seconds");
        await until("it closes by itself", ({ viewing, gone }) => !viewing && gone === 2);
        await shoot("03-gone");
        // One is sent that the other can open once.
        await go("dialog:picture", 600);
        await page.click(562, 513);
        await shoot("03-send-once");
        await page.click(806, 567);
        await until("the sent one", ({ dialog, covered, messages }) => !dialog && covered === 1 && messages === opened.messages + 1);
        await sleep(600);
        await shoot("03-sent-once");
    });

    await check("what advertisers show", async () => {
        const before = (await state()).adverts;
        await inFront(false);
        await go("chat:FerroUI News", 600);
        await page.wheel(900, 500, 0, 4000);
        await sleep(600);
        assert.equal((await state()).adverts, before, "nobody saw it: the window is behind another one");
        await inFront(true);
        await until("it was seen", ({ adverts }) => adverts === before + 1);
        await shoot("03-advert");
        // Its button leads out of Telegram, which is asked first.
        const { dialog } = await state();
        assert.equal(dialog, false);
        await page.click(560, 733);
        await until("the question", ({ dialog }) => dialog);
        await shoot("03-advert-open");
        await go("close");
        for (const [type, buttons] of [["mousePressed", 2], ["mouseReleased", 0]]) {
            await page.send("Input.dispatchMouseEvent", { type, x: 560, y: 680, button: "right", buttons, clickCount: 1 });
        }
        await until("the menu", ({ menuOpen }) => menuOpen);
        await shoot("03-advert-menu");
        await page.press("Escape");
        await until("the menu is closed", ({ menuOpen }) => !menuOpen);
        // Above the chat of a bot, and with a video.
        await go("chat:Build Bot", 400);
        await go("advert");
        await until("it was seen there", ({ adverts }) => adverts === before + 2);
        await shoot("03-advert-bot");
        await go("chat:FerroUI News", 400);
        await go("advert:video", 400);
        await go("chat:0");
    });

    await check("the panels: pinned, at the edge and hidden", async () => {
        await go("chat:0");
        await go("info");
        for (const side of ["left", "right"]) {
            const name = side === "left" ? "chatsPanel" : "infoPanel";
            for (const [place, expected] of [["edge", "AutoHide"], ["hidden", "Hidden"], ["pinned", "Pinned"]]) {
                const now = await go(`panel:${side}:${place}`);
                assert.equal(now[name], expected);
                if (place !== "pinned") {
                    const opened = await go(`panel:${side}:open`);
                    assert.equal(opened[side === "left" ? "leftOpen" : "rightOpen"], true);
                    await shoot(`04-${side}-${place}-open`);
                    await go("back");
                }
            }
        }
        // A file in front belongs to the chat it was opened from.
        await go("panel:right:edge", 500);
        const chat = await look(1396, 0, 44, 260);
        const file = await go("open:md", 800);
        assert(file.documents > 1, JSON.stringify(file));
        await shoot("04-right-edge-file");
        assert.equal(await look(1396, 0, 44, 260), chat, "the strip at the edge changes with a file in front");
        await go("panel:right:pinned");
        await go("chat:0", 800);
        // Who goes from chat to chat fast interrupts what is still on its way: nothing stays half faded.
        const face = () => look(1248, 88, 44, 44);
        const still = await face();
        for (const wait of [20, 60, 120, 180]) {
            await go("chat:Maya Chen", wait);
            await go("chat:0", wait);
        }
        await sleep(800);
        await shoot("04-after-fast-changes");
        assert.equal(await face(), still, "the details are as they were");
    });

    await check("links to join a group, and who asks to", async () => {
        await go("chat:FerroUI Team", 300);
        for (const place of ["links", "requests"]) {
            const now = await go(place, 500);
            assert.equal(now.chat, "FerroUI Team", place);
            await shoot(`05-${place}`);
        }
        for (const dialog of ["link", "link-edit", "code"]) {
            const now = await go(`dialog:${dialog}`, 400);
            assert.equal(now.dialog, true, dialog);
            await shoot(`05-dialog-${dialog}`);
            await go("back", 80);
        }
    });

    await check("a message of pictures in place of emoji", async () => {
        await go("chat:FerroUI Team", 300);
        await go("send:![\u{1F60E}](tg://emoji?id=7004)![\u{1F60D}](tg://emoji?id=7001)", 800);
        // The text has the emoji: the pictures are only how it is shown.
        await until("the message", ({ newest }) => newest === "\u{1F60E}\u{1F60D}");
        await shoot("05-pictures");
    });

    await check("the pages of the left panel", async () => {
        for (const place of ["contacts", "archive", "new-group", "new-channel", "edit-folder"]) { await go(place); await go("chats"); }
        for (const section of ["Main", "Profile", "Notifications", "Privacy", "Blocked", "Password", "Language", "Data", "Appearance", "Folders", "Sessions", "Sites", "Stickers", "About"]) {
            await go(`settings:${section}`);
            if (section === "Password") { await shoot("05-password"); }
        }
        await go("chats");
        await go("search:a", 600);
        await shoot("05-search");
        await go("search:");
    });

    await check("a checklist, and who has voted", async () => {
        await go("chat:Tatra weekend", 700);
        await shoot("05-checklist");
        await go("dialog:tasks", 400);
        await shoot("05-checklist-add");
        await go("close");
        // A new one, written and sent with nothing but the keys.
        await go("chat:Noah Berg", 500);
        const before = (await state()).messages;
        await go("dialog:checklist", 500);
        for (const text of ["Trip", "Tickets", "Map", ""]) {
            await page.type(text);
            await shoot(`05-checklist-new-${text}`);
            await page.press("Enter");
        }
        await until("the new checklist", ({ dialog, messages }) => !dialog && messages === before + 1);
        await sleep(400);
        await shoot("05-checklist-sent");
        await go("chat:0", 500);
        await go("dialog:voters", 500);
        await shoot("05-votes");
        await go("close");
    });

    await check("what an administrator decides", async () => {
        await go("chat:FerroUI News", 500);
        await go("edit", 400);
        await shoot("05-edit-channel");
        await go("dialog:discussion", 400);
        await shoot("05-discussion");
        await go("close");
        await go("chat:0", 400);
        await go("reactions", 400);
        await shoot("05-reactions-allowed");
        await go("close");
    });

    await check("the dialogs", async () => {
        await go("chat:0");
        for (const dialog of ["forward", "share", "files", "poll", "contact", "location", "new-contact", "mute", "auto-delete", "report", "schedule", "date", "pinned", "scheduled", "ask"]) {
            const now = await go(`dialog:${dialog}`);
            assert.equal(now.dialog, true, dialog);
            await go("back", 80);
        }
    });

    await check("who read it, recent actions and translations", async () => {
        await go("chat:0");
        for (const dialog of ["actions", "readers", "story", "viewers"]) {
            const now = await go(`dialog:${dialog}`, 400);
            assert.equal(now.dialog, true, dialog);
            await shoot(`05-dialog-${dialog}`);
            await go("back", 80);
        }
        await go("chat:FerroUI Team", 300);
        await go("translate", 600);
        await shoot("05-translated");
        await go("translate:off");
    });

    await check("a link and a bot while writing, and stickers", async () => {
        await go("chat:0");
        await go("write:Look at https://ferroui.com", 1200);
        await shoot("05-link");
        await go("write:@ferro_build_bot main", 1200);
        await shoot("05-bot");
        await go("write:");
        await go("picker:stickers", 600);
        await shoot("05-stickers");
        await go("picker:stickers:robot", 900);
        await shoot("05-found-stickers");
        await go("picker:off");
    });

    await check("the stories", async () => {
        assert.equal((await go("story:0", 700)).story, true);
        await shoot("05-own-story");
        await go("back");
        assert.equal((await go("story:1", 700)).story, true);
        await shoot("05-story");
        await go("back");
    });

    await check("notifications are allowed or blocked by the browser", async () => {
        const browserSays = async (setting, expected) => {
            await page.setPermission("notifications", setting);
            await inFront(true);
            return until(`notifications are ${setting}`, ({ permission }) => permission === expected);
        };
        await browserSays("prompt", "Open");
        await go("settings:Notifications", 400);
        await shoot("20-notifications-open");
        await browserSays("denied", "Blocked");
        await sleep(300);
        await shoot("20-notifications-blocked");
        await browserSays("granted", "Allowed");
        await sleep(300);
        await shoot("20-notifications");
        await go("chats");
    });

    await check("a message of another chat comes inside of the window in front", async () => {
        await go("chat:0");
        await go("notify:message");
        await until("the banner", ({ banner }) => banner.startsWith("Maya Chen: "));
        assert.deepEqual(await notices(), [], "the system shows it only when the window is behind others");
        await sleep(400);
        await shoot("21-banner");
        await go("notify:read");
        await until("the banner goes when the message is read", ({ banner }) => banner === "");
        await go("notify:picture");
        await until("the banner with a picture", ({ banner }) => banner.startsWith("Tatra weekend: "));
        await sleep(500);
        await shoot("21-banner-picture");
        // A press leads to the chat.
        await drawn();
        await page.click(1160, 98);
        const opened = await until("the chat of the banner", ({ chat }) => chat === "Tatra weekend");
        assert.equal(opened.banner, "");
        await go("chat:0");
    });

    await check("the system shows one notification for each chat while the window is behind others", async () => {
        // Chrome forgets a notification when it is asked for all of them while it puts that one up.
        // The application waits for one before the other, and so does this check.
        await page.evaluate(`(() => {
            globalThis.pictures = {};
            const worker = ServiceWorkerRegistration.prototype;
            const { showNotification, getNotifications } = worker;
            let last = Promise.resolve();
            const inTurn = (run) => (last = last.then(run, run));
            worker.showNotification = function (title, options) {
                pictures[title] = options.image?.slice(0, 11) ?? "none";
                return inTurn(() => showNotification.call(this, title, options));
            };
            worker.getNotifications = function (filter) { return inTurn(() => getNotifications.call(this, filter)); };
        })()`);
        await inFront(false);
        await go("notify:message");
        const [first, ...rest] = await untilNotices("the first message", (all) => all.length > 0);
        assert.deepEqual(rest, []);
        assert.equal(first.title, "Maya Chen");
        assert.equal(first.icon, "data:image/png;base64,", "the picture of who wrote it");
        assert.deepEqual(first.actions, ["Mark as read", "Mute for 1 hour"]);
        assert.match(await page.evaluate("document.title"), /^\(\d+\) FerroGram$/);
        await go("notify:message");
        const [both, ...none] = await untilNotices("the second message", ([one]) => one?.title === "Maya Chen (2 messages)");
        assert.deepEqual(none, [], "it replaces the first one");
        assert.equal(both.tag, first.tag);
        await go("notify:edit");
        await untilNotices("the changed message", ([one]) => /\(corrected\)$/.test(one?.body));
        await go("notify:delete");
        await untilNotices("a message is deleted", ([one]) => one?.title === "Maya Chen");
        await go("notify:picture");
        await untilNotices("the photo", (all) => all.length === 2 && all.some(({ title }) => title === "Tatra weekend"));
        // Not every browser shows a picture, or says that it does: Chrome has none on macOS.
        assert.match(await page.evaluate(`globalThis.pictures["Tatra weekend"]`), /^data:image/);
        await go("notify:mention");
        await go("notify:reaction");
        await go("notify:story");
        const all = await untilNotices("a mention, a reaction and a story", (all) => all.length === 5);
        console.log(`      ${all.map(({ title, body }) => `${title}: ${body.replaceAll("\n", " / ")}`).join("\n      ")}`);
        await go("notify:read");
        await untilNotices("what is read elsewhere goes", (all) => all.length === 4);
    });

    await check("a click on a notification, and on its buttons", async () => {
        const press = await presser();
        await sleep(300);
        const before = (await state()).chat;
        await press("Tatra weekend", "0");
        await untilNotices("the chat is marked as read", (all) => !all.some(({ title }) => title === "Tatra weekend"));
        assert.equal((await state()).chat, before, "a button opens nothing");
        await press("Maya Chen", "");
        await until("the chat of the notification", ({ chat }) => chat === "Maya Chen");
        await inFront(true);
        await untilNotices("the open chat has none", (all) => !all.some(({ title }) => title.startsWith("Maya Chen")));
        await closeNotices();
    });

    await check("the settings of the notifications", async () => {
        await go("chat:0");
        for (const place of ["private", "groups", "channels", "stories", "reactions", "add:groups", "exception"]) {
            await go(`notify:${place}`, 400);
            await shoot(`22-${place.replace(":", "-")}`);
        }
        await go("chats");
        await go("notify:chat", 400);
        await shoot("22-chat");
        assert.equal((await go("notify:tone", 400)).dialog, true);
        await shoot("22-tone");
        await go("back");
        assert.equal((await go("dialog:mute", 400)).dialog, true);
        await shoot("22-mute-until");
        await go("close");
    });

    await check("light and dark, and every accent", async () => {
        const around = () => page.evaluate(`document.documentElement.dataset.theme + " " + [...document.querySelectorAll('meta[name="theme-color"]')].map((meta) => meta.content)`);
        assert.equal((await go("theme:light")).dark, false);
        assert.equal(await around(), "light #e9edf0,#e9edf0", "the page around the window is light");
        await shoot("06-light");
        for (let accent = 5; accent >= 0; accent -= 1) { await go(`accent:${accent}`, 120); }
        assert.equal((await go("theme:dark")).dark, true);
        assert.equal(await around(), "dark #0f161e,#0f161e", "and dark");
        await shoot("07-dark");
    });

    await check("a tablet and a phone", async () => {
        await go("close");
        await resize(900, 700);
        await go("chat:0", 400);
        await shoot("08-tablet");
        const tabs = (await state()).documents;
        assert.equal((await resize(390, 844, true)).phone, true);
        await shoot("09-phone-chat");
        await go("info", 400);
        await shoot("10-phone-info");
        await go("close");
        await go("chats", 800);
        await shoot("11-phone-chats");
        // The large picture of the profile, which was still on its way, did not stay behind.
        const head = () => look(0, 60, 390, 70);
        const now = await head();
        await sleep(2500);
        assert.equal(await head(), now, "nothing is left of what was on its way");
        // Holding a chat opens its menu, and lifting the finger is not a press of the chat.
        const before = (await state()).chat;
        const touch = async (type, points) => {
            if (type === "touchStart") { await drawn(); }
            await page.send("Input.dispatchTouchEvent", { type, touchPoints: points });
        };
        for (const x of [120, 370]) {
            await touch("touchStart", [{ x, y: 412 }]);
            await until("the menu of a chat", ({ menuOpen }) => menuOpen);
            await sleep(300);
            await touch("touchEnd", []);
            await sleep(500);
            const after = await state();
            assert.deepEqual([after.chat, after.menuOpen], [before, true], "the menu stays when the finger is lifted");
            await shoot(`11-phone-menu-${x}`);
            await touch("touchStart", [{ x: 200, y: 20 }]);
            await touch("touchEnd", []);
            await until("the menu closes", ({ menuOpen }) => !menuOpen);
        }
        await touch("touchStart", [{ x: 120, y: 412 }]);
        await touch("touchEnd", []);
        await until("a tap opens the chat", ({ chat }) => chat !== "" && chat !== before);
        // A swipe to the left answers a message, one to the right goes back to the chats.
        const swipe = async (from, to, picture, tries = 3) => {
            await touch("touchStart", [{ x: from, y: 600 }]);
            // A hand starts fast: who moves only a little in half a second holds the message.
            for (let step = 5; step <= 10; step += 1) {
                await touch("touchMove", [{ x: from + (to - from) * step / 10, y: 600 + step }]);
                await sleep(20);
            }
            await sleep(100);
            await drawn();
            await shoot(picture);
            await touch("touchEnd", []);
            await sleep(500);
            await drawn();
            const after = await state();
            if (!after.menuOpen || tries === 1) { return after; }
            // The machine was so slow that the finger seemed to stand still.
            await touch("touchStart", [{ x: 200, y: 20 }]);
            await touch("touchEnd", []);
            await until("the menu closes", ({ menuOpen }) => !menuOpen);
            return swipe(from, to, picture, tries - 1);
        };
        await go("chat:Ada Lovett", 700);
        assert.equal((await swipe(300, 260, "11-phone-swipe-short")).replying, false, "a short swipe answers nothing");
        assert.equal((await swipe(300, 160, "11-phone-swipe-reply")).replying, true, "a swipe answers a message");
        // Two fingers enlarge a photo.
        assert.equal((await go("view:photo", 700)).viewing, true);
        const fingers = (apart) => [{ x: 195 - apart, y: 400, id: 1 }, { x: 195 + apart, y: 400, id: 2 }];
        await touch("touchStart", fingers(40).slice(0, 1));
        await touch("touchStart", fingers(40));
        for (const apart of [60, 80, 100, 120]) { await touch("touchMove", fingers(apart)); }
        await until("the larger photo", ({ zoom }) => zoom > 2);
        await touch("touchEnd", []);
        await shoot("11-phone-pinch");
        assert.equal((await state()).viewing, true, "lifting the fingers leaves the photo open");
        await go("back");
        assert.equal((await swipe(100, 300, "11-phone-swipe-back")).chat, "", "a swipe goes back");
        // In the chats they go from folder to folder, and not further than the first one.
        const all = (await state()).folder;
        const next = await swipe(300, 160, "11-phone-folder");
        assert.notEqual(next.folder, all, "a swipe goes to the next folder");
        await shoot("11-phone-folder-next");
        assert.equal((await swipe(100, 300, "11-phone-folder-back")).folder, all);
        assert.equal((await swipe(100, 300, "11-phone-folder-first")).folder, all);
        // The smallest phones.
        await resize(320, 640, true);
        await go("chat:Tatra weekend", 400);
        await shoot("11-phone-small");
        for (const place of ["notify:chat", "notify:tone", "settings:Notifications", "notify:private"]) {
            if (place.startsWith("settings")) {
                // The pages of the settings take the place of the chats.
                await go("close");
                await go("chats", 300);
            }
            await go(place, 400);
            await shoot(`23-phone-${place.split(":")[1].toLowerCase()}`);
        }
        await go("close");
        await go("chat:0", 300);
        await go("notify:picture", 900);
        await shoot("23-phone-banner");
        // A phone on its side.
        await resize(667, 320, true);
        await shoot("11-phone-side");
        await go("notify:message", 900);
        await shoot("23-side-banner");
        await go("notify:chat", 400);
        await shoot("23-side-chat");
        await go("dialog:mute", 400);
        await shoot("23-side-mute-until");
        await go("close");
        assert.equal((await resize(1440, 900)).documents, tabs, "a phone opens no tabs");
    });

    await check("contrast and the size of the text", async () => {
        const wanted = (value) => page.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-contrast", value }] });
        await go("chat:0");
        const usual = await go("size:100");
        assert.equal(usual.strong, false);
        await wanted("more");
        await until("more contrast, as the system wants it", ({ strong }) => strong);
        await shoot("25-more-contrast");
        assert.equal((await go("contrast:usual")).strong, false, "the own choice comes first");
        await wanted("no-preference");
        assert.equal((await go("contrast:more")).strong, true);
        assert.equal((await go("contrast:system")).strong, false);
        await go("size:150");
        await until("the messages are larger", ({ scroll }) => scroll[1] > usual.scroll[1] * 1.15);
        await shoot("25-larger-text");
        await go("size:100");
        await until("the messages are as before", ({ scroll }) => Math.abs(scroll[1] - usual.scroll[1]) < 2);
    });

    await check("a file of somebody else is no page of this site", async () => {
        const kindOf = (mime) => page.evaluate(`(async () => {
            const address = ferrogramHost.fileAddress(${JSON.stringify(mime)}, new TextEncoder().encode("<script>alert(1)</script>"));
            const { type } = await (await fetch(address)).blob();
            ferrogramHost.releaseAddress(address);
            return type;
        })()`);
        for (const mime of ["text/html", "image/svg+xml", "application/xhtml+xml", "text/xml", "video/mp4,text/html", ""]) {
            assert.equal(await kindOf(mime), "application/octet-stream", mime);
        }
        assert.equal(await kindOf("video/mp4"), "video/mp4");
        assert.equal(await page.evaluate(`ferrogramHost.openFile("text/html", new Uint8Array(4))`), false);
    });

    await check("a photo follows the hand", async () => {
        await go("chat:0");
        const last = (await go("view:photo", 900)).picture;
        assert(last > 1, "there is a photo before this one");
        const middle = [720, 450];
        await drag(middle, [900, 450], () => shoot("24-photo-across"));
        await until("the photo before it", ({ picture }) => picture === last - 1);
        await drag(middle, [540, 450]);
        await until("the next photo", ({ picture }) => picture === last);
        await drag(middle, [540, 450]);
        assert.equal((await state()).picture, last, "the last photo stays");
        await drag(middle, [720, 500]);
        assert.equal((await state()).viewing, true, "a short pull closes nothing");
        await drag(middle, [720, 640], () => shoot("24-photo-pulled"));
        await until("the photo is closed", ({ viewing }) => !viewing);
        await shoot("24-photo-closed");
    });

    await check("the letters the fonts of the site do not have", async () => {
        await go("chat:0");
        await go("send:\u4f60\u597d \u3053\u3093\u306b\u3061\u306f \uc548\ub155 \u0645\u0631\u062d\u0628\u0627 \u05e9\u05dc\u05d5\u05dd \u0e2a\u0e27\u0e31\u0e2a\u0e14\u0e35 \ud83d\udc4b\ud83c\udffd \ud83c\uddf5\ud83c\uddf1 \u2764\ufe0f", 1500);
        await shoot("12-letters");
    });

    await check("somebody unknown writes", async () => {
        const { chats } = await go("chat:Nina Kovacs", 600);
        await untilSeen("Joined Telegram");
        await untilSeen("Add contact");
        await shoot("13-stranger");
        await pressOn("Block");
        await until("the question", ({ dialog }) => dialog);
        await untilSeen("Report spam");
        await shoot("13-block");
        await page.press("Escape");
        await until("nothing happened", (now) => !now.dialog && now.chats === chats);
        await pressOn("Add contact");
        await until("the contact", ({ dialog }) => dialog);
        await pressOn("Save");
        await until("it is saved", ({ dialog }) => !dialog);
        // Somebody who is a contact needs neither the bar nor the card.
        await page.waitFor("ferrogram.ferrogramPlace('Add contact') === 'null' && ferrogram.ferrogramPlace('Joined Telegram') === 'null'", 15000);
        await shoot("13-contact");
    });

    await check("a voice message is shown as text", async () => {
        await go("chat:Tatra weekend", 500);
        await go("spoken", 300);
        const text = "Good morning from the terrace, the coffee is ready.";
        await untilSeen(text);
        await shoot("15-spoken-video");
        await go("chat:Maya Chen", 500);
        await go("spoken", 300);
        await untilSeen("Hide the text");
        await shoot("15-spoken");
        await pressOn("Hide the text");
        await page.waitFor("ferrogram.ferrogramPlace('Hide the text') === 'null'", 15000);
    });

    await check("saved messages by their chats and tags", async () => {
        await go("saved", 500);
        await pressOn("Sara Lind");
        await until("what was saved from there", ({ chat, messages }) => chat === "Sara Lind" && messages === 2);
        await untilSeen("Messages that were saved from this chat");
        await shoot("15-saved");
        await pressOn("Back");
        await until("the list", ({ chat }) => chat === "Saved Messages");
        await pressOn("My Notes");
        await until("the notes", ({ chat }) => chat === "My Notes");
        const { messages } = await go("saved:messages", 400);
        assert.ok(messages >= 7, `all of them: ${messages}`);
        await go("tag:0", 800);
        await untilSeen("1 of 2");
        await shoot("15-tags");
        await pressOn("Close search");
        await page.waitFor("ferrogram.ferrogramPlace('1 of 2') === 'null'", 15000);
    });

    await check("channels that are like one that is joined", async () => {
        await go("chat:FerroUI News", 400);
        await go("similar", 600);
        await shoot("15-similar");
        await pressOn("Rust in Practice");
        await until("the other channel", ({ chat }) => chat === "Rust in Practice");
        await pressOn("Join");
        await go("close", 400);
        await untilSeen("Similar channels");
        await shoot("15-joined");
        await pressOn("Hide");
        await page.waitFor("ferrogram.ferrogramPlace('Letters and Layout') === 'null'", 15000);
    });

    await check("stories that stay on a profile", async () => {
        await go("chat:Ada Lovett", 400);
        await go("stories", 700);
        await shoot("16-stories");
        await go("story-kept:1", 900);
        await untilSeen("Above the clouds");
        await shoot("16-story");
        await go("back", 600);
        assert.equal((await state()).story, false, "the story is closed");
        await go("settings:Stories", 600);
        await pressOn("Archive");
        await shoot("16-archive");
    });

    await check("the albums of a profile", async () => {
        await go("chat:Ada Lovett", 400);
        await go("stories", 700);
        await pressOn("At the sea");
        await sleep(500);
        await shoot("16-album");
        // A link leads to an album as well.
        await go("chat:0", 300);
        await go("follow:https://t.me/ada_lovett/a/2", 700);
        await until("the album of the link", ({ chat, right }) => chat === "Ada Lovett" && right.startsWith("Album("));
        // The user makes one, gives it another name and removes it.
        await go("settings:Stories", 600);
        await pressOn("On my profile");
        await untilSeen("Winter");
        await go("dialog:album", 400);
        await page.type("Summer");
        await pressOn("Create");
        await pressOn("Summer");
        await untilSeen("Nothing in this album");
        await shoot("16-own-album");
        await pressOn("Summer");
        await pressOn("Delete album");
        await until("the question", ({ dialog }) => dialog);
        await pressOn("Delete");
        await until("it is gone", ({ albums }) => albums === 1);
        await untilSeen("All");
        await go("chats");
    });

    await check("a link leads to what it names", async () => {
        await go("chat:0", 300);
        // A topic, by its number and as the one that holds a message.
        await go("follow:https://t.me/rust_graphics/20", 400);
        await until("the topic", ({ chat, topic }) => chat === "Rust Graphics" && topic === 20);
        await go("follow:https://t.me/rust_graphics/2", 400);
        await until("the topic of the message", ({ topic, aim }) => topic === 1 && aim.startsWith("Middle("));
        // A comment on a post, in the group where it was written.
        await go("follow:https://t.me/ferroui/1?comment=1003", 600);
        await until("the comment", ({ chat, aim }) => chat === "FerroUI Talk" && aim.startsWith("Middle("));
        await shoot("19-comment-link");
        await go("follow:https://t.me/maya_chen?text=See+you+at+10%3A30", 400);
        await until("the words", ({ chat, writing }) => chat === "Maya Chen" && writing === "See you at 10:30");
        // What was written is not thrown away without a question.
        await go("follow:https://t.me/maya_chen?text=Hello", 400);
        await until("the question", ({ dialog, writing }) => dialog && writing === "See you at 10:30");
        await pressOn("Replace");
        await until("the other words", ({ writing }) => writing === "Hello");
        await go("write:", 200);
        await go("follow:https://t.me/maya_chen?profile", 400);
        await until("the profile", ({ right }) => right.startsWith("Info("));
        await go("follow:https://t.me/share/url?url=https%3A%2F%2Fferroui.com&text=Have%20a%20look", 400);
        await untilSeen("Share with");
        await shoot("19-share-link");
        await page.type("Tatra");
        await sleep(400);
        await pressOn("Tatra weekend");
        await until("the link in the input", ({ chat, writing }) => chat === "Tatra weekend" && writing === "https://ferroui.com\nHave a look");
        await go("write:", 200);
        await go("follow:https://t.me/ada_lovett/s/-2", 900);
        await until("the story", ({ story }) => story);
        await go("back", 500);
        await go("follow:tg://settings/privacy/2sv", 500);
        await until("the page of the settings", ({ left }) => left === "Settings(Password)");
        await go("follow:tg://new/group", 400);
        await until("a new group", ({ left }) => left === "NewGroup");
        await go("chats");
    });

    await check("a bot is added to a group by its link", async () => {
        await go("follow:https://t.me/ferro_build_bot?startgroup=main&admin=delete_messages+pin_messages", 500);
        await untilSeen("Add Build Bot to a group");
        await shoot("19-bot-group");
        await pressOn("Tatra weekend");
        await untilSeen("Add Build Bot?");
        await shoot("19-bot-question");
        await pressOn("Add");
        await until("its group", ({ chat }) => chat === "Tatra weekend");
        await go("members", 500);
        await untilSeen("Build Bot");
    });

    await check("a bot that answers for the user", async () => {
        await go("chat:Leo Novak", 400);
        // A press beside the open panel would only close that.
        await go("close", 400);
        await untilSeen("Order Desk answers here for you.");
        await shoot("19-helper-bot");
        await pressOn("Pause");
        await untilSeen("Order Desk is paused in this chat.");
        await pressOn("Go on");
        await untilSeen("Order Desk answers here for you.");
        await pressOn("Remove");
        await until("the question", ({ dialog }) => dialog);
        await shoot("19-helper-question");
        await pressOn("Remove from this chat");
        await until("the answer", ({ dialog }) => !dialog);
        await sleep(600);
        await shoot("19-helper-gone");
    });

    await check("a folder that is shared by a link", async () => {
        await go("edit-folder:2", 500);
        await pressOn("New link");
        await untilSeen("Share folder");
        await shoot("16-share-folder");
        await pressOn("Create link");
        await until("the link is there", ({ dialog }) => dialog === false);
        await go("follow:https://t.me/addlist/DesignFolder", 500);
        await shoot("16-folder-link");
        await pressOn("Add folder");
        const { folders } = await until("the folder is there", ({ dialog }) => dialog === false);
        assert.ok(folders >= 4, `the folders: ${folders}`);
        await go("folder:5", 400);
        await untilSeen("1 new chat in this folder");
        await shoot("16-folder-news");
        await pressOn("Join");
        await untilSeen("Open Source Weekly");
        await go("folder:0", 300);
    });

    await check("the statistics of a channel, of a day and of a post", async () => {
        await go("chat:FerroUI News", 400);
        await go("statistics", 900);
        await untilSeen("Overview");
        await shoot("17-statistics");
        await pressOn("3 months");
        await shoot("17-three-months");
        await go("statistics:0", 900);
        await untilSeen("Views and shares");
        await shoot("17-post");
        // The story of the channel leads to its own numbers.
        await go("story:4", 700);
        await untilSeen("One interface, every screen");
        await pressOn("Statistics");
        await until("the story is closed", ({ story }) => !story);
        await untilSeen("Statistics of the story");
        await untilSeen("Views and shares");
        await shoot("17-story");
        await go("close", 400);
    });

    await check("a chat is exported", async () => {
        const folder = fs.mkdtempSync(path.join(os.tmpdir(), "ferrogram-export-"));
        try {
            await page.browserSend("Browser.setDownloadBehavior", { behavior: "allow", downloadPath: folder });
            await go("chat:0", 400);
            await go("dialog:export", 400);
            await untilSeen("Pages to read");
            await shoot("18-export");
            await pressOn("Files and music");
            await pressOn("Export");
            await untilSeen("FerroUI Team is exported");
            await shoot("18-export-ready");
            await pressOn("Save");
            await until("the dialog is closed", ({ dialog }) => !dialog);
            const archive = async () => {
                for (let tries = 0; tries < 100; tries += 1) {
                    const name = fs.readdirSync(folder).find((name) => name.endsWith(".zip"));
                    if (name) { return fs.readFileSync(path.join(folder, name)); }
                    await sleep(100);
                }
                throw new Error("no archive was saved");
            };
            const bytes = await archive();
            // The list at the end of the archive names every file in it.
            const end = bytes.lastIndexOf("PK\x05\x06", undefined, "latin1");
            const names = [];
            for (let at = bytes.readUInt32LE(end + 16); at < end;) {
                const size = bytes.readUInt16LE(at + 28);
                names.push(bytes.toString("utf8", at + 46, at + 46 + size));
                at += 46 + size + bytes.readUInt16LE(at + 30) + bytes.readUInt16LE(at + 32);
            }
            assert.equal(names.length, bytes.readUInt16LE(end + 10));
            assert.ok(names.includes("messages.html") && names.includes("style.css"), names.join(", "));
            assert.ok(names.some((name) => name.startsWith("photos/")) && names.some((name) => name.startsWith("files/")), names.join(", "));
        } finally {
            fs.rmSync(folder, { recursive: true, force: true });
        }
    });

    await check("a photo is changed before it is sent", async () => {
        const stroke = async (points) => {
            await page.mouseMove(...points[0]);
            await page.mouseDown(...points[0]);
            for (const point of points.slice(1)) {
                await page.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: point[0], y: point[1], button: "left", buttons: 1, pointerType: "mouse" });
                await sleep(30);
            }
            await page.mouseUp(...points[points.length - 1]);
            await sleep(150);
        };
        await go("chat:0", 400);
        const { messages } = await go("dialog:picture", 600);
        await pressOn("Edit photo");
        await until("the editor", ({ editing }) => editing);
        await sleep(600);
        // The corner of the frame, then a turn, and a drawing on it.
        await stroke([[1180, 760], [1100, 700], [1000, 640], [960, 600]]);
        await shoot("14-crop");
        await pressOn("Rotate");
        await sleep(200);
        await pressOn("Draw");
        await sleep(300);
        await stroke([[640, 200], [680, 260], [700, 330], [690, 420], [650, 480]]);
        await pressOn("Arrow");
        await pressOn("Yellow");
        await stroke([[800, 560], [780, 500], [750, 430], [720, 380]]);
        await pressOn("Marker");
        await pressOn("Green");
        await stroke([[620, 620], [700, 625], [800, 615]]);
        await shoot("14-draw");
        await pressOn("Undo");
        await pressOn("Redo");
        await pressOn("Done");
        await until("it is back in the dialog", ({ editing, dialog, notice }) => !editing && dialog && notice === "");
        await sleep(400);
        await shoot("14-changed");
        await pressOn("Send");
        const sent = await until("it is sent", (now) => !now.dialog && now.messages >= messages + 1 && now.photo[0] > 0);
        assert.ok(sent.photo[1] > sent.photo[0], `it was turned: ${sent.photo}`);
        await sleep(600);
        await shoot("14-sent");
        // The picture of somebody is a square.
        await go("photo:face", 800);
        await shoot("14-face");
        await page.press("Escape");
        await until("it is closed", ({ editing }) => !editing);
    });

    await check("a passcode hides the chats", async () => {
        await resize(1440, 900);
        await go("chats");
        await go("settings:Passcode", 600);
        await page.type("2468");
        await pressOn("New passcode again");
        await page.press("Tab");
        await page.type("2468");
        await pressOn("Set the passcode");
        await pressOn("Lock now");
        await until("the lock", ({ locked }) => locked);
        await sleep(500);
        await shoot("12-locked");
        const hidden = async (text) => assert.equal(await page.evaluate(`ferrogram.ferrogramPlace(${JSON.stringify(text)})`), "null", text);
        await hidden("FerroUI Team");
        // No key reaches what is behind it.
        const { chat } = await state();
        await page.press("ArrowDown", ["alt"]);
        await page.type("0000");
        await page.press("Enter");
        await pressOn("That is not the passcode.");
        assert.deepEqual([(await state()).locked, (await state()).chat], [true, chat]);
        await shoot("12-wrong");
        await page.type("2468");
        await page.press("Enter");
        await until("the chats again", ({ locked }) => !locked);
        await pressOn("Turn the passcode off");
        await pressOn("Turn off");
        await pressOn("New passcode");
        await go("chats");
    });

    await check("signing out leads back to the sign-in", async () => {
        assert.equal((await go("sign-out", 500)).mode, "Login");
        await shoot("13-signed-out");
    });

    await check("a click on a notification after the page was closed", async () => {
        await go("demo", 600);
        await page.setPermission("notifications", "granted");
        await inFront(true);
        await until("notifications are allowed", ({ permission }) => permission === "Allowed");
        await go("chat:0");
        await inFront(false);
        await go("notify:message");
        await untilNotices("the message", ([one]) => one?.title === "Maya Chen");
        const press = await presser();
        await page.send("Page.navigate", { url: "about:blank" });
        await sleep(500);
        await press("Maya Chen", "");
        // Only a page of the site can read what its worker has opened.
        await page.send("Page.navigate", { url: new URL("favicon.svg", page.url).href });
        const address = `caches.open("smoke").then((store) => store.match("opened")).then((known) => known?.text())`;
        await page.waitFor(address, 15000);
        const opened = await page.evaluate(address);
        assert(opened.startsWith(new URL("./#ferroui-notification=", page.url).href), opened);
        await page.send("Page.navigate", { url: `${page.url}${new URL(opened).hash}` });
        await page.waitFor("typeof globalThis.ferrogram === 'object'", 180000);
        await go("demo", 600);
        await until("the chat of the notification", ({ chat }) => chat === "Maya Chen");
    });

    assert.deepEqual(failed, [], "requests failed");
    assert.deepEqual(page.errors, [], "the page reported errors");
    console.log("ok    no failed request and no error");
} catch (error) {
    console.error(`the page: ${await page.evaluate("ferrogram.ferrogramState()").catch(String)}`);
    await shoot("99-failed").catch(() => {});
    throw error;
} finally {
    await closeNotices().catch(() => {});
    await page.close();
}
