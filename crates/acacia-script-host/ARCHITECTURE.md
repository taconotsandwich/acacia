# acacia-script-host

Rust scripts as the twin of C# scripts: the script model, the record
slices the `#[script]` and `#[data]` macros fill, and the host side that
registers, attaches, runs and tears down Rust script instances. Engine
crates name this crate; a game names `acacia-script-rs`, the thin crate
that carries the macros and the author-facing `script` module.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns the Rust script model: fourteen opt-in callback traits mirroring
  the managed `IAwake` ... `IOnLowMemory` interfaces, the
  `ScriptCtx` a callback programs the world through, and `Behavior` tasks.
- Owns the host type tables, one dynamic ECS blob column per script type,
  the attach router, stage runners, declared parallel nodes, despawn
  teardown and the `acacia-script-manifest` JSON renderers.
- Holds no managed lifecycle and no `unsafe` code; builds without `std`.

## Layout

| Module | Responsibility |
|---|---|
| `callbacks`, `mask`, `identity` | The fourteen traits; `Callback` to `CallbackMask` bits; `ScriptName` (`<crate>::<TypeIdent>`) and its `ScriptTypeId` |
| `export` (`src/export.rs`), `fields`, `field_access` | Macro support, re-exported by `acacia-script-rs::__private`: `SCRIPT_RECORD_BUILDERS`, `DATA_RECORD_BUILDERS`, `OPTIONS_SCHEMA_BUILDERS`, `PROJECT_SETTINGS_CLAIMS`, the `Probe` callback probes, `make_record`; `FieldValue`, `FieldElement`, `DeserializeFields`, `field_deserialize_thunk`; generated `ScriptFieldAccess` |
| `registry` | `NativeScriptRegistry`, `NativeDataRegistry` (each `DataTypeEntry` names the `header` its data assets carry as their catalog type), `ForeignClaims`; `ScriptRecord`, the thunk types in `src/registry/records.rs`, with `SCRIPT_ABI_REVISION` from `acacia-script-manifest`; `src/registry/linked.rs`, the staging core every path shares |
| `storage`, `access` | `register_script_components`; `resolve_script_access`, declared names to an `Access`; the `ResourceAccessRegistry` and `EventAccessRegistry` allowlists; `CallAccess`, the claims a script call type's calls reach, and `AccessDeclaration`, the `const` merge that folds `call_read` and `call_write` into the record's lists |
| `ctx` | `ScriptCtx` and `ScriptSeams`: components, resources (`resources_mut` lends a `ResourceSet` tuple for writing at once), events (`Events` reads broadcast and per-entity targeted streams and, from exclusive callbacks only, sends broadcast or targeted events into the same ECS queue), hierarchy, `World` (node asset spawns and `create_node`; roots, name, absolute path and tag searches over the nodes acacia-node marks, found by the marker's registered name), commands (`CommandSeam`: `reparent` by `ReparentMode`, `teleport_2d`, `teleport_3d`, node creation), assets (`AssetSeam`; `Assets` loads, non-loading `get_loaded`, `resolve`, `is_compatible`, `reload`, `resident_count`, exclusive `add_catalog`, catalog queries, and label/group loads into `AssetGroupHandle`), `ProjectSettings` and `ProjectSettingsType` through `SettingsSeam` over `ProjectSettingsTables`, `Application` over `AppExit`, `FrameDemand`, `PlayerSettings` and `ApplicationSeam` (payload paths and `open_url` with `OpenUrlError`), `Debug` lines through `DebugSeam` to the log path managed `Debug` reaches, saves and options (`PersistenceSeam` finds the world's `PersistenceStore` once; the `SaveSystem` and `Options` handles, and the `PersistenceRegistry` `with_views` hands an editor, hold that store, not the world, and work on any thread: `_async` calls keep the store worker's start order, the others run on the caller, `on_changed` handlers on the script thread in the frame after a save, and a handle that found no store answers every call `Unavailable` or `NotConfigured`; `Options` reads hand out a copy and never write, its saves return the write's `SaveTask<()>`, and every call is bounded on `OptionsType`); `DeclaredView` and `Violation` gate declared scripts |
| `attach`, `lifecycle`, `transitions` | `attach_pending_native_scripts` and `#[script(requires(..))]`; `NativeScriptStates`; `OnEnable` and `OnDisable` at the barrier that lands a toggle |
| `runners`, `application`, `schedule`, `invoke` | The fixed, update (fused `Start`) and late runners and the application-signal runner; their phases and node keys; `invoke_callback`, the one dispatch primitive |
| `parallel`, `teardown`, `behavior` | `DeclaredScriptNode` and `install_declared_script_nodes`; the despawn observer and `detach_native_script` (`DetachNativeScriptError`); `Behaviors`, `pump_behaviors`, `install_behavior_systems` |
| `methods`, `rpc`, `replication` | `invoke_native_method` for timeline clips; `ScriptRpcMethods` and `invoke_native_rpc`; `script_field_metadata`, the canonical C# field metadata (`ScriptFieldReplicationError`) |
| `bound`, `ui` | `BoundCallback<A>`: a method of one script attachment, bound once (`bind`), that a package keeps and calls later (`invoke`: the instance, an exclusive context, the panic guard and a `BoundCallbackOutcome`) through the image `install_bound_callback_host` names; it is never called on another attachment, and `is_attached` tells its keeper when to drop it. `ui`: per-canvas `Document` (`ScriptCtx::ui_document`), `ScriptCtx::ui_world_placement` (the `UIWorldPlacement` of a 2D or 3D node) and `ScriptCtx::ui_listener` -> `UIListener`, a `BoundCallback<UIEvent>` the listener slot on its element owns as a `UIListenerCallback`; teardown removes an instance's listeners, and a listener of an attached but disabled instance waits until it is enabled |
| `manifest_json`, `editor`, `diagnostics`, `profiler`, `reference`, `engine` | Manifest renderers; `EDITOR_DECLARATIONS` (ordered build/asset processors and hooks), `EDITOR_CALLBACKS`; `install_fault_observer`; `Profiler`; `NodeId` (`NodeIdParseError`), `NodePath` (`NodePathError`); cross-crate `ScriptCtx` constructors (`new_script_ctx`, `new_declared_script_ctx`, `script_ctx_with_unscaled_timing`), `store_loader_handle` and `adopt_loader_handle`; what an engine type in a script's field needs of its owner's context (`script_attachment`, `world_access`, `host_resource`, `component_is_active`, `push_world_command`, `undeclared_write`); `ResourceSetSeal`; with `test-harness`, `run_harness_system`, for a package's tests of an exclusive system that calls bound callbacks |
| `test_harness` | `ScriptHarness`: a world, empty (`new`) or the one an app's package plugins built (`from_app`), wired as boot wires a player (hierarchy, columns, clock, teardown, activity and fault observers) that attaches a script from its captured `#[field]`s, runs each frame phase as boot installs it (declared nodes, then the exclusive runner) on a 1/60 s clock, and lends a `ScriptCtx` through `ctx` and `script`; `test-harness` with `std` |

## Key types

- `ScriptRecord`: what `#[script]` publishes per type: name, mask, size,
  alignment, thunks, declared access, layout claims and field metadata
  (`DataRecord` is the `#[data]` twin).
- `NativeScriptRegistry`: a table of `ScriptTypeEntry`, each holding its
  `resolved_access`; instances live in the column its registration issues.
- `ScriptCtx`: the callback argument; it reaches the host through one
  `ScriptSeams`, built per dispatch pass.

## Flow

1. Boot (`wire_native_rust_scripts` in `acacia-runtime` and `acacia-boot`):
   `register_linked_native` registers the linked scripts and data in one
   transaction, `register_script_components` mints columns, and
   `resolve_script_access` runs once every column exists.
2. Attach: the script router calls `attach_pending_native_scripts` before
   the managed pass. Per name in `PendingScriptFields` it meets
   requirements, constructs, deserializes fields, moves the value into its
   column, seeds `NativeScriptStates`, then fires `Awake` and `OnEnable`.
3. Frame: `FixedUpdate`, `Update` (`Start`, checkpoint, `Update`),
   `LateUpdate`, then at frame end (`PostRender` or `end_unrendered_frame`)
   application signals and `EndOfFrame` behaviors. In a tick phase declared nodes run in parallel
   and flush commands by `(execution_order, script type id)`; then the
   exclusive runner drives undeclared scripts.
4. Despawn: the observer runs `OnDisable` and `OnDestroy` on the live
   instance, by ascending script type id, before the ECS drops the row,
   then the packages' detach hooks for each, then (with `ui`) removes its UI
   listeners. `detach_native_script` takes the same path for one script.

## Invariants and decisions

1. Names are derived, never authored, and hashed by `ScriptTypeId::from_name`.
   Rust names use `RUST_PATH_SEPARATOR`, C# names `CS_PATH_SEPARATOR`, so
   both share one id space; registration rejects duplicates and, through
   `ForeignClaims`, collisions with C# names.
2. Registration is all-or-nothing through one staging core; the mask must
   agree with the thunk slots (`RegistryError::MaskThunkMismatch`); both
   come from the probes in `make_record`.
3. `plugin` compiles `#[used]` linkme slices; only one image in a process
   may compile them, or linkme's duplicate-slice guard faults the merged
   image. Only `acacia-script-rs`, the crate a game links, turns it on; an
   engine image links a plugin through that plugin's `acacia-script-rs`.
4. Identity never crosses an image as `ComponentTypeId::of` or `TypeId`:
   components, resources and events resolve by name through host tables.
   `AssetSeam` and `DebugSeam` have a `local` arm only with `assets`; `PersistenceSeam` uses
   the seam a host registers (`register_persistence_seam`), else
   `PersistenceSeam::unavailable`. `AssetError` implements `Display` and
   `core::error::Error` with one message per code, so a game logs `{error}`.
   A domain call binds a host loader handle into a component's `Handle<T>` with
   `engine::store_loader_handle` and makes the script's `AssetHandle` of one with `engine::adopt_loader_handle`, both in the host image.
5. A script panic is a callback fault: the plugin's thunk catches it
   (`acacia_dylib::guard_entry_point`), `invoke_callback` logs it and
   dispatch continues without disabling the script.
6. Ordering mirrors the managed host: `Start` runs once, before the first
   `Update` of that frame, so the first `FixedUpdate` lands the next frame
   and the first `LateUpdate` the same frame. `OnDestroy` and the drop
   happen once each, in that order.
7. A script never inserts or removes a component at runtime; structural
   commands ride the managed queue in `acacia_scripting_core::script_commands`.
8. A declared script reaches only what it names or a call type's
   `CallAccess` claims, else a `Violation`; declared and exclusive runs
   end in the same world state. Equal manifests are equal bytes.
9. `ScriptHarness` runs the host's own passes and nodes, adding none; each
   frame pass first resolves the declared scripts attached since the last,
   so an undeclared reach raises the game's `Violation`. `insert_resource`
   widens its allowlist; a callback fault fails the call that ran it.

## Dependencies

- `acacia-app`, `acacia-scripting-core`, `acacia-script-fields`, `acacia-script-time`,
  `acacia-script-manifest`, `acacia-core`, `acacia-ecs`, `acacia-api-desc`,
  `acacia-binary`, `acacia-tree`; features add the rest.
- `dependency_contract` keeps `acacia-editor-cli` from reaching this crate,
  and `acacia-editor-app` from reaching it through `acacia-editor-runtime`.
- Dependents: `acacia-script-rs`, `acacia-runtime`, `acacia-boot`,
  `acacia-boot-linkcheck`, `acacia-net`, `acacia-build`, `acacia-play-child`,
  `acacia-editor-rs`, `acacia-editor-runtime`, `acacia-test`,
  `acacia-test-host` and the editor crates whose UI is a Rust script.

## Features

- `std` (default): manifest renderers, `diagnostics`, input keys.
- `plugin`: `export` and `editor`, the record and declaration slices; adds
  `acacia-dylib`, `linkme`. `acacia-script-rs` forwards it; editor crates,
  `acacia-runtime`'s `scripting-rs` and the unit tests turn it on.
- `test-harness` (adds `plugin`): `test_harness` with `std`, for games'
  tests through `acacia-test`'s `native` and for the unit tests;
  `authoring` (adds it), editor-only, compiles `ScriptHarness::add_component`.
- `assets` (adds `acacia-loader`, `acacia-scripting-ffi`): the local asset
  and debug seam arms, from `acacia-runtime`'s `scripting-rs`. `node-components` (adds
  `acacia-node`): attach adds required engine components, for `acacia-boot`.
- `replication` (for `acacia-net`) compiles `replication`; `profiler`
  makes `Profiler` record through `acacia-profiler`; `ui`: Rust script UI
  listeners, from the player's UI package.

## Testing

- `src/tests/` mirrors the modules; `equivalence` runs one program
  declared and exclusive, `soundness` holds the guard-laundering and
  provenance suites, `nostd_surface` keeps std use gated.
  `test_harness` drives `ScriptHarness` over hand-built records, declared
  ones among them; the linked path of `new` runs in `acacia-script-rs`.
- No breadth step (`NAMED_STEP_PACKAGES`). Steps: `fast.script-host-tests`, `fast.script-host-parallel-tests`,
  `fast.script-rs-node-components-tests`, `fast.coroutines-sequential`, `fast.coroutines-sequential-registration`,
  `fast.coroutines-parallel`, `fast.coroutines-parallel-registration`, `net.native-script-sdk`,
  `net.native-asset-api`, `isolation.node-file-users-unified-check`, `isolation.engine-no-std-aarch64-check`.
  Macro tests live in `acacia-script-rs`, which this crate cannot dev-depend on.

## Entry points

- Boot: `register_linked_native`, `register_script_components`, `resolve_script_access`, `attach_pending_native_scripts`, runners, observers, `install_behavior_systems`; manifest: `render_manifest_from_registry`, `render_manifest_from_registries`.
- `export`: what the derive output names, through `acacia-script-rs::__private`; `editor`: the declaration types and slices; `test_harness::ScriptHarness`, through `acacia::testing` (`acacia-test`).
