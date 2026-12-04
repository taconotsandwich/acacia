# acacia-ecs

The entity-component-system core: `World` with its archetype tables,
queries under an activity policy, function systems, deferred commands,
events, and the phased `Schedule` with its sequential and parallel
executors, plus the hierarchy, activity, tag, layer and transform
components built on them.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns `World`: entity allocation, archetype tables and their columns,
  resources, structural changes, entity activity and per-component enable
  state, and the extra instances of multi-instance components.
- Owns queries (`Query`, `ActiveQuery`, `AllQuery`, `QueryState`, the
  `With`, `Without`, `Added` and `Changed` filters) and change reading
  (`ChangeReader`, `ChangeCursor`).
- Owns systems (`System`, `SystemParam`, `FunctionSystem`, `IntoSystem`),
  commands (`Commands`, `CommandQueue`, `Bundle`) and double-buffered
  events (`Events`, `EventQueue`).
- Owns `Schedule`, `Phase`, `SystemSet`, `FixedTimestep` and the phase
  executors, and with `profiler` the per-frame system timings.
- Owns `Parent` and `Children`, `Disabled`, `Tags` and `TagRegistry`,
  `Name`, `CollisionFilter` and `RenderLayers`, and the 2D and 3D local
  and global transforms with their propagation and teleport resets.
- Holds no I/O and no domain logic; `acacia-app` drives the schedule.

## Layout

| Module | Responsibility |
|---|---|
| `world` | `World` split by concern: `entity`, `structural`, `component`, `resources`, `instances`, `enable`, `activity`, `removal`, `reserve`, `clone`, `dynamic` |
| `archetype` | `ArchetypeTable` and `Archetypes`; row `transfer`, `occupancy`, per-row `activity` bits, `clone` |
| `column` | Typed and byte columns, `ComponentSlot`, `ComponentSlotMut`, `SplitBorrow` |
| `query` | `WorldQuery`, `Access`, filters, iteration, `QueryState`, activity policies in `src/query/policy.rs` |
| `system` | `System`, `FunctionSystem`, the parameters `Query`, `Res`, `ResMut`, `EventReader`, `EventWriter` |
| `schedule` | `Schedule`, phases, sets, the dependency graph, `run_frame`, panic cleanup; `src/schedule/executor/` with the sequential and `parallel` runners |
| `world_access` | `WorldAccess`, `ComponentRow`, `ComponentRowMut`, split borrows of one entity |
| `command`, `event`, `resource`, `change_detection`, `dynamic` | Deferred commands, events, resources, change stamps, runtime-typed components |
| `hierarchy`, `disable`, `multi_instance`, `node_guard` | Parent links, activity, extra component instances, the node dimension hooks |
| `tags`, `layers` | `Tags`, `TagRegistry`, `TagQuery`, `Name`; `CollisionFilter`, `RenderLayers` |
| `transform2d` (`dimension-2d`), `transform3d` (`dimension-3d`), `transform_propagation`, `transform_depth`, `transform_motion` | Transform components, propagation, teleport resets |
| `src/proofs/` | Kani proofs of the activity, layer, policy and tag bit rules, compiled only under `cfg(kani)` |

## Key types

- `World`: the store. Entity generations start at 1 and rise on despawn,
  so a stale `Entity` reads as absent.
- `WorldAccess`: the capability systems receive to project their declared
  access without holding the world exclusively.
- `Query`: rows matching a `WorldQuery` and filter under an
  `ActivityPolicy`. `ActiveQuery` uses `Active` (rows active in the
  hierarchy, disabled components counted absent); `AllQuery` uses
  `IncludeInactive` and yields each row's `Activity`.
- `Schedule`: one `PhaseExecutor` per `Phase` plus the frame-end systems.
  Systems run on any worker or, through `add_schedule_thread_system`, on
  the schedule thread; `add_exclusive_system` takes the whole world.
- `FixedTimestep`: fixed step (`DEFAULT_FIXED_DELTA_SECS`), iteration cap,
  accumulator and the `in_fixed_update` flag.
- `NodeGuardHooks`: function hooks `acacia-node` installs, through which
  scripting crates look up node dimensions and check parent edges.

## Flow

`run_frame` initializes phases on first use. When the frame updates, it
swaps event buffers, runs `EarlyUpdate`, ticks delayed destroys, then
`FixedUpdate` zero or more times from the accumulated delta, `Update`
and `LateUpdate`; when it renders, `PreRender`, `Render` and
`PostRender`. A frame that skips rendering ends with
`end_unrendered_frame`. Within a phase, conflicting accesses become edges
in registration order and whole-world systems are barriers. Commands
flush before each whole-world system and at the end of the phase. With
`parallel`, outside `wasm32`, ready systems run on `rayon` workers;
otherwise, or when the graph is serial, they run in order on the calling
thread.

## Invariants and decisions

1. A phase orders declared-access systems ahead of whole-world ones by
   registration, then applies set ordering; a cycle in set ordering
   panics, so ordering never depends on thread timing.
2. In debug builds a system that touches a resource outside its declared
   `Access` panics.
3. Command flushing repeats while systems produce more commands and
   panics after eight rounds instead of looping.
4. `FixedUpdate` runs at most `max_iterations` times a frame, and the
   leftover accumulator is clamped to one step. Without a `FixedTimestep`
   resource it runs once.
5. A system panic restores schedule state through `SchedulePanicCleanup`
   callbacks before the panic continues, so `in_fixed_update` never stays
   set.
6. `set_active` inserts or removes the `Disabled` marker on the entity
   itself; descendants keep their tables and get a per-row inactive bit.
   `set_component_enabled` disables an `EnableableComponent` in place.
7. The first instance of a multi-instance component lives in the
   archetype; extras live in `MultiInstanceMap`, so ordinary queries see
   one instance.
8. `parallel` is off by default so a downstream switch can turn it off;
   `acacia-runtime` forwards it.
9. No `unsafe` code: `forbid(unsafe_code)`, as the unsafe lint in
   `.config/just/lint.just` requires. `no_std` with `alloc` without `std`.
10. When a node's `Parent` and a `Children` list disagree, a pass that
    walks the list's owner places the node under it, once; a pass that
    reaches only the node places it from `Parent`.

## Dependencies

- Workspace: `acacia-binary` and `acacia-core` without default features,
  `acacia-derive`, `acacia-profiler` with `profiler`. External: `glam`,
  `hashbrown`, `serde`, `smallvec`, `tracing`, `uuid`; `rayon` with
  `parallel`; `web-time` on `wasm32`.
- `acacia-ui-api` depends on it optionally, and `dependency_contract`
  (`ui_api_depends_only_on_shared_descriptors`) limits that crate's
  first-party closure to `acacia-api-desc`, `acacia-binary`,
  `acacia-core`, `acacia-curve`, `acacia-derive`, `acacia-ecs`,
  `acacia-events`, `acacia-profiler`, `acacia-reflect` and
  `acacia-value`, so any other first-party dependency here breaks it.
- Dependents: about 150 crates, among them `acacia-app`, `acacia-node`,
  `acacia-events` (with `ecs`) and `acacia-runtime`.

## Features

- `std` (default): the system timing clock (`web-time` on `wasm32`) and
  the `std` paths of the dependencies.
- `parallel`: the `rayon` executor and parallel queries.
- `authoring`: `acacia-binary` authoring support.
- `profiler`: per-system timings and worker spans carried back to the
  schedule thread, read with `take_frame_timings`.
- `dimension-2d`, `dimension-3d`: the 2D and 3D transform modules.

## Testing

- `src/tests/`: one directory per module, with a counting global
  allocator from `acacia-benchmark-support`; `formal_safety_tests` with
  `parallel`.
- `tests/integration/main.rs`: change detection, phase gating with
  `insta` snapshots, and 2D transforms with `dimension-2d`.
- `fast.ecs-tests` runs the tests with `dimension-2d`. The crate is in
  `NAMED_STEP_PACKAGES`, so it has no breadth step.
- `formal.reachability.ecs-schedule` and
  `formal.reachability.ecs-transform-scale` compile the schedule and
  transform benches; `formal.reachability.benchmark-workloads` compiles
  every bench; `kani.classification` runs the `src/proofs/` harnesses.

## Entry points

- `World::new`, `Schedule::new`, `Schedule::add_system` and `run_frame`.
- `Query`, `Commands`, `Res` and `ResMut` as system parameters.
- The `Component` derive, re-exported from `acacia-derive`.
