# acacia-import-core

The small shared kit every importer crate builds on: the registry trait
importer packages register into, the `.acaciadata` typed data contract,
the verbatim copy importer, source path confinement and the ATEX-backed
model importer adapter.

Package: `acacia-core`. Zone: tooling.

## Responsibilities

- Defines `ImporterRegistry`, the one surface a package's `register`
  function sees; `acacia-import` implements it in the import worker.
- Owns the typed `.acaciadata` path: parse a source once, dispatch on its
  `type` header to a `TypedDataImporter`, or bake it as generic typed
  data; reserved package types fail when their package is absent.
- Owns `canonical_source_input`, the check that an importer reads only
  regular files inside the canonical asset root.
- With `model-textures`, adapts a format's `ModelFormatImporter` into an
  `Importer` that encodes embedded textures as ATEX.
- Runs no pipeline and spawns no process.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `ImporterRegistry` |
| `typed_data`, `typed`, `source` | `TypedDataImporter`, `TypedDataImporters`, `RESERVED_PACKAGE_TYPE_NAMES`, `UnavailableTypedData`, field references; `bake_typed_acaciadata`, `write_typed_acaciadata`, `write_typed_acaciadata_output`, `write_output`, `write_payload`; `AcaciaDataSource` |
| `copy_importer` | `CopyImporter` (id `copy`) and the `CopyImporterExtensions` packages contribute |
| `source_path` | `canonical_source_input` |
| `worker_request_hooks` | `WorkerRequestHook`, `WorkerRequestHooks`, `WorkerRequestCleanupError`: per-importer execute timeouts and cleanup |
| `authored_enum` | The enum rule for authored values: declared name, its snake_case form or a declared integer |
| `model_importer`, `atex_texture_encoder` | `ModelFormatImporter`, `AtexModelImporter`, `AtexTextureEncoder` (`model-textures`) |

## Key types

- `TypedDataImporter`: imports the sources of one `type` header and names
  their asset references as `FieldReference`s, so an unresolved one fails
  on its field. `TypedDataImporters::reserved` starts with an
  `UnavailableTypedData` per reserved type.
- `ModelFormatImporter`: the hooks a model format supplies (id,
  algorithm, package, extensions, `ModelImportCapabilities`, input files,
  import with an encoder); `AtexModelImporter` wraps it as an
  `Importer`.
- `AtexTextureEncoder`: a `TextureEncoder` built from the `ImportTarget`
  so an embedded texture bakes like a loose image under that target.

## Invariants and decisions

1. A source is read and parsed once (`AcaciaDataSource`); the header
   dispatch and the typed importer share that parse.
2. A reserved type whose package is not enabled fails to import instead
   of baking as generic data, so content never silently loses its
   package's meaning.
3. Typed payloads reject non-finite floats and name the key, because TOML
   spells `nan` and `inf` and no runtime reader accepts them.
4. `canonical_source_input` refuses a non-canonical root, anything
   outside it, the root itself and anything that is not a regular file.
5. A worker request hook can only shorten the fallback timeout, and each
   importer id registers at most one hook.
6. `AtexTextureEncoder` premultiplies alpha except for channel-packed
   material masks (`preserve_channels`).
7. `write_typed_acaciadata_output` records every asset id its value names
   as a reference of the output (`acacia_node::collect_value_asset_ids`),
   less the output's own id and its dependencies, sorted and unique. A
   reference orders no import, pins no content and may name no asset, so
   two data assets may name each other. The list is kept whole, never
   filtered by the registry, so a record stays a function of its action
   for the shared action cache; each reader resolves the ids it needs.

## Dependencies

- `acacia-asset` and `acacia-binary` (authoring), `acacia-core`,
  `acacia-loader`, `acacia-import-support` and `acacia-node` (default
  features off); `acacia-model-import` and `image` with `model-textures`.
- Dependents: `acacia-import`, `acacia-gltf`, `acacia-fbx`, `acacia-obj`
  and the package importer crates (`acacia-rendering-import`,
  `acacia-audio-import`, `acacia-ui-import` and the other `-import`
  crates).

## Features

- `model-textures` (default): `model_importer` and
  `atex_texture_encoder`, adding `acacia-model-import`, `image` and
  `acacia-import-support/texture`. `acacia-gltf`, `acacia-fbx` and
  `acacia-obj` turn it on; `acacia-rendering-import` forwards it.

## Testing

- `src/tests/` covers typed baking and its references, path
  confinement, the copy importer, the enum rule, request hooks and the
  ATEX encoder's channel packing, with `acacia-import-test-support`
  building requests.
- `src/tests/contracts.rs` covers extension replacement, source identity,
  typed importer lookup, unresolved fields and model adapter validation.
- Steps: `breadth.acacia-import-core`.

## Entry points

- `ImporterRegistry::register_builtin` and `register_typed_data`,
  called by every package's `register` function.
