# acacia-asset

Asset identity and the import data model: `AssetKey` URIs, the packed
asset group format, and, with `authoring`, the asset registry, importer
contracts, import targets and manifests, and the transactional project
import store that holds every imported output.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns `AssetKey`, the readable source identity (`project://`, `pkg://`,
  `builtin://`, with `#` fragments for subassets), beside the runtime
  `AssetId` from `acacia-core`.
- Owns the asset group format: `AssetGroup` decoding always, `encode_asset_group` with `authoring`.
- Owns `resolve_node_instance_source` and `ResolvedNodeInstanceSource`,
  so every consumer resolves node `instance` paths alike without a
  dependency on `acacia-node`.
- With `authoring`, owns `AssetRegistry` (path, key and id of every
  source and subasset, with its importer binding), the `Importer` trait
  and `ImporterCatalog`, `ImporterSettings` and its schema, the import
  action types, `ImportTarget`, `ImportRole`, `RuntimeRole`,
  `ImportManifest`, and `ProjectImportStore` with its write transactions.
- Holds no loading or decoding of asset payloads; `acacia-loader` and the
  importer crates do that.

## Layout

| Module | Responsibility |
|---|---|
| `uri` | `AssetKey`, `AssetUriError`, editor-folder detection, `resolve_assets_uri` (`std`) |
| `group` | `AssetGroup`, `AssetGroupRecord`, the encoder |
| `node_instance` | Instance source resolution; `ProjectNodeInstanceSourceResolver` over one generation, naming the object behind a source that did not decode (`failed_load`), in `src/node_instance/project_registry.rs` |
| `error` | `AssetRegistryError` (`Toml` / `TomlSer` wrap boxed `core::error::Error`) |
| `registry` | `AssetRegistry`, `RegistryEntry`, `ImporterBinding`; edits in `src/registry/mutations.rs` |
| `importer` | `Importer`, `ImporterCatalog` (`materialize_registry_defaults_reporting`, `DroppedAssetImporterSetting`, `reconcile_settings`: managed importers drop removed or incompatible fields while built-ins stay strict and unloaded importers stay untouched), declarations; source scope, validation and progress in `src/importer_source_scope.rs`, `src/importer_validation.rs`, `src/importer_progress.rs` |
| `importer_settings` | `ImporterSettings`, `ImporterSettingsSchema`, `ImporterSettingField` (`label`, `tooltip`, `hidden`), `reconcile_managed_settings` (`ReconciledImporterSettings`, `DroppedImporterSetting`), field types and validation |
| `import_action` | Analyze, execute and settings requests, `ImportActionIdentity`, `invoke_importer`; `src/import_action/identity.rs`, `src/import_action/execute.rs` |
| `target`, `manifest` | `ImportTarget`, `ImportRole`, `RuntimeRole`; `ImportManifest`, `ImportRecord`, `ManifestOutput`, `CompiledOutput`, `CompiledOutputState`, `CompiledArtifactRef`, `CompiledShaderLibrary` |
| `project_import_store` | The store: layout, schema, reads (`read_output`, `read_raw_output`, `read_shader_library`), transactions, baseline publishing, the write fence, garbage collection; `CheckedDocuments`, the registries and manifests this process found canonical by the SHA-256 of their text, so a load hashes all text and looks at every object reference but parses only text it has not read, bounded by the text's size; `FailedLoad`, the published object behind an output that did not decode (`failed_load`) |
| `hash`, `kind`, `acaciadata` | `Sha256Digest`; model-extension classification; the `.acaciadata` type header |

## Key types

- `AssetKey`: `deterministic_id` is the UUIDv5 of the key, used for
  package assets; `subasset_id` derives a subasset's id from its parent's
  id and fragment. `is_editor_only` marks assets under an `editor`
  folder, which player builds leave out.
- `AssetRegistry`: the asset-id map, serialized as TOML. An authored or
  imported source gets a random id at first registration and keeps it
  across moves (`retarget_project_source`).
- `RuntimeRole`: client (the default) or server, what a player, plugin build or host
  is built for; `ImportRole::runtime_role` maps editor imports to client.
- `ImportActionIdentity`: everything an import depends on (primary input
  content hash, other source inputs, asset dependencies, settings, target,
  and importer identity and implementation), normalized and hashed with
  `sha256`.
- `ImportManifest`: per target, one `ImportRecord` per source plus optional
  `CompiledOutput` entries and a `CompiledShaderLibrary`. `published_outputs`
  serves `Ready` / `Failed` `last_good` compiled objects and omits `BuildOnly`;
  `dependents_of` / `dependent_sources_of` cover action deps, output
  dependencies and output `references` (no order, pin or load; may cycle).
- `ProjectImportStore`: one validated, immutable generation of the
  registry and every target's manifest, selected by a HEAD file.
- `ProjectImportWrite`: a write transaction over the store, with savepoints
  that stage outputs; `hash_objects_with` may vouch for objects stored before.

## Flow

An importer's `analyze` declares its inputs and dependencies; the caller
builds the `ImportActionIdentity`, and `matches_action` (`satisfies`) says
whether the target's manifest is up to date (ignoring only a managed
importer's assembly digest, while `sha256` stays exact). If not, `execute`
writes outputs into a savepoint's staging directory; `prepare` hashes them
and `publish_savepoint` moves them into the content-addressed object
store. `commit` writes the registry and manifests into a generation named
by its own SHA-256, publishes it, loads it back, and then switches HEAD.
`invoke_importer` runs them behind `ImporterRequest` and `ImporterResponse`.
Analysis requests share one id map; `acacia-import-protocol` encodes them.

## Invariants and decisions

1. The machine-local import tree holds writes, objects, locks and staging.
   The tracked baseline supplies the generation only when the live HEAD is
   absent. A malformed store is an error. A HEAD with an unsupported schema
   is refused without changing its tree, because the registry holds asset
   IDs and importer settings. Store migrations run outside the engine.
   Only `publish_baseline` writes the tracked baseline.
2. A generation is immutable and content-addressed; HEAD moves by an
   atomic replace, so readers see the old or the complete one. A failed
   commit restores HEAD and removes its published generation.
3. A missing or mismatched object reads as a stale record, never as data,
   so the import pipeline rebuilds it. `read_output`, `read_raw_output`
   and `read_shader_library` check the object's SHA-256 before returning
   bytes. Garbage collection retains every object named by a record, a
   compiled output, a `last_good` reference or the shader library.
4. One writer per store across processes: a writer holds the lock file
   exclusively, a reader shares it while it loads a generation, and an
   in-process gate orders threads. A pending write-fence marker blocks
   reads and writes until recovery is authorized.
5. Store files open without following links and must stay inside the
   project; instance paths and import sources that escape the project
   are refused.
6. Every importer id is unique and every extension has one owner. Cargo
   manifests and files inside script crates are never import sources.
7. `validate_for` refuses an analysis that depends on its own source or
   an unknown asset, or resolves a reference differently from the
   request; `validate_result` refuses an output that depends on itself
   or on an asset the action did not declare, and checks no reference.
8. `AssetGroup` rejects a bad magic, an unknown version, duplicate
   ids, truncated records and trailing bytes.
9. No `unsafe` code (`forbid(unsafe_code)`); `no_std` with `alloc`
   without `std`, keeping `AssetKey`, the group decoder and the errors.

## Dependencies

- Workspace: `acacia-core` without default features; with `authoring`,
  `acacia-binary` (settings values and tables),
  `acacia-file-lock` and `acacia-paths` (durable replace and directory
  sync). External: `serde`, `thiserror`, `uuid`; with `authoring`,
  `libc`, `serde_json`, `serde_with`, `sha2`, `toml`, and `same-file` on
  Windows.
- Edge feature purity (`crates/acacia-engine-packages/src/feature_sync/contracts/edge_feature_purity.rs`)
  flags a game-linkable edge that turns on `authoring` here.
- Dependents: about 60 crates: `acacia-loader`, the importers,
  `acacia-import`, `acacia-build`, `acacia-pkg`, `acacia-project` and the
  editor crates.

## Features

- `std` (default): `std` in the dependencies, I/O errors and
  `resolve_assets_uri`.
- `authoring`: every import module above. Tests compile those modules
  with `std` alone.

## Testing

- `src/tests/`: one directory per module; `src/tests/project_import_store/`
  covers baselines, schema refusal, the fence, garbage collection, integrity,
  OS metadata files, history rebasing, and durability and recovery after
  injected commit faults. `src/tests/registry/` pins the TOML form with an
  `insta` snapshot.
- `breadth.acacia-asset` runs the tests with the default features;
  feature-coverage rows also check without default features on a bare target.

## Entry points

- `AssetKey::parse`, `AssetGroup::from_bytes`, `resolve_node_instance_source`.
- With `authoring`: `ProjectImportStore::{open, begin_write}`,
  `AssetRegistry`, `ImporterCatalog` and `invoke_importer`.
