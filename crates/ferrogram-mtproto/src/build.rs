//! Builds and encodes TL objects by name, from the schema tables.
//!
//! [`tl`] starts a constructor and [`call`] a function of the API. Arguments are given by name;
//! the encoder writes them in the order of the schema, computes the flags from the optional
//! arguments that are present, and gives a required number, text, list or flag that was left out
//! its empty value. A required object that is missing, and a name the schema does not have, are
//! errors.
//!
//! ```
//! use ferrogram_mtproto::{call, tl};
//!
//! let query = call("messages.getHistory")
//!     .arg("peer", tl("inputPeerSelf"))
//!     .arg("limit", 40)
//!     .encode()
//!     .unwrap();
//! assert_eq!(0, query.len() % 4);
//! ```

use crate::tl::{
    SchemaCtor, SchemaFieldKind, TlObject, TlValue, TlWriter, CTOR_VECTOR, SCHEMA_CTORS,
    SCHEMA_CTORS_BY_NAME, SCHEMA_FUNCTIONS,
};

fn constructor(name: &str) -> Option<&'static SchemaCtor> {
    SCHEMA_CTORS_BY_NAME
        .binary_search_by(|&index| SCHEMA_CTORS[index as usize].name.cmp(name))
        .ok()
        .map(|found| &SCHEMA_CTORS[SCHEMA_CTORS_BY_NAME[found] as usize])
}

fn function(name: &str) -> Option<&'static SchemaCtor> {
    SCHEMA_FUNCTIONS
        .binary_search_by(|f| f.name.cmp(name))
        .ok()
        .map(|found| &SCHEMA_FUNCTIONS[found])
}

/// A constructor or a function with its arguments.
#[derive(Clone, Debug)]
pub struct Tl {
    name: &'static str,
    schema: Option<&'static SchemaCtor>,
    fields: Vec<(&'static str, TlValue)>,
}

/// Starts a value of the constructor `name`.
pub fn tl(name: &'static str) -> Tl {
    Tl { name, schema: constructor(name), fields: Vec::new() }
}

/// Starts a call of the function `name`.
pub fn call(name: &'static str) -> Tl {
    Tl { name, schema: function(name), fields: Vec::new() }
}

impl Tl {
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// Gives the argument `name`. An argument of `None` is left out.
    pub fn arg(mut self, name: &'static str, value: impl IntoTl) -> Self {
        if let Some(value) = value.into_tl() {
            self.fields.push((name, value));
        }
        self
    }

    /// Sets the flag `name` when `on` holds.
    pub fn flag(self, name: &'static str, on: bool) -> Self {
        if on {
            self.arg(name, true)
        } else {
            self
        }
    }

    /// The bytes of the value.
    pub fn encode(&self) -> Result<Vec<u8>, String> {
        let mut writer = TlWriter::new();
        self.write(&mut writer)?;
        Ok(writer.into_bytes())
    }

    fn write(&self, writer: &mut TlWriter) -> Result<(), String> {
        let schema = self.schema.ok_or_else(|| format!("the schema has no {}", self.name))?;
        write_fields(writer, schema, &self.fields)
    }

    /// The value as the decoder gives it. Fields that were left out stay absent.
    pub fn into_object(self) -> TlObject {
        TlObject {
            id: self.schema.map_or(0, |schema| schema.id),
            name: self.name,
            fields: self.fields,
        }
    }
}

/// Writes an object that was decoded or built before.
pub fn write_object(writer: &mut TlWriter, object: &TlObject) -> Result<(), String> {
    let schema = constructor(object.name)
        .or_else(|| function(object.name))
        .ok_or_else(|| format!("the schema has no {}", object.name))?;
    write_fields(writer, schema, &object.fields)
}

fn write_fields(
    writer: &mut TlWriter,
    schema: &'static SchemaCtor,
    given: &[(&'static str, TlValue)],
) -> Result<(), String> {
    for (name, _) in given {
        if !schema.fields.iter().any(|field| field.name == *name) {
            return Err(format!("{} has no field {name}", schema.name));
        }
    }
    let value_of = |name: &str| given.iter().find(|(k, _)| *k == name).map(|(_, v)| v);

    writer.write_u32(schema.id);
    let mut masks = [0u32; 4];
    for field in schema.fields {
        let value = value_of(field.name);
        if let SchemaFieldKind::Flags(slot) = field.kind {
            let mut mask = 0u32;
            for optional in schema.fields.iter().filter(|f| f.cond_slot == slot as i8) {
                let present = match (optional.kind, value_of(optional.name)) {
                    (SchemaFieldKind::FlagTrue, Some(TlValue::Bool(on))) => *on,
                    (_, found) => found.is_some(),
                };
                if present {
                    mask |= 1 << optional.cond_bit;
                }
            }
            masks[slot as usize] = mask;
            writer.write_u32(mask);
            continue;
        }
        if matches!(field.kind, SchemaFieldKind::FlagTrue) {
            continue;
        }
        match value {
            Some(value) => write_value(writer, field.kind, value)
                .map_err(|error| format!("{}.{}: {error}", schema.name, field.name))?,
            // Two fields can share one flag: what the other one brought in is written empty.
            None if field.cond_slot >= 0
                && masks[field.cond_slot as usize] & (1 << field.cond_bit) == 0 => {}
            None => write_empty(writer, field.kind)
                .map_err(|error| format!("{}.{}: {error}", schema.name, field.name))?,
        }
    }
    Ok(())
}

fn write_value(writer: &mut TlWriter, kind: SchemaFieldKind, value: &TlValue) -> Result<(), String> {
    match (kind, value) {
        (SchemaFieldKind::Int, TlValue::Int(v)) => writer.write_i32(*v),
        (SchemaFieldKind::Int, TlValue::Long(v)) => {
            writer.write_i32(i32::try_from(*v).map_err(|_| format!("{v} is not an int"))?)
        }
        (SchemaFieldKind::Long, TlValue::Long(v)) => writer.write_i64(*v),
        (SchemaFieldKind::Long, TlValue::Int(v)) => writer.write_i64(*v as i64),
        (SchemaFieldKind::Double, TlValue::Double(v)) => writer.write_f64(*v),
        (SchemaFieldKind::Int128, TlValue::Int128(v)) => writer.write_raw(v),
        (SchemaFieldKind::Int256, TlValue::Int256(v)) => writer.write_raw(v),
        (SchemaFieldKind::String, TlValue::String(v)) => writer.write_string(v),
        (SchemaFieldKind::Bytes, TlValue::Bytes(v)) => writer.write_bytes(v),
        (SchemaFieldKind::String, TlValue::Bytes(v)) => writer.write_bytes(v),
        (SchemaFieldKind::Bytes, TlValue::String(v)) => writer.write_string(v),
        (SchemaFieldKind::Bool, TlValue::Bool(v)) => writer.write_bool(*v),
        (SchemaFieldKind::BoxedObject, value) => write_boxed(writer, value)?,
        (SchemaFieldKind::VecInt, TlValue::Vec(items)) => {
            write_items(writer, items, |w, item| write_value(w, SchemaFieldKind::Int, item))?
        }
        (SchemaFieldKind::VecLong, TlValue::Vec(items)) => {
            write_items(writer, items, |w, item| write_value(w, SchemaFieldKind::Long, item))?
        }
        (SchemaFieldKind::VecString, TlValue::Vec(items)) => {
            write_items(writer, items, |w, item| write_value(w, SchemaFieldKind::String, item))?
        }
        (SchemaFieldKind::VecBytes, TlValue::Vec(items)) => {
            write_items(writer, items, |w, item| write_value(w, SchemaFieldKind::Bytes, item))?
        }
        (SchemaFieldKind::VecBoxed, TlValue::Vec(items)) => {
            write_items(writer, items, |w, item| write_boxed(w, item))?
        }
        (kind, value) => return Err(format!("a value of another type for {kind:?}: {value:?}")),
    }
    Ok(())
}

fn write_items(
    writer: &mut TlWriter,
    items: &[TlValue],
    mut write: impl FnMut(&mut TlWriter, &TlValue) -> Result<(), String>,
) -> Result<(), String> {
    writer.write_u32(CTOR_VECTOR);
    writer.write_u32(items.len() as u32);
    for item in items {
        write(writer, item)?;
    }
    Ok(())
}

fn write_boxed(writer: &mut TlWriter, value: &TlValue) -> Result<(), String> {
    match value {
        TlValue::Object(object) => write_object(writer, object),
        TlValue::Bool(v) => {
            writer.write_bool(*v);
            Ok(())
        }
        // A query given as bytes (the query of `invokeWithoutUpdates`).
        TlValue::Bytes(raw) => {
            writer.write_raw(raw);
            Ok(())
        }
        other => Err(format!("expected an object, got {other:?}")),
    }
}

fn write_empty(writer: &mut TlWriter, kind: SchemaFieldKind) -> Result<(), String> {
    match kind {
        SchemaFieldKind::Int => writer.write_i32(0),
        SchemaFieldKind::Long => writer.write_i64(0),
        SchemaFieldKind::Double => writer.write_f64(0.0),
        SchemaFieldKind::String | SchemaFieldKind::Bytes => writer.write_bytes(&[]),
        SchemaFieldKind::Bool => writer.write_bool(false),
        SchemaFieldKind::VecInt
        | SchemaFieldKind::VecLong
        | SchemaFieldKind::VecString
        | SchemaFieldKind::VecBytes
        | SchemaFieldKind::VecBoxed => {
            writer.write_u32(CTOR_VECTOR);
            writer.write_u32(0);
        }
        other => return Err(format!("the value is required ({other:?})")),
    }
    Ok(())
}

/// What an argument of a TL value is made from.
pub trait IntoTl {
    /// The value, or `None` for an argument that is left out.
    fn into_tl(self) -> Option<TlValue>;
}

macro_rules! into_tl {
    ($($type:ty => |$value:ident| $make:expr),* $(,)?) => {
        $(impl IntoTl for $type {
            fn into_tl(self) -> Option<TlValue> {
                let $value = self;
                Some($make)
            }
        })*
    };
}

into_tl! {
    bool => |v| TlValue::Bool(v),
    i32 => |v| TlValue::Int(v),
    i64 => |v| TlValue::Long(v),
    f64 => |v| TlValue::Double(v),
    &str => |v| TlValue::String(v.to_string()),
    String => |v| TlValue::String(v),
    &String => |v| TlValue::String(v.clone()),
    Vec<u8> => |v| TlValue::Bytes(v),
    &[u8] => |v| TlValue::Bytes(v.to_vec()),
    [u8; 32] => |v| TlValue::Int256(v),
    Vec<i32> => |v| TlValue::Vec(v.into_iter().map(TlValue::Int).collect()),
    Vec<i64> => |v| TlValue::Vec(v.into_iter().map(TlValue::Long).collect()),
    Vec<String> => |v| TlValue::Vec(v.into_iter().map(TlValue::String).collect()),
    Vec<Vec<u8>> => |v| TlValue::Vec(v.into_iter().map(TlValue::Bytes).collect()),
    Vec<Tl> => |v| TlValue::Vec(v.into_iter().map(|t| TlValue::Object(t.into_object())).collect()),
    Vec<TlValue> => |v| TlValue::Vec(v),
    Tl => |v| TlValue::Object(v.into_object()),
    TlObject => |v| TlValue::Object(v),
    TlValue => |v| v,
}

impl<T: IntoTl> IntoTl for Option<T> {
    fn into_tl(self) -> Option<TlValue> {
        self.and_then(IntoTl::into_tl)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tl::{encode_messages_get_dialogs, encode_messages_search_global, InputPeer, TlReader};

    #[test]
    fn calls_have_the_bytes_of_the_handwritten_encoders() {
        let dialogs = call("messages.getDialogs")
            .arg("offset_peer", tl("inputPeerEmpty"))
            .arg("limit", 45)
            .encode()
            .unwrap();
        assert_eq!(encode_messages_get_dialogs(45, None), dialogs);

        let search = call("messages.searchGlobal")
            .arg("q", "ferro")
            .arg("filter", tl("inputMessagesFilterEmpty"))
            .arg("offset_peer", tl("inputPeerEmpty"))
            .arg("limit", 20)
            .encode()
            .unwrap();
        assert_eq!(encode_messages_search_global("ferro", 20), search);

        let mut expected = TlWriter::new();
        InputPeer::User { user_id: 7, access_hash: 9 }.write(&mut expected);
        let peer = tl("inputPeerUser").arg("user_id", 7).arg("access_hash", 9i64).encode().unwrap();
        assert_eq!(expected.into_bytes(), peer);
    }

    #[test]
    fn what_is_encoded_decodes_to_the_same_fields() {
        let bytes = tl("message")
            .flag("out", true)
            .arg("id", 41)
            .arg("peer_id", tl("peerChannel").arg("channel_id", 12i64))
            .arg("date", 1_700_000_000)
            .arg("message", "bold text")
            .arg("entities", vec![tl("messageEntityBold").arg("offset", 0).arg("length", 4)])
            .arg("views", 900)
            .encode()
            .unwrap();
        let mut reader = TlReader::new(&bytes);
        let value = reader.read_boxed().unwrap();
        assert_eq!(0, reader.remaining());
        let message = value.as_obj().unwrap();
        assert!(message.flag("out"));
        assert!(!message.flag("silent"));
        assert_eq!(Some(900), message.int("views"));
        assert_eq!(Some(12), message.obj("peer_id").unwrap().long("channel_id"));
        assert_eq!(Some(4), message.vec("entities")[0].as_obj().unwrap().int("length"));
        assert_eq!(None, message.get("media").map(|_| ()));
    }

    #[test]
    fn mistakes_are_reported() {
        assert!(call("messages.noSuchMethod").encode().is_err());
        assert!(call("messages.getHistory").arg("limit", 1).encode().unwrap_err().contains("peer"));
        assert!(tl("peerUser").arg("userid", 1i64).encode().unwrap_err().contains("userid"));
    }

    #[test]
    fn vectors_of_numbers_are_results_too() {
        let mut writer = TlWriter::new();
        writer.write_vec_i64(&[5, 6, 7]);
        let bytes = writer.into_bytes();
        let value = TlReader::new(&bytes).read_boxed().unwrap();
        let numbers: Vec<i64> = value.as_vec().unwrap().iter().filter_map(TlValue::as_long).collect();
        assert_eq!(vec![5, 6, 7], numbers);
    }
}
