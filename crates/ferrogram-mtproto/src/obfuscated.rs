//! Telegram MTProto Obfuscated2 + Intermediate (`0xeeeeeeee`) transport framing and
//! official Telegram DC1..=DC5 WebSocket (`wss://*.web.telegram.org/apiws`) & TCP endpoints.

use crate::crypto::{fill_random, Aes256Ctr};

/// Official Telegram datacenter metadata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DcEndpoint {
    pub dc_id: i32,
    pub label: &'static str,
    pub region: &'static str,
    pub tcp_addr: &'static str,
    pub ws_url: &'static str,
    pub ws_fallback_url: &'static str,
    pub ws_test_url: &'static str,
}

pub const TELEGRAM_DCS: &[DcEndpoint] = &[
    DcEndpoint {
        dc_id: 1,
        label: "DC1 · Pluto",
        region: "Miami, US",
        tcp_addr: "149.154.175.53:443",
        ws_url: "wss://pluto.web.telegram.org/apiws",
        ws_fallback_url: "wss://kws1.web.telegram.org/apiws",
        ws_test_url: "wss://pluto.web.telegram.org/apiws_test",
    },
    DcEndpoint {
        dc_id: 2,
        label: "DC2 · Venus",
        region: "Amsterdam, NL",
        tcp_addr: "149.154.167.51:443",
        ws_url: "wss://venus.web.telegram.org/apiws",
        ws_fallback_url: "wss://kws2.web.telegram.org/apiws",
        ws_test_url: "wss://venus.web.telegram.org/apiws_test",
    },
    DcEndpoint {
        dc_id: 3,
        label: "DC3 · Aurora",
        region: "Miami, US",
        tcp_addr: "149.154.175.100:443",
        ws_url: "wss://aurora.web.telegram.org/apiws",
        ws_fallback_url: "wss://kws3.web.telegram.org/apiws",
        ws_test_url: "wss://aurora.web.telegram.org/apiws_test",
    },
    DcEndpoint {
        dc_id: 4,
        label: "DC4 · Vesta",
        region: "Amsterdam, NL",
        tcp_addr: "149.154.167.91:443",
        ws_url: "wss://vesta.web.telegram.org/apiws",
        ws_fallback_url: "wss://kws4.web.telegram.org/apiws",
        ws_test_url: "wss://vesta.web.telegram.org/apiws_test",
    },
    DcEndpoint {
        dc_id: 5,
        label: "DC5 · Flora",
        region: "Singapore, SG",
        tcp_addr: "91.108.56.130:443",
        ws_url: "wss://flora.web.telegram.org/apiws",
        ws_fallback_url: "wss://kws5.web.telegram.org/apiws",
        ws_test_url: "wss://flora.web.telegram.org/apiws_test",
    },
];

pub fn dc_endpoint(dc_id: i32) -> &'static DcEndpoint {
    TELEGRAM_DCS
        .iter()
        .find(|dc| dc.dc_id == dc_id)
        .unwrap_or(&TELEGRAM_DCS[1]) // Default DC2 (Venus, Europe)
}

/// Stateful MTProto Obfuscated2 + Intermediate (`0xeeeeeeee`) transport cipher.
///
/// Works identically over browser WebSockets (`wss://*.web.telegram.org/apiws`, subprotocol
/// `"binary"`, 1 MTProto packet per WebSocket binary frame) and native TCP port 443!
pub struct ObfuscatedTransport {
    encryptor: Aes256Ctr,
    decryptor: Aes256Ctr,
    rx_buf: Vec<u8>,
}

impl ObfuscatedTransport {
    /// Generates a new Obfuscated2 handshake for `dc_id` and returns `(transport, init_64_bytes)`.
    pub fn new(dc_id: i32) -> (Self, [u8; 64]) {
        let mut init = [0u8; 64];
        loop {
            fill_random(&mut init);
            let first = u32::from_le_bytes(init[0..4].try_into().unwrap());
            let second = u32::from_le_bytes(init[4..8].try_into().unwrap());
            let forbidden = init[0] == 0xef
                || first == 0x4441_4548 // "HEAD"
                || first == 0x5453_4f50 // "POST"
                || first == 0x2054_4547 // "GET "
                || first == 0x4954_504f // "OPTI"
                || first == 0x0201_0316 // TLS ClientHello
                || first == 0xeeee_eeee
                || first == 0xdddd_dddd
                || second == 0x0000_0000;
            if !forbidden {
                break;
            }
        }

        // Intermediate protocol tag (0xeeeeeeee) at bytes 56..60 + DC ID (i16 LE) at bytes 60..62
        init[56..60].copy_from_slice(&[0xee, 0xee, 0xee, 0xee]);
        let dc_le = (dc_id as i16).to_le_bytes();
        init[60] = dc_le[0];
        init[61] = dc_le[1];

        let enc_key: [u8; 32] = init[8..40].try_into().unwrap();
        let enc_iv: [u8; 16] = init[40..56].try_into().unwrap();

        let mut rev = init;
        rev.reverse();
        let dec_key: [u8; 32] = rev[8..40].try_into().unwrap();
        let dec_iv: [u8; 16] = rev[40..56].try_into().unwrap();

        let mut encryptor = Aes256Ctr::new(&enc_key, &enc_iv);
        let decryptor = Aes256Ctr::new(&dec_key, &dec_iv);

        // Encrypt the full 64-byte header to advance encryptor CTR by 64 bytes,
        // and replace bytes 56..64 in the cleartext init packet with their ciphertext!
        let mut encrypted = init;
        encryptor.apply(&mut encrypted);
        init[56..64].copy_from_slice(&encrypted[56..64]);

        (
            Self {
                encryptor,
                decryptor,
                rx_buf: Vec::with_capacity(4096),
            },
            init,
        )
    }

    /// Encodes a single MTProto packet using Intermediate framing (`u32 LE len || payload`)
    /// encrypted with the stateful AES-256-CTR cipher.
    pub fn encode_packet(&mut self, payload: &[u8]) -> Vec<u8> {
        let mut frame = Vec::with_capacity(4 + payload.len());
        frame.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        frame.extend_from_slice(payload);
        self.encryptor.apply(&mut frame);
        frame
    }

    /// Feeds incoming raw bytes (from a WebSocket binary frame or TCP read) and returns
    /// zero or more complete decrypted MTProto payloads (or a negative transport error code like -404).
    pub fn feed_bytes(&mut self, raw: &[u8]) -> Vec<Result<Vec<u8>, i32>> {
        let mut dec = raw.to_vec();
        self.decryptor.apply(&mut dec);
        self.rx_buf.extend_from_slice(&dec);

        let mut packets = Vec::new();
        while self.rx_buf.len() >= 4 {
            let len_raw = u32::from_le_bytes(self.rx_buf[0..4].try_into().unwrap());
            // Quick-ack bit (top bit) cleared
            let len = (len_raw & 0x7fff_ffff) as usize;
            if len == 4 && self.rx_buf.len() >= 8 {
                let err_code = i32::from_le_bytes(self.rx_buf[4..8].try_into().unwrap());
                self.rx_buf.drain(..8);
                packets.push(Err(err_code));
                continue;
            }
            if self.rx_buf.len() < 4 + len {
                break;
            }
            let payload = self.rx_buf[4..4 + len].to_vec();
            self.rx_buf.drain(..4 + len);
            packets.push(Ok(payload));
        }
        packets
    }
}
