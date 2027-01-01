//! Compiles `tl/mtproto.tl` and `tl/api.tl` into compact schema tables (`tl_schema_gen.rs`):
//! the constructors by id (for the decoder), the constructors by name and the functions by name
//! (for the encoder). One small interpreter reads the tables, so supporting a method of the API
//! costs no generated code.

use std::collections::{BTreeMap, HashMap};
use std::env;
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Debug)]
struct ParsedField {
    name: String,
    cond_slot: i8, // -1 if unconditional, else index of flags slot (0, 1, ...)
    cond_bit: u8,
    kind: FieldKindCode,
}

#[derive(Clone, Debug)]
enum FieldKindCode {
    Flags(u8),
    FlagTrue,
    Int,
    Long,
    Int128,
    Int256,
    Double,
    String,
    Bytes,
    Bool,
    BoxedObject,
    VecBoxed,
    VecInt,
    VecLong,
    VecString,
    VecBytes,
    VecBare(u32),
    Bare(u32),
}

struct ParsedCtor {
    id: u32,
    name: String,
    fields: Vec<ParsedField>,
}

/// Which declarations of a schema file are read.
#[derive(Clone, Copy, PartialEq)]
enum Section {
    Types,
    Functions,
}

fn parse_tl_file(
    src: &str,
    section: Section,
    bare_ids: &mut HashMap<String, u32>,
    out: &mut BTreeMap<u32, ParsedCtor>,
) {
    let mut in_functions = false;
    // First pass: collect constructor name -> id for bare type references (like future_salt)
    let mut raw_lines = Vec::new();
    for raw in src.lines() {
        let line = raw.split("//").next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line == "---functions---" {
            in_functions = true;
            continue;
        }
        if line == "---types---" {
            in_functions = false;
            continue;
        }
        if in_functions != (section == Section::Functions) {
            continue;
        }
        let line = line.trim_end_matches(';').trim();
        let Some((lhs, _rhs)) = line.split_once('=') else {
            continue;
        };
        let lhs = lhs.trim();
        let mut parts = lhs.split_whitespace();
        let Some(head) = parts.next() else {
            continue;
        };
        let Some((name, hex_id)) = head.split_once('#') else {
            continue;
        };
        let Ok(id) = u32::from_str_radix(hex_id, 16) else {
            continue;
        };
        if section == Section::Types {
            bare_ids.insert(name.to_string(), id);
        }
        raw_lines.push((id, name.to_string(), parts.map(|s| s.to_string()).collect::<Vec<_>>()));
    }

    for (id, name, tokens) in raw_lines {
        // Handled natively in TlReader
        if matches!(
            name.as_str(),
            "boolFalse"
                | "boolTrue"
                | "true"
                | "vector"
                | "null"
                | "gzip_packed"
                | "msg_container"
                | "rpc_result"
        ) {
            continue;
        }

        let mut flags_slots: HashMap<String, u8> = HashMap::new();
        let mut next_slot: u8 = 0;
        let mut fields = Vec::new();
        let mut skip_ctor = false;

        for tok in tokens {
            if tok.starts_with('{') && tok.ends_with('}') {
                // Generic type parameter like {t:Type}
                continue;
            }
            if tok == "#" || tok == "[" || tok == "]" {
                skip_ctor = true;
                break;
            }
            let Some((fname, ftype_raw)) = tok.split_once(':') else {
                continue;
            };
            let (cond_slot, cond_bit, ftype) = if let Some((cond, inner)) = ftype_raw.split_once('?') {
                let Some((flag_name, bit_str)) = cond.split_once('.') else {
                    skip_ctor = true;
                    break;
                };
                let slot = *flags_slots.get(flag_name).unwrap_or(&0) as i8;
                let bit = bit_str.parse::<u8>().unwrap_or(0);
                (slot, bit, inner)
            } else {
                (-1i8, 0u8, ftype_raw)
            };

            let kind = if ftype == "#" {
                let slot = next_slot;
                next_slot += 1;
                flags_slots.insert(fname.to_string(), slot);
                FieldKindCode::Flags(slot)
            } else if ftype == "true" {
                FieldKindCode::FlagTrue
            } else if ftype == "int" {
                FieldKindCode::Int
            } else if ftype == "long" {
                FieldKindCode::Long
            } else if ftype == "int128" {
                FieldKindCode::Int128
            } else if ftype == "int256" {
                FieldKindCode::Int256
            } else if ftype == "double" {
                FieldKindCode::Double
            } else if ftype == "string" {
                FieldKindCode::String
            } else if ftype == "bytes" {
                FieldKindCode::Bytes
            } else if ftype == "Bool" {
                FieldKindCode::Bool
            } else if let Some(inner) = ftype
                .strip_prefix("Vector<")
                .or_else(|| ftype.strip_prefix("vector<"))
                .and_then(|s| s.strip_suffix('>'))
            {
                let bare_vec = ftype.starts_with("vector<");
                let inner_clean = inner.trim_start_matches('%');
                match inner_clean {
                    "int" => FieldKindCode::VecInt,
                    "long" => FieldKindCode::VecLong,
                    "string" => FieldKindCode::VecString,
                    "bytes" => FieldKindCode::VecBytes,
                    other => {
                        if bare_vec {
                            if let Some(&bid) = bare_ids.get(other) {
                                FieldKindCode::VecBare(bid)
                            } else {
                                FieldKindCode::VecBoxed
                            }
                        } else {
                            FieldKindCode::VecBoxed
                        }
                    }
                }
            } else if let Some(bare_name) = ftype.strip_prefix('%') {
                if let Some(&bid) = bare_ids.get(bare_name) {
                    FieldKindCode::Bare(bid)
                } else {
                    FieldKindCode::BoxedObject
                }
            } else if ftype.chars().next().is_some_and(|c| c.is_ascii_lowercase())
                && !ftype.contains('.')
            {
                if let Some(&bid) = bare_ids.get(ftype) {
                    FieldKindCode::Bare(bid)
                } else {
                    FieldKindCode::BoxedObject
                }
            } else {
                FieldKindCode::BoxedObject
            };

            fields.push(ParsedField {
                name: fname.to_string(),
                cond_slot,
                cond_bit,
                kind,
            });
        }

        if !skip_ctor {
            out.entry(id).or_insert(ParsedCtor { id, name, fields });
        }
    }
}

fn format_kind(k: &FieldKindCode) -> String {
    match k {
        FieldKindCode::Flags(s) => format!("SchemaFieldKind::Flags({s})"),
        FieldKindCode::FlagTrue => "SchemaFieldKind::FlagTrue".to_string(),
        FieldKindCode::Int => "SchemaFieldKind::Int".to_string(),
        FieldKindCode::Long => "SchemaFieldKind::Long".to_string(),
        FieldKindCode::Int128 => "SchemaFieldKind::Int128".to_string(),
        FieldKindCode::Int256 => "SchemaFieldKind::Int256".to_string(),
        FieldKindCode::Double => "SchemaFieldKind::Double".to_string(),
        FieldKindCode::String => "SchemaFieldKind::String".to_string(),
        FieldKindCode::Bytes => "SchemaFieldKind::Bytes".to_string(),
        FieldKindCode::Bool => "SchemaFieldKind::Bool".to_string(),
        FieldKindCode::BoxedObject => "SchemaFieldKind::BoxedObject".to_string(),
        FieldKindCode::VecBoxed => "SchemaFieldKind::VecBoxed".to_string(),
        FieldKindCode::VecInt => "SchemaFieldKind::VecInt".to_string(),
        FieldKindCode::VecLong => "SchemaFieldKind::VecLong".to_string(),
        FieldKindCode::VecString => "SchemaFieldKind::VecString".to_string(),
        FieldKindCode::VecBytes => "SchemaFieldKind::VecBytes".to_string(),
        FieldKindCode::VecBare(id) => format!("SchemaFieldKind::VecBare(0x{id:08x})"),
        FieldKindCode::Bare(id) => format!("SchemaFieldKind::Bare(0x{id:08x})"),
    }
}

fn write_table<'a>(code: &mut String, name: &str, rows: impl Iterator<Item = &'a ParsedCtor>) {
    code.push_str(&format!("pub static {name}: &[SchemaCtor] = &[\n"));
    for ctor in rows {
        code.push_str(&format!(
            "    SchemaCtor {{ id: 0x{:08x}, name: {:?}, fields: &[\n",
            ctor.id, ctor.name
        ));
        for f in &ctor.fields {
            code.push_str(&format!(
                "        SchemaField {{ name: {:?}, cond_slot: {}, cond_bit: {}, kind: {} }},\n",
                f.name,
                f.cond_slot,
                f.cond_bit,
                format_kind(&f.kind)
            ));
        }
        code.push_str("    ] },\n");
    }
    code.push_str("];\n");
}

fn main() {
    println!("cargo:rerun-if-changed=tl/mtproto.tl");
    println!("cargo:rerun-if-changed=tl/api.tl");

    let mtproto_src = fs::read_to_string("tl/mtproto.tl").expect("read tl/mtproto.tl");
    let api_src = fs::read_to_string("tl/api.tl").expect("read tl/api.tl");

    let layer = api_src
        .lines()
        .find_map(|l| l.trim().strip_prefix("// LAYER "))
        .and_then(|s| s.trim().parse::<i32>().ok())
        .unwrap_or(222);

    let mut bare_ids = HashMap::new();
    let mut ctors = BTreeMap::new();
    parse_tl_file(&mtproto_src, Section::Types, &mut bare_ids, &mut ctors);
    parse_tl_file(&api_src, Section::Types, &mut bare_ids, &mut ctors);
    let mut functions = BTreeMap::new();
    parse_tl_file(&api_src, Section::Functions, &mut bare_ids, &mut functions);

    let mut code = String::with_capacity(256 * 1024);
    code.push_str(&format!("pub const TELEGRAM_LAYER: i32 = {layer};\n\n"));
    code.push_str(
        "#[derive(Clone, Copy, Debug)]\n\
         pub enum SchemaFieldKind {\n\
             Flags(u8),\n\
             FlagTrue,\n\
             Int,\n\
             Long,\n\
             Int128,\n\
             Int256,\n\
             Double,\n\
             String,\n\
             Bytes,\n\
             Bool,\n\
             BoxedObject,\n\
             VecBoxed,\n\
             VecInt,\n\
             VecLong,\n\
             VecString,\n\
             VecBytes,\n\
             VecBare(u32),\n\
             Bare(u32),\n\
         }\n\n\
         #[derive(Clone, Copy, Debug)]\n\
         pub struct SchemaField {\n\
             pub name: &'static str,\n\
             pub cond_slot: i8,\n\
             pub cond_bit: u8,\n\
             pub kind: SchemaFieldKind,\n\
         }\n\n\
         #[derive(Clone, Copy, Debug)]\n\
         pub struct SchemaCtor {\n\
             pub id: u32,\n\
             pub name: &'static str,\n\
             pub fields: &'static [SchemaField],\n\
         }\n\n",
    );

    write_table(&mut code, "SCHEMA_CTORS", ctors.values());

    // Indices into `SCHEMA_CTORS`, sorted by the name of the constructor.
    let mut by_name: Vec<(usize, &str)> =
        ctors.values().enumerate().map(|(index, ctor)| (index, ctor.name.as_str())).collect();
    by_name.sort_by(|a, b| a.1.cmp(b.1));
    code.push_str("pub static SCHEMA_CTORS_BY_NAME: &[u16] = &[");
    for (index, _) in &by_name {
        code.push_str(&format!("{index},"));
    }
    code.push_str("];\n");

    // The functions, sorted by name.
    let mut sorted: Vec<&ParsedCtor> = functions.values().collect();
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    write_table(&mut code, "SCHEMA_FUNCTIONS", sorted.into_iter());

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    fs::write(out_dir.join("tl_schema_gen.rs"), code).expect("write tl_schema_gen.rs");
}
