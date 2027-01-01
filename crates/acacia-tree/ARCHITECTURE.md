# acacia-tree

Value-tree serialization for Rust script types under the rules of the
managed `TreeSerializer`: the same `AVAL` bytes, field order, reserved
keys, former names, versions, Strict and Lenient reads and error text, so
one logical type reads and writes the same file from Rust and C#.

Package: none. Zone: runtime.

## Responsibilities

- Owns the codec traits: `TreeCodec` for any stored value, `TreeObject`
  for a table of named fields (the shape the `#[serializable]` derive in
  `acacia-script-rs-derive` generates) and `TreeKey` for dictionary keys.
- Owns `TreeWriter`, `TreeReader` and `LoadMode`, and the reserved keys
  `$null` and `$version`.
- Owns the encodings of leaves, engine leaves (GUIDs, entities, asset
  references), `acacia-core`'s maths types, colours and `RangeInt`,
  arrays, sets, dictionaries and unit enums.
- Owns the data-asset read: `read_data_asset` reads an asset's fields
  Strict, without the root `type` (`DATA_TYPE_KEY`) that names the asset.
- Owns the hooks `SerializationCallbacks` and `Upgradable`, and
  `StoredFields` for upgrades. Each hook returns `Result<(), TreeError>`,
  and its error fails the read or write that ran it, as an exception of
  the C# hook does.
- Owns `via_serde`, which stores a type through its `serde` impls under
  the same read rules.
- Does no file I/O: it turns values into `Value` trees and `AVAL` bytes
  through `acacia-binary`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `write`, `write_table`, `read`, `read_into`, `read_data_asset`, `write_fields_with`, `read_fields_with` |
| `codec` | `TreeCodec`, `TreeObject`, `TreeKey`, `type_id`, `simple_name`, the object helpers |
| `writer` | `TreeWriter`, the reserved keys, `MAX_DEPTH`, set ordering |
| `reader` | `TreeReader`, `LoadMode`, version checks, the unknown-key check, key and table helpers |
| `leaves`, `values`, `math`, `collections`, `enums` | The stored forms and the strict conversions back |
| `upgrade` | `SerializationCallbacks`, `Upgradable`, `StoredFields` |
| `probe` | How the derive finds a type's optional hooks |
| `text` | How error messages name values, as the managed reader does |
| `error` | `TreeError`, a message with the path of the failing value, and `From<TreeError>` for `PersistenceError` |
| `via_serde` | The `serde` bridge; `src/via_serde/ser.rs` and `src/via_serde/de.rs` |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `TreeObject`: `NAME`, `FORMER_NAMES`, `VERSION`, `KEYS`, `FIELDS` and
  `TYPE_ID`, the XXH64 of `NAME` with seed 0, the id the managed side
  derives from the same name; `write_fields` and `read_fields`.
- `TreeReader`: one read in a `LoadMode`; `version` reads `$version` (the
  default when absent).
- `TreeWriter`: one write, with the nesting depth.

## Flow

`write` calls `write_fields` on the root: each field's `TreeCodec`
writes its value under the snake_case form of the field's name (the key
the managed codec writes for the C# field, which drops one leading
underscore, so `_sampleCount` and `SampleCount` both store as
`sample_count`), object fields land in UTF-8 key order, and `$version`
is added for a nondefault version. `read` decodes the table and calls `read_fields` on a default value: the version
check, the known fields by current or former name, the upgrade, then the
after-load hook, in the managed order.

## Invariants and decisions

1. A missing key keeps the field's current value. Strict fails the whole
   read on any broken value or unknown key, with its path; Lenient keeps
   the field and ignores unknown keys.
2. Former names are read, never written. A stored `$version` newer than
   the type's fails a Strict read.
3. An `Upgradable` type keeps the keys it does not know for its upgrade,
   so its Strict read does not reject them.
4. Sets are written in a canonical order and dictionaries by encoded key,
   so the bytes are deterministic.
5. Writes and reads follow at most `MAX_DEPTH` (64) levels of nesting,
   so a by-value cycle fails instead of recursing.
6. A data asset reads Strict. Reference objects (`$id`, `$type`, `$ref`)
   are a C# feature: a Rust Strict read fails on those keys as unknown.
7. Error text matches the C# `TreeValueException` for the same tree.
8. No `unsafe` code (`forbid(unsafe_code)`); `no_std` with `alloc`
   without `std`, which drops the `HashMap` and `HashSet` codecs.

## Dependencies

- Workspace: `acacia-binary`, `acacia-core`, both without default
  features. External: `glam`, `libm`, `serde`, `thiserror`, `uuid`,
  `xxhash-rust`.
- Dependents: `acacia-script-host` (re-exports it as `export::acacia_tree` for
  the code the `#[serializable]` derive generates) and `acacia-storage` (typed
  `SaveSystem` and `Options` serialization).

## Features

- `std` (default): `std` in the dependencies, and the `HashMap` and
  `HashSet` codecs.

## Testing

- `src/tests/`: one file per module.
- `tests/integration/main.rs`: the C#-written fixtures under
  `testdata/serialization/aval/tree/`, read and written by hand-written
  mirrors of the managed test types: the same bytes both ways and the
  same Strict error paths.
- `fast.tree-tests` runs the crate's tests. The crate is in
  `NAMED_STEP_PACKAGES`, so it has no breadth step.

## Entry points

- `write`, `read`, `read_into` and `read_data_asset`.
- `TreeObject` implementations generated by `#[serializable]`.
- `via_serde` for fields of foreign types.
- `script`: opt-in script surface re-exporting the serialization callback, upgrade,
  error and range types, which a game reaches in `acacia::core`.
