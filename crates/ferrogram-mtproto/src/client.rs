//! Sans-IO Telegram MTProto 2.0 client state machine & persistent session model.
//!
//! Drives the complete MTProto 2.0 lifecycle cleanly over any byte transport (browser WebSocket
//! `wss://*.web.telegram.org/apiws` or desktop TCP `*:443`):
//! - Obfuscated2 + Intermediate (`0xeeeeeeee`) framing
//! - 3-step Diffie-Hellman Authorization Key exchange (`req_pq_multi` -> `req_DH_params` -> `set_client_DH_params` -> `dh_gen_ok`)
//! - `invokeWithLayer(222, initConnection(...))`
//! - MTProto 2.0 encrypted RPC calls, `msgs_ack`, `bad_server_salt` & clock-skew auto-retry
//! - Real-time incoming `Updates` extraction & DC migration detection

use crate::crypto::{
    aes256_ige_decrypt, aes256_ige_encrypt, base64url_decode, base64url_encode,
    calc_new_nonce_hash, compute_auth_key_id, decrypt_mtproto2_message, encrypt_mtproto2_message,
    factorize_pq, fill_random, random_array, random_i64, rsa_pad_encrypt,
    server_rsa_key_for_fingerprint, sha1, sha1_slices, sha256, BigUint,
};
use crate::obfuscated::ObfuscatedTransport;
use crate::tl::{
    encode_client_dh_inner_data, encode_invoke_with_layer_init, encode_msgs_ack,
    encode_ping_delay_disconnect, encode_pq_inner_data, encode_pq_inner_data_dc,
    encode_req_dh_params, encode_req_pq_multi, encode_set_client_dh_params, TlReader, TlValue,
    CTOR_RPC_ERROR,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::{SystemTime, UNIX_EPOCH};

/// Per-DC persisted MTProto 2.0 authorization state.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DcAuthState {
    pub dc_id: i32,
    /// Base64url-encoded 256-byte MTProto authorization key.
    pub auth_key_b64: String,
    pub server_salt: i64,
    pub time_offset: i32,
}

/// Serializable real Telegram session persisted to `localStorage` (web) or disk (desktop).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MtProtoSession {
    pub api_id: i32,
    pub api_hash: String,
    pub active_dc: i32,
    pub authorized: bool,
    pub user_id: Option<i64>,
    pub user_name: Option<String>,
    pub user_handle: Option<String>,
    pub user_phone: Option<String>,
    pub dcs: BTreeMap<i32, DcAuthState>,
}

impl MtProtoSession {
    pub fn new(api_id: i32, api_hash: impl Into<String>) -> Self {
        Self {
            api_id,
            api_hash: api_hash.into(),
            active_dc: 2, // DC2 (Venus, Europe) default
            authorized: false,
            user_id: None,
            user_name: None,
            user_handle: None,
            user_phone: None,
            dcs: BTreeMap::new(),
        }
    }

    pub fn auth_key_for(&self, dc_id: i32) -> Option<([u8; 256], i64, i32)> {
        let entry = self.dcs.get(&dc_id)?;
        let raw = base64url_decode(&entry.auth_key_b64).ok()?;
        if raw.len() != 256 {
            return None;
        }
        let mut key = [0u8; 256];
        key.copy_from_slice(&raw);
        Some((key, entry.server_salt, entry.time_offset))
    }

    pub fn set_dc_auth(&mut self, dc_id: i32, auth_key: &[u8; 256], salt: i64, time_offset: i32) {
        self.dcs.insert(
            dc_id,
            DcAuthState {
                dc_id,
                auth_key_b64: base64url_encode(auth_key),
                server_salt: salt,
                time_offset,
            },
        );
    }
}

/// RPC error returned by Telegram's MTProto server (`rpc_error#2144ca19`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RpcError {
    pub code: i32,
    pub message: String,
}

impl RpcError {
    /// Extracts the target DC ID from `PHONE_MIGRATE_X`, `USER_MIGRATE_X`, `NETWORK_MIGRATE_X`,
    /// `MIGRATE_X`, or `FILE_MIGRATE_X`.
    pub fn migrate_dc(&self) -> Option<i32> {
        for prefix in [
            "PHONE_MIGRATE_",
            "USER_MIGRATE_",
            "NETWORK_MIGRATE_",
            "FILE_MIGRATE_",
            "MIGRATE_",
        ] {
            if let Some(rest) = self.message.strip_prefix(prefix) {
                if let Ok(dc) = rest.trim().parse::<i32>() {
                    if (1..=5).contains(&dc) {
                        return Some(dc);
                    }
                }
            }
        }
        None
    }

    pub fn is_session_password_needed(&self) -> bool {
        self.message == "SESSION_PASSWORD_NEEDED"
    }

    pub fn is_auth_key_unregistered(&self) -> bool {
        self.code == 401
            && (self.message == "AUTH_KEY_UNREGISTERED"
                || self.message == "SESSION_REVOKED"
                || self.message == "SESSION_EXPIRED"
                || self.message == "USER_DEACTIVATED")
    }
}

/// High-level events produced by [`MtProtoClient::on_transport_bytes`].
#[derive(Clone, Debug)]
pub enum MtProtoEvent {
    /// DH Authorization Key handshake completed for `dc_id`! Ready to send encrypted RPCs.
    Ready {
        dc_id: i32,
        auth_key: [u8; 256],
        server_salt: i64,
        time_offset: i32,
    },
    /// Encrypted RPC response matching `req_id`.
    RpcResult {
        req_id: u64,
        result: Result<TlValue, RpcError>,
    },
    /// The server started a new session: updates from before it may have been lost, so the client
    /// asks for the difference.
    SessionCreated,
    /// Unsolicited server update (`updates`, `updateShort`, `updateShortMessage`, `updateLoginToken`, etc.).
    Update(TlValue),
    /// Transport or protocol error (caller should display or reconnect).
    Error(String),
}

/// Internal DH handshake phase.
enum HandshakePhase {
    Idle,
    SentReqPq {
        nonce: [u8; 16],
    },
    SentReqDh {
        nonce: [u8; 16],
        server_nonce: [u8; 16],
        new_nonce: [u8; 32],
    },
    SentSetClientDh {
        nonce: [u8; 16],
        server_nonce: [u8; 16],
        new_nonce: [u8; 32],
        auth_key: [u8; 256],
        time_offset: i32,
    },
    Ready,
}

struct PendingRpc {
    req_id: u64,
    raw_query: Vec<u8>,
    needs_init_wrap: bool,
}

/// Pure Sans-IO MTProto 2.0 connection engine for a single Telegram DC.
pub struct MtProtoClient {
    pub dc_id: i32,
    pub api_id: i32,
    pub device_model: String,
    pub system_version: String,
    pub app_version: String,
    transport: ObfuscatedTransport,
    phase: HandshakePhase,
    auth_key: Option<[u8; 256]>,
    server_salt: i64,
    time_offset: i32,
    session_id: i64,
    seq_no: i32,
    last_msg_id: i64,
    connection_initialized: bool,
    next_req_id: u64,
    pending: HashMap<i64, PendingRpc>,
    pending_acks: Vec<i64>,
    outbound: Vec<Vec<u8>>,
    use_pq_inner_dc: bool,
    /// The ids of the last messages from the server, to drop repeated ones.
    received: BTreeSet<i64>,
}

impl MtProtoClient {
    /// Creates a new Sans-IO MTProto 2.0 client for `dc_id`.
    /// If `existing_auth` is `Some((auth_key, salt, time_offset))`, skips DH handshake and goes
    /// straight to encrypted `Ready` state after sending the 64-byte Obfuscated2 header.
    pub fn new(
        dc_id: i32,
        api_id: i32,
        device_model: impl Into<String>,
        system_version: impl Into<String>,
        app_version: impl Into<String>,
        existing_auth: Option<([u8; 256], i64, i32)>,
    ) -> Self {
        let (transport, init_64) = ObfuscatedTransport::new(dc_id);
        let mut outbound = vec![init_64.to_vec()];

        let (phase, auth_key, server_salt, time_offset) = match existing_auth {
            Some((key, salt, offset)) => (HandshakePhase::Ready, Some(key), salt, offset),
            None => (HandshakePhase::Idle, None, 0, 0),
        };

        let mut client = Self {
            dc_id,
            api_id,
            device_model: device_model.into(),
            system_version: system_version.into(),
            app_version: app_version.into(),
            transport,
            phase,
            auth_key,
            server_salt,
            time_offset,
            session_id: random_i64(),
            seq_no: 0,
            last_msg_id: 0,
            connection_initialized: false,
            next_req_id: 1,
            pending: HashMap::new(),
            pending_acks: Vec::new(),
            outbound: Vec::new(),
            use_pq_inner_dc: true,
            received: BTreeSet::new(),
        };
        client.outbound.append(&mut outbound);
        if matches!(client.phase, HandshakePhase::Idle) {
            client.start_dh_handshake();
        }
        client
    }

    pub fn is_ready(&self) -> bool {
        matches!(self.phase, HandshakePhase::Ready)
    }

    pub fn auth_key(&self) -> Option<[u8; 256]> {
        self.auth_key
    }

    pub fn server_salt(&self) -> i64 {
        self.server_salt
    }

    pub fn time_offset(&self) -> i32 {
        self.time_offset
    }

    /// Forgets a query, so a late answer to it is dropped.
    pub fn cancel_rpc(&mut self, req_id: u64) {
        self.pending.retain(|_, pending| pending.req_id != req_id);
    }

    /// Updates `api_id` on an existing client and ensures `invokeWithLayer(initConnection(...))`
    /// is sent on the next RPC call if the API ID changed.
    pub fn set_api_id(&mut self, api_id: i32) {
        if self.api_id != api_id {
            self.api_id = api_id;
            self.connection_initialized = false;
        }
    }

    /// Returns Telegram server time in Unix seconds using the negotiated `time_offset`.
    pub fn server_unix_secs(&self) -> i64 {
        let local_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(1_767_139_200);
        local_secs + (self.time_offset as i64)
    }

    /// Drains all encrypted transport frames ready to be sent over WebSocket or TCP.
    pub fn drain_outbound(&mut self) -> Vec<Vec<u8>> {
        if !self.pending_acks.is_empty() && self.is_ready() {
            let ids = std::mem::take(&mut self.pending_acks);
            let ack = encode_msgs_ack(&ids);
            self.enqueue_encrypted(&ack, false);
        }
        std::mem::take(&mut self.outbound)
    }

    /// Queues a `ping_delay_disconnect` keepalive packet.
    pub fn send_ping(&mut self) {
        if !self.is_ready() {
            return;
        }
        let body = encode_ping_delay_disconnect(random_i64(), 75);
        self.enqueue_encrypted(&body, false);
    }

    /// Sends an encrypted Layer 222 RPC query and returns its local `req_id` handle.
    pub fn invoke_rpc(&mut self, query: Vec<u8>) -> Result<u64, String> {
        if !self.is_ready() {
            return Err("MTProto connection is not ready yet".to_string());
        }
        let req_id = self.next_req_id;
        self.next_req_id += 1;

        let needs_init_wrap = !self.connection_initialized;
        let wire_query = if needs_init_wrap && self.api_id > 0 {
            self.connection_initialized = true;
            encode_invoke_with_layer_init(
                self.api_id,
                &self.device_model,
                &self.system_version,
                &self.app_version,
                &query,
            )
        } else {
            query.clone()
        };

        let msg_id = self.enqueue_encrypted(&wire_query, true);
        self.pending.insert(
            msg_id,
            PendingRpc {
                req_id,
                raw_query: query,
                needs_init_wrap,
            },
        );
        Ok(req_id)
    }

    /// Feeds incoming raw bytes from WebSocket/TCP and returns decoded events.
    pub fn on_transport_bytes(&mut self, raw: &[u8]) -> Vec<MtProtoEvent> {
        let mut events = Vec::new();
        for pkt in self.transport.feed_bytes(raw) {
            match pkt {
                Err(code) => {
                    if code == -404 {
                        // Auth key invalid/unknown on this DC: restart DH handshake cleanly.
                        // Any in-flight pending RPCs will be re-enqueued once `dh_gen_ok` arrives.
                        self.auth_key = None;
                        self.connection_initialized = false;
                        self.seq_no = 0;
                        self.session_id = random_i64();
                        self.start_dh_handshake();
                    } else {
                        events.push(MtProtoEvent::Error(format!(
                            "MTProto transport error code {code}"
                        )));
                    }
                }
                Ok(payload) => {
                    self.handle_mtproto_packet(&payload, &mut events);
                }
            }
        }
        events
    }

    // ------------------------------------------------------------------------
    // Internal DH Handshake & Packet Framing
    // ------------------------------------------------------------------------

    fn next_msg_id(&mut self) -> i64 {
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(1_767_139_200_000)
            + (self.time_offset as i64) * 1000;
        let secs = now_ms / 1000;
        let frac = ((now_ms % 1000) << 32) / 1000;
        let mut id = ((secs << 32) | frac) & !3;
        if id <= self.last_msg_id {
            id = self.last_msg_id + 4;
        }
        self.last_msg_id = id;
        id
    }

    fn enqueue_unencrypted(&mut self, body: &[u8]) {
        let msg_id = self.next_msg_id();
        let mut pkt = Vec::with_capacity(20 + body.len());
        pkt.extend_from_slice(&0i64.to_le_bytes()); // auth_key_id = 0
        pkt.extend_from_slice(&msg_id.to_le_bytes());
        pkt.extend_from_slice(&(body.len() as i32).to_le_bytes());
        pkt.extend_from_slice(body);
        let frame = self.transport.encode_packet(&pkt);
        self.outbound.push(frame);
    }

    fn enqueue_encrypted(&mut self, body: &[u8], content_related: bool) -> i64 {
        let auth_key = self.auth_key.expect("enqueue_encrypted requires auth_key");
        let msg_id = self.next_msg_id();
        let seq_no = if content_related {
            let s = self.seq_no * 2 + 1;
            self.seq_no += 1;
            s
        } else {
            self.seq_no * 2
        };

        let mut inner = Vec::with_capacity(32 + body.len());
        inner.extend_from_slice(&self.server_salt.to_le_bytes());
        inner.extend_from_slice(&self.session_id.to_le_bytes());
        inner.extend_from_slice(&msg_id.to_le_bytes());
        inner.extend_from_slice(&seq_no.to_le_bytes());
        inner.extend_from_slice(&(body.len() as i32).to_le_bytes());
        inner.extend_from_slice(body);

        let encrypted = encrypt_mtproto2_message(&auth_key, &inner);
        let frame = self.transport.encode_packet(&encrypted);
        self.outbound.push(frame);
        msg_id
    }

    fn start_dh_handshake(&mut self) {
        let nonce: [u8; 16] = random_array();
        let req = encode_req_pq_multi(&nonce);
        self.phase = HandshakePhase::SentReqPq { nonce };
        self.enqueue_unencrypted(&req);
    }

    fn handle_mtproto_packet(&mut self, payload: &[u8], events: &mut Vec<MtProtoEvent>) {
        if payload.len() < 20 {
            events.push(MtProtoEvent::Error(format!(
                "short MTProto packet ({} bytes)",
                payload.len()
            )));
            return;
        }
        let key_id = i64::from_le_bytes(payload[0..8].try_into().unwrap());
        if key_id == 0 {
            // Unencrypted handshake response
            let _server_msg_id = i64::from_le_bytes(payload[8..16].try_into().unwrap());
            let body_len = u32::from_le_bytes(payload[16..20].try_into().unwrap()) as usize;
            if payload.len() < 20 + body_len {
                events.push(MtProtoEvent::Error("truncated unencrypted packet".to_string()));
                return;
            }
            let body = &payload[20..20 + body_len];
            if let Err(err) = self.handle_handshake_body(body, events) {
                events.push(MtProtoEvent::Error(format!("DH handshake error: {err}")));
            }
            return;
        }

        let Some(auth_key) = self.auth_key else {
            events.push(MtProtoEvent::Error(
                "received encrypted packet before auth_key established".to_string(),
            ));
            return;
        };
        let plain = match decrypt_mtproto2_message(&auth_key, payload) {
            Ok(p) => p,
            Err(e) => {
                events.push(MtProtoEvent::Error(e));
                return;
            }
        };
        if plain.len() < 32 {
            events.push(MtProtoEvent::Error("truncated decrypted inner payload".to_string()));
            return;
        }
        let _salt = i64::from_le_bytes(plain[0..8].try_into().unwrap());
        let session_id = i64::from_le_bytes(plain[8..16].try_into().unwrap());
        let msg_id = i64::from_le_bytes(plain[16..24].try_into().unwrap());
        let seq_no = i32::from_le_bytes(plain[24..28].try_into().unwrap());
        let body_len = u32::from_le_bytes(plain[28..32].try_into().unwrap()) as usize;
        if plain.len() < 32 + body_len {
            events.push(MtProtoEvent::Error("decrypted message length mismatch".to_string()));
            return;
        }
        // A message of another session, or one that was received before, is not handled.
        if session_id != self.session_id {
            return;
        }
        if (seq_no & 1) != 0 {
            self.pending_acks.push(msg_id);
        }
        if !self.received.insert(msg_id) {
            return;
        }
        if self.received.len() > 2000 {
            let half = self.received.iter().copied().nth(1000).unwrap_or_default();
            self.received = self.received.split_off(&half);
        }

        let mut reader = TlReader::new(&plain[32..32 + body_len]);
        match reader.read_boxed() {
            Ok(val) => self.dispatch_server_value(msg_id, val, events),
            Err(e) => events.push(MtProtoEvent::Error(format!("TL decode error: {e}"))),
        }
    }

    fn handle_handshake_body(
        &mut self,
        body: &[u8],
        events: &mut Vec<MtProtoEvent>,
    ) -> Result<(), String> {
        let mut reader = TlReader::new(body);
        let val = reader.read_boxed()?;
        let obj = val
            .as_obj()
            .ok_or_else(|| "expected TL object in handshake".to_string())?;

        match std::mem::replace(&mut self.phase, HandshakePhase::Idle) {
            HandshakePhase::SentReqPq { nonce } => {
                if obj.name != "resPQ" {
                    return Err(format!("expected resPQ, got {}", obj.name));
                }
                let got_nonce = obj.int128("nonce").ok_or("missing resPQ.nonce")?;
                if got_nonce != nonce {
                    return Err("resPQ nonce mismatch".to_string());
                }
                let server_nonce = obj
                    .int128("server_nonce")
                    .ok_or("missing resPQ.server_nonce")?;
                let pq_bytes = obj.bytes("pq").ok_or("missing resPQ.pq")?;
                if pq_bytes.len() > 8 {
                    return Err(format!("invalid pq length {}", pq_bytes.len()));
                }
                let mut pq_u64 = 0u64;
                for &b in pq_bytes {
                    pq_u64 = (pq_u64 << 8) | (b as u64);
                }
                let (p_val, q_val) = factorize_pq(pq_u64);
                let p_raw = (p_val as u32).to_be_bytes();
                let q_raw = (q_val as u32).to_be_bytes();
                let p_start = p_raw.iter().position(|&b| b != 0).unwrap_or(p_raw.len() - 1);
                let q_start = q_raw.iter().position(|&b| b != 0).unwrap_or(q_raw.len() - 1);
                let p_bytes = &p_raw[p_start..];
                let q_bytes = &q_raw[q_start..];

                let fingerprints: Vec<i64> = obj
                    .vec("server_public_key_fingerprints")
                    .iter()
                    .filter_map(TlValue::as_long)
                    .collect();
                let key = fingerprints
                    .iter()
                    .find_map(|&fp| server_rsa_key_for_fingerprint(fp))
                    .ok_or_else(|| format!("unknown server RSA fingerprints: {fingerprints:?}"))?;

                let new_nonce: [u8; 32] = random_array();
                let rsa_rand: [u8; 224] = random_array();

                let inner = if self.use_pq_inner_dc {
                    encode_pq_inner_data_dc(
                        pq_bytes,
                        &p_bytes,
                        &q_bytes,
                        &nonce,
                        &server_nonce,
                        &new_nonce,
                        self.dc_id,
                    )
                } else {
                    encode_pq_inner_data(
                        pq_bytes,
                        &p_bytes,
                        &q_bytes,
                        &nonce,
                        &server_nonce,
                        &new_nonce,
                    )
                };

                let encrypted_data = rsa_pad_encrypt(&inner, &key, &rsa_rand);
                let req = encode_req_dh_params(
                    &nonce,
                    &server_nonce,
                    &p_bytes,
                    &q_bytes,
                    key.fingerprint,
                    &encrypted_data,
                );
                self.phase = HandshakePhase::SentReqDh {
                    nonce,
                    server_nonce,
                    new_nonce,
                };
                self.enqueue_unencrypted(&req);
                Ok(())
            }
            HandshakePhase::SentReqDh {
                nonce,
                server_nonce,
                new_nonce,
            } => {
                if obj.name != "server_DH_params_ok" {
                    return Err(format!("expected server_DH_params_ok, got {}", obj.name));
                }
                let enc_answer = obj
                    .bytes("encrypted_answer")
                    .ok_or("missing encrypted_answer")?;
                let (tmp_aes_key, tmp_aes_iv) = dh_tmp_aes_key_iv(&new_nonce, &server_nonce);
                if enc_answer.len() < 32 || !enc_answer.len().is_multiple_of(16) {
                    return Err("invalid encrypted_answer length".to_string());
                }
                let mut answer_with_hash = enc_answer.to_vec();
                aes256_ige_decrypt(&mut answer_with_hash, &tmp_aes_key, &tmp_aes_iv);

                let expected_hash = &answer_with_hash[0..20];
                let inner_bytes = &answer_with_hash[20..];
                let mut inner_reader = TlReader::new(inner_bytes);
                let dh_inner_val = inner_reader.read_boxed()?;
                let consumed = inner_bytes.len() - inner_reader.remaining();
                let actual_hash = sha1(&inner_bytes[..consumed]);
                if actual_hash != expected_hash {
                    return Err("server_DH_inner_data SHA-1 mismatch".to_string());
                }
                let dh_inner = dh_inner_val
                    .as_obj()
                    .ok_or("expected server_DH_inner_data object")?;
                let g = dh_inner.int("g").ok_or("missing g")?;
                let dh_prime = dh_inner.bytes("dh_prime").ok_or("missing dh_prime")?;
                let g_a_bytes = dh_inner.bytes("g_a").ok_or("missing g_a")?;
                let server_time = dh_inner.int("server_time").ok_or("missing server_time")?;

                let local_now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs() as i32)
                    .unwrap_or(server_time);
                let time_offset = server_time.wrapping_sub(local_now);

                let big_p = BigUint::from_bytes_be(dh_prime);
                let big_g = BigUint::from_u64(g as u64);
                let big_g_a = BigUint::from_bytes_be(g_a_bytes);
                check_dh_parameters(g, dh_prime, g_a_bytes)?;

                let mut b_bytes = [0u8; 256];
                fill_random(&mut b_bytes);
                let big_b = BigUint::from_bytes_be(&b_bytes);

                // g_b = g^b mod p, auth_key = g_a^b mod p
                let g_b = big_g.modpow(&big_b, &big_p).to_bytes_be();
                let gab = big_g_a.modpow(&big_b, &big_p).to_bytes_be_padded(256);
                let auth_key: [u8; 256] = gab.try_into().unwrap();

                let client_inner = encode_client_dh_inner_data(&nonce, &server_nonce, 0, &g_b);
                let mut data_with_hash = Vec::with_capacity(20 + client_inner.len() + 16);
                data_with_hash.extend_from_slice(&sha1(&client_inner));
                data_with_hash.extend_from_slice(&client_inner);
                let pad = (16 - (data_with_hash.len() % 16)) % 16;
                let mut pad_bytes = vec![0u8; pad];
                fill_random(&mut pad_bytes);
                data_with_hash.extend_from_slice(&pad_bytes);

                aes256_ige_encrypt(&mut data_with_hash, &tmp_aes_key, &tmp_aes_iv);
                let req = encode_set_client_dh_params(&nonce, &server_nonce, &data_with_hash);
                self.phase = HandshakePhase::SentSetClientDh {
                    nonce,
                    server_nonce,
                    new_nonce,
                    auth_key,
                    time_offset,
                };
                self.enqueue_unencrypted(&req);
                Ok(())
            }
            HandshakePhase::SentSetClientDh {
                nonce,
                server_nonce,
                new_nonce,
                auth_key,
                time_offset,
            } => {
                if obj.name != "dh_gen_ok" {
                    return Err(format!("DH auth key failed: {}", obj.name));
                }
                let got_nonce = obj.int128("nonce").ok_or("missing dh_gen_ok.nonce")?;
                let got_sn = obj
                    .int128("server_nonce")
                    .ok_or("missing dh_gen_ok.server_nonce")?;
                let got_hash = obj
                    .int128("new_nonce_hash1")
                    .ok_or("missing new_nonce_hash1")?;
                if got_nonce != nonce || got_sn != server_nonce {
                    return Err("dh_gen_ok nonce mismatch".to_string());
                }
                let expected = calc_new_nonce_hash(&auth_key, &new_nonce, 1);
                if got_hash != expected {
                    return Err("dh_gen_ok new_nonce_hash1 mismatch".to_string());
                }

                let mut salt_bytes = [0u8; 8];
                for i in 0..8 {
                    salt_bytes[i] = new_nonce[i] ^ server_nonce[i];
                }
                let server_salt = i64::from_le_bytes(salt_bytes);

                self.auth_key = Some(auth_key);
                self.server_salt = server_salt;
                self.time_offset = time_offset;
                self.phase = HandshakePhase::Ready;
                let _ = compute_auth_key_id(&auth_key);

                events.push(MtProtoEvent::Ready {
                    dc_id: self.dc_id,
                    auth_key,
                    server_salt,
                    time_offset,
                });

                // If a stale persisted auth key triggered a -404 re-handshake while RPCs were
                // in flight, re-enqueue those RPCs seamlessly under the fresh authorization key.
                if !self.pending.is_empty() {
                    let retry_list: Vec<PendingRpc> =
                        self.pending.drain().map(|(_, p)| p).collect();
                    for mut p in retry_list {
                        let wrap = !self.connection_initialized && self.api_id > 0;
                        p.needs_init_wrap = wrap;
                        let wire_query = if wrap {
                            self.connection_initialized = true;
                            encode_invoke_with_layer_init(
                                self.api_id,
                                &self.device_model,
                                &self.system_version,
                                &self.app_version,
                                &p.raw_query,
                            )
                        } else {
                            p.raw_query.clone()
                        };
                        let new_msg_id = self.enqueue_encrypted(&wire_query, true);
                        self.pending.insert(new_msg_id, p);
                    }
                }
                Ok(())
            }
            _ => Err("unexpected handshake message".to_string()),
        }
    }

    fn dispatch_server_value(
        &mut self,
        server_msg_id: i64,
        val: TlValue,
        events: &mut Vec<MtProtoEvent>,
    ) {
        match val {
            TlValue::Container(msgs) => {
                for m in msgs {
                    if (m.seq_no & 1) != 0 {
                        self.pending_acks.push(m.msg_id);
                    }
                    self.dispatch_server_value(m.msg_id, m.body, events);
                }
            }
            TlValue::RpcResult { req_msg_id, body } => {
                let Some(pending) = self.pending.remove(&req_msg_id) else {
                    return;
                };
                if let TlValue::Object(ref obj) = *body {
                    if obj.id == CTOR_RPC_ERROR || obj.name == "rpc_error" {
                        let code = obj.int("error_code").unwrap_or(500);
                        let message = obj
                            .str("error_message")
                            .unwrap_or("RPC_ERROR")
                            .to_string();
                        events.push(MtProtoEvent::RpcResult {
                            req_id: pending.req_id,
                            result: Err(RpcError { code, message }),
                        });
                        return;
                    }
                }
                events.push(MtProtoEvent::RpcResult {
                    req_id: pending.req_id,
                    result: Ok(*body),
                });
            }
            TlValue::Object(obj) => match obj.name {
                "bad_server_salt" => {
                    if let Some(new_salt) = obj.long("new_server_salt") {
                        self.server_salt = new_salt;
                    }
                    if let Some(bad_id) = obj.long("bad_msg_id") {
                        self.resend_pending(bad_id);
                    }
                }
                "bad_msg_notification" => {
                    let err_code = obj.int("error_code").unwrap_or(0);
                    if err_code == 16 || err_code == 17 {
                        let server_secs = server_msg_id >> 32;
                        let local_secs = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|d| d.as_secs() as i64)
                            .unwrap_or(server_secs);
                        self.time_offset = (server_secs - local_secs) as i32;
                        self.last_msg_id = 0;
                    } else if err_code == 32 || err_code == 33 {
                        self.session_id = random_i64();
                        self.seq_no = 0;
                        self.connection_initialized = false;
                    }
                    if let Some(bad_id) = obj.long("bad_msg_id") {
                        self.resend_pending(bad_id);
                    }
                }
                "new_session_created" => {
                    if let Some(salt) = obj.long("server_salt") {
                        self.server_salt = salt;
                    }
                    events.push(MtProtoEvent::SessionCreated);
                }
                "msgs_ack" | "pong" | "msg_detailed_info" | "msg_new_detailed_info" => {}
                _ => {
                    // Forward Telegram Updates (`updates`, `updateShort`, `updateShortMessage`, etc.)
                    events.push(MtProtoEvent::Update(TlValue::Object(obj)));
                }
            },
            other => {
                events.push(MtProtoEvent::Update(other));
            }
        }
    }

    fn resend_pending(&mut self, bad_msg_id: i64) {
        if let Some(p) = self.pending.remove(&bad_msg_id) {
            let wire_query = if p.needs_init_wrap && self.api_id > 0 {
                encode_invoke_with_layer_init(
                    self.api_id,
                    &self.device_model,
                    &self.system_version,
                    &self.app_version,
                    &p.raw_query,
                )
            } else {
                p.raw_query.clone()
            };
            let new_msg_id = self.enqueue_encrypted(&wire_query, true);
            self.pending.insert(new_msg_id, p);
        }
    }
}

/// The SHA-256 of the prime the servers use for the key exchange.
const DH_PRIME_SHA256: [u8; 32] = [
    0x02, 0xf8, 0x5e, 0x76, 0x87, 0xfc, 0x6f, 0x33, 0xba, 0x67, 0x82, 0x26, 0xa9, 0x63, 0xb3, 0xc8, 0xa1, 0x91, 0xb4,
    0x7c, 0x89, 0x0c, 0xf3, 0x0d, 0xeb, 0xe1, 0x7c, 0x1d, 0x62, 0x3b, 0x5a, 0xf1,
];

/// Whether a prime is the one the servers use, for the key exchange and for passwords.
pub fn is_known_prime(prime: &[u8]) -> bool {
    prime.len() == 256 && sha256(prime) == DH_PRIME_SHA256
}

/// Refuses a key exchange whose numbers would weaken the key: the prime has to be the known one,
/// and the public number of the server has to lie well inside of the group.
pub(crate) fn check_dh_parameters(g: i32, prime: &[u8], g_a: &[u8]) -> Result<(), String> {
    if !is_known_prime(prime) {
        return Err("the key exchange uses an unknown prime".to_string());
    }
    if !(2..=7).contains(&g) {
        return Err(format!("the key exchange uses the generator {g}"));
    }
    // 2^1984 <= g_a <= prime - 2^1984, which 64 leading bits decide.
    let lead = |bytes: &[u8]| u64::from_be_bytes(bytes[..8].try_into().unwrap_or_default());
    if g_a.len() != 256 || lead(g_a) == 0 || lead(g_a) >= lead(prime) {
        return Err("the public number of the server is out of range".to_string());
    }
    Ok(())
}

/// Computes `tmp_aes_key` and `tmp_aes_iv` for Step 2/3 of MTProto DH handshake.
pub fn dh_tmp_aes_key_iv(new_nonce: &[u8; 32], server_nonce: &[u8; 16]) -> ([u8; 32], [u8; 32]) {
    let h1 = sha1_slices(&[new_nonce, server_nonce]);
    let h2 = sha1_slices(&[server_nonce, new_nonce]);
    let h3 = sha1_slices(&[new_nonce, new_nonce]);

    let mut key = [0u8; 32];
    key[0..20].copy_from_slice(&h1);
    key[20..32].copy_from_slice(&h2[0..12]);

    let mut iv = [0u8; 32];
    iv[0..8].copy_from_slice(&h2[12..20]);
    iv[8..28].copy_from_slice(&h3);
    iv[28..32].copy_from_slice(&new_nonce[0..4]);

    (key, iv)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A server with a known key: what it encrypts, the client has to accept.
    fn from_server(client: &MtProtoClient, session: i64, msg_id: i64, body: &[u8]) -> Vec<u8> {
        let mut plain = Vec::new();
        plain.extend(client.server_salt.to_le_bytes());
        plain.extend(session.to_le_bytes());
        plain.extend(msg_id.to_le_bytes());
        plain.extend(1i32.to_le_bytes());
        plain.extend((body.len() as i32).to_le_bytes());
        plain.extend_from_slice(body);
        crate::crypto::encrypt_from_server_for_tests(&client.auth_key.unwrap(), &plain)
    }

    #[test]
    fn messages_of_other_sessions_and_repeated_ones_are_dropped() {
        let mut client = MtProtoClient::new(2, 1, "d", "s", "a", Some(([7; 256], 1, 0)));
        let update = crate::tl("updatesTooLong").encode().unwrap();
        let mut events = Vec::new();
        let packet = from_server(&client, client.session_id, 9, &update);
        client.handle_mtproto_packet(&packet, &mut events);
        assert!(matches!(events[..], [MtProtoEvent::Update(_)]), "{events:?}");
        client.handle_mtproto_packet(&packet, &mut events);
        assert_eq!(1, events.len());
        let packet = from_server(&client, client.session_id ^ 1, 13, &update);
        client.handle_mtproto_packet(&packet, &mut events);
        assert_eq!(1, events.len());
    }

    #[test]
    fn a_new_session_asks_for_the_difference() {
        let mut client = MtProtoClient::new(2, 1, "d", "s", "a", Some(([7; 256], 1, 0)));
        let body = crate::tl("new_session_created").arg("server_salt", 99i64).encode().unwrap();
        let mut events = Vec::new();
        let packet = from_server(&client, client.session_id, 9, &body);
        client.handle_mtproto_packet(&packet, &mut events);
        assert!(matches!(events[..], [MtProtoEvent::SessionCreated]));
        assert_eq!(99, client.server_salt());
    }

    #[test]
    fn weak_key_exchanges_are_refused() {
        assert!(check_dh_parameters(3, &[0xc7; 256], &[1; 256]).is_err());
    }
}
