use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde::de::{self, DeserializeOwned, MapAccess, Visitor};
use serde_json::value::RawValue;

use crate::{DefaultValue, Field, Kind, MAX_FIELDS, Plan, Presence};

const SCHEMA: &str = "smithplates.capnp#schema";
const ORDINAL: &str = "smithplates.capnp#ordinal";
const DEFAULT: &str = "smithy.api#default";
const REQUIRED: &str = "smithy.api#required";

const RESERVED: &[&str] = &[
    "Void",
    "Bool",
    "Int8",
    "Int16",
    "Int32",
    "Int64",
    "UInt8",
    "UInt16",
    "UInt32",
    "UInt64",
    "Float32",
    "Float64",
    "Text",
    "Data",
    "List",
    "AnyPointer",
    "AnyStruct",
    "AnyList",
    "Capability",
    "BoolValue",
    "Int8Value",
    "Int16Value",
    "Int32Value",
    "Int64Value",
    "Float32Value",
    "Float64Value",
];

// Delay decoding unrelated shapes and keep numeric trait literals exact.
type Table = BTreeMap<String, Box<RawValue>>;

fn table<'de, D: de::Deserializer<'de>>(de: D) -> Result<Table, D::Error> {
    struct Unique;
    impl<'de> Visitor<'de> for Unique {
        type Value = Table;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an object with unique keys")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Table, A::Error> {
            let mut entries = Table::new();
            while let Some(key) = map.next_key::<String>()? {
                if entries.contains_key(&key) {
                    return Err(de::Error::custom(format!("duplicate key: {key}")));
                }
                entries.insert(key, map.next_value()?);
            }
            Ok(entries)
        }
    }
    de.deserialize_map(Unique)
}

#[derive(Deserialize)]
struct Model {
    smithy: String,
    #[serde(deserialize_with = "table")]
    shapes: Table,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Shape {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default, deserialize_with = "table")]
    members: Table,
    #[serde(default, deserialize_with = "table")]
    traits: Table,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Member {
    target: String,
    #[serde(default, deserialize_with = "table")]
    traits: Table,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Schema {
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Required {}

// Serde also accepts an array of positional fields for a struct.
fn object<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    ensure!(
        bytes.trim_ascii_start().starts_with(b"{"),
        "expected an object"
    );
    Ok(serde_json::from_slice(bytes)?)
}

pub(super) fn plan(ast: &[u8], root: &str) -> Result<Plan> {
    let model: Model = object(ast).context("invalid Smithy JSON AST")?;
    ensure!(model.smithy == "2.0", "expected Smithy 2.0");
    model.plan(root).with_context(|| format!("root {root}"))
}

impl Model {
    fn shape(&self, id: &str) -> Result<Shape> {
        let raw = self
            .shapes
            .get(id)
            .with_context(|| format!("unknown shape {id}"))?;
        object(raw.get().as_bytes()).with_context(|| format!("unsupported shape {id}"))
    }

    fn plan(&self, root: &str) -> Result<Plan> {
        let name = shape_name(root)?;
        check_name(name, true)?;
        ensure!(!RESERVED.contains(&name), "reserved wire type name {name}");
        let shape = self.shape(root)?;
        ensure!(shape.kind == "structure", "expected a structure");
        check_traits(&shape.traits, &[SCHEMA])?;
        let schema = shape.traits.get(SCHEMA).context("missing @schema")?;
        let Schema { id } = object(schema.get().as_bytes()).context("invalid @schema")?;
        let file_id = id
            .strip_prefix("0x")
            .filter(|s| s.len() == 16 && s.bytes().all(|c| c.is_ascii_hexdigit()))
            .and_then(|s| u64::from_str_radix(s, 16).ok())
            .filter(|n| *n >= 1 << 63)
            .context("invalid @schema id: expected 0x plus 16 hex digits with high bit set")?;
        ensure!(
            (1..=MAX_FIELDS).contains(&shape.members.len()),
            "expected 1..={MAX_FIELDS} members"
        );

        let mut fields = Vec::with_capacity(shape.members.len());
        let mut names = BTreeSet::new();
        for (name, raw) in shape.members {
            ensure!(
                names.insert(name.to_ascii_lowercase()),
                "ambiguous field {name}"
            );
            let field = self
                .field(&name, &raw)
                .with_context(|| format!("{root}${name}"))?;
            fields.push(field);
        }
        fields.sort_by_key(|f| f.ordinal);
        for (a, b) in fields.iter().zip(fields.iter().skip(1)) {
            ensure!(
                a.ordinal != b.ordinal,
                "duplicate ordinal {}: {} and {}",
                a.ordinal,
                a.name,
                b.name
            );
        }
        for (index, field) in fields.iter().enumerate() {
            ensure!(
                usize::from(field.ordinal) == index,
                "ordinal gap: expected @{index}, found @{} on {}",
                field.ordinal,
                field.name
            );
        }
        Ok(Plan {
            file_id,
            name: name.into(),
            fields,
        })
    }

    fn field(&self, name: &str, raw: &RawValue) -> Result<Field> {
        check_name(name, false)?;
        let member: Member = object(raw.get().as_bytes()).context("invalid member")?;
        let traits = member.traits;
        check_traits(&traits, &[ORDINAL, REQUIRED, DEFAULT])?;
        let ordinal = traits.get(ORDINAL).context("missing @ordinal")?;
        let ordinal: u16 = serde_json::from_str(ordinal.get()).context("invalid @ordinal")?;
        let kind = self
            .kind(&member.target)
            .with_context(|| format!("target {}", member.target))?;
        let presence = if let Some(required) = traits.get(REQUIRED) {
            object::<Required>(required.get().as_bytes()).context("invalid @required")?;
            ensure!(
                !traits.contains_key(DEFAULT),
                "@required conflicts with @default"
            );
            Presence::Required
        } else if let Some(value) = traits.get(DEFAULT).filter(|v| v.get() != "null") {
            Presence::Default(default_value(kind, value.get()).context("invalid @default")?)
        } else {
            Presence::Optional
        };
        Ok(Field {
            name: name.into(),
            ordinal,
            kind,
            presence,
        })
    }

    fn kind(&self, target: &str) -> Result<Kind> {
        let name = shape_name(target)?;
        let ty = if target.starts_with("smithy.api#") {
            // A projection can include explicit prelude declarations with applied traits.
            if self.shapes.contains_key(target) {
                check_traits(&self.shape(target)?.traits, &[])?;
            }
            ensure!(
                name.starts_with(|c: char| c.is_ascii_uppercase()),
                "invalid prelude shape"
            );
            let mut ty = name.to_owned();
            ty[..1].make_ascii_lowercase();
            ty
        } else {
            let shape = self.shape(target)?;
            check_traits(&shape.traits, &[])?;
            ensure!(
                shape.members.is_empty(),
                "expected primitive, found {}",
                shape.kind
            );
            shape.kind
        };
        Ok(match ty.as_str() {
            "boolean" => Kind::Bool,
            "byte" => Kind::Int8,
            "short" => Kind::Int16,
            "integer" => Kind::Int32,
            "long" => Kind::Int64,
            "float" => Kind::Float32,
            "double" => Kind::Float64,
            "string" => Kind::Text,
            "blob" => Kind::Data,
            _ => bail!("unsupported type {ty}"),
        })
    }
}

fn shape_name(id: &str) -> Result<&str> {
    fn identifier(s: &str) -> bool {
        s.trim_start_matches('_')
            .starts_with(|c: char| c.is_ascii_alphabetic())
            && s.bytes().all(|c| c == b'_' || c.is_ascii_alphanumeric())
    }
    let (ns, name) = id
        .split_once('#')
        .context("expected an absolute shape ID")?;
    ensure!(
        ns.split('.').all(identifier) && identifier(name),
        "invalid shape ID {id}"
    );
    Ok(name)
}

fn check_name(name: &str, structure: bool) -> Result<()> {
    let initial = name.as_bytes().first().context("empty wire name")?;
    let valid = if structure {
        initial.is_ascii_uppercase()
    } else {
        initial.is_ascii_lowercase()
    };
    ensure!(
        valid && name.len() <= 128 && name.bytes().all(|c| c.is_ascii_alphanumeric()),
        "invalid wire name {name}"
    );
    Ok(())
}

fn check_traits(traits: &Table, allowed: &[&str]) -> Result<()> {
    for key in traits.keys().map(String::as_str) {
        if key.starts_with("smithplates.capnp#")
            || matches!(
                key,
                REQUIRED
                    | DEFAULT
                    | "smithy.api#sensitive"
                    | "smithy.api#clientOptional"
                    | "smithy.api#streaming"
                    | "smithy.api#enum"
                    | "smithy.api#mixin"
                    | "smithy.api#trait"
            )
        {
            ensure!(allowed.contains(&key), "unsupported trait {key}");
        }
    }
    Ok(())
}

fn default_value(kind: Kind, raw: &str) -> Result<DefaultValue> {
    Ok(match kind {
        Kind::Bool => DefaultValue::Bool(serde_json::from_str(raw)?),
        Kind::Int8 => DefaultValue::Integer(raw.parse::<i8>()?.into()),
        Kind::Int16 => DefaultValue::Integer(raw.parse::<i16>()?.into()),
        Kind::Int32 => DefaultValue::Integer(raw.parse::<i32>()?.into()),
        Kind::Int64 => DefaultValue::Integer(raw.parse()?),
        Kind::Float32 | Kind::Float64 if matches!(raw, "0" | "0.0") => DefaultValue::FloatZero,
        Kind::Text | Kind::Data if raw == "\"\"" => DefaultValue::Empty,
        _ => bail!("only zero float or empty text/data defaults are supported"),
    })
}
