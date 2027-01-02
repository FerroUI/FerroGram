// What the page does for FerroGram: connections, storage, files, sound and video.
//
// The application calls the functions of `globalThis.ferrogramHost`. What takes time gets a number,
// and its answers go to the exported function `hostEvent(number, name, bytes, text, numbers)`, never
// while the call is still running. The number 0 is for what nobody asked for.

import { drawGlyphs } from "./glyphs.js";

const NOTHING = new Uint8Array(0);
/** Larger files do not fit into the memory of a page together with their copies. */
const LARGEST_FILE = 500 * 1024 * 1024;
const CACHE = "ferrogram-files-v1";
const TITLE = "FerroGram";

let send = () => {};
const answer = (id, name, { bytes = NOTHING, text = "", numbers = [] } = {}) =>
    send(id, name, bytes, text, new Float64Array(numbers));
/** An answer that may be ready at once still waits until the call is over. */
const answerLater = (...rest) => setTimeout(() => answer(...rest), 0);

const out = document.getElementById("out");
const say = (error) => String(error?.message || error);
/** Bytes of the application are a view of its memory, which moves. */
const own = (bytes) => bytes.slice();

// ---- What this browser can do -----------------------------------------------------------------

/** Two pictures of 16 by 16 points, VP9 with an alpha channel: what stickers made of video are. */
const ASKED =
    "GkXfo59ChoEBQveBAULygQRC84EIQoKEd2VibUKHgQRChYECGFOAZwEAAAAAAAGXEU2bdLlNu4tTq4QVSalmU6yBbk27i1OrhBZUrmtTrIGT" +
    "TbuLU6uEH0O2dVOsgdRNu4xTq4QcU7trU6yCAYXsrgAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAVSalm" +
    "oCrXsYMPQkBEiYRCGmZmTYCGQ2hyb21lV0GGQ2hyb21lFlSua7yuuteBAXPFhxpK74TrKQyDgQFV7oEBhoVWX1ZQOeCdsIEQuoEQU8CBAVWw" +
    "kFWxgQFVuYECVbqBDVW7gQEfQ7Z1AQAAAAAAAKXngQCg4aGrgQAAAIJJg0JQAPAA9gY4JBwYOgAAIEAAexx///5hqG3///7hIFQ0sOxsgHWh" +
    "saav7oEBpaqCSYNCAADwAPYGOCQcGEYAACBAAHscf//+CTht///+qaEMz/dvL9gLwACgvaGTgQAmAIYAQJKcKEggAANwAABCQHWhoqag7oEB" +
    "pZuGAECSnChIYAADcAAAeLAYOIFomuzqq7VZrQD7gQAcU7trjbuLs4EAt4b3gQHxgdQ=";

/** Whether the pictures of such a video come with their alpha channel. Without it they have a black ground. */
let clearVideos = false;
const askForClearVideos = async () => {
    const video = document.createElement("video");
    if (typeof VideoFrame !== "function" || !video.requestVideoFrameCallback) { return; }
    const address = URL.createObjectURL(new Blob([Uint8Array.from(atob(ASKED), (c) => c.charCodeAt(0))], { type: "video/webm" }));
    try {
        video.muted = true;
        // A video that never played has no picture to ask.
        await new Promise((done, fail) => {
            video.requestVideoFrameCallback(done);
            video.src = address;
            video.play().catch(fail);
        });
        const frame = new VideoFrame(video, { timestamp: 0 });
        clearVideos = (frame.format ?? "").includes("A");
        frame.close();
    } catch { /* It does not play them at all. */ }
    video.removeAttribute("src");
    URL.revokeObjectURL(address);
};
void askForClearVideos();

// ---- Connections ---------------------------------------------------------------------------

const sockets = new Map();

function openSocket(id, urls) {
    const url = urls.shift();
    let socket;
    try {
        socket = new WebSocket(url, "binary");
    } catch (error) {
        answerLater(id, "closed", { text: say(error) });
        return;
    }
    socket.binaryType = "arraybuffer";
    sockets.set(id, socket);
    let opened = false;
    const mine = () => sockets.get(id) === socket;
    const ended = (reason) => {
        clearTimeout(timer);
        if (!mine()) {
            return;
        }
        sockets.delete(id);
        socket.close();
        if (!opened && urls.length > 0) {
            openSocket(id, urls);
        } else {
            answer(id, "closed", { text: reason });
        }
    };
    const timer = setTimeout(() => ended("the server did not answer"), 10000);
    socket.onopen = () => {
        clearTimeout(timer);
        if (mine()) {
            opened = true;
            answer(id, "open");
        }
    };
    socket.onmessage = ({ data }) => {
        if (mine()) {
            answer(id, "bytes", { bytes: new Uint8Array(data) });
        }
    };
    socket.onerror = () => ended("the connection failed");
    socket.onclose = ({ reason, code }) => ended(reason || `the connection ended (${code})`);
}

// ---- Storage -------------------------------------------------------------------------------

const quietly = (action, otherwise) => {
    try {
        return action() ?? otherwise;
    } catch {
        return otherwise;
    }
};

let cache;
const fileCache = () => (cache ??= globalThis.caches ? caches.open(CACHE) : Promise.reject(new Error("no cache")));
const cacheAddress = (key) => `./cached/${encodeURIComponent(key)}`;

/** Keeps the cache below a limit: the files that were stored first go first. */
async function trimCache() {
    const { usage = 0, quota = Infinity } = (await navigator.storage?.estimate?.()) ?? {};
    if (usage < Math.min(1024 * 1024 * 1024, quota * 0.6)) {
        return;
    }
    const files = await fileCache();
    const keys = await files.keys();
    await Promise.all(keys.slice(0, Math.ceil(keys.length / 3)).map((key) => files.delete(key)));
}

// ---- Files ---------------------------------------------------------------------------------

const waitFor = (element, event) =>
    new Promise((done, failed) => {
        element.addEventListener(event, done, { once: true });
        element.addEventListener("error", () => failed(new Error("it cannot be read")), { once: true });
        setTimeout(() => failed(new Error("it takes too long")), 8000);
    });

/** The size and the length of a picture, a video or a sound. */
async function measure(file) {
    const kind = file.type.split("/")[0];
    try {
        if (kind === "image") {
            const picture = await createImageBitmap(file);
            const { width, height } = picture;
            picture.close();
            return [width, height, 0];
        }
        if (kind === "video" || kind === "audio") {
            const media = document.createElement(kind);
            media.preload = "metadata";
            media.src = URL.createObjectURL(file);
            try {
                await waitFor(media, "loadedmetadata");
                const length = Number.isFinite(media.duration) ? media.duration : 0;
                return [media.videoWidth || 0, media.videoHeight || 0, length];
            } finally {
                URL.revokeObjectURL(media.src);
            }
        }
    } catch {
        // A file that cannot be measured is still a file.
    }
    return [0, 0, 0];
}

async function hand(id, files) {
    for (const file of files) {
        if (file.size > LARGEST_FILE) {
            answer(id, "too-large", { text: file.name });
            continue;
        }
        try {
            const numbers = await measure(file);
            const bytes = new Uint8Array(await file.arrayBuffer());
            const name = (file.name || "file").replace(/[\r\n]+/g, " ");
            answer(id, "file", { bytes, text: `${name}\n${file.type || "application/octet-stream"}`, numbers });
        } catch (error) {
            answer(id, "unreadable", { text: `${file.name}: ${say(error)}` });
        }
    }
    answer(id, "done");
}

/** Kinds a browser shows in a page that cannot run scripts of the file. */
const SHOWN = /^(application\/pdf|text\/plain|image\/(png|jpeg|gif|webp|avif|bmp)|(audio|video)\/[\w.+-]+)$/;

/**
 * An address of this page belongs to the site, and the kind of a file is what its sender wrote: as a
 * page of text or a drawing it could run scripts here.
 */
const addressOf = (bytes, type) =>
    URL.createObjectURL(new Blob([own(bytes)], { type: SHOWN.test(type) ? type : "application/octet-stream" }));

// ---- Pictures of notifications --------------------------------------------------------------

/** A file as an address that holds all of it: the address of a blob is unknown outside of the page. */
function dataAddress(mime, bytes) {
    let text = "";
    for (let at = 0; at < bytes.length; at += 0x8000) {
        text += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
    }
    return `data:${mime};base64,${btoa(text)}`;
}

/** The picture of somebody without a photo, as the avatars of the application look. */
function faceAddress(initials, top, bottom) {
    const side = 192;
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = side;
    const context = canvas.getContext("2d");
    const color = context.createLinearGradient(0, 0, 0, side);
    color.addColorStop(0, top);
    color.addColorStop(1, bottom);
    context.fillStyle = color;
    context.fillRect(0, 0, side, side);
    context.fillStyle = "#fff";
    context.font = `600 ${side * 0.37}px Inter, system-ui, sans-serif`;
    context.textAlign = "center";
    const { actualBoundingBoxAscent: above, actualBoundingBoxDescent: below } = context.measureText(initials);
    context.fillText(initials, side / 2, (side + above - below) / 2);
    return canvas.toDataURL("image/png");
}

// ---- Addresses of files -----------------------------------------------------------------------

/** Safari on iOS shows the first page of a document in a page, in its real size. */
const ON_IOS = "standalone" in navigator && navigator.maxTouchPoints > 1;
/** The pages around documents, with the address of the document in each. */
const papers = new Map();

/** A page that shows the first page of a document in the width it has. */
function paperOf(address) {
    const style = "html{background:#525659}body{margin:0}img{display:block;width:100%}";
    const page = `<!DOCTYPE html><meta name="viewport" content="width=device-width"><style>${style}</style><img alt="" src="${address}">`;
    const around = URL.createObjectURL(new Blob([page], { type: "text/html" }));
    papers.set(around, address);
    return around;
}

// ---- Sound ---------------------------------------------------------------------------------

let player = null;

function stopPlayer() {
    if (player) {
        clearInterval(player.timer);
        player.sound.onended = player.sound.onerror = player.sound.onplay = player.sound.onpause = null;
        player.sound.pause();
        URL.revokeObjectURL(player.sound.src);
        player = null;
    }
}

function tellPlayer(ended = false) {
    const { sound, id } = player;
    const length = Number.isFinite(sound.duration) ? sound.duration : 0;
    answer(id, "playing", { numbers: [ended || sound.paused ? 0 : 1, sound.currentTime, length, ended ? 1 : 0] });
}

/** What plays the sounds of the application. It only exists once the user pressed something. */
let speaker = null;
let playing = null;
let resting = 0;

/** A browser lets a page sound only from a press on, so the first one opens the speaker. */
async function openSpeaker() {
    if (speaker || !globalThis.AudioContext) {
        return;
    }
    const opened = new AudioContext();
    try {
        await opened.resume();
        if (!speaker && opened.state === "running") {
            speaker = opened;
            await speaker.suspend();
            return;
        }
    } catch {
        // There is no device for sound.
    }
    opened.close().catch(() => {});
}

/** The speaker sleeps again after a sound. */
function restAfter(seconds) {
    clearTimeout(resting);
    resting = setTimeout(() => void speaker.suspend().catch(() => {}), seconds * 1000 + 400);
}

/** Plays a sound of the account, or the one of the application when there is none or it cannot be read. */
async function playTone(bytes) {
    if (!speaker) {
        return;
    }
    playing?.stop();
    playing = null;
    clearTimeout(resting);
    await speaker.resume();
    const sound = bytes.length > 0 ? await speaker.decodeAudioData(bytes.buffer).catch(() => null) : null;
    if (!sound) {
        chime();
        restAfter(0.5);
        return;
    }
    playing = speaker.createBufferSource();
    playing.buffer = sound;
    playing.connect(speaker.destination);
    playing.start();
    restAfter(sound.duration);
}

function chime() {
    const start = speaker.currentTime + 0.02;
    for (const [pitch, delay] of [[784, 0], [1175, 0.09]]) {
        const tone = speaker.createOscillator();
        const volume = speaker.createGain();
        tone.type = "sine";
        tone.frequency.value = pitch;
        volume.gain.setValueAtTime(0.0001, start + delay);
        volume.gain.exponentialRampToValueAtTime(0.09, start + delay + 0.015);
        volume.gain.exponentialRampToValueAtTime(0.0001, start + delay + 0.28);
        tone.connect(volume).connect(speaker.destination);
        tone.start(start + delay);
        tone.stop(start + delay + 0.3);
    }
}

const RECORDED = ["audio/ogg;codecs=opus", "audio/webm;codecs=opus", "audio/mp4"];
const HEARD = { echoCancellation: true, noiseSuppression: true, autoGainControl: true };
let recorder = null;

async function record(id) {
    const mine = { id, parts: [], levels: [], stopped: false };
    recorder = mine;
    try {
        mine.stream = await navigator.mediaDevices.getUserMedia({ audio: HEARD });
    } catch (error) {
        if (recorder === mine) {
            recorder = null;
        }
        const refused = error?.name === "NotAllowedError";
        answer(id, "failed", { text: refused ? "The browser does not allow the microphone" : "No microphone was found" });
        return;
    }
    if (mine.stopped) {
        mine.stream.getTracks().forEach((track) => track.stop());
        return;
    }
    const mimeType = RECORDED.find((type) => MediaRecorder.isTypeSupported(type));
    mine.media = new MediaRecorder(mine.stream, { mimeType, audioBitsPerSecond: 32000 });
    mine.media.ondataavailable = ({ data }) => mine.parts.push(data);
    mine.media.start(250);
    mine.started = performance.now();
    mine.context = new AudioContext();
    const analyser = mine.context.createAnalyser();
    analyser.fftSize = 1024;
    mine.context.createMediaStreamSource(mine.stream).connect(analyser);
    const samples = new Float32Array(analyser.fftSize);
    mine.timer = setInterval(() => {
        analyser.getFloatTimeDomainData(samples);
        const level = Math.min(1, Math.sqrt(samples.reduce((sum, value) => sum + value * value, 0) / samples.length) * 4);
        mine.levels.push(level);
        answer(id, "level", { numbers: [(performance.now() - mine.started) / 1000, level] });
    }, 50);
}

/** A hundred values from 0 to 31. */
function waveform(levels) {
    const most = Math.max(...levels, 0.05);
    return Array.from({ length: 100 }, (_, at) => {
        const from = Math.floor((at * levels.length) / 100);
        const part = levels.slice(from, Math.max(from + 1, Math.floor(((at + 1) * levels.length) / 100)));
        return Math.round((Math.max(...part, 0) / most) * 31);
    });
}

async function endRecording(id, keep) {
    const mine = recorder;
    recorder = null;
    if (!mine?.media) {
        if (mine) {
            mine.stopped = true;
        }
        answerLater(id, "nothing");
        return;
    }
    clearInterval(mine.timer);
    const length = (performance.now() - mine.started) / 1000;
    const ended = new Promise((done) => (mine.media.onstop = done));
    mine.media.stop();
    await ended;
    mine.stream.getTracks().forEach((track) => track.stop());
    mine.context.close();
    if (!keep) {
        answer(id, "nothing");
        return;
    }
    const type = mine.media.mimeType.split(";")[0];
    const bytes = new Uint8Array(await new Blob(mine.parts).arrayBuffer());
    answer(id, "recording", { bytes, text: type, numbers: [length, ...waveform(mine.levels)] });
}

// ---- Video messages -------------------------------------------------------------------------

/** What every application of Telegram plays. A browser that writes neither makes no video messages. */
const FILMED = ["video/mp4;codecs=avc1.42E01E,mp4a.40.2", "video/mp4"];
const filmedType = () => globalThis.MediaRecorder && FILMED.find((type) => MediaRecorder.isTypeSupported(type));

/** The camera and the microphone for one video message: a square of `side` pixels, `most` seconds at most. */
class Film {
    #closed = false;
    #draw = null;

    constructor(side, most) {
        Object.assign(this, { side, most, shots: 0, shot: null });
        this.opened = this.#open();
        this.opened.catch(() => this.close());
    }

    async #open() {
        const stream = await navigator.mediaDevices.getUserMedia({
            audio: HEARD,
            video: {
                facingMode: "user",
                width: { ideal: this.side },
                height: { ideal: this.side },
                aspectRatio: { ideal: 1 },
                frameRate: { ideal: 30, max: 30 },
            },
        });
        this.stream = stream;
        if (this.#closed) {
            this.#release();
            throw new DOMException("The camera is not wanted any more", "AbortError");
        }
        this.track = stream.getVideoTracks()[0];
        this.video = Object.assign(document.createElement("video"), { muted: true, playsInline: true, srcObject: stream });
        const next = (_, { mediaTime }) => {
            this.shots += 1;
            // The size that comes with a picture is the one before the browser cut it.
            const { videoWidth: width, videoHeight: height } = this.video;
            this.shot = { image: this.video, sequence: this.shots, timestamp: mediaTime, width, height };
            this.#draw?.();
            this.waits = this.video.requestVideoFrameCallback(next);
        };
        this.waits = this.video.requestVideoFrameCallback(next);
        await this.video.play();
    }

    /** The newest picture, which the graphics card takes from the video. */
    sample() {
        if (this.#closed || this.track?.readyState !== "live") {
            throw new DOMException("The camera was taken away", "NotReadableError");
        }
        return this.shot;
    }

    get front() {
        return this.track?.getSettings().facingMode !== "environment";
    }

    /** A canvas with the middle of the picture, and what draws it there. */
    #square() {
        const canvas = Object.assign(document.createElement("canvas"), { width: this.side, height: this.side });
        const context = canvas.getContext("2d", { alpha: false });
        const draw = () => {
            const { videoWidth: width, videoHeight: height } = this.video;
            const part = Math.min(width, height);
            context.drawImage(this.video, (width - part) / 2, (height - part) / 2, part, part, 0, 0, this.side, this.side);
        };
        draw();
        return [canvas, draw];
    }

    /** One picture of it as a JPEG: what is seen before the video is loaded. */
    async still() {
        const [canvas] = this.#square();
        const blob = await new Promise((done) => canvas.toBlob(done, "image/jpeg", 0.85));
        return new Uint8Array(await blob.arrayBuffer());
    }

    start() {
        let track = this.track;
        const { width, height } = track.getSettings();
        if (width !== height || width > this.side) {
            // This camera gives no square of that size by itself.
            const [canvas, draw] = this.#square();
            this.#draw = draw;
            [track] = canvas.captureStream(30).getVideoTracks();
        }
        this.parts = [];
        this.media = new MediaRecorder(new MediaStream([track, ...this.stream.getAudioTracks()]), {
            mimeType: filmedType(),
            videoBitsPerSecond: 1_000_000,
            audioBitsPerSecond: 64_000,
        });
        this.media.ondataavailable = ({ data }) => this.parts.push(data);
        this.ended = new Promise((done) => {
            this.media.onstop = () => {
                this.seconds = (performance.now() - this.started) / 1000;
                done();
            };
        });
        this.started = performance.now();
        this.media.start(1000);
        // Also in a tab that is not seen, where the application draws nothing and counts no seconds.
        this.limit = setTimeout(() => this.#stop(), this.most * 1000);
    }

    #stop() {
        clearTimeout(this.limit);
        if (this.media && this.media.state !== "inactive") {
            this.media.stop();
        }
    }

    /** A browser may write the picture larger than it says, so the file is asked. */
    async #sizeOf(file) {
        const video = Object.assign(document.createElement("video"), { preload: "metadata", muted: true });
        const address = URL.createObjectURL(file);
        try {
            await new Promise((done, failed) => Object.assign(video, { onloadedmetadata: done, onerror: failed, src: address }));
            return [video.videoWidth || this.side, video.videoHeight || this.side];
        } catch {
            return [this.side, this.side];
        } finally {
            video.removeAttribute("src");
            URL.revokeObjectURL(address);
        }
    }

    async finish() {
        this.#stop();
        await this.ended;
        const mime = this.media.mimeType.split(";")[0];
        const file = new Blob(this.parts, { type: mime });
        const [width, height] = await this.#sizeOf(file);
        const bytes = new Uint8Array(await file.arrayBuffer());
        return { bytes, mime, width, height, seconds: Math.min(this.seconds, this.most) };
    }

    #release() {
        this.stream?.getTracks().forEach((track) => track.stop());
    }

    close() {
        if (this.#closed) {
            return;
        }
        this.#closed = true;
        this.#stop();
        this.#draw = null;
        if (this.video) {
            this.video.cancelVideoFrameCallback(this.waits);
            this.video.pause();
            this.video.srcObject = null;
        }
        this.#release();
    }
}

// ---- Glyphs --------------------------------------------------------------------------------

let artist = null;

/** A worker draws the glyphs when it can draw, and the page draws them when not. */
function startArtist() {
    if (typeof OffscreenCanvas === "undefined" || !OffscreenCanvas.prototype.convertToBlob) {
        return { draw: drawGlyphs };
    }
    const waiting = new Map();
    const worker = new Worker(new URL("./glyphs.js", import.meta.url), { type: "module" });
    const giveUp = () => {
        artist = { draw: drawGlyphs };
        for (const [, { wanted, done }] of waiting) {
            drawGlyphs(wanted).then(done);
        }
        waiting.clear();
    };
    worker.onerror = giveUp;
    worker.onmessage = ({ data: { id, bytes } }) => {
        if (!bytes) {
            worker.terminate();
            giveUp();
            return;
        }
        waiting.get(id)?.done(bytes);
        waiting.delete(id);
    };
    let count = 0;
    return {
        draw: (wanted) =>
            new Promise((done) => {
                count += 1;
                waiting.set(count, { wanted, done });
                worker.postMessage({ id: count, wanted });
            }),
    };
}

// ---- The functions of the application --------------------------------------------------------

/** The first picture of a video, for stickers that move. */
async function firstPicture(bytes) {
    const video = document.createElement("video");
    video.muted = true;
    video.playsInline = true;
    video.src = addressOf(bytes, "video/webm");
    try {
        await waitFor(video, "loadeddata");
        return await createImageBitmap(video);
    } finally {
        URL.revokeObjectURL(video.src);
    }
}

globalThis.ferrogramHost = {
    socketOpen: (id, url, other) => openSocket(id, other && other !== url ? [url, other] : [url]),
    socketSend(id, bytes) {
        const socket = sockets.get(id);
        if (socket?.readyState === WebSocket.OPEN) {
            socket.send(own(bytes));
        }
    },
    socketClose(id) {
        const socket = sockets.get(id);
        sockets.delete(id);
        socket?.close();
    },

    load: (key) => quietly(() => localStorage.getItem(key), undefined),
    save: (key, value) => quietly(() => localStorage.setItem(key, value)),
    remove: (key) => quietly(() => localStorage.removeItem(key)),

    async cacheGet(id, key) {
        try {
            const found = await (await fileCache()).match(cacheAddress(key));
            if (found) {
                answer(id, "found", { bytes: new Uint8Array(await found.arrayBuffer()) });
                return;
            }
        } catch {
            // Without a cache the file is downloaded again.
        }
        answerLater(id, "missing");
    },
    async cachePut(key, bytes) {
        const mine = new Response(own(bytes));
        try {
            await (await fileCache()).put(cacheAddress(key), mine);
            await trimCache();
        } catch {
            // The file stays in memory only.
        }
    },
    cacheClear() {
        cache = undefined;
        globalThis.caches?.delete(CACHE);
    },

    async fetchFile(id, url) {
        try {
            const response = await fetch(url);
            if (!response.ok) {
                throw new Error(`the server answered ${response.status}`);
            }
            answer(id, "found", { bytes: new Uint8Array(await response.arrayBuffer()) });
        } catch (error) {
            answerLater(id, "failed", { text: say(error) });
        }
    },

    async copyText(text) {
        try {
            await navigator.clipboard.writeText(text);
        } catch {
            const field = document.createElement("textarea");
            field.value = text;
            document.body.append(field);
            field.select();
            document.execCommand("copy");
            field.remove();
        }
    },
    openUrl: (url) => void window.open(url, "_blank", "noopener,noreferrer"),

    pickFiles(id, kinds, multiple) {
        const input = document.createElement("input");
        input.type = "file";
        input.accept = kinds;
        input.multiple = multiple;
        input.onchange = () => hand(id, [...input.files]);
        input.oncancel = () => answer(id, "done");
        input.click();
    },
    async measureFile(id, mime, bytes) {
        answer(id, "measured", { numbers: await measure(new Blob([own(bytes)], { type: mime })) });
    },
    largestFile: () => LARGEST_FILE,
    saveFile(name, mime, bytes) {
        const link = document.createElement("a");
        link.href = addressOf(bytes, mime);
        link.download = name;
        link.click();
        setTimeout(() => URL.revokeObjectURL(link.href), 60000);
    },
    openFile(mime, bytes) {
        if (!SHOWN.test(mime)) {
            return false;
        }
        const address = addressOf(bytes, mime);
        setTimeout(() => URL.revokeObjectURL(address), 60000);
        return window.open(address, "_blank") !== null;
    },

    async decodeImage(id, bytes, side) {
        const mine = own(bytes);
        try {
            const isVideo = mine[0] === 0x1a && mine[1] === 0x45;
            const picture = isVideo ? await firstPicture(mine) : await createImageBitmap(new Blob([mine]));
            const scale = side > 0 ? Math.min(1, side / Math.max(picture.width, picture.height)) : 1;
            const canvas = document.createElement("canvas");
            canvas.width = Math.max(1, Math.round(picture.width * scale));
            canvas.height = Math.max(1, Math.round(picture.height * scale));
            const context = canvas.getContext("2d");
            context.imageSmoothingQuality = "high";
            context.drawImage(picture, 0, 0, canvas.width, canvas.height);
            picture.close();
            const { data } = context.getImageData(0, 0, canvas.width, canvas.height);
            answer(id, "picture", { bytes: new Uint8Array(data.buffer), numbers: [canvas.width, canvas.height] });
        } catch {
            answerLater(id, "failed");
        }
    },
    async drawGlyphs(id, wanted) {
        artist ??= startArtist();
        const list = wanted.split("\n").map((line) => [line.slice(1), line[0] === "b"]);
        answer(id, "glyphs", { bytes: await artist.draw(list) });
    },

    hasDocuments: () => navigator.pdfViewerEnabled === true,
    showsOnePage: () => ON_IOS,
    playsClearVideos: () => clearVideos,
    fileAddress(mime, bytes) {
        const address = addressOf(bytes, mime);
        if (mime !== "application/pdf") {
            return address;
        }
        return ON_IOS ? paperOf(address) : `${address}#navpanes=0&view=FitH`;
    },
    releaseAddress(address) {
        const [file] = address.split("#");
        URL.revokeObjectURL(file);
        if (papers.has(file)) {
            URL.revokeObjectURL(papers.get(file));
            papers.delete(file);
        }
    },

    audioPlay(id, bytes, mime, rate) {
        stopPlayer();
        const sound = new Audio(addressOf(bytes, mime));
        player = { id, sound, timer: 0 };
        sound.playbackRate = rate;
        sound.preservesPitch = true;
        sound.onplay = sound.onpause = () => tellPlayer();
        sound.onended = () => {
            tellPlayer(true);
            stopPlayer();
        };
        sound.onerror = () => {
            tellPlayer(true);
            stopPlayer();
            answer(0, "sound-failed");
        };
        player.timer = setInterval(() => !sound.paused && tellPlayer(), 100);
        sound.play().catch((error) => error?.name === "NotAllowedError" && tellPlayer());
    },
    audioPause: (paused) => void (paused ? player?.sound.pause() : player?.sound.play().catch(() => {})),
    audioSeek(seconds) {
        if (player) {
            player.sound.currentTime = seconds;
            setTimeout(() => player && tellPlayer(), 0);
        }
    },
    audioRate(rate) {
        if (player) {
            player.sound.playbackRate = rate;
        }
    },
    audioStop: stopPlayer,
    keepSystemKeyboard,
    canRecord: () => Boolean(navigator.mediaDevices?.getUserMedia && globalThis.MediaRecorder),
    recordStart: (id) => void record(id),
    recordStop: (id, keep) => void endRecording(id, keep),
    canFilm: () => Boolean(navigator.mediaDevices?.getUserMedia && HTMLVideoElement.prototype.requestVideoFrameCallback && filmedType()),
    film: (side, most) => new Film(side, most),

    setUnread(count) {
        document.title = count > 0 ? `(${count > 999 ? "999+" : count}) ${TITLE}` : TITLE;
    },
    playsTones: () => speaker !== null,
    playTone: (bytes) => void playTone(own(bytes)).catch(() => {}),
    dataAddress,
    faceAddress: (...look) => quietly(() => faceAddress(...look)),
    hasScreenKeyboard: () => matchMedia("(hover: none) and (pointer: coarse)").matches,
    setDark(dark) {
        document.documentElement.dataset.theme = dark ? "dark" : "light";
        // The bars of the browser around the page, whatever the system prefers.
        const around = getComputedStyle(document.documentElement).getPropertyValue("--window").trim();
        for (const meta of document.querySelectorAll('meta[name="theme-color"]')) {
            meta.content = around;
        }
    },

    utcOffset: () => -new Date().getTimezoneOffset() * 60,
    isVisible: () => document.visibilityState === "visible" && document.hasFocus(),
    device() {
        const agent = navigator.userAgent;
        const browser =
            [["Edg", "Edge"], ["OPR", "Opera"], ["Firefox"], ["FxiOS", "Firefox"], ["CriOS", "Chrome"], ["Chrome"], ["Version", "Safari"]]
                .map(([mark, name = mark]) => [name, agent.match(new RegExp(`${mark}/(\\d+)`))?.[1]])
                .find(([, version]) => version) ?? ["Browser", ""];
        const system = /Android/.test(agent) ? "Android"
            : /iPhone|iPad/.test(agent) || (/Mac/.test(agent) && navigator.maxTouchPoints > 1) ? "iOS"
            : /Mac/.test(agent) ? "macOS"
            : /Windows/.test(agent) ? "Windows"
            : /CrOS/.test(agent) ? "ChromeOS"
            : /Linux/.test(agent) ? "Linux"
            : "Unknown";
        return `${browser.join(" ").trim()}\n${system}`;
    },
};

let keyboardGuard;

/** The keyboard of a phone stays closed while the app shows its own: the inputs ask for none. */
function keepSystemKeyboard(closed) {
    const page = document.getElementById("out");
    const mark = "ferrogramInput";
    if (!closed) {
        keyboardGuard?.disconnect();
        keyboardGuard = undefined;
        for (const input of page.querySelectorAll("[data-ferrogram-input]")) {
            const before = input.dataset[mark];
            delete input.dataset[mark];
            before ? input.setAttribute("inputmode", before) : input.removeAttribute("inputmode");
        }
        return;
    }
    const close = () => {
        for (const input of page.querySelectorAll("input, textarea, [contenteditable], [inputmode]")) {
            const now = input.getAttribute("inputmode") ?? "";
            if (now !== "none") {
                input.dataset[mark] = now;
                input.setAttribute("inputmode", "none");
            }
        }
    };
    close();
    if (!keyboardGuard) {
        keyboardGuard = new MutationObserver(close);
        keyboardGuard.observe(page, { subtree: true, childList: true, attributeFilter: ["inputmode"] });
    }
    navigator.virtualKeyboard?.hide?.();
}

/** Connects the page with the application, before it starts. */
export function attachHost(runtime) {
    send = (...rest) => runtime.hostEvent(...rest);
    const seen = () => globalThis.ferrogramHost.isVisible() && answer(0, "seen");
    window.addEventListener("focus", seen);
    document.addEventListener("visibilitychange", seen);
    for (const press of ["pointerup", "keydown"]) {
        window.addEventListener(press, () => void openSpeaker(), { capture: true, passive: true });
    }
}
