# acacia-api-manifest

The JSON manifests through which editor and codegen tooling exchange
component descriptors: the whole-set `DescriptorManifest` and the native
Rust script behavior and data manifests, with whole-set validation.

Package: none. Zone: tooling.

## Responsibilities

- Owns manifest assembly, versioning and whole-set validation over the
  descriptor model of `acacia-api-desc`.
- Owns the native script manifest shapes and their file names
  (`NATIVE_BEHAVIOR_MANIFEST_FILE`, `NATIVE_DATA_MANIFEST_FILE`).
- Holds no descriptor model of its own and no `unsafe` code
  (`#![forbid(unsafe_code)]`). The shipped runtime decodes descriptors
  through `acacia-api-desc` and links nothing from here.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `DescriptorManifest`, `ManifestError`, `DescriptorManifest::validate` |
| `native` | `NativeBehaviorManifest` and `NativeBehaviorEntry`, `NativeDataManifest` and `NativeDataEntry`, `NATIVE_MANIFEST_SCHEMA_V1` |

## Key types

- `DescriptorManifest`: a schema version and a list of
  `ComponentDescriptor`s; the component set an editor session reads.
- `NativeBehaviorEntry`: one native script type: full and short name,
  type id, callback mask, former `<crate>::<Type>` names and its whole
  `ComponentDescriptor`, in the shape of the C# descriptor manifest.
- `NativeDataEntry`: one native data type: names, type id and its
  `FieldDescriptor`s.

## Invariants and decisions

1. One schema version per manifest, matched exactly, with no
   compatibility path: `validate` refuses any version but
   `DescriptorManifest::SCHEMA_V1` (`UnsupportedVersion`), and the
   editor's readers of the native manifests refuse any but
   `NATIVE_MANIFEST_SCHEMA_V1`.
2. Every manifest type rejects unknown fields, so drift between writer
   and reader fails to decode.
3. `validate` checks each descriptor, then refuses two differing
   descriptors with one key or one id. Equal repeats pass, mirroring
   idempotent registration.

## Dependencies

- `acacia-api-desc` with `authoring` (serde for descriptors); `serde`,
  `thiserror`.
- Dependents: `acacia-editor`, `acacia-editor-cli`, `acacia-editor-host`
  and `acacia-editor-manifest`, which writes the native manifests
  (`crates/acacia-editor-manifest/src/native_manifest.rs`). Several
  editor and acceptance crates use it in tests.

## Testing

- `src/tests/lib/` round-trips a manifest through JSON and covers
  repeated descriptors, key conflicts, exact root properties, unknown
  reference-field properties and an unsupported schema.
- Steps: `breadth.acacia-api-manifest`.

## Entry points

- `DescriptorManifest::validate`; `NativeBehaviorManifest` and
  `NativeDataManifest`, read by `acacia-editor`
  (`crates/acacia-editor/src/project/scripts/behavior_manifest.rs`,
  `crates/acacia-editor/src/data_fields/json.rs`).
