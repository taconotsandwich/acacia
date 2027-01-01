# acacia-scripting-ffi

`ScriptingPlugin` schedules C# lifecycle callbacks. The crate exports the
core C ABI and provides hooks for domain `-ffi` crates.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Schedules managed Start, Update, FixedUpdate and LateUpdate callbacks as
  frame graph nodes, one per script type and stage, plus enable and
  disable transitions and application signals.
- Exports the core C ABI: script registration, attach, fields, packet exchange and the script harness; nodes, node assets, assets, data
  assets, zones, curves (`ffi::curve::scalar_curve_from_ffi` lends domain `-ffi` crates the C# `Curve<float>` wire
  decode), `FloatCurve` assets, layers, launch values, the application's play state, frame demand and frame-rate cap, debug logging and profiler scopes. `acacia-spline-ffi` has splines.
- Fires script teardown, clone and activity callbacks from ECS observers;
  gives domain `-ffi` crates hook registries and a deferred domain command
  buffer without depending on them (cycle). `acacia-script-cs` hosts .NET.

## Layout

| Module | Responsibility |
|---|---|
| `plugin` | `ScriptingPlugin`; `src/plugin/schedule.rs` installs the script clock, application signals and network ordering |
| `lifecycle_graph` | Builds the managed frame nodes into a `LifecycleGraphTarget` (the app schedule or the harness phases); runs one-shot enable, disable and attach event waves; `src/lifecycle_graph/clock.rs` holds `DispatchClock` |
| `harness` | `ScriptHarness`, the world behind the `acacia_script_harness_*` exports in `src/ffi/script/harness.rs`, for C# script tests: the runtime builds its app and binds it through `install_script_harness`, and `acacia_script_harness_insert_resource` loads engine or script-claimed settings tables into it as a game loads its settings file; both build only under `test-fixtures` and in this crate's tests; `add_script_harness_component`, behind the runtime's `acacia_script_harness_add_component`, adds a component at its defaults through `acacia_node::add_default_component`, as the editor does, and also needs `authoring` |
| `systems` | `ScriptDispatchIndex`, the sequential phase runners, dispatch guards, and the teardown, clone and activity observers |
| `ffi` | The `extern "C"` exports, a submodule per area; `src/ffi/script.rs` holds registration, attach, fields, the fixed arena, overlays, RPC and the packet exchange; `ffi::debug::write_log` is the log path `acacia_debug_log` and Rust `Debug` share |
| `package_hooks` | The hooks domain `-ffi` crates register, on `acacia_scripting_core::hook_registry`; `package_hooks::data_assets` holds data-asset prepare hooks |
| `domain_commands` | Thread-local buffer of type-erased `DomainCommand`s applied after dispatch |
| `node_persistence` | Installs `ManagedScriptFieldReaders`, which node saving uses to read managed script fields |
| `script_spawn` | Queues node asset and node file spawns with placement, and `enqueue_node`, the creation of an empty node of one dimension |
| `test_fixtures` | `acacia_launch_values_test_world_install`, a world with or without `LaunchValues` for the C# tests |
| `test_support` | `Slot` and `property` helpers behind `test-support` |

## Key types

- `ScriptingPlugin`: inserts the dispatch resources, installs the
  observers, the script schedule and the lifecycle graph.
- `ManagedLifecycleRegistry`: per-type lifecycle descriptors (access
  mode, declared reads and writes) set by
  `acacia_script_set_lifecycle_descriptor`.
- `ManagedLifecycleFrame`: what one phase's nodes share: the managed
  callback, storage epoch, delta, entries per stage and type, the started list, a cancelled flag
  and a `DispatchClock`: the `Time` snapshot declared nodes read, with the scale and pause they set.
- `ScriptDispatchIndex`: the attached scripts in dispatch order, with
  per-phase entry lists and activity tracking; the lifecycle frame, the
  sequential runners and the activity transitions read it.
- `ScheduleHooks`, `SystemHooks`, `PluginBuildHook`,
  `AdministrativeResetHook` (`AdministrativeResetError`),
  `data_assets::PrepareHook` (`DataAssetPrepareError`): domain `-ffi` hooks.
- `BinaryTableError`, `DataPreCacheError`, `ScriptPacketStorageError`,
  `DeferredReferenceCollectionError`: typed public entry-point errors.

## Flow

`ScriptingPlugin` runs plugin-build hooks, inserts resources, installs
observers, `install_script_schedule` and `reconcile_managed_lifecycle_graph`.
EarlyUpdate runs `script_network_pump` and `script_active_transitions`.
Update runs `acacia::managed::update::prepare`, Start nodes for unstarted
scripts, `acacia::managed::update::start-checkpoint`, Update nodes, and
`acacia::managed::update::finish`; FixedUpdate and LateUpdate follow
prepare, nodes, finish, FixedUpdate after `acacia::managed::fixed::waits`, which resumes `await Acacia.NextFixedUpdate()`. Declared-access nodes (`ManagedDeclaredSystem`) run
on workers; `WorldExclusive` types run `run_fallback_stage`. Export writes
defer as script/domain commands flushed by `finish_lifecycle_phase`, which applies declared nodes'
clock sets first; a `WorldExclusive` node applies them first and its own become the snapshot. Event
waves keep a `DispatchClock` the same way. `script_application_signals`, then `script_end_of_frame_waits` (`await Acacia.EndOfFrame()`), run as frame-end systems.
A `ScriptHarness` reconciles the same graph into its own phase executors and runs one per test step, on a hand-set clock.

## Invariants and decisions

1. The engine has no Startup phase: Start runs inside Update, only for
   unstarted scripts, and every Start of a frame runs before its Updates.
2. Within a stage, nodes run in `execution_order`, then registration
   order, so dispatch order never depends on schedule insertion.
3. Managed finish runs before the native script sets
   (`NATIVE_SCRIPTS_UPDATE_SET` and the others) in every phase, and
   before `AnimEvaluate`, `net_validate` and `net_replication_emit`, so
   animation, validation and replication see the frame's script writes.
4. Reconciling removes the nodes it installed and clears ordering under
   `acacia::managed::` before rebuilding, so `acacia-runtime` can call it
   again after every assembly load or reload.
5. A node panic sets the frame's cancelled flag; `abort_lifecycle_dispatch`
   (`SchedulePanicCleanup`) drops deferred controls, core and domain
   commands and clock sets (sequential runners mirror this via `ScriptDispatchWindow`).
   UI dispatch flushes its command window before the default runs.
6. `install_script_time` shares one script clock with the native Rust
   script host, so both see one time driver.
7. One despawn observer fires `OnDisable` and `OnDestroy`, then runs the detach hooks, for every despawn path, including timer-delayed
   `tick_delayed_destroys`. The rollback of a failed attach runs the hooks too; the discard of all storage runs only them.
8. Application signals fire at frame end (`PostRender` or `end_unrendered_frame`)
   via a private cursor resource; `OnApplicationQuit` precedes teardown.
9. A cloned entity's scripts are deep copies with managed handles
   neutralized, staged through `PendingScriptFields`, so a clone never
   aliases a live managed instance.
10. `acacia_script_exchange` bounds the packet length and catches panics; a panic or fatal status
    goes to `report_packet_fatal` instead of unwinding across the C ABI.
11. The `component_exists!` probe checks at compile time that the bindgen enablement flag matches `Component::ENABLEABLE`.
12. Hook registries are keyed by owner `TypeId`; a second registration by the same owner does nothing.
13. The managed asset catalog request table recognizes core (`acacia-core`)
    asset ids by default; each optional package registers its own catalog
    ids through `acacia_scripting_core::requested_assets::register`, and
    package matchers handle the shared material request.
14. `acacia_node_load` uses the shared `load_registered_node_file`.
15. No launch value export puts a value, which can be a secret, in an error.
16. A zone query buffer capacity the allocator refuses is `InvalidArgument` with the zone error.
    A zone export that panics keeps the handles already given out: both hosts run in `resource_scope`.
17. A node spawn applies the world's `NodeLoadPolicy` at the call, so Play refuses what a build does.
18. The harness runs the game's lifecycle nodes with its world unbound, as a player's frame does, so access holds as in a game; no player carries it.
19. A registration set that drops, refuses or changes the layout of a neutralized script's type drops its storage and keeps its
    fields and old types by name; reattaching converts what fits and warns once per script and field on initializer fallback.

## Dependencies

- `acacia-ffi-abi`, `acacia-scripting-core`, `acacia-script-fields` and
  `acacia-script-time` (managed dispatch, fields, clock), `acacia-ecs`,
  `acacia-app`, `acacia-node`, `acacia-loader`, `acacia-zone`, `acacia-curve`,
  `acacia-binary`, `acacia-core`, desktop `opener` (for `acacia_application_open_url`), and smaller `acacia-*` crates.
- Dependents: `acacia-script-cs`, `acacia-script-host`, `acacia-editor-runtime`
  and nearly every domain `-ffi` crate.

## Features

- `profiler` (default): links `acacia-profiler`; off, its exports no-op.
- `authoring`: `authoring` in `acacia-zone`, whose registries keep the profile blocks of unregistered types; with `test-fixtures`, the harness's component adding.
- `dimension-2d`, `dimension-3d`: the zone exports, spawn placement and
  2D or 3D component probes.
- `test-support`: the `test_support` module. `test-fixtures`: the `harness` module and its exports.

## Testing

- `src/tests/` mirrors the modules, on the `acacia-benchmark-support` counting allocator so a zone
  query buffer test can refuse a capacity; `tests/integration/main.rs` runs `production_script_invariants`
  and `script_spawn`; the `dispatch_index` bench drives the runners and a resource read.
- Curve exports compare against `acacia-curve`, `FloatCurve` included. Asset tests register the sole global
  `TextureInfo` query (first wins) and get a group error from a catalog entry with no loader.
- Steps: `breadth.acacia-scripting-ffi`, `breadth.acacia-scripting-ffi.harness-authoring` (the
  harness tests with `authoring`), `animation.scheduling.feedback.after-managed` (runs
  `animation_runs_after_managed_callbacks_across_reconciliation`),
  `isolation.node-spawn-2d-only-tests`, `net.script-clock-dispatch`, `net.node-commands-native`,
  `net.node-commands-managed`, `net.script-rpc-ffi`, `net.script-packet-ffi`, `net.node-asset-ffi`,
  `formal.reachability.benchmark-workloads`.

## Entry points

- `ScriptingPlugin` and `reconcile_managed_lifecycle_graph`, through `acacia-script-cs`.
- The `register_*` functions in `package_hooks`, `register_domain_command`
  and `push_domain_command`, for domain `-ffi` crates.
- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
