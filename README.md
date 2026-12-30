# smithplates-capn-proto-core

Turn one Smithy 2.0 structure into a deterministic Cap'n Proto schema. The
[model package](models/smithplates.capnp.smithy) defines two traits. The Rust
library validates the projection and supplies the same wire plan to each
language generator.

## Try the model

Import `models/smithplates.capnp.smithy` into the Smithy build. The
[example](examples/record.smithy) uses this contract:

```smithy
$version: "2"
namespace demo

use smithplates.capnp#ordinal
use smithplates.capnp#schema

integer Count

@schema(id: "0xeedcba9876543210")
structure Record {
    @ordinal(0) @required title: String
    @ordinal(1) count: Count = 7
    @ordinal(2) isActive: Boolean
    @ordinal(3) payload: Blob
}
```

With the Smithy CLI, Rust 1.101.0 and `capnp` on `PATH`:

```sh
mkdir -p build
smithy ast --no-config models examples/record.smithy > build/model.json
cargo run --locked --quiet --example schema < build/model.json > build/record.capnp
diff -u examples/record.capnp build/record.capnp
capnp compile -o- build/record.capnp > /dev/null
```

`examples/smithy-build.json` also defines the import and source for
`rusty-smithy validate --config examples/smithy-build.json`.

## Library

```rust
use smithplates_capn_proto_core::Plan;

fn schema(ast: &[u8]) -> anyhow::Result<String> {
    let plan = Plan::from_json(ast, "demo#Record")?;
    Ok(plan.schema())
}
```

`Plan::file_id`, `name` and `fields` expose the validated ID, wire type
name and fields in ordinal order. Each field has a kind, presence rule and
`wrapped()` flag. `MODEL` contains the Smithy IDL. Planning runs in process.

## Wire contract

Select an absolute structure ID in an assembled, flattened Smithy 2.0 JSON
AST. Only the selected structure and its primitive targets are mapped.

| Smithy target or named primitive | Cap'n Proto kind |
| --- | --- |
| Boolean | Bool |
| Byte, Short, Integer, Long | Int8, Int16, Int32, Int64 |
| Float, Double | Float32, Float64 |
| String, Blob | Text, Data |

- **Required** (`@required`): the pointer must be present, even for zero,
  false or empty data.
- **Optional** (no default or a null default): a null pointer means absent.
- **Defaulted**: store the kind directly. Supported member defaults are
  booleans, signed integers within the target width, zero floats (`0` or
  `0.0`), and empty text or blobs. Missing fields decode to their default.
  Combining `@required` and `@default` is an error.

Text and Data already have pointers. To preserve presence, required and
optional numbers and booleans use a one-field struct, e.g.
`struct BoolValue { value @0 :Bool; }`. Independent readers must check the
pointer before reading its value. Each Smithy field in the
[schema](examples/record.capnp) has a comment describing its presence rule
or default. These comments leave the binary layout unchanged.

Planning rejects `@sensitive` on the selected structure, its members and
their primitive targets, including named aliases. Generated debug output
and public bindings can expose field values.

The initial mapping supports 1–256 members. Structure names start with an
uppercase ASCII letter and field names with a lowercase one. Use ASCII letters
and digits, at most 128 characters. Wire primitives and wrapper names are
reserved. Field names must be distinct ignoring case.

Nested structures, collections, enums, unions, documents, timestamps,
arbitrary-precision numbers, streaming, mixins, target defaults and
`@clientOptional` are unsupported. Assemble and validate Smithy first.
Application constraints such as `@length`, `@range` and `@pattern` remain
the caller's responsibility.

## Evolution

1. Allocate a unique file ID once with `capnp id`. Use the `0x` prefix and
   16 hex digits with the high bit set. Keep the file ID and root name stable.
2. Give each member an explicit, permanent `@ordinal`, consecutive from
   zero. Reordering declarations leaves the schema unchanged.
3. Append optional or defaulted fields at the next ordinal. Older readers
   skip these fields. New readers recover absence or defaults from old data.
4. Keep existing ordinals, types, presence and defaults. Deprecate fields
   in place. Use a new file ID for a breaking redesign.

Tightening presence is incompatible. For example, making an optional field
required rejects older messages that omit it, even with identical field
types and ordinals. The planner checks one projection. Compare schemas,
including the presence comments, across releases.

## Verification and packaging

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked -- --include-ignored  # also assemble and compile with smithy and capnp
```

### Registry release

On PRs and manual runs, [Release](.github/workflows/release.yml) checks
`rusty-smithy.json` against the Cargo version, the empty dependency list
and the original `smithplates.capnp.smithy` bytes and SHA-256.
Before tagging the [Rust provider](https://github.com/Smithplates/smithplates-capn-proto-rust)
at `v0.1.0`, confirm that `Smithplates/smithplates-capn-proto-core:v0.1.0`
is selectable (`active` or `deprecated`) on the registry's `main` branch.

1. Keep `SMITHPLATES_RELEASES_ENABLED` unset until registry activation,
   immutable releases and protected `v*` tags are in place. Restrict both
   environments to those tags and require independent approval. Store
   `REGISTRY_ISSUE_TOKEN` only in `registry-request`, scoped to Issues write
   access on the registry alone.
2. With rollout approval, set the repository variable to `true`. Before tagging,
   verify the reviewed commit is in the first-parent history of `main`
   (`git fetch origin main` then `git log --first-parent FETCH_HEAD`).
   Create a protected `vX.Y.Z` tag matching `Cargo.toml` at that commit. Approve
   `plugin-release`, then `registry-request` to submit for catalog review.
   Only the first attempt can publish or submit.
3. On failure, inspect the release and uploads. Search open and closed requests.
   [Submit manually](https://github.com/Smithplates/rusty-smithy-plugin-registry/blob/main/docs/publisher.md)
   only for a verified release with no request. Never move tags or replace
   assets. Use a new version for changed bytes.
