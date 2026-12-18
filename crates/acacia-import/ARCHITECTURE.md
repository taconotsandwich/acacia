# acacia-import

The project import pipeline: plans, runs and publishes the import of a
project's source assets for one target, with every importer running in a
contained worker process.

Package: none. Zone: tooling.

## Responsibilities

- Owns `ProjectImportService`, the entry for one project, target and
  host role: it starts the importers, runs import batches in
  transactions and commits import store generations.
- Owns planning and execution: discovery, analysis, source claims,
  dependency order, freshness, the shared action cache and publication.
- Owns both halves of the import worker: the coordinator's process
  pool and the `acacia-import-worker` binary, whose runtime registers
  built-in, native and managed importers.
- Owns asset hot reload for editor and development apps.
- Owns the authoring component registry: the node component descriptors
  of every engine package it is compiled with, each attributed to its
  owning package. The node importer and `acacia-build` both resolve
  authored component names through it.
- Holds no format logic: format and domain importers live in their own
  crates and register through `acacia-import-core`.

## Layout

| Module | Responsibility |
|---|---|
| `project_service` | `ProjectImportService`, `ProjectImportTransaction`, `ProjectGenerationActivation`, `ImportPreparationControl`, `EditorTargetHeal`, `EditorTargetImportReason`, `EditorTargetPreparationProgress`, `FailedLoadRetry`; incremental editor target preparation (`prepare_editor_target`), importer reload, cache settings, failed load retry, batch progress |
| `project_catalog` | `HostPluginRole` and a project's `WorkerInitialization`: engine packages, native importer artifacts for the host role, script crates under the assets |
| `pipeline` | `ImportPipeline`: discovery, pruning, analysis and planning (`batch_graph`, `claims`), scheduling, stale cache retry (`retry`), resolution, publication, Stage 2 project shader/material compilation (`project_materials`) and state; `ImportOptions`, `ImportOutcome`, `ImportReport`, `ProjectMaterialCompileReport`, `CompiledAssetDiagnostic`, `RetriedImport`, `ImportBatchProgress`, `RegistryValidationMode` |
| `registry`, `evaluation` | `ImporterRegistry`, the worker catalog and supervisor behind `analyze` and `execute`; `ImportEvaluation`, whether a recorded action is current |
| `action_cache` | `ActionCacheTransport`, `HttpActionCacheTransport`, `ActionCacheStats` |
| `worker` | Coordinator: `WorkerSupervisor` (`client`), `WorkerProcess` and its protocol driver (`process`), `WorkerPoolConfig`, executable lookup, failures. Worker: `runtime`, `capabilities`, `builtins` |
| `authoring_registry` | `AuthoringComponents` and `authoring_components`: the descriptors of every compiled engine package with their owners, and `validate_enabled_packages` |
| `acaciadata_importer`, `node_importer`, `managed_importer` | Worker importers: typed `.acaciadata` sources (materials, timelines with retired-track rejection in analysis and execution, shape profiles, 3D tilesets), `.acacia` nodes packed with descriptor-id component keys, and C# importers through the hosted .NET runtime |
| `morph_bindings` | Republishes morph binding descriptors after each commit for the managed source generator |
| `watcher`, `systems`, `plugin` | `AssetWatcher`, `poll_watcher_system`, `AssetWatcherPlugin` |
| `rename_detect` | `RenameDetector`, rename detection by content hash |
| `src/bin/acacia-import-worker.rs` | The worker binary (`import-worker`), initialized with stderr `init_process_logging` (`warn`) |

## Key types

- `ProjectImportService`: a cloneable handle, also an ECS resource, that holds
  the importer catalog, the pipeline and what it needs to reload importers.
- `ProjectImportTransaction`: one batch over the pipeline's registry
  and manifest; `commit` writes one generation, and dropping it
  unfinished restores the baseline.
- `ImporterRegistry`: the catalog the first worker reported and the
  `WorkerSupervisor` that sends requests to the pool.
- `ImportReport`: timings, executed and skipped counts, worker spawns,
  action cache statistics, retried sources, Stage 2 compile stats and
  emitted `CompiledAssetDiagnostic`s of one batch.

## Flow

Opening a service reads the project manifest into a `WorkerInitialization`,
finds the worker as the `ImportWorker` tool of the host's `InstallLayout` (or
takes a given path) and starts the first worker, whose catalog the service
keeps. A batch begins a transaction, discovers files under the assets folder
(skipping dot entries and script crates), prunes deleted sources, analyzes
every source in the worker, resolves claims and builds the dependency graph.
The scheduler admits ready actions on scoped threads up to the pool size. Each
action takes a shared cache hit, reuses a current local record or executes in
a worker; its source is then analyzed again and its outputs validated. A
failed step that read cache entries holds back its dependents, and the batch
plans again with those sources imported from source. Before commit, Stage 2
compiles project `.wgsl`, `MaterialShader` and `MaterialInstance` via
`acacia-rendering-shader-aot` (skipping on a matching stamp) — or marks them
`BuildOnly` for server targets and projects without `acacia-rendering`, with
or without `shader-compiler` — stages outputs and `shaders.acsl` via a
savepoint, folds changes into `ImportOutcome`s and emits root
`CompiledAssetDiagnostic`s. Commit writes one generation and morph bindings.

## Invariants and decisions

1. Importers never run in the host process. Each worker is contained,
   proves the session token in its hello and reports its own
   executable hash as its build identity; a later worker must have the
   same hash and the same catalog as the first.
2. A worker refuses an engine package it was not compiled with, as
   reported by `build.rs`, which links `$ORIGIN/../lib` on Linux so a
   bundle finds its shared libraries beside `bin/`. Editor targets always
   register `acacia-ui` importers, scoped editor-only when the package is off.
3. Native importer libraries load only with the digest the coordinator
   sent; managed assemblies are read once, checked against their digest
   and loaded from exactly those bytes.
4. A worker that fails, times out or is canceled is terminated and the request
   hooks clean up after it; an importer error returns the worker to the pool.
5. A batch is all or nothing: a failure or cancellation restores the registry
   and manifest it started with, and nothing is visible until commit.
6. Changed declarations or inputs found by the second analysis fail the
   action with `InputsChanged` instead of publishing a mixed result.
7. A claimed source has exactly one retained owner, whose primary output
   satisfies dependencies on that claimed source; cyclic claims fail
   planning.
8. `RegistryValidationMode::Strict` rejects any registry entry the
   catalog cannot account for; `TolerateUnbound` forgives only entries
   bound to an importer no enabled package provides.
9. The HTTP action cache needs HTTPS with a bearer token and allows
   plain HTTP only on loopback; objects are size and hash checked while
   they stream, and each socket wait is bounded by an idle timeout.
10. A morph binding publication failure is logged, never reported as an
    import failure, because the generation is already durable.
11. Action identities outlive compiled data shapes until release, so
    with `[assets] import_cache_retry = "once"` (the default) a failed
    shared cache fetch, hit or store, refused dependency object or
    failed load clears the entries it read, bypassed in the transaction,
    and imports from source once per source, or once per object for a
    load, its fresh objects included; a second failure carries the first
    as `first_attempt`. `off` reports the first failure.
12. The node importer packs every component in the descriptor-id form
    players decode, so an imported node loads as is. A component no
    compiled engine package registers, or one whose fields break its
    descriptor, fails the import.

## Dependencies

- `acacia-asset` (`authoring`), `acacia-import-protocol`,
  `acacia-process-supervisor`, `acacia-import-core`, `acacia-project`,
  `acacia-paths`, `acacia-core`, `acacia-fs` (`watch`), `acacia-loader`
  (`hot-reload`), `acacia-ecs`, `acacia-app`, `acacia-node`,
  `acacia-binary`, `acacia-api-desc`, `acacia-zone` (`authoring`), `ureq`.
- Engine package features add format and domain import crates, and the
  package crates whose node component descriptors `authoring_registry`
  registers; the 2D and 3D rendering, physics and navigation packages
  enable the matching `acacia-audio` dimension, and `authoring_registry`
  registers the audio source and listener descriptors of the dimensions
  enabled;
  `import-worker` adds `acacia-dylib`, `acacia-engine-packages`,
  `acacia-script-cs`, `acacia-node/node-references`; `shader-compiler`
  adds `acacia-rendering-shader-aot`, `acacia-shader`, `acacia-shader-aot`.
- Dependents: `acacia-editor`, `acacia-editor-host`, `acacia-editor-app`,
  `acacia-editor-cli`, `acacia-build`, `acacia-import-cli`,
  `acacia-test-runner`, `acacia-dev-fixtures`, domain editors.

## Features

- Engine package features (`default`), written by `just packages sync --write`.
- `import-worker`: worker runtime and binary, excluding shader AOT crates.
- `import-worker-fixtures`: test importers and fixture constructors.
- `shader-compiler`: Stage 2 shader/material compilation in pipeline hosts.
- `test-animation3d`, `test-graph`, `test-terrain3d`, `test-ui`: dev-only
  features enabling domain inspection crates for `tests/integration/`.

## Testing

- `src/tests/` covers planning, claims, batch graphs, progress, scheduling,
  cache and retry, state, Stage 2 shader/material compilation, worker lifecycle, catalog
  scoping, service, failed loads, built-in importers, the authoring
  registry, watcher, rename detection.
- `tests/integration/` exercises `acacia-import-worker` end-to-end across
  worker contracts, package importers (`import_*`) and `tests/fixtures/import_model_parity/`.
- Steps: `breadth.acacia-import` (`import-worker-fixtures`),
  `breadth.acacia-import.shader-compiler`, `import.graph-pipeline`, `import.model-parity`,
  `import.sprite`, `import.terrain`, `import.ui-documents`, `isolation.import-default-check`, `isolation.editor-only-lint`.

## Entry points

- `ProjectImportService::open`, `open_editor`, `prepare_editor_target`,
  `retry_failed_load`, `collect_project_material_inputs` (`shader-compiler`),
  `root_compiled_asset_diagnostics`, `run_import_worker_stdio`,
  `authoring_components` and `AssetWatcherPlugin`.
