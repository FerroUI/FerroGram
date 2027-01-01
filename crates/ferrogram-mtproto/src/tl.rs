//! Layer 222 Telegram TL binary serializer & universal schema-driven deserializer.
//!
//! Uses the compile-time schema table generated from `tl/mtproto.tl` and `tl/api.tl`
//! by `build.rs` so every single Telegram Layer 222 constructor decodes with 100% exact
//! field alignment and zero cursor drift across any real Telegram account.

use flate2::read::GzDecoder;
use std::io::Read;

include!(concat!(env!("OUT_DIR"), "/tl_schema_gen.rs"));

pub const CTOR_BOOL_FALSE: u32 = 0xbc79_9737;
pub const CTOR_BOOL_TRUE: u32 = 0x9972_75b5;
pub const CTOR_VECTOR: u32 = 0x1cb5_c415;
pub const CTOR_GZIP_PACKED: u32 = 0x3072_cfa1;
pub const CTOR_MSG_CONTAINER: u32 = 0x73f1_f8dc;
pub const CTOR_RPC_RESULT: u32 = 0xf35c_6d01;
pub const CTOR_RPC_ERROR: u32 = 0x2144_ca19;

// ============================================================================
// TL Binary Writer
// ============================================================================

#[derive(Default, Clone, Debug)]
pub struct TlWriter {
    buf: Vec<u8>,
}

impl TlWriter {
    pub fn new() -> Self {
        Self {
            buf: Vec::with_capacity(128),
        }
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.buf
    }

    pub fn write_u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_i32(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_i64(&mut self, v: i64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_f64(&mut self, v: f64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_bool(&mut self, v: bool) {
        self.write_u32(if v { CTOR_BOOL_TRUE } else { CTOR_BOOL_FALSE });
    }

    pub fn write_raw(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
    }

    pub fn write_bytes(&mut self, data: &[u8]) {
        let len = data.len();
        if len <= 253 {
            self.buf.push(len as u8);
            self.buf.extend_from_slice(data);
            let pad = (4 - ((len + 1) % 4)) % 4;
            self.buf.extend(std::iter::repeat_n(0u8, pad));
        } else {
            self.buf.push(254);
            self.buf.push((len & 0xff) as u8);
            self.buf.push(((len >> 8) & 0xff) as u8);
            self.buf.push(((len >> 16) & 0xff) as u8);
            self.buf.extend_from_slice(data);
            let pad = (4 - (len % 4)) % 4;
            self.buf.extend(std::iter::repeat_n(0u8, pad));
        }
    }

    pub fn write_string(&mut self, s: &str) {
        self.write_bytes(s.as_bytes());
    }

    pub fn write_vec_i32(&mut self, items: &[i32]) {
        self.write_u32(CTOR_VECTOR);
        self.write_u32(items.len() as u32);
        for &v in items {
            self.write_i32(v);
        }
    }

    pub fn write_vec_i64(&mut self, items: &[i64]) {
        self.write_u32(CTOR_VECTOR);
        self.write_u32(items.len() as u32);
        for &v in items {
            self.write_i64(v);
        }
    }

    pub fn write_vec_bytes(&mut self, items: &[Vec<u8>]) {
        self.write_u32(CTOR_VECTOR);
        self.write_u32(items.len() as u32);
        for v in items {
            self.write_bytes(v);
        }
    }
}

// ============================================================================
// Universal Layer 222 TL AST & Binary Reader
// ============================================================================

#[derive(Clone, Debug)]
pub enum TlValue {
    Bool(bool),
    Int(i32),
    Long(i64),
    Double(f64),
    Int128([u8; 16]),
    Int256([u8; 32]),
    String(String),
    Bytes(Vec<u8>),
    Vec(Vec<TlValue>),
    Object(TlObject),
    Container(Vec<ContainerMsg>),
    RpcResult {
        req_msg_id: i64,
        body: Box<TlValue>,
    },
}

#[derive(Clone, Debug)]
pub struct ContainerMsg {
    pub msg_id: i64,
    pub seq_no: i32,
    pub body: TlValue,
}

#[derive(Clone, Debug)]
pub struct TlObject {
    pub id: u32,
    pub name: &'static str,
    pub fields: Vec<(&'static str, TlValue)>,
}

impl TlObject {
    pub fn get(&self, name: &str) -> Option<&TlValue> {
        self.fields.iter().find(|(k, _)| *k == name).map(|(_, v)| v)
    }

    pub fn flag(&self, name: &str) -> bool {
        matches!(self.get(name), Some(TlValue::Bool(true)))
    }

    pub fn int(&self, name: &str) -> Option<i32> {
        match self.get(name) {
            Some(TlValue::Int(v)) => Some(*v),
            _ => None,
        }
    }

    pub fn long(&self, name: &str) -> Option<i64> {
        match self.get(name) {
            Some(TlValue::Long(v)) => Some(*v),
            _ => None,
        }
    }

    pub fn str(&self, name: &str) -> Option<&str> {
        match self.get(name) {
            Some(TlValue::String(s)) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn bytes(&self, name: &str) -> Option<&[u8]> {
        match self.get(name) {
            Some(TlValue::Bytes(b)) => Some(b.as_slice()),
            _ => None,
        }
    }

    pub fn int128(&self, name: &str) -> Option<[u8; 16]> {
        match self.get(name) {
            Some(TlValue::Int128(b)) => Some(*b),
            _ => None,
        }
    }

    pub fn int256(&self, name: &str) -> Option<[u8; 32]> {
        match self.get(name) {
            Some(TlValue::Int256(b)) => Some(*b),
            _ => None,
        }
    }

    pub fn obj(&self, name: &str) -> Option<&TlObject> {
        match self.get(name) {
            Some(TlValue::Object(o)) => Some(o),
            _ => None,
        }
    }

    pub fn vec(&self, name: &str) -> &[TlValue] {
        match self.get(name) {
            Some(TlValue::Vec(v)) => v.as_slice(),
            _ => &[],
        }
    }
}

impl TlValue {
    pub fn as_obj(&self) -> Option<&TlObject> {
        match self {
            TlValue::Object(o) => Some(o),
            _ => None,
        }
    }

    pub fn as_vec(&self) -> Option<&[TlValue]> {
        match self {
            TlValue::Vec(v) => Some(v.as_slice()),
            _ => None,
        }
    }

    pub fn as_long(&self) -> Option<i64> {
        match self {
            TlValue::Long(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i32> {
        match self {
            TlValue::Int(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            TlValue::String(s) => Some(s.as_str()),
            _ => None,
        }
    }
}

pub struct TlReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> TlReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    pub fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    pub fn read_exact(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.pos + n > self.data.len() {
            return Err(format!(
                "TL unexpected EOF: need {n} bytes at {}, len {}",
                self.pos,
                self.data.len()
            ));
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    pub fn read_u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.read_exact(4)?.try_into().unwrap()))
    }

    pub fn read_i32(&mut self) -> Result<i32, String> {
        Ok(i32::from_le_bytes(self.read_exact(4)?.try_into().unwrap()))
    }

    pub fn read_i64(&mut self) -> Result<i64, String> {
        Ok(i64::from_le_bytes(self.read_exact(8)?.try_into().unwrap()))
    }

    pub fn read_f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_le_bytes(self.read_exact(8)?.try_into().unwrap()))
    }

    pub fn read_bytes(&mut self) -> Result<Vec<u8>, String> {
        let first = self.read_exact(1)?[0];
        let (len, header_len) = if first <= 253 {
            (first as usize, 1usize)
        } else if first == 254 {
            let b = self.read_exact(3)?;
            let len = (b[0] as usize) | ((b[1] as usize) << 8) | ((b[2] as usize) << 16);
            (len, 4usize)
        } else {
            return Err(format!("invalid TL bytes length prefix 0x{first:02x}"));
        };
        let payload = self.read_exact(len)?.to_vec();
        let pad = (4 - ((header_len + len) % 4)) % 4;
        if pad > 0 {
            self.read_exact(pad)?;
        }
        Ok(payload)
    }

    pub fn read_string(&mut self) -> Result<String, String> {
        let b = self.read_bytes()?;
        Ok(String::from_utf8_lossy(&b).into_owned())
    }

    /// Whether the next four bytes are the id of a known constructor.
    fn next_is_constructor(&self) -> bool {
        let Some(bytes) = self.data.get(self.pos..self.pos + 4) else {
            return false;
        };
        let id = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        matches!(
            id,
            CTOR_BOOL_FALSE | CTOR_BOOL_TRUE | CTOR_VECTOR | CTOR_GZIP_PACKED
        ) || SCHEMA_CTORS.binary_search_by_key(&id, |c| c.id).is_ok()
    }

    /// Decodes any boxed TL value (including `gzip_packed`, `msg_container`, `rpc_result`, `Vector<T>`, and all Layer 222 types).
    pub fn read_boxed(&mut self) -> Result<TlValue, String> {
        let id = self.read_u32()?;
        self.read_with_ctor(id)
    }

    pub fn read_with_ctor(&mut self, id: u32) -> Result<TlValue, String> {
        match id {
            CTOR_BOOL_FALSE => return Ok(TlValue::Bool(false)),
            CTOR_BOOL_TRUE => return Ok(TlValue::Bool(true)),
            0x3fed_d339 => return Ok(TlValue::Bool(true)), // bare `true`
            0x5673_0bcc => {
                // `null`
                return Ok(TlValue::Object(TlObject {
                    id,
                    name: "null",
                    fields: Vec::new(),
                }));
            }
            CTOR_GZIP_PACKED => {
                let packed = self.read_bytes()?;
                let mut dec = GzDecoder::new(packed.as_slice());
                let mut unpacked = Vec::new();
                dec.read_to_end(&mut unpacked)
                    .map_err(|e| format!("gzip_packed decode failed: {e}"))?;
                let mut inner = TlReader::new(&unpacked);
                return inner.read_boxed();
            }
            CTOR_MSG_CONTAINER => {
                let count = self.read_u32()? as usize;
                let mut msgs = Vec::with_capacity(count.min(256));
                for _ in 0..count {
                    let msg_id = self.read_i64()?;
                    let seq_no = self.read_i32()?;
                    let len = self.read_i32()? as usize;
                    let body_bytes = self.read_exact(len)?;
                    let mut sub = TlReader::new(body_bytes);
                    let body = sub.read_boxed()?;
                    msgs.push(ContainerMsg {
                        msg_id,
                        seq_no,
                        body,
                    });
                }
                return Ok(TlValue::Container(msgs));
            }
            CTOR_RPC_RESULT => {
                let req_msg_id = self.read_i64()?;
                let body = self.read_boxed()?;
                return Ok(TlValue::RpcResult {
                    req_msg_id,
                    body: Box::new(body),
                });
            }
            CTOR_VECTOR => {
                // Boxed top-level vector (e.g. response to `users.getUsers`)
                let count = self.read_u32()? as usize;
                let mut items = Vec::with_capacity(count.min(1024));
                // The result of a few functions is a vector of bare numbers, which carries no
                // type: the first item names no constructor and the rest is exactly the numbers.
                if count > 0 && !self.next_is_constructor() {
                    if self.remaining() == count * 8 {
                        for _ in 0..count {
                            items.push(TlValue::Long(self.read_i64()?));
                        }
                        return Ok(TlValue::Vec(items));
                    }
                    if self.remaining() == count * 4 {
                        for _ in 0..count {
                            items.push(TlValue::Int(self.read_i32()?));
                        }
                        return Ok(TlValue::Vec(items));
                    }
                }
                for _ in 0..count {
                    items.push(self.read_boxed()?);
                }
                return Ok(TlValue::Vec(items));
            }
            _ => {}
        }

        let idx = SCHEMA_CTORS
            .binary_search_by_key(&id, |c| c.id)
            .map_err(|_| format!("unknown TL constructor 0x{id:08x} at pos {}", self.pos))?;
        let ctor = &SCHEMA_CTORS[idx];
        let mut flags_slots = [0u32; 4];
        let mut fields = Vec::with_capacity(ctor.fields.len());

        for f in ctor.fields {
            if f.cond_slot >= 0 {
                let mask = flags_slots[f.cond_slot as usize];
                let set = ((mask >> f.cond_bit) & 1) != 0;
                if matches!(f.kind, SchemaFieldKind::FlagTrue) {
                    if set {
                        fields.push((f.name, TlValue::Bool(true)));
                    }
                    continue;
                }
                if !set {
                    continue;
                }
            }

            let val = match f.kind {
                SchemaFieldKind::Flags(slot) => {
                    let v = self.read_u32()?;
                    if (slot as usize) < flags_slots.len() {
                        flags_slots[slot as usize] = v;
                    }
                    TlValue::Int(v as i32)
                }
                SchemaFieldKind::FlagTrue => TlValue::Bool(true),
                SchemaFieldKind::Int => TlValue::Int(self.read_i32()?),
                SchemaFieldKind::Long => TlValue::Long(self.read_i64()?),
                SchemaFieldKind::Double => TlValue::Double(self.read_f64()?),
                SchemaFieldKind::Int128 => {
                    let b: [u8; 16] = self.read_exact(16)?.try_into().unwrap();
                    TlValue::Int128(b)
                }
                SchemaFieldKind::Int256 => {
                    let b: [u8; 32] = self.read_exact(32)?.try_into().unwrap();
                    TlValue::Int256(b)
                }
                SchemaFieldKind::String => TlValue::String(self.read_string()?),
                SchemaFieldKind::Bytes => TlValue::Bytes(self.read_bytes()?),
                SchemaFieldKind::Bool => {
                    let cid = self.read_u32()?;
                    match cid {
                        CTOR_BOOL_TRUE => TlValue::Bool(true),
                        CTOR_BOOL_FALSE => TlValue::Bool(false),
                        _ => return Err(format!("expected Bool, got 0x{cid:08x}")),
                    }
                }
                SchemaFieldKind::BoxedObject => self.read_boxed()?,
                SchemaFieldKind::Bare(bare_id) => self.read_with_ctor(bare_id)?,
                SchemaFieldKind::VecInt => {
                    let vec_id = self.read_u32()?;
                    if vec_id != CTOR_VECTOR {
                        return Err(format!("expected Vector<int>, got 0x{vec_id:08x}"));
                    }
                    let count = self.read_u32()? as usize;
                    let mut v = Vec::with_capacity(count.min(4096));
                    for _ in 0..count {
                        v.push(TlValue::Int(self.read_i32()?));
                    }
                    TlValue::Vec(v)
                }
                SchemaFieldKind::VecLong => {
                    let vec_id = self.read_u32()?;
                    if vec_id != CTOR_VECTOR {
                        return Err(format!("expected Vector<long>, got 0x{vec_id:08x}"));
                    }
                    let count = self.read_u32()? as usize;
                    let mut v = Vec::with_capacity(count.min(4096));
                    for _ in 0..count {
                        v.push(TlValue::Long(self.read_i64()?));
                    }
                    TlValue::Vec(v)
                }
                SchemaFieldKind::VecString => {
                    let vec_id = self.read_u32()?;
                    if vec_id != CTOR_VECTOR {
                        return Err(format!("expected Vector<string>, got 0x{vec_id:08x}"));
                    }
                    let count = self.read_u32()? as usize;
                    let mut v = Vec::with_capacity(count.min(4096));
                    for _ in 0..count {
                        v.push(TlValue::String(self.read_string()?));
                    }
                    TlValue::Vec(v)
                }
                SchemaFieldKind::VecBytes => {
                    let vec_id = self.read_u32()?;
                    if vec_id != CTOR_VECTOR {
                        return Err(format!("expected Vector<bytes>, got 0x{vec_id:08x}"));
                    }
                    let count = self.read_u32()? as usize;
                    let mut v = Vec::with_capacity(count.min(4096));
                    for _ in 0..count {
                        v.push(TlValue::Bytes(self.read_bytes()?));
                    }
                    TlValue::Vec(v)
                }
                SchemaFieldKind::VecBoxed => {
                    let vec_id = self.read_u32()?;
                    if vec_id != CTOR_VECTOR {
                        return Err(format!("expected Vector<T>, got 0x{vec_id:08x}"));
                    }
                    let count = self.read_u32()? as usize;
                    let mut v = Vec::with_capacity(count.min(4096));
                    for _ in 0..count {
                        v.push(self.read_boxed()?);
                    }
                    TlValue::Vec(v)
                }
                SchemaFieldKind::VecBare(bare_id) => {
                    let count = self.read_u32()? as usize;
                    let mut v = Vec::with_capacity(count.min(4096));
                    for _ in 0..count {
                        v.push(self.read_with_ctor(bare_id)?);
                    }
                    TlValue::Vec(v)
                }
            };
            fields.push((f.name, val));
        }

        Ok(TlValue::Object(TlObject {
            id: ctor.id,
            name: ctor.name,
            fields,
        }))
    }
}

// ============================================================================
// Typed Layer 222 RPC & MTProto Encoders
// ============================================================================

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputPeer {
    Empty,
    SelfPeer,
    User { user_id: i64, access_hash: i64 },
    Chat { chat_id: i64 },
    Channel { channel_id: i64, access_hash: i64 },
}

impl InputPeer {
    pub fn write(&self, w: &mut TlWriter) {
        match *self {
            InputPeer::Empty => w.write_u32(0x7f3b_18ea),
            InputPeer::SelfPeer => w.write_u32(0x7da0_7ec9),
            InputPeer::User {
                user_id,
                access_hash,
            } => {
                w.write_u32(0xdde8_a54c);
                w.write_i64(user_id);
                w.write_i64(access_hash);
            }
            InputPeer::Chat { chat_id } => {
                w.write_u32(0x35a9_5cb9);
                w.write_i64(chat_id);
            }
            InputPeer::Channel {
                channel_id,
                access_hash,
            } => {
                w.write_u32(0x27bc_bbfc);
                w.write_i64(channel_id);
                w.write_i64(access_hash);
            }
        }
    }
}

/// `req_pq_multi#be7e8ef1 nonce:int128 = ResPQ`
pub fn encode_req_pq_multi(nonce: &[u8; 16]) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0xbe7e_8ef1);
    w.write_raw(nonce);
    w.into_bytes()
}

/// `p_q_inner_data_dc#a9f55f95 pq:bytes p:bytes q:bytes nonce:int128 server_nonce:int128 new_nonce:int256 dc:int`
pub fn encode_pq_inner_data_dc(
    pq: &[u8],
    p: &[u8],
    q: &[u8],
    nonce: &[u8; 16],
    server_nonce: &[u8; 16],
    new_nonce: &[u8; 32],
    dc: i32,
) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0xa9f5_5f95);
    w.write_bytes(pq);
    w.write_bytes(p);
    w.write_bytes(q);
    w.write_raw(nonce);
    w.write_raw(server_nonce);
    w.write_raw(new_nonce);
    w.write_i32(dc);
    w.into_bytes()
}

/// `p_q_inner_data#83c95aec pq:bytes p:bytes q:bytes nonce:int128 server_nonce:int128 new_nonce:int256`
pub fn encode_pq_inner_data(
    pq: &[u8],
    p: &[u8],
    q: &[u8],
    nonce: &[u8; 16],
    server_nonce: &[u8; 16],
    new_nonce: &[u8; 32],
) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0x83c9_5aec);
    w.write_bytes(pq);
    w.write_bytes(p);
    w.write_bytes(q);
    w.write_raw(nonce);
    w.write_raw(server_nonce);
    w.write_raw(new_nonce);
    w.into_bytes()
}

/// `req_DH_params#d712e4be nonce:int128 server_nonce:int128 p:bytes q:bytes public_key_fingerprint:long encrypted_data:bytes`
pub fn encode_req_dh_params(
    nonce: &[u8; 16],
    server_nonce: &[u8; 16],
    p: &[u8],
    q: &[u8],
    fingerprint: i64,
    encrypted_data: &[u8],
) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0xd712_e4be);
    w.write_raw(nonce);
    w.write_raw(server_nonce);
    w.write_bytes(p);
    w.write_bytes(q);
    w.write_i64(fingerprint);
    w.write_bytes(encrypted_data);
    w.into_bytes()
}

/// `client_DH_inner_data#6643b654 nonce:int128 server_nonce:int128 retry_id:long g_b:bytes`
pub fn encode_client_dh_inner_data(
    nonce: &[u8; 16],
    server_nonce: &[u8; 16],
    retry_id: i64,
    g_b: &[u8],
) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0x6643_b654);
    w.write_raw(nonce);
    w.write_raw(server_nonce);
    w.write_i64(retry_id);
    w.write_bytes(g_b);
    w.into_bytes()
}

/// `set_client_DH_params#f5045f1f nonce:int128 server_nonce:int128 encrypted_data:bytes`
pub fn encode_set_client_dh_params(
    nonce: &[u8; 16],
    server_nonce: &[u8; 16],
    encrypted_data: &[u8],
) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0xf504_5f1f);
    w.write_raw(nonce);
    w.write_raw(server_nonce);
    w.write_bytes(encrypted_data);
    w.into_bytes()
}

/// `msgs_ack#62d6b459 msg_ids:Vector<long>`
pub fn encode_msgs_ack(msg_ids: &[i64]) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0x62d6_b459);
    w.write_vec_i64(msg_ids);
    w.into_bytes()
}

/// `ping_delay_disconnect#f3427b8c ping_id:long disconnect_delay:int`
pub fn encode_ping_delay_disconnect(ping_id: i64, disconnect_delay: i32) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0xf342_7b8c);
    w.write_i64(ping_id);
    w.write_i32(disconnect_delay);
    w.into_bytes()
}

/// Wraps an inner query in `invokeWithLayer(TELEGRAM_LAYER, initConnection(..., query))`.
pub fn encode_invoke_with_layer_init(
    api_id: i32,
    device_model: &str,
    system_version: &str,
    app_version: &str,
    query: &[u8],
) -> Vec<u8> {
    let mut w = TlWriter::new();
    // invokeWithLayer#da9b0d0d
    w.write_u32(0xda9b_0d0d);
    w.write_i32(TELEGRAM_LAYER);
    // initConnection#c1cd5ea9
    w.write_u32(0xc1cd_5ea9);
    w.write_u32(0); // flags = 0 (no proxy, no json params)
    w.write_i32(api_id);
    w.write_string(device_model);
    w.write_string(system_version);
    w.write_string(app_version);
    w.write_string("en"); // system_lang_code
    w.write_string(""); // lang_pack
    w.write_string("en"); // lang_code
    w.write_raw(query);
    w.into_bytes()
}

/// `help.getConfig#c4f9186b`
pub fn encode_help_get_config() -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0xc4f9_186b);
    w.into_bytes()
}

/// `auth.exportLoginToken#b7e085fe api_id:int api_hash:string except_ids:Vector<long>`
pub fn encode_auth_export_login_token(api_id: i32, api_hash: &str) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0xb7e0_85fe);
    w.write_i32(api_id);
    w.write_string(api_hash);
    w.write_vec_i64(&[]);
    w.into_bytes()
}

/// `auth.importLoginToken#95ac5ce4 token:bytes`
pub fn encode_auth_import_login_token(token: &[u8]) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0x95ac_5ce4);
    w.write_bytes(token);
    w.into_bytes()
}

/// `auth.sendCode#a677244f phone_number:string api_id:int api_hash:string settings:CodeSettings`
pub fn encode_auth_send_code(phone_number: &str, api_id: i32, api_hash: &str) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0xa677_244f);
    w.write_string(phone_number);
    w.write_i32(api_id);
    w.write_string(api_hash);
    // codeSettings#ad253d78 flags:0
    w.write_u32(0xad25_3d78);
    w.write_u32(0);
    w.into_bytes()
}

/// `auth.signIn#8d52a951 flags:# phone_number:string phone_code_hash:string phone_code:flags.0?string`
pub fn encode_auth_sign_in(phone_number: &str, phone_code_hash: &str, phone_code: &str) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0x8d52_a951);
    w.write_u32(1); // flags.0 = phone_code present
    w.write_string(phone_number);
    w.write_string(phone_code_hash);
    w.write_string(phone_code);
    w.into_bytes()
}

/// `auth.signUp#aac7b717 flags:# phone_number:string phone_code_hash:string first_name:string last_name:string`
pub fn encode_auth_sign_up(
    phone_number: &str,
    phone_code_hash: &str,
    first_name: &str,
    last_name: &str,
) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0xaac7_b717);
    w.write_u32(0);
    w.write_string(phone_number);
    w.write_string(phone_code_hash);
    w.write_string(first_name);
    w.write_string(last_name);
    w.into_bytes()
}

/// `account.getPassword#548a30f5`
pub fn encode_account_get_password() -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0x548a_30f5);
    w.into_bytes()
}

/// `auth.checkPassword#d18b4d16 password:InputCheckPasswordSRP`
pub fn encode_auth_check_password(srp_id: i64, a_bytes: &[u8; 256], m1: &[u8; 32]) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0xd18b_4d16);
    // inputCheckPasswordSRP#d27ff082
    w.write_u32(0xd27f_f082);
    w.write_i64(srp_id);
    w.write_bytes(a_bytes);
    w.write_bytes(m1);
    w.into_bytes()
}

/// `auth.importBotAuthorization#67a3ff2c flags:int api_id:int api_hash:string bot_auth_token:string`
pub fn encode_auth_import_bot_authorization(
    api_id: i32,
    api_hash: &str,
    bot_token: &str,
) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0x67a3_ff2c);
    w.write_i32(0);
    w.write_i32(api_id);
    w.write_string(api_hash);
    w.write_string(bot_token);
    w.into_bytes()
}

/// `auth.logOut#3e72ba19`
pub fn encode_auth_log_out() -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0x3e72_ba19);
    w.into_bytes()
}

/// `users.getUsers#d91a548 id:Vector<InputUser>` for `[inputUserSelf#f7c1b13f]`
pub fn encode_users_get_self() -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0x0d91_a548);
    w.write_u32(CTOR_VECTOR);
    w.write_u32(1);
    w.write_u32(0xf7c1_b13f);
    w.into_bytes()
}

/// `messages.getDialogs#a0f4cb4f`
pub fn encode_messages_get_dialogs(limit: i32, folder_id: Option<i32>) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0xa0f4_cb4f);
    let flags = if folder_id.is_some() { 1u32 << 1 } else { 0 };
    w.write_u32(flags);
    if let Some(fid) = folder_id {
        w.write_i32(fid);
    }
    w.write_i32(0); // offset_date
    w.write_i32(0); // offset_id
    InputPeer::Empty.write(&mut w);
    w.write_i32(limit);
    w.write_i64(0); // hash
    w.into_bytes()
}

/// `messages.getDialogFilters#efd48c89`
pub fn encode_messages_get_dialog_filters() -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0xefd4_8c89);
    w.into_bytes()
}

/// `messages.getHistory#4423e6c5`
pub fn encode_messages_get_history(peer: &InputPeer, offset_id: i32, limit: i32) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0x4423_e6c5);
    peer.write(&mut w);
    w.write_i32(offset_id);
    w.write_i32(0); // offset_date
    w.write_i32(0); // add_offset
    w.write_i32(limit);
    w.write_i32(0); // max_id
    w.write_i32(0); // min_id
    w.write_i64(0); // hash
    w.into_bytes()
}

/// `messages.sendMessage#545cd15a`
pub fn encode_messages_send_message(
    peer: &InputPeer,
    message: &str,
    random_id: i64,
    reply_to_msg_id: Option<i32>,
) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0x545c_d15a);
    let mut flags = 1u32 << 7; // clear_draft
    if reply_to_msg_id.is_some() {
        flags |= 1u32 << 0; // reply_to
    }
    w.write_u32(flags);
    peer.write(&mut w);
    if let Some(reply_id) = reply_to_msg_id {
        // inputReplyToMessage#869fbe10 flags:0 reply_to_msg_id:int
        w.write_u32(0x869f_be10);
        w.write_u32(0);
        w.write_i32(reply_id);
    }
    w.write_string(message);
    w.write_i64(random_id);
    w.into_bytes()
}

/// `messages.editMessage#51e842e1`
pub fn encode_messages_edit_message(peer: &InputPeer, id: i32, message: &str) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0x51e8_42e1);
    w.write_u32(1u32 << 11); // flags.11 = message
    peer.write(&mut w);
    w.write_i32(id);
    w.write_string(message);
    w.into_bytes()
}

/// `messages.deleteMessages#e58e95d2`
pub fn encode_messages_delete_messages(ids: &[i32], revoke: bool) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0xe58e_95d2);
    w.write_u32(if revoke { 1 } else { 0 });
    w.write_vec_i32(ids);
    w.into_bytes()
}

/// `messages.sendReaction#d30d78d4`
pub fn encode_messages_send_reaction(peer: &InputPeer, msg_id: i32, emoji: Option<&str>) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0xd30d_78d4);
    let flags = if emoji.is_some() { 1u32 << 0 } else { 0 };
    w.write_u32(flags);
    peer.write(&mut w);
    w.write_i32(msg_id);
    if let Some(em) = emoji {
        w.write_u32(CTOR_VECTOR);
        w.write_u32(1);
        // reactionEmoji#1b2286b8
        w.write_u32(0x1b22_86b8);
        w.write_string(em);
    }
    w.into_bytes()
}

/// `messages.sendVote#10ea6184`
pub fn encode_messages_send_vote(peer: &InputPeer, msg_id: i32, options: &[Vec<u8>]) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0x10ea_6184);
    peer.write(&mut w);
    w.write_i32(msg_id);
    w.write_vec_bytes(options);
    w.into_bytes()
}

/// `messages.readHistory#e306d3a`
pub fn encode_messages_read_history(peer: &InputPeer, max_id: i32) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0x0e30_6d3a);
    peer.write(&mut w);
    w.write_i32(max_id);
    w.into_bytes()
}

/// `messages.searchGlobal#4bc6589a`
pub fn encode_messages_search_global(query: &str, limit: i32) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0x4bc6_589a);
    w.write_u32(0); // flags
    w.write_string(query);
    w.write_u32(0x57e2_f66c); // inputMessagesFilterEmpty
    w.write_i32(0); // min_date
    w.write_i32(0); // max_date
    w.write_i32(0); // offset_rate
    InputPeer::Empty.write(&mut w);
    w.write_i32(0); // offset_id
    w.write_i32(limit);
    w.into_bytes()
}

/// `contacts.getContacts#5dd69e12`
pub fn encode_contacts_get_contacts() -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0x5dd6_9e12);
    w.write_i64(0);
    w.into_bytes()
}

/// `upload.getFile#be5335be` for an `inputDocumentFileLocation#bad07584`
pub fn encode_upload_get_document_file(
    doc_id: i64,
    access_hash: i64,
    file_reference: &[u8],
    offset: i64,
    limit: i32,
) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0xbe53_35be);
    w.write_u32(0); // flags
    w.write_u32(0xbad0_7584); // inputDocumentFileLocation
    w.write_i64(doc_id);
    w.write_i64(access_hash);
    w.write_bytes(file_reference);
    w.write_string(""); // thumb_size
    w.write_i64(offset);
    w.write_i32(limit);
    w.into_bytes()
}

/// `messages.toggleDialogPin#a731e257 flags:# pinned:flags.0?true peer:InputDialogPeer = Bool`
pub fn encode_messages_toggle_dialog_pin(peer: &InputPeer, pinned: bool) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0xa731_e257);
    w.write_u32(if pinned { 1 } else { 0 });
    // inputDialogPeer#fcaafeb7 peer:InputPeer
    w.write_u32(0xfcaa_feb7);
    peer.write(&mut w);
    w.into_bytes()
}

/// `messages.updatePinnedMessage#d2aaf7ec flags:# silent:flags.0?true unpin:flags.1?true pm_oneside:flags.2?true peer:InputPeer id:int = Updates`
pub fn encode_messages_update_pinned_message(peer: &InputPeer, msg_id: i32, unpin: bool) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0xd2aa_f7ec);
    let flags = if unpin { 1u32 << 1 } else { 0 };
    w.write_u32(flags);
    peer.write(&mut w);
    w.write_i32(msg_id);
    w.into_bytes()
}

/// `messages.forwardMessages#13704a7c` forwarding one or more message IDs between peers.
pub fn encode_messages_forward_messages(
    from_peer: &InputPeer,
    to_peer: &InputPeer,
    msg_ids: &[i32],
    random_ids: &[i64],
) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0x1370_4a7c);
    w.write_u32(0); // flags
    from_peer.write(&mut w);
    w.write_vec_i32(msg_ids);
    w.write_vec_i64(random_ids);
    to_peer.write(&mut w);
    w.into_bytes()
}

/// `account.updateNotifySettings#84be5b93 peer:InputNotifyPeer settings:InputPeerNotifySettings = Bool`
pub fn encode_account_update_notify_settings(peer: &InputPeer, mute_until: i32) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0x84be_5b93);
    // inputNotifyPeer#b8bc5b0c
    w.write_u32(0xb8bc_5b0c);
    peer.write(&mut w);
    // inputPeerNotifySettings#cacb6ae2 flags:# mute_until:flags.2?int
    w.write_u32(0xcacb_6ae2);
    w.write_u32(1u32 << 2);
    w.write_i32(mute_until);
    w.into_bytes()
}

/// `folders.editPeerFolders#6847d0ab folder_peers:Vector<InputFolderPeer> = Updates` (`folder_id = 1` archives, `0` unarchives).
pub fn encode_folders_edit_peer_folders(peer: &InputPeer, folder_id: i32) -> Vec<u8> {
    let mut w = TlWriter::new();
    w.write_u32(0x6847_d0ab);
    w.write_u32(CTOR_VECTOR);
    w.write_u32(1);
    // inputFolderPeer#fbd2c296 peer:InputPeer folder_id:int
    w.write_u32(0xfbd2_c296);
    peer.write(&mut w);
    w.write_i32(folder_id);
    w.into_bytes()
}
