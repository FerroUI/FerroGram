//! Pure-Rust MTProto 2.0 cryptographic primitives (zero heavy crypto crate bloat):
//! - SHA-1 (FIPS 180-4), SHA-256 & SHA-512 (FIPS 180-4), HMAC-SHA512, PBKDF2-HMAC-SHA512
//! - AES-256 ECB / IGE (MTProto 2.0 payloads) / CTR (Obfuscated2 transport)
//! - Arbitrary-precision `BigUint` + fast 2048-bit modular exponentiation (`modpow`)
//! - Pollard's Rho + Brent 64-bit PQ prime factorization
//! - MTProto 2.0 `rsa_pad` encryption with official Telegram DC RSA-2048 public keys
//! - Telegram SRP-6a 2FA Cloud Password derivation (`account.getPassword` -> `InputCheckPasswordSRP`)
//! - Base64url encoding/decoding for QR login tokens (`tg://login?token=...`)

use std::cmp::Ordering;

// ============================================================================
// Random Bytes (CSPRNG via `getrandom`)
// ============================================================================

pub fn fill_random(dest: &mut [u8]) {
    getrandom::fill(dest).expect("CSPRNG getrandom::fill failed");
}

pub fn random_array<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    fill_random(&mut out);
    out
}

pub fn random_i64() -> i64 {
    i64::from_le_bytes(random_array::<8>())
}

// ============================================================================
// SHA-1 (FIPS 180-4) — used for auth_key_id, RSA key fingerprint & DH handshake
// ============================================================================

pub fn sha1(data: &[u8]) -> [u8; 20] {
    sha1_slices(&[data])
}

pub fn sha1_slices(parts: &[&[u8]]) -> [u8; 20] {
    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;

    let total_len: usize = parts.iter().map(|p| p.len()).sum();
    let mut buf = Vec::with_capacity(total_len + 72);
    for p in parts {
        buf.extend_from_slice(p);
    }
    buf.push(0x80);
    while (buf.len() % 64) != 56 {
        buf.push(0);
    }
    buf.extend_from_slice(&((total_len as u64) * 8).to_be_bytes());

    let mut w = [0u32; 80];
    for chunk in buf.chunks_exact(64) {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

// ============================================================================
// SHA-256 (FIPS 180-4) — used for MTProto 2.0 msg_key, KDF, RSA-PAD & SRP-6a
// ============================================================================

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub fn sha256(data: &[u8]) -> [u8; 32] {
    sha256_slices(&[data])
}

pub fn sha256_slices(parts: &[&[u8]]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let total_len: usize = parts.iter().map(|p| p.len()).sum();
    let mut buf = Vec::with_capacity(total_len + 72);
    for p in parts {
        buf.extend_from_slice(p);
    }
    buf.push(0x80);
    while (buf.len() % 64) != 56 {
        buf.push(0);
    }
    buf.extend_from_slice(&((total_len as u64) * 8).to_be_bytes());

    let mut w = [0u32; 64];
    for chunk in buf.chunks_exact(64) {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, &word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

// ============================================================================
// SHA-512, HMAC-SHA512 & PBKDF2-HMAC-SHA512 — used for Telegram 2FA SRP-6a
// ============================================================================

const SHA512_K: [u64; 80] = [
    0x428a2f98d728ae22, 0x7137449123ef65cd, 0xb5c0fbcfec4d3b2f, 0xe9b5dba58189dbbc,
    0x3956c25bf348b538, 0x59f111f1b605d019, 0x923f82a4af194f9b, 0xab1c5ed5da6d8118,
    0xd807aa98a3030242, 0x12835b0145706fbe, 0x243185be4ee4b28c, 0x550c7dc3d5ffb4e2,
    0x72be5d74f27b896f, 0x80deb1fe3b1696b1, 0x9bdc06a725c71235, 0xc19bf174cf692694,
    0xe49b69c19ef14ad2, 0xefbe4786384f25e3, 0x0fc19dc68b8cd5b5, 0x240ca1cc77ac9c65,
    0x2de92c6f592b0275, 0x4a7484aa6ea6e483, 0x5cb0a9dcbd41fbd4, 0x76f988da831153b5,
    0x983e5152ee66dfab, 0xa831c66d2db43210, 0xb00327c898fb213f, 0xbf597fc7beef0ee4,
    0xc6e00bf33da88fc2, 0xd5a79147930aa725, 0x06ca6351e003826f, 0x142929670a0e6e70,
    0x27b70a8546d22ffc, 0x2e1b21385c26c926, 0x4d2c6dfc5ac42aed, 0x53380d139d95b3df,
    0x650a73548baf63de, 0x766a0abb3c77b2a8, 0x81c2c92e47edaee6, 0x92722c851482353b,
    0xa2bfe8a14cf10364, 0xa81a664bbc423001, 0xc24b8b70d0f89791, 0xc76c51a30654be30,
    0xd192e819d6ef5218, 0xd69906245565a910, 0xf40e35855771202a, 0x106aa07032bbd1b8,
    0x19a4c116b8d2d0c8, 0x1e376c085141ab53, 0x2748774cdf8eeb99, 0x34b0bcb5e19b48a8,
    0x391c0cb3c5c95a63, 0x4ed8aa4ae3418acb, 0x5b9cca4f7763e373, 0x682e6ff3d6b2b8a3,
    0x748f82ee5defb2fc, 0x78a5636f43172f60, 0x84c87814a1f0ab72, 0x8cc702081a6439ec,
    0x90befffa23631e28, 0xa4506cebde82bde9, 0xbef9a3f7b2c67915, 0xc67178f2e372532b,
    0xca273eceea26619c, 0xd186b8c721c0c207, 0xeada7dd6cde0eb1e, 0xf57d4f7fee6ed178,
    0x06f067aa72176fba, 0x0a637dc5a2c898a6, 0x113f9804bef90dae, 0x1b710b35131c471b,
    0x28db77f523047d84, 0x32caab7b40c72493, 0x3c9ebe0a15c9bebc, 0x431d67c49c100d4c,
    0x4cc5d4becb3e42b6, 0x597f299cfc657e2a, 0x5fcb6fab3ad6faec, 0x6c44198c4a475817,
];

const SHA512_IV: [u64; 8] = [
    0x6a09e667f3bcc908, 0xbb67ae8584caa73b, 0x3c6ef372fe94f82b, 0xa54ff53a5f1d36f1,
    0x510e527fade682d1, 0x9b05688c2b3e6c1f, 0x1f83d9abfb41bd6b, 0x5be0cd19137e2179,
];

#[derive(Clone)]
struct Sha512State {
    h: [u64; 8],
    buf: [u8; 128],
    buf_len: usize,
    total_bytes: u128,
}

impl Sha512State {
    fn new() -> Self {
        Self {
            h: SHA512_IV,
            buf: [0u8; 128],
            buf_len: 0,
            total_bytes: 0,
        }
    }

    fn compress(&mut self, block: &[u8; 128]) {
        let mut w = [0u64; 80];
        for i in 0..16 {
            w[i] = u64::from_be_bytes([
                block[i * 8],
                block[i * 8 + 1],
                block[i * 8 + 2],
                block[i * 8 + 3],
                block[i * 8 + 4],
                block[i * 8 + 5],
                block[i * 8 + 6],
                block[i * 8 + 7],
            ]);
        }
        for i in 16..80 {
            let s0 = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8) ^ (w[i - 15] >> 7);
            let s1 = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61) ^ (w[i - 2] >> 6);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = self.h;
        for i in 0..80 {
            let s1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA512_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        self.h[0] = self.h[0].wrapping_add(a);
        self.h[1] = self.h[1].wrapping_add(b);
        self.h[2] = self.h[2].wrapping_add(c);
        self.h[3] = self.h[3].wrapping_add(d);
        self.h[4] = self.h[4].wrapping_add(e);
        self.h[5] = self.h[5].wrapping_add(f);
        self.h[6] = self.h[6].wrapping_add(g);
        self.h[7] = self.h[7].wrapping_add(hh);
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_bytes += data.len() as u128;
        if self.buf_len > 0 {
            let take = (128 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 128 {
                let blk = self.buf;
                self.compress(&blk);
                self.buf_len = 0;
            }
        }
        while data.len() >= 128 {
            let blk: [u8; 128] = data[..128].try_into().unwrap();
            self.compress(&blk);
            data = &data[128..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn finalize(mut self) -> [u8; 64] {
        let bit_len = self.total_bytes * 8;
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 112 {
            for b in &mut self.buf[self.buf_len..128] {
                *b = 0;
            }
            let blk = self.buf;
            self.compress(&blk);
            self.buf_len = 0;
        }
        for b in &mut self.buf[self.buf_len..112] {
            *b = 0;
        }
        self.buf[112..128].copy_from_slice(&bit_len.to_be_bytes());
        let blk = self.buf;
        self.compress(&blk);

        let mut out = [0u8; 64];
        for (i, &w) in self.h.iter().enumerate() {
            out[i * 8..i * 8 + 8].copy_from_slice(&w.to_be_bytes());
        }
        out
    }
}

pub fn sha512(data: &[u8]) -> [u8; 64] {
    let mut s = Sha512State::new();
    s.update(data);
    s.finalize()
}

pub fn pbkdf2_hmac_sha512(password: &[u8], salt: &[u8], iterations: u32) -> [u8; 64] {
    let mut key_block = [0u8; 128];
    if password.len() > 128 {
        key_block[..64].copy_from_slice(&sha512(password));
    } else {
        key_block[..password.len()].copy_from_slice(password);
    }
    let mut ipad = [0x36u8; 128];
    let mut opad = [0x5cu8; 128];
    for i in 0..128 {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }
    let mut inner_base = Sha512State::new();
    inner_base.update(&ipad);
    let mut outer_base = Sha512State::new();
    outer_base.update(&opad);

    // Block 1 (64 bytes output = exact SHA-512 block size)
    let mut inner = inner_base.clone();
    inner.update(salt);
    inner.update(&1u32.to_be_bytes());
    let mut outer = outer_base.clone();
    outer.update(&inner.finalize());
    let mut u = outer.finalize();
    let mut out = u;

    for _ in 1..iterations {
        let mut inner = inner_base.clone();
        inner.update(&u);
        let mut outer = outer_base.clone();
        outer.update(&inner.finalize());
        u = outer.finalize();
        for i in 0..64 {
            out[i] ^= u[i];
        }
    }
    out
}

// ============================================================================
// AES-256 (FIPS 197): ECB block cipher + IGE mode + CTR mode
// ============================================================================

const SBOX: [u8; 256] = [
    0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7, 0xab, 0x76,
    0xca, 0x82, 0xc9, 0x7d, 0xfa, 0x59, 0x47, 0xf0, 0xad, 0xd4, 0xa2, 0xaf, 0x9c, 0xa4, 0x72, 0xc0,
    0xb7, 0xfd, 0x93, 0x26, 0x36, 0x3f, 0xf7, 0xcc, 0x34, 0xa5, 0xe5, 0xf1, 0x71, 0xd8, 0x31, 0x15,
    0x04, 0xc7, 0x23, 0xc3, 0x18, 0x96, 0x05, 0x9a, 0x07, 0x12, 0x80, 0xe2, 0xeb, 0x27, 0xb2, 0x75,
    0x09, 0x83, 0x2c, 0x1a, 0x1b, 0x6e, 0x5a, 0xa0, 0x52, 0x3b, 0xd6, 0xb3, 0x29, 0xe3, 0x2f, 0x84,
    0x53, 0xd1, 0x00, 0xed, 0x20, 0xfc, 0xb1, 0x5b, 0x6a, 0xcb, 0xbe, 0x39, 0x4a, 0x4c, 0x58, 0xcf,
    0xd0, 0xef, 0xaa, 0xfb, 0x43, 0x4d, 0x33, 0x85, 0x45, 0xf9, 0x02, 0x7f, 0x50, 0x3c, 0x9f, 0xa8,
    0x51, 0xa3, 0x40, 0x8f, 0x92, 0x9d, 0x38, 0xf5, 0xbc, 0xb6, 0xda, 0x21, 0x10, 0xff, 0xf3, 0xd2,
    0xcd, 0x0c, 0x13, 0xec, 0x5f, 0x97, 0x44, 0x17, 0xc4, 0xa7, 0x7e, 0x3d, 0x64, 0x5d, 0x19, 0x73,
    0x60, 0x81, 0x4f, 0xdc, 0x22, 0x2a, 0x90, 0x88, 0x46, 0xee, 0xb8, 0x14, 0xde, 0x5e, 0x0b, 0xdb,
    0xe0, 0x32, 0x3a, 0x0a, 0x49, 0x06, 0x24, 0x5c, 0xc2, 0xd3, 0xac, 0x62, 0x91, 0x95, 0xe4, 0x79,
    0xe7, 0xc8, 0x37, 0x6d, 0x8d, 0xd5, 0x4e, 0xa9, 0x6c, 0x56, 0xf4, 0xea, 0x65, 0x7a, 0xae, 0x08,
    0xba, 0x78, 0x25, 0x2e, 0x1c, 0xa6, 0xb4, 0xc6, 0xe8, 0xdd, 0x74, 0x1f, 0x4b, 0xbd, 0x8b, 0x8a,
    0x70, 0x3e, 0xb5, 0x66, 0x48, 0x03, 0xf6, 0x0e, 0x61, 0x35, 0x57, 0xb9, 0x86, 0xc1, 0x1d, 0x9e,
    0xe1, 0xf8, 0x98, 0x11, 0x69, 0xd9, 0x8e, 0x94, 0x9b, 0x1e, 0x87, 0xe9, 0xce, 0x55, 0x28, 0xdf,
    0x8c, 0xa1, 0x89, 0x0d, 0xbf, 0xe6, 0x42, 0x68, 0x41, 0x99, 0x2d, 0x0f, 0xb0, 0x54, 0xbb, 0x16,
];

const INV_SBOX: [u8; 256] = [
    0x52, 0x09, 0x6a, 0xd5, 0x30, 0x36, 0xa5, 0x38, 0xbf, 0x40, 0xa3, 0x9e, 0x81, 0xf3, 0xd7, 0xfb,
    0x7c, 0xe3, 0x39, 0x82, 0x9b, 0x2f, 0xff, 0x87, 0x34, 0x8e, 0x43, 0x44, 0xc4, 0xde, 0xe9, 0xcb,
    0x54, 0x7b, 0x94, 0x32, 0xa6, 0xc2, 0x23, 0x3d, 0xee, 0x4c, 0x95, 0x0b, 0x42, 0xfa, 0xc3, 0x4e,
    0x08, 0x2e, 0xa1, 0x66, 0x28, 0xd9, 0x24, 0xb2, 0x76, 0x5b, 0xa2, 0x49, 0x6d, 0x8b, 0xd1, 0x25,
    0x72, 0xf8, 0xf6, 0x64, 0x86, 0x68, 0x98, 0x16, 0xd4, 0xa4, 0x5c, 0xcc, 0x5d, 0x65, 0xb6, 0x92,
    0x6c, 0x70, 0x48, 0x50, 0xfd, 0xed, 0xb9, 0xda, 0x5e, 0x15, 0x46, 0x57, 0xa7, 0x8d, 0x9d, 0x84,
    0x90, 0xd8, 0xab, 0x00, 0x8c, 0xbc, 0xd3, 0x0a, 0xf7, 0xe4, 0x58, 0x05, 0xb8, 0xb3, 0x45, 0x06,
    0xd0, 0x2c, 0x1e, 0x8f, 0xca, 0x3f, 0x0f, 0x02, 0xc1, 0xaf, 0xbd, 0x03, 0x01, 0x13, 0x8a, 0x6b,
    0x3a, 0x91, 0x11, 0x41, 0x4f, 0x67, 0xdc, 0xea, 0x97, 0xf2, 0xcf, 0xce, 0xf0, 0xb4, 0xe6, 0x73,
    0x96, 0xac, 0x74, 0x22, 0xe7, 0xad, 0x35, 0x85, 0xe2, 0xf9, 0x37, 0xe8, 0x1c, 0x75, 0xdf, 0x6e,
    0x47, 0xf1, 0x1a, 0x71, 0x1d, 0x29, 0xc5, 0x89, 0x6f, 0xb7, 0x62, 0x0e, 0xaa, 0x18, 0xbe, 0x1b,
    0xfc, 0x56, 0x3e, 0x4b, 0xc6, 0xd2, 0x79, 0x20, 0x9a, 0xdb, 0xc0, 0xfe, 0x78, 0xcd, 0x5a, 0xf4,
    0x1f, 0xdd, 0xa8, 0x33, 0x88, 0x07, 0xc7, 0x31, 0xb1, 0x12, 0x10, 0x59, 0x27, 0x80, 0xec, 0x5f,
    0x60, 0x51, 0x7f, 0xa9, 0x19, 0xb5, 0x4a, 0x0d, 0x2d, 0xe5, 0x7a, 0x9f, 0x93, 0xc9, 0x9c, 0xef,
    0xa0, 0xe0, 0x3b, 0x4d, 0xae, 0x2a, 0xf5, 0xb0, 0xc8, 0xeb, 0xbb, 0x3c, 0x83, 0x53, 0x99, 0x61,
    0x17, 0x2b, 0x04, 0x7e, 0xba, 0x77, 0xd6, 0x26, 0xe1, 0x69, 0x14, 0x63, 0x55, 0x21, 0x0c, 0x7d,
];

#[inline]
fn xtime(x: u8) -> u8 {
    (x << 1) ^ (if (x & 0x80) != 0 { 0x1b } else { 0 })
}

#[inline]
fn gmul(mut a: u8, mut b: u8) -> u8 {
    let mut p = 0u8;
    for _ in 0..8 {
        if (b & 1) != 0 {
            p ^= a;
        }
        a = xtime(a);
        b >>= 1;
    }
    p
}

#[derive(Clone)]
pub struct Aes256 {
    rk: [[u8; 16]; 15],
}

impl Aes256 {
    pub fn new(key: &[u8; 32]) -> Self {
        let mut w = [0u32; 60];
        for i in 0..8 {
            w[i] = u32::from_be_bytes([
                key[i * 4],
                key[i * 4 + 1],
                key[i * 4 + 2],
                key[i * 4 + 3],
            ]);
        }
        let rcon: [u8; 8] = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80];
        for i in 8..60 {
            let mut temp = w[i - 1];
            if i % 8 == 0 {
                temp = temp.rotate_left(8);
                let b = temp.to_be_bytes();
                temp = u32::from_be_bytes([
                    SBOX[b[0] as usize] ^ rcon[i / 8 - 1],
                    SBOX[b[1] as usize],
                    SBOX[b[2] as usize],
                    SBOX[b[3] as usize],
                ]);
            } else if i % 8 == 4 {
                let b = temp.to_be_bytes();
                temp = u32::from_be_bytes([
                    SBOX[b[0] as usize],
                    SBOX[b[1] as usize],
                    SBOX[b[2] as usize],
                    SBOX[b[3] as usize],
                ]);
            }
            w[i] = w[i - 8] ^ temp;
        }
        let mut rk = [[0u8; 16]; 15];
        for r in 0..15 {
            for c in 0..4 {
                rk[r][c * 4..c * 4 + 4].copy_from_slice(&w[r * 4 + c].to_be_bytes());
            }
        }
        Self { rk }
    }

    pub fn encrypt_block(&self, input: &[u8; 16]) -> [u8; 16] {
        let mut s = *input;
        for i in 0..16 {
            s[i] ^= self.rk[0][i];
        }
        for round in 1..14 {
            // SubBytes
            for b in &mut s {
                *b = SBOX[*b as usize];
            }
            // ShiftRows (column-major)
            let t = s[1];
            s[1] = s[5];
            s[5] = s[9];
            s[9] = s[13];
            s[13] = t;
            s.swap(2, 10);
            s.swap(6, 14);
            let t = s[15];
            s[15] = s[11];
            s[11] = s[7];
            s[7] = s[3];
            s[3] = t;
            // MixColumns
            for col in 0..4 {
                let i = col * 4;
                let (a0, a1, a2, a3) = (s[i], s[i + 1], s[i + 2], s[i + 3]);
                let t = a0 ^ a1 ^ a2 ^ a3;
                s[i] = a0 ^ t ^ xtime(a0 ^ a1);
                s[i + 1] = a1 ^ t ^ xtime(a1 ^ a2);
                s[i + 2] = a2 ^ t ^ xtime(a2 ^ a3);
                s[i + 3] = a3 ^ t ^ xtime(a3 ^ a0);
            }
            // AddRoundKey
            for i in 0..16 {
                s[i] ^= self.rk[round][i];
            }
        }
        // Final round
        for b in &mut s {
            *b = SBOX[*b as usize];
        }
        let t = s[1];
        s[1] = s[5];
        s[5] = s[9];
        s[9] = s[13];
        s[13] = t;
        s.swap(2, 10);
        s.swap(6, 14);
        let t = s[15];
        s[15] = s[11];
        s[11] = s[7];
        s[7] = s[3];
        s[3] = t;
        for i in 0..16 {
            s[i] ^= self.rk[14][i];
        }
        s
    }

    pub fn decrypt_block(&self, input: &[u8; 16]) -> [u8; 16] {
        let mut s = *input;
        for i in 0..16 {
            s[i] ^= self.rk[14][i];
        }
        for round in (1..14).rev() {
            // InvShiftRows
            let t = s[13];
            s[13] = s[9];
            s[9] = s[5];
            s[5] = s[1];
            s[1] = t;
            s.swap(2, 10);
            s.swap(6, 14);
            let t = s[3];
            s[3] = s[7];
            s[7] = s[11];
            s[11] = s[15];
            s[15] = t;
            // InvSubBytes
            for b in &mut s {
                *b = INV_SBOX[*b as usize];
            }
            // AddRoundKey
            for i in 0..16 {
                s[i] ^= self.rk[round][i];
            }
            // InvMixColumns
            for col in 0..4 {
                let i = col * 4;
                let (a0, a1, a2, a3) = (s[i], s[i + 1], s[i + 2], s[i + 3]);
                s[i] = gmul(a0, 14) ^ gmul(a1, 11) ^ gmul(a2, 13) ^ gmul(a3, 9);
                s[i + 1] = gmul(a0, 9) ^ gmul(a1, 14) ^ gmul(a2, 11) ^ gmul(a3, 13);
                s[i + 2] = gmul(a0, 13) ^ gmul(a1, 9) ^ gmul(a2, 14) ^ gmul(a3, 11);
                s[i + 3] = gmul(a0, 11) ^ gmul(a1, 13) ^ gmul(a2, 9) ^ gmul(a3, 14);
            }
        }
        // Final round
        let t = s[13];
        s[13] = s[9];
        s[9] = s[5];
        s[5] = s[1];
        s[1] = t;
        s.swap(2, 10);
        s.swap(6, 14);
        let t = s[3];
        s[3] = s[7];
        s[7] = s[11];
        s[11] = s[15];
        s[15] = t;
        for b in &mut s {
            *b = INV_SBOX[*b as usize];
        }
        for i in 0..16 {
            s[i] ^= self.rk[0][i];
        }
        s
    }
}

pub fn aes256_ige_encrypt(data: &mut [u8], key: &[u8; 32], iv: &[u8; 32]) {
    assert_eq!(data.len() % 16, 0, "AES-IGE input must be 16-byte aligned");
    let aes = Aes256::new(key);
    let mut iv1: [u8; 16] = iv[0..16].try_into().unwrap();
    let mut iv2: [u8; 16] = iv[16..32].try_into().unwrap();
    for chunk in data.chunks_exact_mut(16) {
        let mut plain = [0u8; 16];
        plain.copy_from_slice(chunk);
        let mut xored = [0u8; 16];
        for i in 0..16 {
            xored[i] = plain[i] ^ iv1[i];
        }
        let mut cipher = aes.encrypt_block(&xored);
        for i in 0..16 {
            cipher[i] ^= iv2[i];
        }
        iv1 = cipher;
        iv2 = plain;
        chunk.copy_from_slice(&cipher);
    }
}

pub fn aes256_ige_decrypt(data: &mut [u8], key: &[u8; 32], iv: &[u8; 32]) {
    assert_eq!(data.len() % 16, 0, "AES-IGE input must be 16-byte aligned");
    let aes = Aes256::new(key);
    let mut iv1: [u8; 16] = iv[0..16].try_into().unwrap();
    let mut iv2: [u8; 16] = iv[16..32].try_into().unwrap();
    for chunk in data.chunks_exact_mut(16) {
        let mut cipher = [0u8; 16];
        cipher.copy_from_slice(chunk);
        let mut xored = [0u8; 16];
        for i in 0..16 {
            xored[i] = cipher[i] ^ iv2[i];
        }
        let mut plain = aes.decrypt_block(&xored);
        for i in 0..16 {
            plain[i] ^= iv1[i];
        }
        iv1 = cipher;
        iv2 = plain;
        chunk.copy_from_slice(&plain);
    }
}

/// Stateful AES-256-CTR (128-bit big-endian counter) for MTProto Obfuscated2 framing.
#[derive(Clone)]
pub struct Aes256Ctr {
    aes: Aes256,
    counter: [u8; 16],
    keystream: [u8; 16],
    pos: usize,
}

impl Aes256Ctr {
    pub fn new(key: &[u8; 32], iv: &[u8; 16]) -> Self {
        Self {
            aes: Aes256::new(key),
            counter: *iv,
            keystream: [0u8; 16],
            pos: 16,
        }
    }

    pub fn apply(&mut self, data: &mut [u8]) {
        for b in data.iter_mut() {
            if self.pos == 16 {
                self.keystream = self.aes.encrypt_block(&self.counter);
                self.pos = 0;
                // Increment 128-bit big-endian counter
                for c in self.counter.iter_mut().rev() {
                    let (v, carry) = c.overflowing_add(1);
                    *c = v;
                    if !carry {
                        break;
                    }
                }
            }
            *b ^= self.keystream[self.pos];
            self.pos += 1;
        }
    }
}

// ============================================================================
// Arbitrary-Precision Unsigned Big Integer (base 2^32, little-endian limbs)
// Fast 2048-bit RSA & Diffie-Hellman modular exponentiation
// ============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BigUint {
    limbs: Vec<u32>,
}

impl BigUint {
    pub fn zero() -> Self {
        Self { limbs: Vec::new() }
    }

    pub fn from_u64(v: u64) -> Self {
        if v == 0 {
            Self::zero()
        } else if v <= u32::MAX as u64 {
            Self {
                limbs: vec![v as u32],
            }
        } else {
            Self {
                limbs: vec![v as u32, (v >> 32) as u32],
            }
        }
    }

    pub fn from_bytes_be(bytes: &[u8]) -> Self {
        let mut limbs = Vec::with_capacity(bytes.len().div_ceil(4));
        let mut i = bytes.len();
        while i > 0 {
            let start = i.saturating_sub(4);
            let mut val = 0u32;
            for &b in &bytes[start..i] {
                val = (val << 8) | (b as u32);
            }
            limbs.push(val);
            i = start;
        }
        let mut res = Self { limbs };
        res.trim();
        res
    }

    pub fn from_hex(hex: &str) -> Self {
        let bytes = hex_decode(hex).expect("valid hex big integer");
        Self::from_bytes_be(&bytes)
    }

    pub fn from_decimal(dec: &str) -> Self {
        let mut acc = Self::zero();
        for ch in dec.bytes() {
            if !ch.is_ascii_digit() {
                continue;
            }
            acc = acc.mul_u32(10).add_u32((ch - b'0') as u32);
        }
        acc
    }

    pub fn to_bytes_be(&self) -> Vec<u8> {
        if self.limbs.is_empty() {
            return vec![0];
        }
        let mut out = Vec::with_capacity(self.limbs.len() * 4);
        for (idx, &limb) in self.limbs.iter().rev().enumerate() {
            let b = limb.to_be_bytes();
            if idx == 0 {
                let first_nz = b.iter().position(|&x| x != 0).unwrap_or(3);
                out.extend_from_slice(&b[first_nz..]);
            } else {
                out.extend_from_slice(&b);
            }
        }
        out
    }

    pub fn to_bytes_be_padded(&self, len: usize) -> Vec<u8> {
        let raw = self.to_bytes_be();
        if raw.len() >= len {
            raw[raw.len() - len..].to_vec()
        } else {
            let mut out = vec![0u8; len];
            out[len - raw.len()..].copy_from_slice(&raw);
            out
        }
    }

    pub fn is_zero(&self) -> bool {
        self.limbs.is_empty()
    }

    fn trim(&mut self) {
        while self.limbs.last() == Some(&0) {
            self.limbs.pop();
        }
    }

    fn bit_len(&self) -> usize {
        match self.limbs.last() {
            None => 0,
            Some(&top) => (self.limbs.len() - 1) * 32 + (32 - top.leading_zeros() as usize),
        }
    }

    fn get_bit(&self, bit: usize) -> bool {
        let limb_idx = bit / 32;
        let bit_idx = bit % 32;
        if limb_idx >= self.limbs.len() {
            false
        } else {
            (self.limbs[limb_idx] >> bit_idx) & 1 != 0
        }
    }

    fn shl_1_add_bit(&mut self, bit: bool) {
        let mut carry = if bit { 1u32 } else { 0u32 };
        for l in &mut self.limbs {
            let next_carry = *l >> 31;
            *l = (*l << 1) | carry;
            carry = next_carry;
        }
        if carry != 0 {
            self.limbs.push(carry);
        }
    }

    fn mul_u32(&self, m: u32) -> Self {
        if m == 0 || self.is_zero() {
            return Self::zero();
        }
        let mut out = Vec::with_capacity(self.limbs.len() + 1);
        let mut carry = 0u64;
        for &l in &self.limbs {
            let prod = (l as u64) * (m as u64) + carry;
            out.push(prod as u32);
            carry = prod >> 32;
        }
        if carry != 0 {
            out.push(carry as u32);
        }
        Self { limbs: out }
    }

    fn add_u32(&self, v: u32) -> Self {
        let mut out = self.limbs.clone();
        let mut carry = v as u64;
        for l in &mut out {
            let sum = (*l as u64) + carry;
            *l = sum as u32;
            carry = sum >> 32;
            if carry == 0 {
                break;
            }
        }
        if carry != 0 {
            out.push(carry as u32);
        }
        let mut res = Self { limbs: out };
        res.trim();
        res
    }

    pub fn add(&self, other: &Self) -> Self {
        let n = self.limbs.len().max(other.limbs.len());
        let mut out = Vec::with_capacity(n + 1);
        let mut carry = 0u64;
        for i in 0..n {
            let a = *self.limbs.get(i).unwrap_or(&0) as u64;
            let b = *other.limbs.get(i).unwrap_or(&0) as u64;
            let s = a + b + carry;
            out.push(s as u32);
            carry = s >> 32;
        }
        if carry != 0 {
            out.push(carry as u32);
        }
        let mut res = Self { limbs: out };
        res.trim();
        res
    }

    /// Computes `self - other`, assuming `self >= other`.
    pub fn sub(&self, other: &Self) -> Self {
        let mut out = self.limbs.clone();
        let mut borrow = 0i64;
        for i in 0..out.len() {
            let a = out[i] as i64;
            let b = *other.limbs.get(i).unwrap_or(&0) as i64;
            let mut diff = a - b - borrow;
            if diff < 0 {
                diff += 1i64 << 32;
                borrow = 1;
            } else {
                borrow = 0;
            }
            out[i] = diff as u32;
        }
        let mut res = Self { limbs: out };
        res.trim();
        res
    }

    fn sub_in_place(&mut self, other: &Self) {
        let mut borrow = 0i64;
        for i in 0..self.limbs.len() {
            let a = self.limbs[i] as i64;
            let b = *other.limbs.get(i).unwrap_or(&0) as i64;
            let mut diff = a - b - borrow;
            if diff < 0 {
                diff += 1i64 << 32;
                borrow = 1;
            } else {
                borrow = 0;
            }
            self.limbs[i] = diff as u32;
        }
        self.trim();
    }

    pub fn mul(&self, other: &Self) -> Self {
        if self.is_zero() || other.is_zero() {
            return Self::zero();
        }
        let mut out = vec![0u32; self.limbs.len() + other.limbs.len()];
        for (i, &a) in self.limbs.iter().enumerate() {
            let mut carry = 0u64;
            for (j, &b) in other.limbs.iter().enumerate() {
                let prod = (a as u64) * (b as u64) + (out[i + j] as u64) + carry;
                out[i + j] = prod as u32;
                carry = prod >> 32;
            }
            out[i + other.limbs.len()] = carry as u32;
        }
        let mut res = Self { limbs: out };
        res.trim();
        res
    }

    pub fn rem(&self, modulus: &Self) -> Self {
        assert!(!modulus.is_zero(), "modulo by zero");
        if self < modulus {
            return self.clone();
        }
        let bits = self.bit_len();
        let mut r = Self::zero();
        for bit in (0..bits).rev() {
            r.shl_1_add_bit(self.get_bit(bit));
            if &r >= modulus {
                r.sub_in_place(modulus);
            }
        }
        r
    }

    /// Computes `(self - other) mod modulus` in `[0, modulus)`.
    pub fn sub_mod(&self, other: &Self, modulus: &Self) -> Self {
        let a = self.rem(modulus);
        let b = other.rem(modulus);
        if a >= b {
            a.sub(&b)
        } else {
            a.add(modulus).sub(&b)
        }
    }

    /// Computes `self^exp mod modulus` using Montgomery CIOS multiplication for odd moduli
    /// (all RSA, DH, and SRP-6a moduli are odd) and binary square-and-multiply otherwise.
    pub fn modpow(&self, exp: &Self, modulus: &Self) -> Self {
        assert!(!modulus.is_zero(), "modpow modulus zero");
        if modulus.limbs == [1] {
            return Self::zero();
        }
        if exp.is_zero() {
            return Self::from_u64(1);
        }
        // Fast path: Montgomery CIOS multiplication when modulus is odd
        if (modulus.limbs[0] & 1) == 1 {
            return self.modpow_montgomery(exp, modulus);
        }
        let mut result = Self::from_u64(1);
        let mut base = self.rem(modulus);
        let bits = exp.bit_len();
        for bit in 0..bits {
            if exp.get_bit(bit) {
                result = result.mul(&base).rem(modulus);
            }
            if bit + 1 < bits {
                base = base.mul(&base).rem(modulus);
            }
        }
        result
    }

    fn modpow_montgomery(&self, exp: &Self, modulus: &Self) -> Self {
        let n = modulus.limbs.len();
        let m = &modulus.limbs;
        // Compute n0_inv = -m[0]^{-1} mod 2^32 using Newton's method
        let m0 = m[0];
        let mut inv = 1u32;
        for _ in 0..5 {
            inv = inv.wrapping_mul(2u32.wrapping_sub(m0.wrapping_mul(inv)));
        }
        let n0_inv = inv.wrapping_neg();

        // Compute R^2 mod m where R = 2^(32*n)
        let mut r2 = Self::from_u64(1);
        for _ in 0..(64 * n) {
            r2.shl_1_add_bit(false);
            if &r2 >= modulus {
                r2.sub_in_place(modulus);
            }
        }
        let mut r2_limbs = vec![0u32; n];
        for (i, &l) in r2.limbs.iter().enumerate() {
            r2_limbs[i] = l;
        }

        // Montgomery CIOS product: (a * b * R^{-1}) mod m
        let mont_mul = |a: &[u32], b: &[u32]| -> Vec<u32> {
            let mut t = vec![0u32; n + 2];
            for i in 0..n {
                let mut c = 0u64;
                let ai = a[i] as u64;
                for j in 0..n {
                    let s = (t[j] as u64) + ai * (b[j] as u64) + c;
                    t[j] = s as u32;
                    c = s >> 32;
                }
                let s = (t[n] as u64) + c;
                t[n] = s as u32;
                t[n + 1] = (s >> 32) as u32;

                let q = t[0].wrapping_mul(n0_inv) as u64;
                let s0 = (t[0] as u64) + q * (m[0] as u64);
                let mut c2 = s0 >> 32;
                for j in 1..n {
                    let s = (t[j] as u64) + q * (m[j] as u64) + c2;
                    t[j - 1] = s as u32;
                    c2 = s >> 32;
                }
                let s = (t[n] as u64) + c2;
                t[n - 1] = s as u32;
                t[n] = t[n + 1].wrapping_add((s >> 32) as u32);
                t[n + 1] = 0;
            }
            // Final conditional subtraction if t >= m
            let ge = if t[n] != 0 {
                true
            } else {
                let mut g = true;
                for i in (0..n).rev() {
                    if t[i] != m[i] {
                        g = t[i] > m[i];
                        break;
                    }
                }
                g
            };
            if ge {
                let mut borrow = 0i64;
                for i in 0..n {
                    let mut d = (t[i] as i64) - (m[i] as i64) - borrow;
                    if d < 0 {
                        d += 1i64 << 32;
                        borrow = 1;
                    } else {
                        borrow = 0;
                    }
                    t[i] = d as u32;
                }
            }
            t.truncate(n);
            t
        };

        let base_mod = self.rem(modulus);
        let mut base_limbs = vec![0u32; n];
        for (i, &l) in base_mod.limbs.iter().enumerate() {
            base_limbs[i] = l;
        }
        let mut one_limbs = vec![0u32; n];
        one_limbs[0] = 1;

        let mut base_m = mont_mul(&base_limbs, &r2_limbs);
        let mut res_m = mont_mul(&one_limbs, &r2_limbs);

        let bits = exp.bit_len();
        for bit in 0..bits {
            if exp.get_bit(bit) {
                res_m = mont_mul(&res_m, &base_m);
            }
            if bit + 1 < bits {
                base_m = mont_mul(&base_m, &base_m);
            }
        }

        let final_limbs = mont_mul(&res_m, &one_limbs);
        let mut out = Self { limbs: final_limbs };
        out.trim();
        out
    }
}

impl Ord for BigUint {
    fn cmp(&self, other: &Self) -> Ordering {
        match self.limbs.len().cmp(&other.limbs.len()) {
            Ordering::Equal => {
                for (a, b) in self.limbs.iter().rev().zip(other.limbs.iter().rev()) {
                    match a.cmp(b) {
                        Ordering::Equal => continue,
                        ord => return ord,
                    }
                }
                Ordering::Equal
            }
            ord => ord,
        }
    }
}

impl PartialOrd for BigUint {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

// ============================================================================
// 64-bit PQ Factorization (Pollard's Rho + Brent's Cycle Detection)
// ============================================================================

fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

fn mul_mod_u64(a: u64, b: u64, m: u64) -> u64 {
    ((a as u128 * b as u128) % m as u128) as u64
}

/// Factors Telegram's 64-bit `pq = p * q` into `(p, q)` with `p <= q`.
pub fn factorize_pq(pq: u64) -> (u64, u64) {
    if pq.is_multiple_of(2) {
        let other = pq / 2;
        return if 2 <= other { (2, other) } else { (other, 2) };
    }
    let mut g = 1u64;
    let mut c = 1u64;
    'outer: while g == 1 {
        let mut y = 2u64;
        let mut r = 1u64;
        let mut q = 1u64;
        let mut x = 2u64;
        let mut ys = 2u64;
        let m = 128u64;

        while g == 1 {
            x = y;
            for _ in 0..r {
                y = (mul_mod_u64(y, y, pq) + c) % pq;
            }
            let mut k = 0u64;
            while k < r && g == 1 {
                ys = y;
                let lim = m.min(r - k);
                for _ in 0..lim {
                    y = (mul_mod_u64(y, y, pq) + c) % pq;
                    let diff = x.abs_diff(y);
                    q = mul_mod_u64(q, diff, pq);
                }
                g = gcd_u64(q, pq);
                k += m;
            }
            r <<= 1;
        }

        if g == pq {
            loop {
                ys = (mul_mod_u64(ys, ys, pq) + c) % pq;
                g = gcd_u64(x.abs_diff(ys), pq);
                if g > 1 {
                    break;
                }
            }
        }
        if g == pq {
            g = 1;
            c += 1;
            continue 'outer;
        }
    }
    let other = pq / g;
    if g <= other {
        (g, other)
    } else {
        (other, g)
    }
}

// ============================================================================
// MTProto 2.0 Server RSA Public Keys & RSA-PAD Encryption
// ============================================================================

#[derive(Clone, Debug)]
pub struct RsaPublicKey {
    pub fingerprint: i64,
    pub n: BigUint,
    pub e: BigUint,
}

fn tl_bytes_for_fingerprint(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let len = data.len();
    if len <= 253 {
        out.push(len as u8);
        out.extend_from_slice(data);
        let pad = (4 - ((len + 1) % 4)) % 4;
        out.extend(std::iter::repeat_n(0u8, pad));
    } else {
        out.push(254);
        out.push((len & 0xff) as u8);
        out.push(((len >> 8) & 0xff) as u8);
        out.push(((len >> 16) & 0xff) as u8);
        out.extend_from_slice(data);
        let pad = (4 - (len % 4)) % 4;
        out.extend(std::iter::repeat_n(0u8, pad));
    }
    out
}

pub fn rsa_key_from_hex(n_hex: &str, e_hex: &str) -> RsaPublicKey {
    let n_bytes = hex_decode(n_hex).expect("valid RSA modulus hex");
    let e_bytes = hex_decode(e_hex).expect("valid RSA exponent hex");
    let mut tl = Vec::new();
    tl.extend_from_slice(&tl_bytes_for_fingerprint(&n_bytes));
    tl.extend_from_slice(&tl_bytes_for_fingerprint(&e_bytes));
    let digest = sha1(&tl);
    let fp = i64::from_le_bytes(digest[12..20].try_into().unwrap());
    RsaPublicKey {
        fingerprint: fp,
        n: BigUint::from_bytes_be(&n_bytes),
        e: BigUint::from_bytes_be(&e_bytes),
    }
}

pub fn rsa_key_from_decimal(n_dec: &str, e_dec: &str) -> RsaPublicKey {
    let n = BigUint::from_decimal(n_dec);
    let e = BigUint::from_decimal(e_dec);
    let mut tl = Vec::new();
    tl.extend_from_slice(&tl_bytes_for_fingerprint(&n.to_bytes_be()));
    tl.extend_from_slice(&tl_bytes_for_fingerprint(&e.to_bytes_be()));
    let digest = sha1(&tl);
    let fp = i64::from_le_bytes(digest[12..20].try_into().unwrap());
    RsaPublicKey {
        fingerprint: fp,
        n,
        e,
    }
}

/// Returns Telegram's official MTProto 2.0 server RSA-2048 public key matching `fingerprint`.
pub fn server_rsa_key_for_fingerprint(fingerprint: i64) -> Option<RsaPublicKey> {
    // Official Telegram Production & Test DC RSA-2048 Public Keys (core.telegram.org)
    let candidates = [
        // Production DC key (Telegram Web K / TDLib / Grammers)
        rsa_key_from_hex(
            "e8bb3305c0b52c6cf2afdf7637313489e63e05268e5badb601af417786472e5f\
             93b85438968e20e6729a301c0afc121bf7151f834436f7fda680847a66bf64ac\
             cec78ee21c0b316f0edafe2f41908da7bd1f4a5107638eeb67040ace472a14f9\
             0d9f7c2b7def99688ba3073adb5750bb02964902a359fe745d8170e36876d4fd\
             8a5d41b2a76cbff9a13267eb9580b2d06d10357448d20d9da2191cb5d8c93982\
             961cdfdeda629e37f1fb09a0722027696032fe61ed663db7a37f6f263d370f69\
             db53a0dc0a1748bdaaff6209d5645485e6e001d1953255757e4b8e42813347b1\
             1da6ab500fd0ace7e6dfa3736199ccaf9397ed0745a427dcfa6cd67bcb1acff3",
            "010001",
        ),
        // Test DC key
        rsa_key_from_hex(
            "c8c11d635691fac091dd9489aedced2932aa8a0bcefef05fa800892d9b52ed03\
             200865c9e97211cb2ee6c7ae96d3fb0e15aeffd66019b44a08a240cfdd2868a8\
             5e1f54d6fa5deaa041f6941ddf302690d61dc476385c2fa655142353cb4e4b59\
             f6e5b6584db76fe8b1370263246c010c93d011014113ebdf987d093f9d37c2be\
             48352d69a1683f8f6e6c2167983c761e3ab169fde5daaa12123fa1beab621e4d\
             a5935e9c198f82f35eae583a99386d8110ea6bd1abb0f568759f62694419ea5f\
             69847c43462abef858b4cb5edc84e7b9226cd7bd7e183aa974a712c079dde85b\
             9dc063b8a5c08e8f859c0ee5dcd824c7807f20153361a7f63cfd2a433a1be7f5",
            "010001",
        ),
        // Legacy production key fingerprint (c3b42b026ce86b21)
        rsa_key_from_hex(
            "c1cb430431886f60b67a0e2977197f5c79e0c1f06df7776c212302704e04b84a\
             12894a86e2e89df5859f1f4048772e29c26b9a5b5848b84735e3e1240a761c5f\
             782e29a9bc6cc371e09a7df4c6d56f92a35cf5a67b87dc93b2192269923f2447\
             012f618448169062478816c563386774162d36bc3760c327248b35e7dc7a9942\
             f8c1d187e7f6d242429c3a7d0a5259939e141f013e637f929200e7c85c510738\
             e1664180d33b8681f04714122b3e3088c66d85a984862f2689a39b664f696069\
             04861e6e605875f84e1984d3a496f5d579c4c2653b5d694f37d872c18a8f494f\
             6e7a147126d0697a89919465b299923b1c0e1312b4f2b5784c3c13d67d59835b",
            "010001",
        ),
    ];
    candidates
        .into_iter()
        .find(|k| k.fingerprint == fingerprint)
}

fn increment_be(data: &mut [u8]) {
    for b in data.iter_mut().rev() {
        let (n, overflow) = b.overflowing_add(1);
        *b = n;
        if !overflow {
            break;
        }
    }
}

/// MTProto 2.0 `RSA_PAD(data, server_public_key)` per core.telegram.org/mtproto/auth_key#41.
pub fn rsa_pad_encrypt(data: &[u8], key: &RsaPublicKey, random_224: &[u8; 224]) -> Vec<u8> {
    assert!(data.len() <= 144, "rsa_pad data exceeds 144 bytes");
    let mut data_with_padding = Vec::with_capacity(192);
    data_with_padding.extend_from_slice(data);
    data_with_padding.extend_from_slice(&random_224[..192 - data.len()]);

    let data_pad_reversed: Vec<u8> = data_with_padding.iter().copied().rev().collect();
    let mut temp_key: [u8; 32] = random_224[192..224].try_into().unwrap();

    let key_aes_encrypted = loop {
        let hash = sha256_slices(&[&temp_key, &data_with_padding]);
        let mut data_with_hash = Vec::with_capacity(224);
        data_with_hash.extend_from_slice(&data_pad_reversed);
        data_with_hash.extend_from_slice(&hash);

        aes256_ige_encrypt(&mut data_with_hash, &temp_key, &[0u8; 32]);
        let aes_encrypted = data_with_hash;

        let aes_hash = sha256(&aes_encrypted);
        let mut temp_key_xor = temp_key;
        for i in 0..32 {
            temp_key_xor[i] ^= aes_hash[i];
        }

        let mut candidate = Vec::with_capacity(256);
        candidate.extend_from_slice(&temp_key_xor);
        candidate.extend_from_slice(&aes_encrypted);

        if BigUint::from_bytes_be(&candidate) >= key.n {
            increment_be(&mut temp_key);
            continue;
        }
        break candidate;
    };

    let encrypted = BigUint::from_bytes_be(&key_aes_encrypted).modpow(&key.e, &key.n);
    encrypted.to_bytes_be_padded(256)
}

// ============================================================================
// MTProto 2.0 KDF & Message Encryption/Decryption
// ============================================================================

pub fn compute_auth_key_id(auth_key: &[u8; 256]) -> i64 {
    let digest = sha1(auth_key);
    i64::from_le_bytes(digest[12..20].try_into().unwrap())
}

pub fn compute_auth_key_aux_hash(auth_key: &[u8; 256]) -> [u8; 8] {
    let digest = sha1(auth_key);
    digest[0..8].try_into().unwrap()
}

pub fn calc_new_nonce_hash(auth_key: &[u8; 256], new_nonce: &[u8; 32], number: u8) -> [u8; 16] {
    let aux = compute_auth_key_aux_hash(auth_key);
    let digest = sha1_slices(&[new_nonce, &[number], &aux]);
    digest[4..20].try_into().unwrap()
}

/// Computes MTProto 2.0 `aes_key` & `aes_iv` (`x = 0` client->server, `x = 8` server->client).
pub fn mtproto2_kdf(auth_key: &[u8; 256], msg_key: &[u8; 16], from_server: bool) -> ([u8; 32], [u8; 32]) {
    let x = if from_server { 8 } else { 0 };
    let sha256_a = sha256_slices(&[msg_key, &auth_key[x..x + 36]]);
    let sha256_b = sha256_slices(&[&auth_key[40 + x..40 + x + 36], msg_key]);

    let mut aes_key = [0u8; 32];
    aes_key[0..8].copy_from_slice(&sha256_a[0..8]);
    aes_key[8..24].copy_from_slice(&sha256_b[8..24]);
    aes_key[24..32].copy_from_slice(&sha256_a[24..32]);

    let mut aes_iv = [0u8; 32];
    aes_iv[0..8].copy_from_slice(&sha256_b[0..8]);
    aes_iv[8..24].copy_from_slice(&sha256_a[8..24]);
    aes_iv[24..32].copy_from_slice(&sha256_b[24..32]);

    (aes_key, aes_iv)
}

/// Encrypts a plaintext MTProto 2.0 inner payload (`salt || session_id || msg_id || seq_no || len || body`).
pub fn encrypt_mtproto2_message(auth_key: &[u8; 256], inner_plain: &[u8]) -> Vec<u8> {
    let auth_key_id = compute_auth_key_id(auth_key);
    // MTProto 2.0 requires 12..=1024 bytes of random padding such that total is 16-byte aligned
    let min_pad = 12usize;
    let rem = (inner_plain.len() + min_pad) % 16;
    let pad_len = min_pad + ((16 - rem) % 16);
    let mut padded = Vec::with_capacity(inner_plain.len() + pad_len);
    padded.extend_from_slice(inner_plain);
    let mut pad_bytes = vec![0u8; pad_len];
    fill_random(&mut pad_bytes);
    padded.extend_from_slice(&pad_bytes);

    let msg_key_large = sha256_slices(&[&auth_key[88..120], &padded]);
    let msg_key: [u8; 16] = msg_key_large[8..24].try_into().unwrap();
    let (aes_key, aes_iv) = mtproto2_kdf(auth_key, &msg_key, false);

    aes256_ige_encrypt(&mut padded, &aes_key, &aes_iv);

    let mut out = Vec::with_capacity(8 + 16 + padded.len());
    out.extend_from_slice(&auth_key_id.to_le_bytes());
    out.extend_from_slice(&msg_key);
    out.extend_from_slice(&padded);
    out
}

/// Encrypts as the server does, for the tests of what the client receives.
#[cfg(test)]
pub(crate) fn encrypt_from_server_for_tests(auth_key: &[u8; 256], inner_plain: &[u8]) -> Vec<u8> {
    let mut padded = inner_plain.to_vec();
    padded.resize((inner_plain.len() + 12).next_multiple_of(16), 0);
    let digest = sha256_slices(&[&auth_key[96..128], &padded]);
    let msg_key: [u8; 16] = digest[8..24].try_into().unwrap();
    let (aes_key, aes_iv) = mtproto2_kdf(auth_key, &msg_key, true);
    aes256_ige_encrypt(&mut padded, &aes_key, &aes_iv);
    let mut out = compute_auth_key_id(auth_key).to_le_bytes().to_vec();
    out.extend_from_slice(&msg_key);
    out.extend_from_slice(&padded);
    out
}

/// Decrypts & authenticates a server-to-client MTProto 2.0 encrypted packet.
pub fn decrypt_mtproto2_message(auth_key: &[u8; 256], packet: &[u8]) -> Result<Vec<u8>, String> {
    if packet.len() < 24 + 32 || (packet.len() - 24) % 16 != 0 {
        return Err(format!("invalid encrypted packet length: {}", packet.len()));
    }
    let key_id = i64::from_le_bytes(packet[0..8].try_into().unwrap());
    let expected_key_id = compute_auth_key_id(auth_key);
    if key_id != expected_key_id {
        return Err(format!(
            "auth_key_id mismatch: got {key_id:#x}, expected {expected_key_id:#x}"
        ));
    }
    let msg_key: [u8; 16] = packet[8..24].try_into().unwrap();
    let (aes_key, aes_iv) = mtproto2_kdf(auth_key, &msg_key, true);

    let mut plain = packet[24..].to_vec();
    aes256_ige_decrypt(&mut plain, &aes_key, &aes_iv);

    // Verify msg_key (x = 8 -> auth_key[96..128])
    let check_large = sha256_slices(&[&auth_key[96..128], &plain]);
    if check_large[8..24] != msg_key {
        return Err("MTProto 2.0 msg_key verification failed".to_string());
    }
    Ok(plain)
}

// ============================================================================
// Telegram 2FA Cloud Password (SRP-6a)
// ============================================================================

fn sh(data: &[u8], salt: &[u8]) -> [u8; 32] {
    sha256_slices(&[salt, data, salt])
}

fn ph1(password: &[u8], salt1: &[u8], salt2: &[u8]) -> [u8; 32] {
    let inner = sh(password, salt1);
    sh(&inner, salt2)
}

fn ph2(password: &[u8], salt1: &[u8], salt2: &[u8]) -> [u8; 32] {
    let h1 = ph1(password, salt1, salt2);
    let dk = pbkdf2_hmac_sha512(&h1, salt1, 100_000);
    sh(&dk, salt2)
}

fn pad_256(bytes: &[u8]) -> [u8; 256] {
    let mut out = [0u8; 256];
    let n = bytes.len().min(256);
    out[256 - n..].copy_from_slice(&bytes[bytes.len() - n..]);
    out
}

/// Computes Telegram SRP-6a `(M1, A = g_a)` for `auth.checkPassword`.
pub fn compute_srp_2fa(
    salt1: &[u8],
    salt2: &[u8],
    p_bytes: &[u8],
    g: i32,
    g_b_bytes: &[u8],
    a_bytes: &[u8],
    password: &[u8],
) -> ([u8; 32], [u8; 256]) {
    let p_pad = pad_256(p_bytes);
    let g_b = pad_256(g_b_bytes);
    let a_pad = pad_256(a_bytes);
    let g_pad = pad_256(&(g as u32).to_be_bytes());

    let big_p = BigUint::from_bytes_be(&p_pad);
    let big_g = BigUint::from_u64(g as u64);
    let big_a = BigUint::from_bytes_be(&a_pad);
    let big_g_b = BigUint::from_bytes_be(&g_b);

    // k = H(p | g)
    let k = sha256_slices(&[&p_pad, &g_pad]);
    let big_k = BigUint::from_bytes_be(&k);

    // g_a = g^a mod p
    let g_a_vec = big_g.modpow(&big_a, &big_p).to_bytes_be_padded(256);
    let g_a: [u8; 256] = g_a_vec.try_into().unwrap();

    // u = H(g_a | g_b)
    let u = sha256_slices(&[&g_a, &g_b]);
    let big_u = BigUint::from_bytes_be(&u);

    // x = PH2(password, salt1, salt2)
    let x = ph2(password, salt1, salt2);
    let big_x = BigUint::from_bytes_be(&x);

    // v = g^x mod p
    let big_v = big_g.modpow(&big_x, &big_p);
    let k_v = big_k.mul(&big_v).rem(&big_p);
    let big_t = big_g_b.sub_mod(&k_v, &big_p);

    // s_a = t^(a + u*x) mod p
    let exp = big_a.add(&big_u.mul(&big_x));
    let s_a = big_t.modpow(&exp, &big_p).to_bytes_be_padded(256);
    let k_a = sha256(&s_a);

    // M1 = H((H(p) ^ H(g)) | H(salt1) | H(salt2) | g_a | g_b | k_a)
    let h_p = sha256(&p_pad);
    let h_g = sha256(&g_pad);
    let mut p_xor_g = [0u8; 32];
    for i in 0..32 {
        p_xor_g[i] = h_p[i] ^ h_g[i];
    }
    let h_s1 = sha256(salt1);
    let h_s2 = sha256(salt2);
    let m1 = sha256_slices(&[&p_xor_g, &h_s1, &h_s2, &g_a, &g_b, &k_a]);
    (m1, g_a)
}

// ============================================================================
// Hex & Base64url Helpers
// ============================================================================

pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn hex_decode(hex: &str) -> Result<Vec<u8>, String> {
    let clean: Vec<u8> = hex.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !clean.len().is_multiple_of(2) {
        return Err("odd hex length".to_string());
    }
    let mut out = Vec::with_capacity(clean.len() / 2);
    for pair in clean.chunks_exact(2) {
        let hi = (pair[0] as char)
            .to_digit(16)
            .ok_or_else(|| format!("invalid hex char {}", pair[0] as char))?;
        let lo = (pair[1] as char)
            .to_digit(16)
            .ok_or_else(|| format!("invalid hex char {}", pair[1] as char))?;
        out.push(((hi << 4) | lo) as u8);
    }
    Ok(out)
}

pub fn base64url_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((data.len() * 4).div_ceil(3));
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        }
    }
    out
}

pub fn base64url_decode(input: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for b in input.bytes() {
        if b == b'=' || b.is_ascii_whitespace() {
            continue;
        }
        let val = match b {
            b'A'..=b'Z' => (b - b'A') as u32,
            b'a'..=b'z' => (b - b'a' + 26) as u32,
            b'0'..=b'9' => (b - b'0' + 52) as u32,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return Err(format!("invalid base64 byte: {b}")),
        };
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Ok(out)
}
