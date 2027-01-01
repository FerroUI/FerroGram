// Draws clusters of text with the fonts of the device and answers with their outlines, or with
// pictures for what has colours. It runs in a worker, and in the page where a worker cannot draw.
//
// The answer is the format of `read_drawn` in crates/ferrogram-controls/src/device_fonts.rs.

const UNITS = 2048;
/** The pixels of an em for outlines, and for pictures (PICTURE_PIXELS in device_fonts.rs). */
const EM = 128;
const PICTURE = 96;
const FAMILIES = 'system-ui, -apple-system, "Segoe UI", Roboto, "Noto Sans", sans-serif';
/** How far a point may lie from the line that replaces it, in pixels. */
const TOLERANCE = 0.18;
const EDGE = 128;

function newCanvas(width, height) {
    if (typeof OffscreenCanvas !== "undefined") {
        return new OffscreenCanvas(width, height);
    }
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = height;
    return canvas;
}

class Board {
    constructor() {
        this.canvas = newCanvas(EM * 4, EM * 3);
        this.context = this.canvas.getContext("2d", { willReadFrequently: true });
    }

    /** Draws a text in one pure colour and gives the pixels around its ink. */
    draw(text, bold, em) {
        const context = this.context;
        const font = `${bold ? 600 : 400} ${em}px ${FAMILIES}`;
        context.font = font;
        const size = context.measureText(text);
        const left = Math.ceil(Math.max(0, size.actualBoundingBoxLeft) + em * 0.12) + 2;
        const right = Math.ceil(Math.max(size.width, size.actualBoundingBoxRight) + em * 0.12) + 2;
        const up = Math.ceil(Math.max(size.actualBoundingBoxAscent, 0) + em * 0.12) + 2;
        const down = Math.ceil(Math.max(size.actualBoundingBoxDescent, 0) + em * 0.12) + 2;
        const width = Math.min(left + right, 4096);
        const height = Math.min(up + down, 1024);
        if (this.canvas.width < width || this.canvas.height < height) {
            this.canvas.width = Math.max(this.canvas.width, width);
            this.canvas.height = Math.max(this.canvas.height, height);
        } else {
            context.clearRect(0, 0, width, height);
        }
        context.font = font;
        context.textBaseline = "alphabetic";
        context.textAlign = "left";
        context.fillStyle = "#00ff00";
        context.fillText(text, left, up);
        const image = context.getImageData(0, 0, width, height);
        return { image, left, up, advance: size.width / em };
    }
}

/** Whether there are other colours than the one of the text. */
function hasColours({ data }) {
    for (let at = 0; at < data.length; at += 4) {
        if (data[at + 3] > 96 && (data[at] > 48 || data[at + 2] > 48 || data[at + 1] < 200)) {
            return true;
        }
    }
    return false;
}

/** For the corners of a cell that are inside, the edges a line goes from and to: 0 top, 1 right,
 *  2 bottom, 3 left. The inside lies on the right of a line. */
const LINES = [
    [], [0, 3], [1, 0], [1, 3], [2, 1], null, [2, 0], [2, 3],
    [3, 2], [0, 2], null, [1, 2], [3, 1], [0, 1], [3, 0], [],
];

/** The closed lines around the ink, in pixels. */
function trace({ data, width, height }) {
    const alpha = (x, y) => data[(y * width + x) * 4 + 3];
    const next = new Int32Array(width * height * 2).fill(-1);
    const starts = [];
    for (let y = 0; y + 1 < height; y += 1) {
        for (let x = 0; x + 1 < width; x += 1) {
            const at = (y * width + x) * 4 + 3;
            const a = data[at];
            const b = data[at + 4];
            const c = data[at + width * 4 + 4];
            const d = data[at + width * 4];
            const corners = (a >= EDGE ? 1 : 0) | (b >= EDGE ? 2 : 0) | (c >= EDGE ? 4 : 0) | (d >= EDGE ? 8 : 0);
            if (corners === 0 || corners === 15) {
                continue;
            }
            // A point on a horizontal edge has an even number, one on a vertical edge an odd one.
            const place = (y * width + x) * 2;
            const edges = [place, place + 3, place + width * 2, place + 1];
            let lines = LINES[corners];
            if (lines === null) {
                const joined = a + b + c + d >= EDGE * 4;
                if (corners === 5) {
                    lines = joined ? [0, 1, 2, 3] : [0, 3, 2, 1];
                } else {
                    lines = joined ? [3, 0, 1, 2] : [1, 0, 3, 2];
                }
            }
            for (let line = 0; line < lines.length; line += 2) {
                next[edges[lines[line]]] = edges[lines[line + 1]];
                starts.push(edges[lines[line]]);
            }
        }
    }
    const point = (edge) => {
        const cell = edge >> 1;
        const x = cell % width;
        const y = (cell - x) / width;
        const from = alpha(x, y);
        if (edge & 1) {
            return [x + 0.5, y + 0.5 + (EDGE - from) / (alpha(x, y + 1) - from)];
        }
        return [x + 0.5 + (EDGE - from) / (alpha(x + 1, y) - from), y + 0.5];
    };
    const closed = [];
    for (const start of starts) {
        if (next[start] < 0) {
            continue;
        }
        const points = [];
        let edge = start;
        while (edge >= 0 && next[edge] >= 0) {
            points.push(point(edge));
            const following = next[edge];
            next[edge] = -1;
            edge = following;
        }
        if (points.length > 2) {
            closed.push(simplify(points));
        }
    }
    return closed.filter((points) => points.length > 2);
}

/** Leaves out the points that lie close enough to the line between their neighbours. */
function simplify(points) {
    let far = 0;
    let most = -1;
    for (let at = 1; at < points.length; at += 1) {
        const distance = (points[at][0] - points[0][0]) ** 2 + (points[at][1] - points[0][1]) ** 2;
        if (distance > most) {
            most = distance;
            far = at;
        }
    }
    const ring = points.concat([points[0]]);
    const keep = new Uint8Array(ring.length);
    keep[0] = 1;
    keep[far] = 1;
    const parts = [[0, far], [far, ring.length - 1]];
    while (parts.length > 0) {
        const [first, last] = parts.pop();
        const [fromX, fromY] = ring[first];
        const acrossX = ring[last][0] - fromX;
        const acrossY = ring[last][1] - fromY;
        const length = Math.hypot(acrossX, acrossY) || 1;
        let worst = TOLERANCE;
        let split = -1;
        for (let at = first + 1; at < last; at += 1) {
            const away = Math.abs((ring[at][0] - fromX) * acrossY - (ring[at][1] - fromY) * acrossX) / length;
            if (away > worst) {
                worst = away;
                split = at;
            }
        }
        if (split > 0) {
            keep[split] = 1;
            parts.push([first, split], [split, last]);
        }
    }
    return points.filter((_, at) => keep[at] === 1);
}

const clampUnits = (value) => Math.max(-32768, Math.min(32767, Math.round(value)));
const clampWidth = (value) => Math.max(0, Math.min(65535, Math.round(value)));

function head(kind, advance, more) {
    const view = new DataView(new ArrayBuffer(3 + more));
    view.setUint8(0, kind);
    view.setUint16(1, clampWidth(advance * UNITS), true);
    return view;
}

function outline(drawing) {
    const lines = trace(drawing.image);
    if (lines.length === 0) {
        return [head(0, drawing.advance, 0)];
    }
    const points = lines.reduce((sum, line) => sum + line.length, 0);
    const view = head(1, drawing.advance, 2 + lines.length * 2 + points * 4);
    view.setUint16(3, lines.length, true);
    let at = 5;
    for (const line of lines) {
        view.setUint16(at, line.length, true);
        at += 2;
        for (const [x, y] of line) {
            view.setInt16(at, clampUnits(((x - drawing.left) * UNITS) / EM), true);
            view.setInt16(at + 2, clampUnits(((drawing.up - y) * UNITS) / EM), true);
            at += 4;
        }
    }
    return [view];
}

/** The ink of a coloured drawing as a PNG. */
async function picture(drawing) {
    const { data, width, height } = drawing.image;
    let [left, top, right, bottom] = [width, height, -1, -1];
    for (let y = 0; y < height; y += 1) {
        for (let x = 0; x < width; x += 1) {
            if (data[(y * width + x) * 4 + 3] > 0) {
                left = Math.min(left, x);
                right = Math.max(right, x);
                top = Math.min(top, y);
                bottom = Math.max(bottom, y);
            }
        }
    }
    if (right < 0) {
        return [head(0, drawing.advance, 0)];
    }
    bottom += 1;
    right += 1;
    // A picture of exactly one em that stands on the line is moved by the renderer.
    if (bottom - top === PICTURE && bottom === drawing.up) {
        bottom += 1;
    }
    const canvas = newCanvas(right - left, bottom - top);
    canvas.getContext("2d").putImageData(drawing.image, -left, -top, left, top, right - left, bottom - top);
    const blob = canvas.convertToBlob
        ? await canvas.convertToBlob({ type: "image/png" })
        : await new Promise((done) => canvas.toBlob(done, "image/png"));
    const png = new Uint8Array(await blob.arrayBuffer());
    const view = head(2, drawing.advance, 8);
    view.setInt16(3, left - drawing.left, true);
    view.setInt16(5, drawing.up - bottom, true);
    view.setUint32(7, png.length, true);
    return [view, png];
}

let board = null;

/** Draws the clusters `[text, bold]` and gives the bytes of the answer. */
export async function drawGlyphs(wanted) {
    board ??= new Board();
    const parts = await Promise.all(
        wanted.map(([text, bold]) => {
            const drawing = board.draw(text, bold, EM);
            return hasColours(drawing.image) ? picture(board.draw(text, bold, PICTURE)) : outline(drawing);
        }),
    );
    const all = parts.flat();
    const bytes = new Uint8Array(all.reduce((sum, part) => sum + part.byteLength, 0));
    let at = 0;
    for (const part of all) {
        bytes.set(new Uint8Array(part.buffer, part.byteOffset, part.byteLength), at);
        at += part.byteLength;
    }
    return bytes;
}

if (typeof WorkerGlobalScope !== "undefined" && self instanceof WorkerGlobalScope) {
    self.onmessage = async ({ data: { id, wanted } }) => {
        try {
            const bytes = await drawGlyphs(wanted);
            self.postMessage({ id, bytes }, [bytes.buffer]);
        } catch (error) {
            self.postMessage({ id, error: String(error) });
        }
    };
}
