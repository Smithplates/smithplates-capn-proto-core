//! Plan a single flat Cap'n Proto schema from an assembled Smithy 2.0 JSON AST.

mod smithy;

use std::collections::BTreeSet;
use std::fmt::Write;

/// The model asset for use by Smithy assemblers.
pub const MODEL: &str = include_str!("../models/smithplates.capnp.smithy");
pub const MAX_FIELDS: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Bool,
    Int8,
    Int16,
    Int32,
    Int64,
    Float32,
    Float64,
    Text,
    Data,
}

impl Kind {
    pub fn wire_name(self) -> &'static str {
        match self {
            Self::Bool => "Bool",
            Self::Int8 => "Int8",
            Self::Int16 => "Int16",
            Self::Int32 => "Int32",
            Self::Int64 => "Int64",
            Self::Float32 => "Float32",
            Self::Float64 => "Float64",
            Self::Text => "Text",
            Self::Data => "Data",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DefaultValue {
    Bool(bool),
    Integer(i64),
    FloatZero,
    Empty,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    Required,
    Optional,
    Default(DefaultValue),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub ordinal: u16,
    pub kind: Kind,
    pub presence: Presence,
}

impl Field {
    /// Native scalars have no presence bit. A one-field struct supplies a pointer.
    pub fn wrapped(&self) -> bool {
        !matches!(self.kind, Kind::Text | Kind::Data)
            && !matches!(self.presence, Presence::Default(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    file_id: u64,
    name: String,
    fields: Vec<Field>,
}

impl Plan {
    /// Select one absolute structure ID and validate its wire contract.
    pub fn from_json(ast: &[u8], root: &str) -> anyhow::Result<Self> {
        smithy::plan(ast, root)
    }

    pub fn file_id(&self) -> u64 {
        self.file_id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// In permanent ordinal order.
    pub fn fields(&self) -> &[Field] {
        &self.fields
    }

    /// Complete schema, including only the scalar wrappers in use.
    pub fn schema(&self) -> String {
        let mut out = format!("@{:#018x};\n\nstruct {} {{\n", self.file_id, self.name);
        let mut wrappers = BTreeSet::new();
        for field in &self.fields {
            let ty = field.kind.wire_name();
            write!(out, "  {} @{} :{ty}", field.name, field.ordinal).unwrap();
            if field.wrapped() {
                out.push_str("Value");
                wrappers.insert(ty);
            }
            match field.presence {
                Presence::Required => writeln!(out, "; # required: null is invalid"),
                Presence::Optional => writeln!(out, "; # optional: null means absent"),
                Presence::Default(DefaultValue::Bool(b)) => writeln!(out, " = {b}; # default: {b}"),
                Presence::Default(DefaultValue::Integer(n)) => {
                    writeln!(out, " = {n}; # default: {n}")
                }
                Presence::Default(DefaultValue::FloatZero) => writeln!(out, "; # default: 0"),
                Presence::Default(DefaultValue::Empty) if field.kind == Kind::Text => {
                    writeln!(out, "; # default: empty string")
                }
                Presence::Default(DefaultValue::Empty) => writeln!(out, "; # default: empty blob"),
            }
            .unwrap();
        }
        out.push_str("}\n");
        for ty in wrappers {
            writeln!(out, "\nstruct {ty}Value {{\n  value @0 :{ty};\n}}").unwrap();
        }
        out
    }
}
