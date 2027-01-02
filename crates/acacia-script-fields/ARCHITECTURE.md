# acacia-script-fields

The storage and metadata of script fields, shared by the Rust and C# hosts:
the `field_map.bin` loader, fixed and dynamic field storage, the reference
table of managed objects, authored field reads and the node dimension guard.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns the field data both script languages store and that node loading,
  saving, replication and the editor read: field layouts, blobs, dynamic
  values, reference graphs and authored node-reference metadata.
- Holds no script host and dispatches no callback. It sits below
  `acacia-node` and `acacia-scripting-core`, so those crates and the hosts
  reach their storage here without depending on each other.

## Layout

| Module | Responsibility |
|---|---|
| `field_map` | Loads `field_map.bin` into `FieldMapResource`; fixed blob (`FixedBlobApplyError`), live reload field conversion (`LiveFieldType`, `LiveScriptFieldTypes`, `LiveFieldFallback`) and dynamic field codecs, in-place array elements, dictionary and hash-set payloads, authored normalization (`AuthoredNormalizationError`), `field_ids`, `reflection` (`FieldMapLayoutError`), lookup (`FieldMapLookupError`, `FieldMapMetadataError`) |
| `fixed_field_arena` | Paged, slot-addressed storage for fixed-size fields: `FixedFieldAllocation`, `FixedBlobSlot` |
| `dynamic_script_fields` | `DynamicScriptFields`: strings, lists, dictionaries, sets and other variable-size values per entity, with change stamps |
| `reference_table` | `ScriptReferenceTable`, the per-entity graph of managed reference objects; `types` (`OwnerPayloadEncodeError`), `mutation`, `schema_types`, `table_types`, `table_tail`, transactions, mark and sweep, the detached network graph |
| `authored_fields`, `pending_script_fields` | Typed reads of a Rust script's authored `#[field]` values; `PendingScriptFields`, the staged authored bytes |
| `script_reference_fields` | `ScriptReferenceFieldRegistry` (`ScriptReferenceRegistryError`), where node references inside authored fields are recorded for remapping |
| `script_field_snapshot`, `managed_script_fields`, `native_script_fields` | `ScriptFieldSnapshot`; the readers that collect an entity's fields from managed or native storage (`NativeScriptReadError`, `ScriptFieldAccessError`) |
| `node_guard` | `edge_allowed` and `transform_insert_allowed` over the node dimension marker |
| `replication_policy` | `ReplicationPolicy` and its wire bits |

## Key types

- `FieldBlobEntry`: one script type in `field_map.bin`: its id (the
  xxHash64 of the full name), layout fingerprint, network schema id, blob
  size and alignment, fixed and dynamic fields, and defaults.
  `FieldMapResource` holds all entries with lookups by id and name.
- `FixedFieldAllocation`: one script's fixed-size fields in an arena slot;
  `FixedBlobSlot` is the coordinate a host addresses it by.
- `DynamicScriptFields`: the variable-size fields of one entity's
  scripts, each a `DynamicFieldValue` with a `DynamicFieldEncoding`.
- `ScriptReferenceTable`: an ECS component holding `ReferenceEntry`
  values under a `ReferenceSchema`, each with a `GCHandle` to the C# GC
  heap. `ReferenceTableTransaction` stages changes on a working copy.
- `AuthoredScriptFields`: a strict view over the AVAL table a Rust
  script's deserialize thunk reads.
- `ScriptReferenceFieldRegistry`: the node-reference fields of every
  script host in one table.

## Flow

1. The C# weaver (`dotnet/Acacia/Weaver/ShippedMetadata`) writes
   `field_map.bin`. `load_named_field_map` parses it into
   `FieldMapResource`; `dotnet/Acacia/Engine/CompilerServices/ScriptRuntime.cs`
   reads the same file on the managed side.
2. The staging pipeline puts each script's authored fields in
   `PendingScriptFields`. A Rust script reads them through
   `AuthoredScriptFields` from the attach router in `acacia-script-host`; a
   managed script's bytes are applied to its blob through the field map.
3. At runtime fixed fields live in the arena, variable-size fields in
   `DynamicScriptFields` and reference objects in `ScriptReferenceTable`.
4. Node saving in `acacia-node` collects fields through
   `ManagedScriptFieldReaders` or `NativeScriptFieldReaders`; replication
   in `acacia-net` and `acacia-script-host` reads a `ScriptFieldSnapshot`.

## Invariants and decisions

1. An arena page's base address never changes for the life of the
   process, so hosts cache it and address slots by
   `(page, word_offset, len, generation)` coordinates, never by raw
   pointer. Dropping a script zeroes only its own slot's generation and
   returns the slot to a per-size freelist; sibling slots stay valid.
2. Dynamic field change stamps are process-monotonic and start at 1, so
   0 means absent and a managed cache can skip unchanged values.
3. Authored reads are strict and never parse TOML: a duplicate or
   unsorted key invalidates the payload, and a value the field cannot
   hold is `AuthoredFieldError::TypeMismatch`, never a coercion. An absent
   field keeps the member's default.
4. `acacia-node` depends on this crate, so `node_guard` cannot name the
   node dimension type. `acacia-node` inserts `NodeGuardHooks` from
   `acacia-ecs`; an entity without a marker, or a world without the hooks,
   allows the write.
5. Native manifests and managed metadata register into the one
   `ScriptReferenceFieldRegistry`, so node loading remaps references
   without branching on the language.
6. `native_script_fields` is `#[doc(hidden)]` plumbing that lets node
   persistence read Rust script fields without depending on a script
   backend.
7. `commit_staged` refuses a staged table from another owner or one based
   on a stale revision (`ReferenceTableError`). A reload may bring a
   schema that differs in what the scripts it adds, removes or changes the
   layout of use, and in nothing else; `ScriptReferenceTable::after_reload`
   moves the tables to it, with the types of the rows a waiting script
   holds.
8. The `field_map.bin` format is strict: the `ACSF` magic and
   `FIELD_MAP_VERSION` only. The weaver, this loader and the managed reader
   change together.
9. A `ReplicationPolicy` that predicts or interpolates must also be
   replicated; `from_wire_bits` refuses anything else.
10. A `PendingScriptFields` record of live fields has the form of an
    authored one, keeps each field's old type in memory only (no file,
    packet or route holds it), and may hold infinite or NaN numbers; on
    attach, convertible values keep their data (aggregates drop removed
    leaves and default-initialize added leaves) and incompatible ones keep
    the initializer, naming the incompatible aggregate leaf when one fails.

## Dependencies

- `acacia-core`, `acacia-ecs`, `acacia-binary` (AVAL tables),
  `acacia-api-desc`, `glam`, `thiserror`, `xxhash-rust`; `managed-data`
  adds `serde`, `serde_json` and `uuid`.
- Must not depend on `acacia-node`, `acacia-scripting-core`,
  `acacia-scripting-ffi` or `acacia-script-host` (cycles).
- Dependents: `acacia-scripting-core`, `acacia-scripting-ffi`,
  `acacia-script-host`, `acacia-script-cs`, `acacia-node`, `acacia-net`,
  `acacia-behavior-ffi`, `acacia-boot`, `acacia-build`, `acacia-runtime`,
  the editor crates and `acacia-test-host`.

## Features

- `std` (default): without it the crate is `no_std` with `alloc`.
- `managed-data`: `dynamic_script_fields`, `reference_table`,
  `script_field_snapshot` and the dynamic parts of `field_map`; the
  `replication` feature of `acacia-script-host` turns it on.
- `managed`: `fixed_field_arena` and `managed_script_fields`;
  `acacia-scripting-core` and `acacia-scripting-ffi` turn it on.
- `dimension-2d` and `dimension-3d`: passed through to `acacia-ecs`.

## Testing

- `src/tests/` mirrors the modules, including the network graph of
  `reference_table`.
- Steps: `breadth.acacia-script-fields` (with `managed`, `dimension-2d`,
  `dimension-3d`), `isolation.engine-no-std-aarch64-check`,
  `isolation.scripting-core-default-lint`, `net.script-network-schema`.

## Entry points

- `load_named_field_map` and `parse_named_field_map`.
- `PendingScriptFields::register` and `ScriptReferenceTable::register`.
- `edge_allowed` and `transform_insert_allowed` for write paths in
  `acacia-scripting-core`.
