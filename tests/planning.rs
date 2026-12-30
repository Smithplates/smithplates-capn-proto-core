use std::process::Command;

use serde_json::{Value, json};
use smithplates_capn_proto_core::{DefaultValue, Kind, MAX_FIELDS, Plan, Presence};

const ROOT: &str = "demo#Record";
const SCHEMA: &str = "smithplates.capnp#schema";
const ORDINAL: &str = "smithplates.capnp#ordinal";
const DEFAULT: &str = "smithy.api#default";
const REQUIRED: &str = "smithy.api#required";
const SENSITIVE: &str = "smithy.api#sensitive";

fn member(target: &str, ordinal: usize) -> Value {
    json!({"target": target, "traits": {ORDINAL: ordinal}})
}

fn model() -> Value {
    json!({
        "smithy": "2.0",
        "shapes": {
            ROOT: {
                "type": "structure",
                "traits": {SCHEMA: {"id": "0xeedcba9876543210"}},
                "members": {
                    "zeta": member("smithy.api#String", 0),
                    "alpha": member("demo#Count", 1)
                }
            },
            "demo#Count": {"type": "integer"},
            "other#Operation": {"type": "operation", "output": {"target": "smithy.api#Unit"}}
        }
    })
}

fn plan(model: &Value) -> anyhow::Result<Plan> {
    Plan::from_json(&serde_json::to_vec(model)?, ROOT)
}

fn rejects(model: Value, expected: &str) {
    let message = format!("{:#}", plan(&model).unwrap_err());
    assert!(message.contains(expected), "{message}: expected {expected}");
}

#[test]
fn sorted_by_explicit_ordinals_across_projections() {
    let mut ast = model();
    let plan1 = plan(&ast).unwrap();
    assert_eq!(plan1.file_id(), 0xeedcba9876543210);
    assert_eq!(plan1.name(), "Record");
    assert_eq!(plan1.fields()[0].name, "zeta");
    assert_eq!(plan1.fields()[1].kind, Kind::Int32);
    assert_eq!(plan1.fields()[1].presence, Presence::Optional);
    assert!(plan1.fields()[1].wrapped());
    let a = &ast["shapes"][ROOT]["members"]["alpha"];
    let z = &ast["shapes"][ROOT]["members"]["zeta"];
    let reversed = ast.to_string().replace(
        &format!("\"alpha\":{a},\"zeta\":{z}"),
        &format!("\"zeta\":{z},\"alpha\":{a}"),
    );
    assert_ne!(reversed, ast.to_string());
    assert_eq!(Plan::from_json(reversed.as_bytes(), ROOT).unwrap(), plan1);
    ast["shapes"][ROOT]["members"]["added"] = member("smithy.api#Integer", 2);
    let plan2 = plan(&ast).unwrap();
    assert_eq!(plan1.fields(), &plan2.fields()[..2]);
    assert_eq!(plan2.schema().matches("struct Int32Value").count(), 1);
}

#[test]
fn absent_defaults_and_widths_are_explicit() {
    let mut ast = model();
    let fields = &mut ast["shapes"][ROOT]["members"];
    *fields = json!({});
    for (i, (name, default)) in [
        ("Boolean", json!(true)),
        ("Byte", json!(-128)),
        ("Short", json!(32767)),
        ("Integer", json!(-2147483648_i64)),
        ("Long", json!(i64::MAX)),
        ("Float", json!(0.0)),
        ("Double", json!(0)),
        ("String", json!("")),
        ("Blob", json!("")),
    ]
    .into_iter()
    .enumerate()
    {
        let mut m = member(&format!("smithy.api#{name}"), i);
        m["traits"][DEFAULT] = default;
        fields[format!("f{i}")] = m;
    }
    fields["must"] = member("demo#Count", 9);
    fields["must"]["traits"][REQUIRED] = json!({});
    fields["maybe"] = member("smithy.api#String", 10);
    fields["maybe"]["traits"][DEFAULT] = Value::Null;

    let p = plan(&ast).unwrap();
    assert_eq!(
        p.fields()[4].presence,
        Presence::Default(DefaultValue::Integer(i64::MAX))
    );
    assert_eq!(p.fields()[9].presence, Presence::Required);
    assert!(p.fields()[9].wrapped());
    assert_eq!(p.fields()[10].presence, Presence::Optional);
    assert_eq!(
        p.schema(),
        r#"@0xeedcba9876543210;

struct Record {
  f0 @0 :Bool = true; # default: true
  f1 @1 :Int8 = -128; # default: -128
  f2 @2 :Int16 = 32767; # default: 32767
  f3 @3 :Int32 = -2147483648; # default: -2147483648
  f4 @4 :Int64 = 9223372036854775807; # default: 9223372036854775807
  f5 @5 :Float32; # default: 0
  f6 @6 :Float64; # default: 0
  f7 @7 :Text; # default: empty string
  f8 @8 :Data; # default: empty blob
  must @9 :Int32Value; # required: null is invalid
  maybe @10 :Text; # optional: null means absent
}

struct Int32Value {
  value @0 :Int32;
}
"#
    );
}

#[test]
fn rejects_sensitive_declarations_only_on_the_selected_path() {
    let mut ast = model();
    ast["shapes"]["other#Secret"] = json!({"type":"string", "traits":{SENSITIVE:{}}});
    let original = plan(&model()).unwrap();
    assert_eq!(plan(&ast).unwrap(), original);

    ast["shapes"][ROOT]["traits"][SENSITIVE] = json!({});
    rejects(
        ast,
        "root demo#Record: unsupported trait smithy.api#sensitive",
    );

    let mut ast = model();
    ast["shapes"][ROOT]["members"]["zeta"]["traits"][SENSITIVE] = json!({});
    rejects(
        ast,
        "demo#Record$zeta: unsupported trait smithy.api#sensitive",
    );

    for (id, ty) in [("demo#Count", "integer"), ("smithy.api#String", "string")] {
        let mut ast = model();
        ast["shapes"][id] = json!({"type": ty});
        assert_eq!(plan(&ast).unwrap(), original);
        ast["shapes"][id]["traits"][SENSITIVE] = json!({});
        rejects(
            ast,
            &format!("target {id}: unsupported trait smithy.api#sensitive"),
        );
    }
}

#[test]
fn rejects_missing_duplicate_gapped_and_invalid_ordinals() {
    let mut ast = model();
    ast["shapes"][ROOT]["members"]["alpha"]["traits"] = json!({});
    rejects(ast, "demo#Record$alpha: missing @ordinal");
    for invalid in [
        json!(-1),
        json!(65536),
        json!(1.0),
        json!("1"),
        json!(null),
        json!(true),
    ] {
        let mut ast = model();
        ast["shapes"][ROOT]["members"]["alpha"]["traits"][ORDINAL] = invalid;
        rejects(ast, "invalid @ordinal");
    }
    for (field, ordinal, message) in [
        ("alpha", 0, "duplicate ordinal 0"),
        ("alpha", 5, "expected @1"),
        ("zeta", 2, "expected @0"),
    ] {
        let mut ast = model();
        ast["shapes"][ROOT]["members"][field]["traits"][ORDINAL] = json!(ordinal);
        rejects(ast, message);
    }
}

#[test]
fn validates_file_ids_and_schema_shape() {
    let mut ast = model();
    ast["shapes"][ROOT]["traits"] = json!({});
    rejects(ast, "missing @schema");
    for invalid in [
        json!({"id":"0x7fffffffffffffff"}),
        json!({"id":"0x8ffffffffffffff"}),
        json!({"id":"0xf00000000000000g"}),
        json!({"id":"ffffffffffffffff"}),
        json!({"id":"0xffffffffffffffff0"}),
        json!({"id":u64::MAX}),
        json!({"id":"0xffffffffffffffff","extra":true}),
        json!(["0xffffffffffffffff"]),
    ] {
        let mut ast = model();
        ast["shapes"][ROOT]["traits"][SCHEMA] = invalid;
        rejects(ast, "invalid @schema");
    }
    let mut ast = model();
    ast["shapes"][ROOT]["traits"][SCHEMA]["id"] = json!("0x800000000000000A");
    assert!(
        plan(&ast)
            .unwrap()
            .schema()
            .starts_with("@0x800000000000000a;")
    );
}

#[test]
fn rejects_unsupported_shapes_names_and_references() {
    for target in [
        "demo#Unknown",
        "demo#Record",
        "String",
        "demo#Record$a",
        "smithy.api#integer",
        "smithy.api#BigInteger",
        "smithy.api#Document",
        "smithy.api#Timestamp",
    ] {
        let mut ast = model();
        ast["shapes"][ROOT]["members"]["alpha"]["target"] = json!(target);
        rejects(ast, "demo#Record$alpha");
    }
    for ty in [
        "structure",
        "union",
        "list",
        "map",
        "enum",
        "intEnum",
        "bigDecimal",
    ] {
        let mut ast = model();
        ast["shapes"]["demo#Count"]["type"] = json!(ty);
        rejects(ast, "unsupported type");
    }
    for name in ["Snake", "bad_name", "", "é", "x; }", "3abc", "zeTa"] {
        let mut ast = model();
        ast["shapes"][ROOT]["members"][name] = member("smithy.api#String", 2);
        assert!(plan(&ast).is_err(), "{name}");
    }
    for root in [
        "demo#record",
        "demo#Int8Value",
        "demo#Text",
        ".#Name",
        "demo#Name_",
    ] {
        let mut ast = model();
        ast["shapes"][root] = ast["shapes"][ROOT].take();
        assert!(
            Plan::from_json(ast.to_string().as_bytes(), root).is_err(),
            "{root}"
        );
    }
    let mut ast = model();
    ast["shapes"][ROOT]["members"] = json!({});
    rejects(ast.clone(), "expected 1..=");
    for i in 0..=MAX_FIELDS {
        ast["shapes"][ROOT]["members"][format!("field{i}")] = member("demo#Count", i);
    }
    rejects(ast, "expected 1..=");
}

#[test]
fn refuses_ambiguous_presence_or_lossy_defaults() {
    for (target, value) in [
        ("Byte", json!(128)),
        ("Short", json!(-32769)),
        ("Integer", json!(1.2)),
        ("Long", json!(u64::MAX)),
        ("Boolean", json!(0)),
        ("Float", json!(1)),
        ("Double", json!("NaN")),
        ("String", json!("x")),
        ("Blob", json!("AQ==")),
    ] {
        let mut ast = model();
        let field = &mut ast["shapes"][ROOT]["members"]["alpha"];
        field["target"] = json!(format!("smithy.api#{target}"));
        field["traits"][DEFAULT] = value;
        rejects(ast, "invalid @default");
    }
    for traits in [
        json!({ORDINAL:1, REQUIRED:{}, DEFAULT:0}),
        json!({ORDINAL:1, REQUIRED:[]}),
        json!({ORDINAL:1, "smithy.api#clientOptional":{}}),
        json!({ORDINAL:1, SCHEMA:{}}),
    ] {
        let mut ast = model();
        ast["shapes"][ROOT]["members"]["alpha"]["traits"] = traits;
        rejects(ast, "demo#Record$alpha");
    }
    for key in [
        DEFAULT,
        "smithy.api#enum",
        "smithy.api#streaming",
        "smithplates.capnp#unknown",
    ] {
        let mut ast = model();
        ast["shapes"]["demo#Count"]["traits"] = json!({key: {}});
        rejects(ast, "unsupported trait");
    }
}

#[test]
fn malformed_models_fail_closed() {
    let mut ast = model();
    ast["smithy"] = json!("1.0");
    rejects(ast, "Smithy 2.0");
    let duplicate = model().to_string().replace(
        "\"smithplates.capnp#ordinal\":1",
        "\"smithplates.capnp#ordinal\":4,\"smithplates.capnp#ordinal\":1",
    );
    let err = Plan::from_json(duplicate.as_bytes(), ROOT).unwrap_err();
    assert!(format!("{err:#}").contains("duplicate key"));
    let mut ast = model();
    ast["shapes"][ROOT]["mixins"] = json!([{"target":"demo#Mixin"}]);
    rejects(ast, "unsupported shape");
}

#[test]
#[ignore = "requires the Smithy and Cap'n Proto CLIs"]
fn assemble_and_compile_example() {
    let output = Command::new("smithy")
        .args(["ast", "--no-config", "models", "examples/record.smithy"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let plan = Plan::from_json(&output.stdout, ROOT).unwrap();
    assert_eq!(plan.schema(), include_str!("../examples/record.capnp"));
    let compiled = Command::new("capnp")
        .args(["compile", "-o-", "examples/record.capnp"])
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    assert!(!compiled.stdout.is_empty());
}
