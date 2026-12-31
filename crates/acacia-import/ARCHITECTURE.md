# acacia-import

The project import pipeline: plans, runs and publishes the import of a
project's source assets for one target, with every importer running in a
contained worker process.

Package: none. Zone: tooling.

## Responsibilities

- Owns `ProjectImportService`, the entry for one project, target and host
  role: it starts the importers, runs import batches in transactions and
  commits import store generations.
- Owns planning and execution (discovery, analysis, source claims, dependency
  order, freshness, the shared action cache, publication), both halves of the
  import worker (the coordinator's process pool and the `acacia-import-worker`
  binary, whose runtime registers built-in and managed importers) and
  asset hot reload for editor and development apps.
- Owns the authoring component registry: the node component descriptors of
  every engine package it is compiled with, each attributed to its owning
  package; the node importer and `acacia-build` resolve authored component
  names through it.
- Holds no format logic: format and domain importers live in their own
  crates and register through `acacia-import-core`.

## Layout

| Module | Responsibility |
|---|---|
| `project_service`, `managed_importer_pin` | `ProjectImportService`, `ProjectImportTransaction`, `ProjectGenerationActivation`, `ImportPreparationControl` (its flag cancels worker starts and requests and an `import_all_report` batch), `EditorTargetHeal`, `EditorTargetImportReason`, `EditorTargetPreparationProgress`, `FailedLoadRetry`; `WorkerInitialization` (`project_catalog`: engine packages, the service's `RuntimeRole`, which must be the runtime role of the target's import role, and script crates under the assets); incremental editor target preparation (`prepare_editor_target`), importer reload, cache settings, failed load retry, batch progress; `pin_managed_importers`, the `ManagedImporterRuntime` the editor and the player build hand a service, each assembly their script build's list names pinned to the digest of its bytes |
| `pipeline` | `ImportPipeline`: discovery, pruning, analysis and planning (`batch_graph`, `claims`), scheduling, stale cache retry (`retry`), resolution, publication, Stage 2 project shader/material compilation (`project_materials`) and state; `ImportOptions`, `ImportOutcome`, `ImportReport`, `ProjectMaterialCompileReport`, `CompiledAssetDiagnostic`, `RetriedImport`, `ImportBatchProgress`, `RegistryValidationMode` |
| `registry`, `evaluation`, `source_hashes`, `action_cache` | `ImporterRegistry`, the first worker's catalog, the supervisor behind `analyze` and `execute`, and once-per-asset-and-field warnings for dropped managed settings; `ImportEvaluation`, whether a recorded action is current; `SourceHashes`, the content hashes of sources and store objects by path, kept in memory and in the project's `caches/builds/source-hashes`; `ActionCacheTransport`, `HttpActionCacheTransport`, `ActionCacheStats` |
| `worker` | Coordinator: `WorkerSupervisor` (`client`), `WorkerProcess` and its protocol driver (`process`), `WorkerPoolConfig`, executable lookup, failures. Worker: `runtime`, `capabilities`, `builtins`; `src/bin/acacia-import-worker.rs` is the worker binary (`import-worker`), initialized with stderr `init_process_logging` (`warn`) |
| `acaciadata_importer`, `node_importer`, `managed_importer` | Worker importers: typed `.acaciadata` sources (materials, timelines (`TIMELINE_ASSET_TYPE`) with retired-track rejection in analysis and execution, shape profiles, 3D tilesets whose part, collision, preview and tile `scene` references become dependencies), `.acacia` nodes packed with descriptor-id component keys, and C# importers through the hosted .NET runtime (settings schemas and `AVAL` defaults via `TreeSerializer`, `Analyze` source inputs and dependencies, `ReadDependency`, synchronous `ReportProgress`, off-gate `Cancel` dispatching `CancellationToken` callbacks on the thread pool, and `AcaciaDataAsset` outputs written through `acacia-import-core::typed`) |
| `morph_bindings`, `authoring_registry` | Republishes morph binding descriptors after each commit for the managed source generator; `AuthoringComponents`, `authoring_components` (the descriptors of every compiled engine package with their owners), `validate_enabled_packages`, `outside_role` (`OutsideRole`: the nodes of the other role in a node file, by the rule of `acacia-node`, with each `RoleIssue`, the components of the other role and those no kept package owns), `filter_for_role` (the file without them) and `unloaded_components` (the same components for the `NodeLoadPolicy` of a game in Play) |
| `watcher`, `systems`, `plugin` | `AssetWatcher` (`drain` for an owner that polls, `set_waker` for one that sleeps until a batch has settled), `poll_watcher_system` (filtering `.acaciaignore` matches and rescanning when `.acaciaignore` changes), `AssetWatcherPlugin` |

## Key types

- `ProjectImportService`: a cloneable handle and ECS resource holding the
  importer catalog, the pipeline and what it needs to reload importers.
- `ProjectImportTransaction`: one batch over the registry and manifest;
  `commit` writes one generation, dropping it restores the baseline.

## Flow

Opening a service reads the project manifest into a `WorkerInitialization`,
finds the worker as the `ImportWorker` tool of the host's `InstallLayout`
(or takes a given path) and starts the first worker, whose catalog the
service keeps. A batch begins a transaction, discovers files under the
assets folder (skipping dot entries, script crates and `.acaciaignore`
matches), prunes deleted sources, clears import records for ignored sources
while preserving their registry entries, analyzes every source in the worker (the requests share one map of asset ids by key, sent to each worker once), resolves claims and builds the dependency graph. The scheduler admits ready actions on scoped threads up to
the pool size. Each action takes a shared cache hit, reuses a current local
record or executes in a worker; its source is then analyzed again and its
outputs validated. A failed step that read cache entries holds back its
dependents; the batch plans again with those sources imported from source. Before commit, Stage 2 compiles project `.wgsl`, `MaterialShader`
and `MaterialInstance` via `acacia-rendering-shader-aot` (skipping on a
matching stamp; a project with `acacia-rendering3d` gives it the PBR and unlit pass contracts of `acacia-material` for its authored surfaces), or marks them `BuildOnly` for server targets and projects
without `acacia-rendering`, and emits root `CompiledAssetDiagnostic`s.
Commit writes one generation and morph bindings; the batch reports it and its base.

## Invariants and decisions

1. Importers never run in the host process. Each worker is contained, proves
   the session token in its hello and reports its own executable hash as its
   build identity; a later worker must have the same hash and the same
   catalog as the first.
2. A worker refuses an engine package it was not compiled with, as reported
   by `build.rs`, which links `$ORIGIN/../lib` on Linux so a bundle finds
   its shared libraries beside `bin/`. Editor targets always register
   `acacia-ui` importers, scoped editor-only when the package is off.
3. Managed assemblies are read once, checked against their digest and loaded
   from exactly those bytes. Action keys keep the assembly digest exact for the
   shared cache; local freshness ignores only that digest so rebuilding editor
   code at the same `Version` leaves recorded imports untouched (neither
   fetching from nor storing in the shared cache) until reimported.
   A source, and an output object when a project is checked or an import commits, is read and hashed only when its size, modification time or, on Unix, change time and inode differ from those it was hashed under, or were less than two seconds old then. An object is always hashed whole when it is written, read or packed into a build. The file of hashes is a cache: checksummed, written atomically under the store's write lock, and ignored when it is damaged or of another project or version.
4. A worker that fails, times out or is canceled is terminated and the
   request hooks clean up after it; an importer error returns it to the pool.
5. A batch is all or nothing: a failure or cancellation restores the
   registry and manifest it started with; nothing shows until commit.
   Changed declarations or inputs found by the second analysis fail the
   action with `InputsChanged` instead of publishing a mixed result.
6. A claimed source has exactly one retained owner, whose primary output
   satisfies dependencies on that claimed source; cyclic claims fail
   planning.
7. `RegistryValidationMode::Strict` rejects any registry entry the catalog
   cannot account for; `TolerateUnbound` forgives only entries bound to an
   importer no enabled package provides.
8. The HTTP action cache needs HTTPS with a bearer token and allows plain
   HTTP only on loopback; objects are size and hash checked while they
   stream, and each socket wait is bounded by an idle timeout.
9. A morph binding publication failure is logged, never reported as an
    import failure, because the generation is already durable.
10. Action identities outlive compiled data shapes until release, so with
    `[assets] import_cache_retry = "once"` (the default) a failed shared
    cache fetch, hit or store, refused dependency object or failed load
    clears the entries it read and imports from source once per source
    (once per object for a load); a second failure carries the first as
    `first_attempt`. `off` reports the first failure.
11. The node importer packs every component in the descriptor-id form
    players decode. A component no compiled engine package registers, or
    one whose fields break its descriptor, fails the import.

## Dependencies

- `acacia-asset` (`authoring`), `acacia-import-protocol`,
  `acacia-process-supervisor`, `acacia-import-core`, `acacia-project`,
  `acacia-paths`, `acacia-core`, `acacia-fs` (`watch`), `acacia-loader`
  (`hot-reload`), `acacia-ecs`, `acacia-app`, `acacia-node`, `acacia-binary`,
  `acacia-api-desc`, `acacia-spline` and `acacia-zone` (`authoring`), `ureq`.
- Engine package features add format and domain import crates and the
  package crates `authoring_registry` registers descriptors from; 2D and
  3D packages enable that `acacia-audio` dimension and its descriptors;
  `import-worker` adds `acacia-engine-packages`,
  `acacia-script-cs`, `acacia-node/node-references`; `shader-compiler` adds
  `acacia-rendering-shader-aot`, `acacia-shader`, `acacia-shader-aot` and, with `acacia-rendering3d`, `acacia-material` (`shader-authoring`).
- Dependents: `acacia-editor`, `acacia-editor-host`, `acacia-editor-app`,
  `acacia-editor-cli`, `acacia-build`, `acacia-import-cli`,
  `acacia-test-runner`, `acacia-dev-fixtures`, domain editors.

## Features

- Engine package features (`default`), from `just packages sync --write`.
- `import-worker`: worker runtime and binary, excluding shader AOT crates;
  `import-worker-fixtures`: test importers and fixture constructors;
  `shader-compiler`: Stage 2 compilation in pipeline hosts.
- `test-animation3d`, `test-graph`, `test-terrain3d`, `test-ui`: dev-only,
  enable domain inspection crates for `tests/integration/`.

## Testing

- `src/tests/` covers planning, claims, batch graphs, progress, scheduling, cache
  and retry, source hashes, state, Stage 2, worker lifecycle, catalog scoping, service, failed
  loads, built-in importers, managed importer pins, the authoring registry and
  watcher.
- `tests/integration/` runs `acacia-import-worker` end-to-end: worker
  contracts, package importers (`import_*`) and `tests/fixtures/import_model_parity/`.
- Steps: `breadth.acacia-import` (`import-worker-fixtures`),
  `breadth.acacia-import.shader-compiler`, `import.graph-pipeline`,
  `import.model-parity`, `import.sprite`, `import.terrain`, `import.ui-documents`,
  `isolation.import-default-check`, `isolation.editor-only-lint`.

## Entry points

- `ProjectImportService::open`, `open_editor`, `prepare_editor_target`,
  `retry_failed_load`, `collect_project_material_inputs` (`shader-compiler`),
  `root_compiled_asset_diagnostics`, `run_import_worker_stdio`,
  `authoring_components`, `compiled_graph_domains`, `pin_managed_importers`, `AssetWatcherPlugin`.
