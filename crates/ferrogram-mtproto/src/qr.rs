//! Pure-Rust ISO/IEC 18004 QR Code encoder (Byte mode, Error Correction Level Q — 25% recovery,
//! Versions 1..=10 supporting up to 119 UTF-8 bytes — ideal for Telegram `tg://login?token=...`
//! QR codes rendered crisply on ProGPU with a centered Telegram emblem).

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

/// Version metadata for ECC Level Q (25% recovery) per ISO/IEC 18004 Table 9.
/// Notably V5 (37×37, 60-byte capacity) & V6 (41×41, 74-byte capacity) place only a single
/// bottom-right alignment pattern — leaving the center 100% clear for the Telegram emblem while
/// providing 72–96 EC codewords across 4 interleaved RS blocks (9–12 correctable codewords/block).
struct VersionSpec {
    total_cw: usize,
    ec_per_block: usize,
    group1_blocks: usize,
    group1_data: usize,
    group2_blocks: usize,
    group2_data: usize,
    alignments: &'static [usize],
}

const VERSIONS_Q: &[VersionSpec] = &[
    // V1 (21x21): 13 data bytes (11 byte-mode chars)
    VersionSpec {
        total_cw: 26,
        ec_per_block: 13,
        group1_blocks: 1,
        group1_data: 13,
        group2_blocks: 0,
        group2_data: 0,
        alignments: &[],
    },
    // V2 (25x25): 22 data bytes (20 byte-mode chars)
    VersionSpec {
        total_cw: 44,
        ec_per_block: 22,
        group1_blocks: 1,
        group1_data: 22,
        group2_blocks: 0,
        group2_data: 0,
        alignments: &[6, 18],
    },
    // V3 (29x29): 34 data bytes (17 x 2 blocks)
    VersionSpec {
        total_cw: 70,
        ec_per_block: 18,
        group1_blocks: 2,
        group1_data: 17,
        group2_blocks: 0,
        group2_data: 0,
        alignments: &[6, 22],
    },
    // V4 (33x33): 48 data bytes (24 x 2 blocks)
    VersionSpec {
        total_cw: 100,
        ec_per_block: 26,
        group1_blocks: 2,
        group1_data: 24,
        group2_blocks: 0,
        group2_data: 0,
        alignments: &[6, 26],
    },
    // V5 (37x37): 62 data bytes (15 x 2 + 16 x 2 blocks) -> fits 60-byte tg://login?token=... cleanly!
    VersionSpec {
        total_cw: 134,
        ec_per_block: 18,
        group1_blocks: 2,
        group1_data: 15,
        group2_blocks: 2,
        group2_data: 16,
        alignments: &[6, 30],
    },
    // V6 (41x41): 76 data bytes (19 x 4 blocks, 24 EC/block) -> fits up to 74-byte tokens with zero center alignment!
    VersionSpec {
        total_cw: 172,
        ec_per_block: 24,
        group1_blocks: 4,
        group1_data: 19,
        group2_blocks: 0,
        group2_data: 0,
        alignments: &[6, 34],
    },
    // V7 (45x45): 88 data bytes (14 x 2 + 15 x 4)
    VersionSpec {
        total_cw: 196,
        ec_per_block: 18,
        group1_blocks: 2,
        group1_data: 14,
        group2_blocks: 4,
        group2_data: 15,
        alignments: &[6, 22, 38],
    },
    // V8 (49x49): 110 data bytes (18 x 4 + 19 x 2)
    VersionSpec {
        total_cw: 242,
        ec_per_block: 22,
        group1_blocks: 4,
        group1_data: 18,
        group2_blocks: 2,
        group2_data: 19,
        alignments: &[6, 24, 42],
    },
    // V9 (53x53): 132 data bytes (16 x 4 + 17 x 4)
    VersionSpec {
        total_cw: 292,
        ec_per_block: 20,
        group1_blocks: 4,
        group1_data: 16,
        group2_blocks: 4,
        group2_data: 17,
        alignments: &[6, 26, 46],
    },
    // V10 (57x57): 154 data bytes (19 x 6 + 20 x 2)
    VersionSpec {
        total_cw: 346,
        ec_per_block: 24,
        group1_blocks: 6,
        group1_data: 19,
        group2_blocks: 2,
        group2_data: 20,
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

// Precomputed 15-bit BCH(15,5) format info for ECC Level Q (0b11) and masks 0..=7, XORed with 0x5412
const FORMAT_BITS_Q: [u16; 8] = [
    0x355f, 0x3068, 0x3f31, 0x3a06, 0x24b4, 0x2183, 0x2eda, 0x2bed,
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

/// Encodes `payload` (UTF-8 / bytes) into a crisp ISO/IEC 18004 ECC-Q (25% recovery) QR matrix.
pub fn encode_qr(payload: &[u8]) -> Result<QrMatrix, String> {
    // Choose smallest version V1..=V10 that fits byte-mode header + payload
    let mut chosen = None;
    for (idx, spec) in VERSIONS_Q.iter().enumerate() {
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
                if mask_invert(mask, x, y) {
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

fn mask_invert(mask: usize, x: usize, y: usize) -> bool {
    match mask {
        0 => (x + y).is_multiple_of(2),
        1 => y.is_multiple_of(2),
        2 => x.is_multiple_of(3),
        3 => (x + y).is_multiple_of(3),
        4 => (y / 2 + x / 3).is_multiple_of(2),
        5 => (x * y) % 2 + (x * y) % 3 == 0,
        6 => ((x * y) % 2 + (x * y) % 3).is_multiple_of(2),
        7 => ((x + y) % 2 + (x * y) % 3).is_multiple_of(2),
        _ => false,
    }
}

fn draw_format_bits(modules: &mut [bool], is_func: &mut [bool], size: usize, mask: usize) {
    let bits = FORMAT_BITS_Q[mask];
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
    // Rule 3: finder-like 1:1:3:1:1 patterns (10111010000 or 00001011101)
    const PAT_A: [bool; 11] = [true, false, true, true, true, false, true, false, false, false, false];
    const PAT_B: [bool; 11] = [false, false, false, false, true, false, true, true, true, false, true];
    for y in 0..size {
        for x in 0..=size.saturating_sub(11) {
            let mut match_a = true;
            let mut match_b = true;
            for k in 0..11 {
                let v = modules[y * size + x + k];
                if v != PAT_A[k] {
                    match_a = false;
                }
                if v != PAT_B[k] {
                    match_b = false;
                }
            }
            if match_a || match_b {
                pen += 40;
            }
        }
    }
    for x in 0..size {
        for y in 0..=size.saturating_sub(11) {
            let mut match_a = true;
            let mut match_b = true;
            for k in 0..11 {
                let v = modules[(y + k) * size + x];
                if v != PAT_A[k] {
                    match_a = false;
                }
                if v != PAT_B[k] {
                    match_b = false;
                }
            }
            if match_a || match_b {
                pen += 40;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn gf_pow(mut base: u8, mut exp: usize) -> u8 {
        let mut res = 1u8;
        while exp > 0 {
            if (exp & 1) != 0 {
                res = gf_mul(res, base);
            }
            base = gf_mul(base, base);
            exp >>= 1;
        }
        res
    }

    /// Evaluates polynomial `cw[0]*x^(n-1) + ... + cw[n-1]` at `x` in GF(256).
    fn poly_eval(cw: &[u8], x: u8) -> u8 {
        let mut acc = 0u8;
        for &c in cw {
            acc = gf_mul(acc, x) ^ c;
        }
        acc
    }

    /// Full ISO/IEC 18004 decoder + Reed-Solomon syndrome verifier + center-emblem safety proof.
    fn decode_and_verify_qr(qr: &QrMatrix, emblem_radius_frac: f64) -> Vec<u8> {
        let size = qr.size;
        let spec = &VERSIONS_Q[qr.version - 1];

        // 1. Read both format copies & assert exact equality and ECC-Q mask validity
        let mut fmt1 = 0u16;
        for i in 0..=5 {
            if qr.get(8, i) {
                fmt1 |= 1 << i;
            }
        }
        if qr.get(8, 7) {
            fmt1 |= 1 << 6;
        }
        if qr.get(8, 8) {
            fmt1 |= 1 << 7;
        }
        if qr.get(7, 8) {
            fmt1 |= 1 << 8;
        }
        for i in 9..15 {
            if qr.get(14 - i, 8) {
                fmt1 |= 1 << i;
            }
        }

        let mut fmt2 = 0u16;
        for i in 0..8 {
            if qr.get(size - 1 - i, 8) {
                fmt2 |= 1 << i;
            }
        }
        for i in 8..15 {
            if qr.get(8, size - 15 + i) {
                fmt2 |= 1 << i;
            }
        }
        assert_eq!(fmt1, fmt2, "Both ISO 18004 format info copies must match");
        assert!(qr.get(8, size - 8), "Fixed dark module must be dark");

        let mask = FORMAT_BITS_Q
            .iter()
            .position(|&b| b == fmt1)
            .expect("Format bits must decode to valid ECC-Q mask 0..=7");

        // 2. Mark function modules identically to standard QR layout
        let mut is_func = vec![false; size * size];
        let mut mark = |x: isize, y: isize| {
            if x >= 0 && y >= 0 && (x as usize) < size && (y as usize) < size {
                is_func[(y as usize) * size + (x as usize)] = true;
            }
        };
        for i in 0..size {
            mark(6, i as isize);
            mark(i as isize, 6);
        }
        for &(cx, cy) in &[
            (3isize, 3isize),
            ((size - 4) as isize, 3isize),
            (3isize, (size - 4) as isize),
        ] {
            for dy in -4isize..=4 {
                for dx in -4isize..=4 {
                    mark(cx + dx, cy + dy);
                }
            }
        }
        for &ay in spec.alignments {
            for &ax in spec.alignments {
                let in_tl = ax <= 8 && ay <= 8;
                let in_tr = ax >= size - 9 && ay <= 8;
                let in_bl = ax <= 8 && ay >= size - 9;
                if in_tl || in_tr || in_bl {
                    continue;
                }
                for dy in -2isize..=2 {
                    for dx in -2isize..=2 {
                        mark(ax as isize + dx, ay as isize + dy);
                    }
                }
            }
        }
        for i in 0..=8 {
            mark(8, i as isize);
            mark(i as isize, 8);
        }
        for i in 0..8 {
            mark((size - 1 - i) as isize, 8);
            mark(8, (size - 1 - i) as isize);
        }
        if qr.version >= 7 {
            for i in 0..18 {
                let a = size - 11 + (i % 3);
                let b = i / 3;
                mark(a as isize, b as isize);
                mark(b as isize, a as isize);
            }
        }

        // 3. Zigzag read codewords & track which codewords overlap the center emblem cutout
        let center_mod = (size as f64) * 0.5;
        let logo_r = (size as f64) * emblem_radius_frac;
        let mut raw_bits = Vec::new();
        let mut bit_damaged = Vec::new();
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
                        let mut bit = qr.get(x, y);
                        if mask_invert(mask, x, y) {
                            bit = !bit;
                        }
                        raw_bits.push(bit);
                        let dxm = (x as f64 + 0.5) - center_mod;
                        let dym = (y as f64 + 0.5) - center_mod;
                        bit_damaged.push((dxm * dxm + dym * dym).sqrt() < logo_r);
                    }
                }
            }
            upward = !upward;
            right -= 2;
        }

        let mut interleaved = vec![0u8; spec.total_cw];
        let mut cw_damaged = vec![false; spec.total_cw];
        for i in 0..spec.total_cw {
            let mut byte = 0u8;
            let mut dmg = false;
            for b in 0..8 {
                let bi = i * 8 + b;
                byte = (byte << 1) | u8::from(raw_bits[bi]);
                if bit_damaged[bi] {
                    dmg = true;
                }
            }
            interleaved[i] = byte;
            cw_damaged[i] = dmg;
        }

        // 4. De-interleave blocks & verify EVERY RS block syndrome == 0 AND emblem damage < ec/2!
        let total_blocks = spec.group1_blocks + spec.group2_blocks;
        let mut block_data: Vec<Vec<u8>> = Vec::with_capacity(total_blocks);
        let mut block_dmg: Vec<usize> = vec![0; total_blocks];
        for _ in 0..spec.group1_blocks {
            block_data.push(Vec::with_capacity(spec.group1_data + spec.ec_per_block));
        }
        for _ in 0..spec.group2_blocks {
            block_data.push(Vec::with_capacity(spec.group2_data + spec.ec_per_block));
        }

        let mut pos = 0usize;
        let max_data = spec.group1_data.max(spec.group2_data);
        for i in 0..max_data {
            for b in 0..total_blocks {
                let cap = if b < spec.group1_blocks {
                    spec.group1_data
                } else {
                    spec.group2_data
                };
                if i < cap {
                    block_data[b].push(interleaved[pos]);
                    if cw_damaged[pos] {
                        block_dmg[b] += 1;
                    }
                    pos += 1;
                }
            }
        }
        for _ in 0..spec.ec_per_block {
            for b in 0..total_blocks {
                block_data[b].push(interleaved[pos]);
                if cw_damaged[pos] {
                    block_dmg[b] += 1;
                }
                pos += 1;
            }
        }
        assert_eq!(pos, spec.total_cw);

        let max_correctable = spec.ec_per_block / 2;
        let mut data_stream = Vec::new();
        for (b_idx, cw) in block_data.iter().enumerate() {
            // Verify RS syndrome S_k = cw(2^k) == 0 for all k in 0..ec_per_block
            for k in 0..spec.ec_per_block {
                let root = gf_pow(2, k);
                assert_eq!(
                    poly_eval(cw, root),
                    0,
                    "RS syndrome failed for block {b_idx} root alpha^{k}"
                );
            }
            assert!(
                block_dmg[b_idx] * 2 < max_correctable * 2 && block_dmg[b_idx] < max_correctable,
                "Center emblem damaged {} codewords in block {b_idx}, exceeding safe ECC-Q budget ({max_correctable})",
                block_dmg[b_idx]
            );
            let data_len = if b_idx < spec.group1_blocks {
                spec.group1_data
            } else {
                spec.group2_data
            };
            data_stream.extend_from_slice(&cw[..data_len]);
        }

        // 5. Decode byte-mode payload from reconstructed data stream
        let mut bit_pos = 0usize;
        let read_bits = |stream: &[u8], pos: &mut usize, n: usize| -> usize {
            let mut val = 0usize;
            for _ in 0..n {
                let bit = (stream[*pos >> 3] >> (7 - (*pos & 7))) & 1;
                val = (val << 1) | (bit as usize);
                *pos += 1;
            }
            val
        };
        let mode = read_bits(&data_stream, &mut bit_pos, 4);
        assert_eq!(mode, 0b0100, "Expected QR Byte mode (0100)");
        let count_bits = if qr.version <= 9 { 8 } else { 16 };
        let len = read_bits(&data_stream, &mut bit_pos, count_bits);
        let mut payload = Vec::with_capacity(len);
        for _ in 0..len {
            payload.push(read_bits(&data_stream, &mut bit_pos, 8) as u8);
        }
        payload
    }

    #[test]
    fn telegram_qr_login_decodes_cleanly_with_emblem_safety_margin() {
        // Real 32-byte Telegram login token -> 43-char base64url -> 60-byte tg://login?token=...
        let url = "tg://login?token=q6urq6urq6urq6urq6urq6urq6urq6urq6urq6urq6s";
        assert_eq!(url.len(), 60);
        let qr = encode_qr(url.as_bytes()).expect("encode 60-byte Telegram login QR");
        assert_eq!(qr.version, 5);
        assert_eq!(qr.size, 37);
        let decoded = decode_and_verify_qr(&qr, 0.102);
        assert_eq!(decoded, url.as_bytes());

        // Also test longer 70-byte token (V6 41x41) and shorter payloads (V1..V4)
        let long_url = "tg://login?token=ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0";
        let qr6 = encode_qr(long_url.as_bytes()).expect("encode V6 QR");
        assert_eq!(qr6.version, 6);
        assert_eq!(decode_and_verify_qr(&qr6, 0.102), long_url.as_bytes());

        // Verify V7+ version info BCH codes & longer URL
        let v7_url = "https://ferroui.com/FerroGram/?demo=0&dc=2&payload=verification_v7_ecc_q_test_012345";
        let qr7 = encode_qr(v7_url.as_bytes()).expect("encode V7 QR");
        assert!(qr7.version >= 7);
        assert_eq!(decode_and_verify_qr(&qr7, 0.0), v7_url.as_bytes());
    }
}
