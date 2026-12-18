# acacia-script-host

Rust scripts as the twin of C# scripts: the script model, the record
slices the `#[script]` and `#[data]` macros fill, and the host side that
registers, attaches, runs and tears down Rust script instances. Engine
crates name this crate; a game names `acacia-script-rs`, the thin crate
that carries the macros and the author-facing `script` module.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns the Rust script model: eleven opt-in callback traits mirroring
  the managed `IAwake` ... `IOnApplicationFocusLost` interfaces, the
  `ScriptCtx` a callback programs the world through, and `Behavior` tasks.
- Owns the host type tables, one dynamic ECS blob column per script type,
  the attach router, stage runners, declared parallel nodes, despawn
  teardown and the `acacia-script-manifest` JSON renderers.
- Owns `ScriptHarness` (`test-harness`), the world a game's tests attach
  scripts to and drive through those same passes.
- Holds no managed lifecycle and no `unsafe` code
  (`#![forbid(unsafe_code)]`); builds without `std`.

## Layout

| Module | Responsibility |
|---|---|
| `callbacks`, `mask`, `identity` | The eleven traits; `Callback` to `CallbackMask` bits; `ScriptName` (`<crate>::<TypeIdent>`) and its `ScriptTypeId` |
| `export` (`src/export.rs`), `fields`, `field_access` | Macro support, re-exported by `acacia-script-rs::__private`: `SCRIPT_RECORD_BUILDERS`, `DATA_RECORD_BUILDERS`, `OPTIONS_SCHEMA_BUILDERS`, the `Probe` callback probes, `make_record`; `FieldValue`, `FieldElement`, `DeserializeFields`, `field_deserialize_thunk`; generated `ScriptFieldAccess` |
| `registry` | `NativeScriptRegistry`, `NativeDataRegistry` (each `DataTypeEntry` names the `header` its data assets carry as their catalog type), `ForeignClaims`; `ScriptRecord`, the thunk types in `src/registry/records.rs`, with `SCRIPT_ABI_REVISION` from `acacia-script-manifest`; `src/registry/linked.rs`, the staging core every path shares |
| `storage`, `access` | `register_script_components`; `resolve_script_access`, declared names to an `Access`; the `ResourceAccessRegistry` and `EventAccessRegistry` allowlists |
| `ctx` | `ScriptCtx` and `ScriptSeams`: components, resources, events, hierarchy, commands (`CommandSeam`), assets (`AssetSeam`), saves and options (`PersistenceSeam`); `DeclaredView` and `Violation` gate declared scripts |
| `attach`, `lifecycle`, `transitions` | `attach_pending_native_scripts` and `#[script(requires(..))]`; `NativeScriptStates`; `OnEnable` and `OnDisable` at the barrier that lands a toggle |
| `runners`, `application`, `schedule`, `invoke` | The fixed, update (fused `Start`) and late runners and the application-signal runner; their phases and node keys; `invoke_callback`, the one dispatch primitive |
| `parallel`, `teardown`, `behavior` | `DeclaredScriptNode` and `install_declared_script_nodes`; the despawn observer and `detach_native_script` (`DetachNativeScriptError`); `Behaviors`, `pump_behaviors`, `install_behavior_systems` |
| `methods`, `rpc`, `replication` | `invoke_native_method` for timeline clips; `ScriptRpcMethods` and `invoke_native_rpc`; `script_field_metadata`, the canonical C# field metadata (`ScriptFieldReplicationError`) |
| `ui` | Per-canvas `UIPresentation` (`ScriptCtx::ui_presentation`) and bound script methods (`UIListener`), which the listener slot on their element owns as a `UIListenerCallback` calling into the linked Rust image; teardown removes an instance's listeners, and a listener of an attached but disabled instance waits until it is enabled |
| `manifest_json`, `editor`, `diagnostics`, `profiler`, `reference` | Manifest renderers; `EDITOR_DECLARATIONS`, `EDITOR_CALLBACKS`; `install_fault_observer`; `Profiler`; `NodeRef`, `NodePath` |
| `test_harness` | `ScriptHarness`: a world wired as boot wires a player (hierarchy, columns, clock, teardown, activity and fault observers) that attaches a script from its captured `#[field]`s, runs the passes on a 1/60 s clock, and lends a `ScriptCtx` through `ctx` and `script`; `test-harness` with `std` |

## Key types

- `ScriptRecord`: what `#[script]` publishes per type: name, mask, size,
  alignment, thunks, declared access, layout claims and field metadata.
  `DataRecord` is its `#[data]` twin.
- `NativeScriptRegistry`: a type table of `ScriptTypeEntry`; instances
  live in the column `register_script_components` issues, and
  `ScriptTypeEntry::resolved_access` holds the resolved access.
- `ScriptCtx`: the single callback argument; it reaches the host through
  one `ScriptSeams`, built per dispatch pass.

## Flow

1. Boot (`wire_native_rust_scripts` in `acacia-runtime`,
   `crates/acacia-boot/src/scripts.rs`): `register_linked_native` builds
   the linked records and registers scripts and data in one transaction;
   `register_script_components` mints columns; `resolve_script_access`
   runs after every column exists, so a script may name a sibling script.
2. Attach: the script router calls `attach_pending_native_scripts` before
   the managed pass. Per name in `PendingScriptFields` it meets requirements,
   constructs, deserializes fields, moves the value into its column, seeds
   `NativeScriptStates`, then fires `Awake` and `OnEnable`.
3. Frame: `FixedUpdate`, `Update` (a `Start` sub-pass, a checkpoint, an
   `Update` sub-pass), `LateUpdate`, then application signals in
   `PostRender`. In a tick phase declared nodes run first, in parallel,
   their buffered commands flush in ascending `(execution_order, script
   type id)`, then the exclusive runner drives undeclared scripts.
4. Despawn: the observer runs `OnDisable` and `OnDestroy` on the live
   instance, by ascending script type id, before the ECS drops the row.
   With `ui` it then removes the instance's UI listeners, those `OnDestroy`
   added among them. `detach_native_script` takes the same path for one
   script.

## Invariants and decisions

1. Names are derived, never authored, and hashed by `ScriptTypeId::from_name`.
   Rust names use `RUST_PATH_SEPARATOR`, C# names `CS_PATH_SEPARATOR`, so both
   share one id space; registration rejects duplicates and, through
   `ForeignClaims`, collisions with C# names.
2. Registration is all-or-nothing through one staging core; the mask must
   agree with the thunk slots (`RegistryError::MaskThunkMismatch`). Both
   come from the same probes in `make_record`.
3. `plugin` compiles `#[used]` linkme slices. Exactly one image in a
   process may compile them, or linkme's duplicate-slice guard faults the
   merged image. Only `acacia-script-rs`, the crate a game links, turns it on
   (an engine image that links a plugin does so through that plugin's
   `acacia-script-rs`); hosts declare this crate `default-features = false`
   or leave `plugin` off.
4. Identity never crosses an image as `ComponentTypeId::of` or `TypeId`:
   components, resources and events resolve by name through host tables.
   `AssetSeam` has a `local` arm only with `assets`; `PersistenceSeam`
   resolves through a host-registered seam (`register_persistence_seam`),
   falling back to `PersistenceSeam::unavailable`. `AssetError`, the flat
   code that crosses `AssetSeam`, implements `Display` and
   `core::error::Error` with one plain message per code, so a game logs
   `{error}` without naming the type.
5. A script panic is a callback fault: the thunk catches it in the plugin
   (`acacia_dylib::guard_entry_point`), `invoke_callback` logs it and
   dispatch continues without disabling the script.
6. Ordering mirrors the managed host: `Start` runs once, before the first
   `Update` of that frame, so the first `FixedUpdate` lands the next frame
   and the first `LateUpdate` the same frame. `OnDestroy` and the drop
   happen exactly once each, in that order.
7. A script never inserts or removes a component at runtime. Structural
   commands ride the managed queue in `acacia_scripting_core::script_commands`.
8. A declared script reaches only what it declared, else a `Violation`
   diagnostic; declared and exclusive runs end in the same world state.
   Manifest rendering is canonical: equal manifests are equal bytes.
9. `ScriptHarness` runs the host's own passes and adds none. It resolves no
   access, so every script runs exclusively there (invariant 8 keeps the end
   state). Its registry lives in its world, so `insert_resource` widens the
   allowlist its observers read; a callback fault fails the harness call
   that ran it, through the fault observer.

## Dependencies

- `acacia-scripting-core` and `acacia-script-fields` (identity, masks,
  command queue, field storage), `acacia-script-time`,
  `acacia-script-manifest`, `acacia-core`, `acacia-ecs`, `acacia-api-desc`,
  `acacia-binary`, `acacia-curve`, `acacia-tree`; features add the rest.
- `dependency_contract` (`crates/acacia-dev-policy/src/tests/dependency_contract/mod.rs`)
  keeps `acacia-editor-cli` from reaching this crate, and
  `acacia-editor-app` from reaching it through `acacia-editor-runtime`.
- Never depends on `acacia-script-rs`; that crate depends on this one.
- Dependents: `acacia-script-rs`, `acacia-runtime`, `acacia-boot`, `acacia-boot-linkcheck`,
  `acacia-net`, `acacia-build`, `acacia-play-child`, `acacia-editor-rs`,
  `acacia-editor-runtime`, `acacia-test`, `acacia-test-host` and the
  editor crates whose UI is a Rust script.

## Features

- `std` (default): manifest renderers, `diagnostics`, input keys.
- `plugin`: `export` and `editor`, the record and declaration slices;
  adds `acacia-dylib`, `linkme`. Off by default; `acacia-script-rs`
  forwards it, and editor crates and `acacia-runtime`'s `scripting-rs`
  turn it on. The unit tests turn it on through a self dev-dependency.
- `test-harness` (adds `plugin`): `test_harness`, when `std` is on too.
  `acacia-script-rs` forwards it for games' dev-dependencies; no engine
  crate turns it on through a normal dependency. The self dev-dependency
  turns it on for the unit tests.
- `assets` (adds `acacia-loader`, `acacia-scripting-ffi`): the local
  asset seam arm, from `acacia-runtime`'s `scripting-rs`.
- `node-components` (adds `acacia-node`): attach adds a required engine
  component; `acacia-boot` turns it on.
- `replication` (for `acacia-net`) compiles `replication`; `profiler`
  makes `Profiler` record through `acacia-profiler`.
- `ui`: Rust script UI listeners, from the player's UI package.

## Testing

- `src/tests/` mirrors the modules; `equivalence` runs one program
  declared and exclusive, `soundness` holds the guard-laundering and
  provenance suites, `nostd_surface` keeps std use gated.
  `test_harness` drives `ScriptHarness` over hand-built records through
  its crate-private `from_registry`; the linked path `ScriptHarness::new`
  takes is driven by `acacia-script-rs`'s `plugin` binary.
- No breadth step (`NAMED_STEP_PACKAGES`). Steps: `fast.script-host-tests`,
  `fast.script-host-parallel-tests`,
  `fast.script-rs-node-components-tests`,
  `fast.coroutines-sequential`, `fast.coroutines-sequential-registration`,
  `fast.coroutines-parallel`, `fast.coroutines-parallel-registration`,
  `net.native-script-sdk`, `net.native-asset-api`,
  `isolation.node-file-users-unified-check`,
  `isolation.engine-no-std-aarch64-check`. Macro tests live in
  `acacia-script-rs`, which this crate cannot dev-depend on.

## Entry points

- Boot: `register_linked_native`, `register_script_components`, `resolve_script_access`, `attach_pending_native_scripts`, runners, observers, `install_behavior_systems`.
- Manifest: `render_manifest_from_registry`, `render_manifest_from_registries`.
- `export`: what the derive output names, through `acacia-script-rs::__private`; `editor`: the declaration types and slices.
- Game tests: `test_harness::ScriptHarness`, through `acacia-script-rs::test_harness`.
