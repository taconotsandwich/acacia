# acacia-behavior-ffi

The C ABI that C# scripts use to run behavior graphs: `extern "C"`
exports over the `BehaviorInstance`s `acacia-behavior` keeps in each
entity's `BehaviorRuntimeSet`.

Package: `acacia-behavior`. Zone: runtime.

## Responsibilities

- Creates, drives, reads and destroys one `BehaviorInstance` per managed
  brain, and removes an attachment's brains, of either language, when its
  script is detached or its entity despawned.
- Binds a graph's native task nodes against the world's `NativeTaskSet`
  at create and swap, and passes every operation through
  `BehaviorInstance::drive`, so native leaves never reach C#. Holds no
  other behavior logic.

## Layout

| Module | Responsibility |
|---|---|
| `lifecycle` | `acacia_behavior_create` parses the graph and inserts into the owner's `BehaviorRuntimeSet`, adding it if absent; `acacia_behavior_destroy` |
| `operations`, `clock` | Tick, leaf answers, event continuation, cancel, stop, reset, pause, task target binding, forced state, graph swap; `acacia_behavior_step`, `acacia_behavior_configure_clock`, `acacia_behavior_post_feedback` |
| `query`, `snapshot` | `acacia_behavior_get_state`; `BehaviorSnapshot` as `ACBS` bytes through `acacia_behavior_snapshot_len` and `acacia_behavior_snapshot_copy` |
| `access`, `input`, `wire` | Owner validation and world access; graph and `VmError` to `StatusCode`; `VmYield` to `FfiBehaviorYield`, stamped with `graph_revision` |
| `tasks` | `bind_tasks`, which refuses a node under `acacia.` whose task type the world does not register; `task_world`, which defers native writes as script commands while `is_deferred` |
| `ffi_types` | Includes `src/ffi_types_behavior.rs`, written by `acacia-bindgen` from `crates/acacia-bindgen/api/behavior.toml` |

## Key types

- `FfiBehaviorYield`, one `VmYield` on the wire; `DOMAIN_FFI_EXPORTS`.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`.
2. Every call names its owner (entity, script type id, attachment
   identity). `validate_live_owner` refuses a dead or retiring entity, a
   retiring attachment and a stale identity; an instance of another owner
   reads as `StatusCode::InvalidHandle`.
3. A refused outcome is an answer: `acacia_behavior_post_feedback` writes
   it to `out_result` and returns `StatusCode::Ok`.
4. The tick phase comes from `BehaviorOwner::tick_phase`, so owners spread
   over the tick interval. Removing an owner's last instance removes the
   `BehaviorRuntimeSet`, on destroy and in the detach hook.
5. `VmError::RuntimeInvariant` and a leaf kind that disagrees with the
   graph map to `StatusCode::InternalError`; other VM errors map to
   `StatusCode::InvalidArgument`, with the message in the last-error buffer.
6. A graph whose native nodes cannot bind fails create and swap with
   `StatusCode::InvalidArgument`, naming every problem. A native task
   still running ends as `Cancelled` on destroy, and as `OwnerLost` when
   its script is detached or its entity despawned.

## Dependencies

- `acacia-behavior`, `acacia-ffi-abi`, `acacia-scripting-core`,
  `acacia-scripting-ffi`, `acacia-script-fields`, `acacia-ecs`,
  `acacia-core`. Dependent: `acacia-runtime`.

## Testing

- `src/tests/behavior/`: wire conversion, the `ACBS` layout, owner
  cleanup, and the `catalog`, `clock`, `detach`, `lifecycle`, `native`,
  `owner_end` and `rust_owner` modules; `catalog` asks for a behavior
  graph through `acacia_asset_type_compatible_ref`, and `rust_owner` runs
  `#[script]`s in a `ScriptHarness`.
- `tests/script_lifecycle/`: CoreCLR-hosted `AgentBrain` lifecycle and
  parallel-region tests using `acacia-script-cs::test_harness` and
  `ScriptTestAssembly`. Each brain runs a compiled graph asset from
  `tests/script_lifecycle/graphs/`, loaded as an import loads it. This
  crate reaches neither the editor schema nor `BehaviorGraphCompiler`, so
  `behavior_authored` in `acacia-editor-integration` authors and compiles
  each graph and fails when a checked-in file differs;
  `ACACIA_UPDATE_SERIALIZATION_FIXTURES=1` rewrites them. That suite
  mounts `tests/script_lifecycle/fixture.rs` too.
- Steps: `breadth.acacia-behavior-ffi`; `behavior.scheduling.native-abi`,
  `behavior.scheduling.script-lifecycle`,
  `behavior.native-managed.owner-cleanup`,
  `behavior.native-managed.abi-contract`,
  `behavior.native-managed.task-exit`,
  `behavior.native-managed.matching-results`,
  `behavior.native-managed.failing-callbacks`, and
  `behavior.native-managed.parallel-regions` run its tests by exact name.

## Entry points

- The C exports, called from
  `dotnet/Acacia/Engine/Behavior/BehaviorRunner.Native.cs` and kept
  linked by `acacia-runtime` through `bindings/output/ffi_retain.rs`.
- `register` (detach hook, `BehaviorGraph`'s catalog id as a requested
  asset type, export table), called from
  `crates/acacia-runtime/src/package_ffi.rs`.
