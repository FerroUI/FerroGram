//! Pure-Rust ISO/IEC 18004 QR Code encoder (Byte mode, Error Correction Level M,
//! Versions 1..=10 supporting up to 213 UTF-8 bytes — ideal for Telegram `tg://login?token=...`
//! QR codes rendered crisply on ProGPU).

/// Square boolean QR module matrix (`true` = dark module, `false` = light module).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QrMatrix {
    pub version: usize,
    pub size: usize,
    pub modules: Vec<bool>,
}

impl QrMatrix {
    #[inline]
    pub fn get(&self, x: usize, y: usize) -> bool {
        self.modules[y * self.size + x]
    }
}

/// Version metadata for ECC Level M: `(total_codewords, ec_per_block, num_blocks, data_codewords_capacity)`.
/// Note: For Versions 1..=10 at ECC-M, block counts & sizes are exact per ISO/IEC 18004 Table 9.
struct VersionSpec {
    total_cw: usize,
    ec_per_block: usize,
    group1_blocks: usize,
    group1_data: usize,
    group2_blocks: usize,
    group2_data: usize,
    alignments: &'static [usize],
}

const VERSIONS_M: &[VersionSpec] = &[
    // V1 (21x21): 16 data bytes
    VersionSpec {
        total_cw: 26,
        ec_per_block: 10,
        group1_blocks: 1,
        group1_data: 16,
        group2_blocks: 0,
        group2_data: 0,
        alignments: &[],
    },
    // V2 (25x25): 28 data bytes
    VersionSpec {
        total_cw: 44,
        ec_per_block: 16,
        group1_blocks: 1,
        group1_data: 28,
        group2_blocks: 0,
        group2_data: 0,
        alignments: &[6, 18],
    },
    // V3 (29x29): 44 data bytes
    VersionSpec {
        total_cw: 70,
        ec_per_block: 26,
        group1_blocks: 1,
        group1_data: 44,
        group2_blocks: 0,
        group2_data: 0,
        alignments: &[6, 22],
    },
    // V4 (33x33): 64 data bytes (32 x 2 blocks) -> fits Telegram tg://login?token=... (60 bytes!)
    VersionSpec {
        total_cw: 100,
        ec_per_block: 18,
        group1_blocks: 2,
        group1_data: 32,
        group2_blocks: 0,
        group2_data: 0,
        alignments: &[6, 26],
    },
    // V5 (37x37): 86 data bytes (43 x 2 blocks)
    VersionSpec {
        total_cw: 134,
        ec_per_block: 24,
        group1_blocks: 2,
        group1_data: 43,
        group2_blocks: 0,
        group2_data: 0,
        alignments: &[6, 30],
    },
    // V6 (41x41): 108 data bytes (27 x 4 blocks)
    VersionSpec {
        total_cw: 172,
        ec_per_block: 16,
        group1_blocks: 4,
        group1_data: 27,
        group2_blocks: 0,
        group2_data: 0,
        alignments: &[6, 34],
    },
    // V7 (45x45): 124 data bytes (31 x 4 blocks)
    VersionSpec {
        total_cw: 196,
        ec_per_block: 18,
        group1_blocks: 4,
        group1_data: 31,
        group2_blocks: 0,
        group2_data: 0,
        alignments: &[6, 22, 38],
    },
    // V8 (49x49): 154 data bytes (38 x 2 + 39 x 2)
    VersionSpec {
        total_cw: 242,
        ec_per_block: 22,
        group1_blocks: 2,
        group1_data: 38,
        group2_blocks: 2,
        group2_data: 39,
        alignments: &[6, 24, 42],
    },
    // V9 (53x53): 182 data bytes (36 x 3 + 37 x 2)
    VersionSpec {
        total_cw: 292,
        ec_per_block: 22,
        group1_blocks: 3,
        group1_data: 36,
        group2_blocks: 2,
        group2_data: 37,
        alignments: &[6, 26, 46],
    },
    // V10 (57x57): 216 data bytes (43 x 4 + 44 x 1)
    VersionSpec {
        total_cw: 346,
        ec_per_block: 26,
        group1_blocks: 4,
        group1_data: 43,
        group2_blocks: 1,
        group2_data: 44,
        alignments: &[6, 28, 50],
    },
];

// Version info 18-bit BCH codes for versions 7..=10
const VERSION_BITS: &[(usize, u32)] = &[
    (7, 0x07c94),
    (8, 0x085bc),
    (9, 0x09a99),
    (10, 0x0a4d3),
];

// Precomputed 15-bit format info for ECC Level M (00) and masks 0..=7, already XORed with 0x5412
const FORMAT_BITS_M: [u16; 8] = [
    0x5412, 0x5125, 0x5e7c, 0x5b4b, 0x45f9, 0x40ce, 0x4f97, 0x4aa0,
];

fn gf_mul(mut x: u8, mut y: u8) -> u8 {
    let mut z = 0u8;
    for _ in 0..8 {
        if (y & 1) != 0 {
            z ^= x;
        }
        let hi = (x & 0x80) != 0;
        x <<= 1;
        if hi {
            x ^= 0x1d; // x^8 + x^4 + x^3 + x^2 + 1 (0x11d)
        }
        y >>= 1;
    }
    z
}

fn rs_generator(degree: usize) -> Vec<u8> {
    let mut poly = vec![0u8; degree];
    poly[degree - 1] = 1;
    let mut root = 1u8;
    for _ in 0..degree {
        for j in 0..degree {
            poly[j] = gf_mul(poly[j], root);
            if j + 1 < degree {
                poly[j] ^= poly[j + 1];
            }
        }
        root = gf_mul(root, 2);
    }
    poly
}

fn rs_remainder(data: &[u8], gen: &[u8]) -> Vec<u8> {
    let mut rem = vec![0u8; gen.len()];
    for &b in data {
        let factor = b ^ rem[0];
        rem.rotate_left(1);
        *rem.last_mut().unwrap() = 0;
        for (r, &g) in rem.iter_mut().zip(gen.iter()) {
            *r ^= gf_mul(g, factor);
        }
    }
    rem
}

/// Encodes `payload` (UTF-8 / bytes) into a crisp ISO/IEC 18004 ECC-M QR matrix.
pub fn encode_qr(payload: &[u8]) -> Result<QrMatrix, String> {
    // Choose smallest version V1..=V10 that fits byte-mode header + payload
    let mut chosen = None;
    for (idx, spec) in VERSIONS_M.iter().enumerate() {
        let ver = idx + 1;
        let data_cw = spec.group1_blocks * spec.group1_data + spec.group2_blocks * spec.group2_data;
        let count_bits = if ver <= 9 { 8 } else { 16 };
        let needed_bits = 4 + count_bits + payload.len() * 8;
        if needed_bits <= data_cw * 8 {
            chosen = Some((ver, spec, data_cw, count_bits));
            break;
        }
    }
    let (version, spec, data_cw, count_bits) =
        chosen.ok_or_else(|| format!("QR payload too long ({} bytes)", payload.len()))?;

    // 1. Build bit stream: Byte mode (0100), length, payload, terminator, pad bytes
    let mut bits: Vec<bool> = Vec::with_capacity(data_cw * 8);
    let push_bits = |bits: &mut Vec<bool>, val: usize, count: usize| {
        for i in (0..count).rev() {
            bits.push(((val >> i) & 1) != 0);
        }
    };
    push_bits(&mut bits, 0b0100, 4);
    push_bits(&mut bits, payload.len(), count_bits);
    for &b in payload {
        push_bits(&mut bits, b as usize, 8);
    }
    let capacity_bits = data_cw * 8;
    let term = (capacity_bits - bits.len()).min(4);
    push_bits(&mut bits, 0, term);
    while !bits.len().is_multiple_of(8) {
        bits.push(false);
    }
    let mut data_bytes = Vec::with_capacity(data_cw);
    for chunk in bits.chunks_exact(8) {
        let mut b = 0u8;
        for &bit in chunk {
            b = (b << 1) | u8::from(bit);
        }
        data_bytes.push(b);
    }
    let mut pad_toggle = false;
    while data_bytes.len() < data_cw {
        data_bytes.push(if pad_toggle { 0x11 } else { 0xec });
        pad_toggle = !pad_toggle;
    }

    // 2. Split into RS blocks & interleave data + error correction codewords
    let gen = rs_generator(spec.ec_per_block);
    let mut data_blocks: Vec<Vec<u8>> = Vec::new();
    let mut ec_blocks: Vec<Vec<u8>> = Vec::new();
    let mut offset = 0usize;
    for _ in 0..spec.group1_blocks {
        let blk = data_bytes[offset..offset + spec.group1_data].to_vec();
        offset += spec.group1_data;
        ec_blocks.push(rs_remainder(&blk, &gen));
        data_blocks.push(blk);
    }
    for _ in 0..spec.group2_blocks {
        let blk = data_bytes[offset..offset + spec.group2_data].to_vec();
        offset += spec.group2_data;
        ec_blocks.push(rs_remainder(&blk, &gen));
        data_blocks.push(blk);
    }

    let max_data_len = data_blocks.iter().map(|b| b.len()).max().unwrap_or(0);
    let mut interleaved = Vec::with_capacity(spec.total_cw);
    for i in 0..max_data_len {
        for blk in &data_blocks {
            if i < blk.len() {
                interleaved.push(blk[i]);
            }
        }
    }
    for i in 0..spec.ec_per_block {
        for blk in &ec_blocks {
            interleaved.push(blk[i]);
        }
    }

    // 3. Place function patterns on the size x size grid
    let size = 17 + version * 4;
    let mut modules = vec![false; size * size];
    let mut is_func = vec![false; size * size];

    let set_func = |modules: &mut [bool], is_func: &mut [bool], x: isize, y: isize, dark: bool| {
        if x >= 0 && y >= 0 && (x as usize) < size && (y as usize) < size {
            let idx = (y as usize) * size + (x as usize);
            modules[idx] = dark;
            is_func[idx] = true;
        }
    };

    // Timing patterns
    for i in 0..size {
        set_func(&mut modules, &mut is_func, 6, i as isize, i % 2 == 0);
        set_func(&mut modules, &mut is_func, i as isize, 6, i % 2 == 0);
    }

    // Finder patterns + separators (top-left, top-right, bottom-left)
    for &(cx, cy) in &[
        (3isize, 3isize),
        ((size - 4) as isize, 3isize),
        (3isize, (size - 4) as isize),
    ] {
        for dy in -4isize..=4 {
            for dx in -4isize..=4 {
                let dist = dx.abs().max(dy.abs());
                let dark = dist != 2 && dist != 4;
                set_func(&mut modules, &mut is_func, cx + dx, cy + dy, dark);
            }
        }
    }

    // Alignment patterns
    for &ay in spec.alignments {
        for &ax in spec.alignments {
            // Skip overlaps with finder patterns
            let in_tl = ax <= 8 && ay <= 8;
            let in_tr = ax >= size - 9 && ay <= 8;
            let in_bl = ax <= 8 && ay >= size - 9;
            if in_tl || in_tr || in_bl {
                continue;
            }
            for dy in -2isize..=2 {
                for dx in -2isize..=2 {
                    let dist = dx.abs().max(dy.abs());
                    let dark = dist != 1;
                    set_func(
                        &mut modules,
                        &mut is_func,
                        ax as isize + dx,
                        ay as isize + dy,
                        dark,
                    );
                }
            }
        }
    }

    // Reserve format areas + dark module
    draw_format_bits(&mut modules, &mut is_func, size, 0);

    // Version info for versions >= 7
    if let Some(&(_, vbits)) = VERSION_BITS.iter().find(|&&(v, _)| v == version) {
        for i in 0..18 {
            let dark = ((vbits >> i) & 1) != 0;
            let a = size - 11 + (i % 3);
            let b = i / 3;
            set_func(&mut modules, &mut is_func, a as isize, b as isize, dark);
            set_func(&mut modules, &mut is_func, b as isize, a as isize, dark);
        }
    }

    // 4. Zigzag place codewords
    let mut bit_idx = 0usize;
    let total_bits = interleaved.len() * 8;
    let mut right = size as isize - 1;
    let mut upward = true;
    while right >= 1 {
        if right == 6 {
            right = 5;
        }
        for vert in 0..size {
            let y = if upward { size - 1 - vert } else { vert };
            for dx in 0..2 {
                let x = (right - dx) as usize;
                let idx = y * size + x;
                if !is_func[idx] {
                    let dark = if bit_idx < total_bits {
                        ((interleaved[bit_idx >> 3] >> (7 - (bit_idx & 7))) & 1) != 0
                    } else {
                        false
                    };
                    modules[idx] = dark;
                    bit_idx += 1;
                }
            }
        }
        upward = !upward;
        right -= 2;
    }

    // 5. Evaluate all 8 masks & pick lowest penalty score
    let mut best_modules = modules.clone();
    let mut best_penalty = u32::MAX;
    for mask in 0..8usize {
        let mut cand = modules.clone();
        for y in 0..size {
            for x in 0..size {
                let idx = y * size + x;
                if is_func[idx] {
                    continue;
                }
                let invert = match mask {
                    0 => (x + y) % 2 == 0,
                    1 => y % 2 == 0,
                    2 => x % 3 == 0,
                    3 => (x + y) % 3 == 0,
                    4 => (y / 2 + x / 3) % 2 == 0,
                    5 => (x * y) % 2 + (x * y) % 3 == 0,
                    6 => ((x * y) % 2 + (x * y) % 3) % 2 == 0,
                    7 => ((x + y) % 2 + (x * y) % 3) % 2 == 0,
                    _ => false,
                };
                if invert {
                    cand[idx] = !cand[idx];
                }
            }
        }
        let mut tmp_func = is_func.clone();
        draw_format_bits(&mut cand, &mut tmp_func, size, mask);
        let pen = penalty_score(&cand, size);
        if pen < best_penalty {
            best_penalty = pen;
            best_modules = cand;
        }
    }

    Ok(QrMatrix {
        version,
        size,
        modules: best_modules,
    })
}

fn draw_format_bits(modules: &mut [bool], is_func: &mut [bool], size: usize, mask: usize) {
    let bits = FORMAT_BITS_M[mask];
    let mut set = |x: usize, y: usize, dark: bool| {
        let idx = y * size + x;
        modules[idx] = dark;
        is_func[idx] = true;
    };
    // First copy around top-left finder
    for i in 0..=5 {
        set(8, i, ((bits >> i) & 1) != 0);
    }
    set(8, 7, ((bits >> 6) & 1) != 0);
    set(8, 8, ((bits >> 7) & 1) != 0);
    set(7, 8, ((bits >> 8) & 1) != 0);
    for i in 9..15 {
        set(14 - i, 8, ((bits >> i) & 1) != 0);
    }
    // Second copy along bottom-left & top-right
    for i in 0..8 {
        set(size - 1 - i, 8, ((bits >> i) & 1) != 0);
    }
    for i in 8..15 {
        set(8, size - 15 + i, ((bits >> i) & 1) != 0);
    }
    // Fixed dark module
    set(8, size - 8, true);
}

fn penalty_score(modules: &[bool], size: usize) -> u32 {
    let mut pen = 0u32;
    // Rule 1: runs of 5+ same color in rows and columns
    for y in 0..size {
        let mut run = 1u32;
        for x in 1..size {
            if modules[y * size + x] == modules[y * size + x - 1] {
                run += 1;
            } else {
                if run >= 5 {
                    pen += 3 + (run - 5);
                }
                run = 1;
            }
        }
        if run >= 5 {
            pen += 3 + (run - 5);
        }
    }
    for x in 0..size {
        let mut run = 1u32;
        for y in 1..size {
            if modules[y * size + x] == modules[(y - 1) * size + x] {
                run += 1;
            } else {
                if run >= 5 {
                    pen += 3 + (run - 5);
                }
                run = 1;
            }
        }
        if run >= 5 {
            pen += 3 + (run - 5);
        }
    }
    // Rule 2: 2x2 uniform blocks
    for y in 0..size - 1 {
        for x in 0..size - 1 {
            let c = modules[y * size + x];
            if modules[y * size + x + 1] == c
                && modules[(y + 1) * size + x] == c
                && modules[(y + 1) * size + x + 1] == c
            {
                pen += 3;
            }
        }
    }
    // Rule 4: dark/light balance
    let dark = modules.iter().filter(|&&b| b).count();
    let total = size * size;
    let pct = (dark * 100) / total;
    let diff = pct.abs_diff(50) / 5;
    pen += (diff as u32) * 10;
    pen
}
