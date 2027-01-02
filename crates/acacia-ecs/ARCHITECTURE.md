# acacia-ecs

The entity-component-system core: `World` with its archetype tables,
queries under an activity policy, function systems, deferred commands,
events and the phased `Schedule` with its executors, plus the
hierarchy, activity, tag, layer and transform components built on them.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns `World`: entity allocation, archetype tables and their columns,
  resources, structural changes, entity activity and per-component enable
  state, and the extra instances of multi-instance components.
- Owns queries (`Query`, `ActiveQuery`, `AllQuery`, `QueryState`, the
  `With`, `Without`, `Added` and `Changed` filters) and change reading
  (`ChangeReader`, `ChangeCursor`), which covers entity ids through `entity_ids_changed_at`.
- Owns systems (`System`, `SystemParam`, `FunctionSystem`, `IntoSystem`) and their
  run conditions (`Condition`, `IntoCondition`), commands (`Commands`, `CommandQueue`,
  `Bundle`) and double-buffered broadcast and per-entity targeted events (`Events`, `EventQueue`, pruned on despawn).
- Owns `Schedule`, `Phase`, `SystemSet`, `FixedTimestep`, `ReadyExecutor` (`ReadyRoute`,
  `maximum_frontier_width`) and phase executors, plus per-frame system timings with `profiler`.
- Owns `Parent` and `Children`, `Disabled`, `Tags` and `TagRegistry`, `Name`, `CollisionFilter`,
  `PhysicsLayerMask` and `RenderLayers`, and the 2D and 3D local and world transforms with their propagation and teleport resets.
- Holds no I/O and no domain logic; `acacia-app` drives the schedule.

## Layout

| Module | Responsibility |
|---|---|
| `world` | `World` split by concern: `entity`, `structural`, `component` (`ComponentView`, `ComponentViewMut`, `ComponentRef`), `resources`, `instances` (`InstanceLookupError`), `enable`, `activity`, `removal`, `reserve`, `clone`, `dynamic` (`DynamicComponentError`) |
| `archetype` | `ArchetypeTable`, its columns in ascending component id order, and `Archetypes`; row `transfer`, `occupancy`, per-row `activity` bits, `clone` |
| `column` | Typed and byte columns, `ComponentSlot`, `ComponentSlotMut`, `SplitBorrow` |
| `query` | `WorldQuery`, `Access`, filters, iteration, `QueryState`, activity policies in `src/query/policy.rs` |
| `system` | `System`, `FunctionSystem`, the parameters `Query`, `Res`, `ResMut`, `EventReader`, `EventWriter`; `condition` with `resource_changed`, `component_changed`, `resource_exists` |
| `schedule` | `Schedule`, phases, sets, the dependency graph, `run_frame`, panic cleanup; `ReadyExecutor` (`src/schedule/ready.rs`) and `src/schedule/executor/` with sequential and `parallel` runners |
| `world_access` | `WorldAccess`, `ComponentRow`, `ComponentRowMut`, split borrows of one entity |
| `command`, `event`, `resource`, `change_detection`, `dynamic`, `id_map` | Deferred commands, events, resources, change stamps, runtime-typed components, the map hasher for ids the process assigns |
| `hierarchy`, `disable`, `multi_instance`, `node_guard` | Parent links, activity, extra component instances, the node hooks |
| `tags`, `layers` | `Tags`, `TagRegistry`, `TagQuery`, `TagError`, `Name`; `CollisionFilter` over two `PhysicsLayerMask`s, whose layers are found by name in `PhysicsLayerNames`, `RenderLayers` |
| `transform2d` (`dimension-2d`), `transform3d` (`dimension-3d`), `transform_propagation`, `transform_depth`, `transform_motion` | Transform components (private fields behind accessors), propagation, teleport resets; `WorldTransform2D` and `WorldTransform3D` answer world axes, point and direction conversions and, in 2D, `to_matrix`; `Transform2D` and `Transform3D` move, rotate, look at (2D local `+X`, 3D local `+Z`) and set world poses against their parent |
| `engine`, `src/script.rs` | Cross-crate engine helpers (`QueryPolicySeal`, `collision_filter_matches_query`, `register_tags`, `spawn_child` and `despawn_children` for parents of thousands, `world_transform_{2d,3d}`, `transform_{2d,3d}_changed` since propagation, `interpolation_alpha`, `PreviousPoseReader2D`, `TransformTeleportHooks` and `visual_world_transform_2d`, `WorldPlacedComponents`, `TRANSFORM_*_OFFSET`); opt-in script API re-exports |
| `src/proofs/` | Kani proofs of the activity, layer, policy and tag bit rules, compiled only under `cfg(kani)` |

## Key types

- `World`: the store. Entity generations start at 1 and rise on despawn,
  so a stale `Entity` reads as absent.
- `Component`: its `CLONE` (`ComponentClone`) says what a clone does with
  the type; `MapEntities` visits the entities a copy redirects.
- `WorldAccess`: the capability systems receive to project their declared access without holding the
  world exclusively.
- `Query`: rows matching a `WorldQuery` and filter under a `QueryPolicy`. `ActiveQuery` uses `Active`
  (rows active in the hierarchy, disabled components counted absent); `AllQuery` uses `IncludeInactive`
  and yields each row's `Activity`. A `&mut T` term and every typed mutable lookup (`get_component_mut`,
  a view, `for_each_component_mut`) yield `MutRef`: the row is marked changed on its first write, or
  when `into_inner` hands out the plain reference.
- `Res`, `ResMut`: a system's resources. `ResMut`, `resource_scope` and `World::resource_mut` mark a
  resource changed as `MutRef` does a row, on its first write. `is_changed`: since the last run.
- `Schedule`: one `PhaseExecutor` per `Phase`. Frame-end systems are `PostRender` nodes (plain, set-labeled via
  `add_frame_end_system_to_set`, or keyed in-place via `upsert_frame_end_system`). Systems run on any worker or,
  through `add_schedule_thread_system`, on the schedule thread; `add_exclusive_system` takes the whole world. A
  declared system skips while a `run_if` condition (`or`-joined) is false, then sees changes since its last run.
- `ReadyExecutor`: retained DAG scheduler with `ReadyRoute::Caller` and `ReadyRoute::Worker` lanes
  and reused per-run scratch storage.
- `FixedTimestep`: fixed step (`DEFAULT_FIXED_DELTA_SECS`), iteration cap,
  accumulator and `in_fixed_update` flag.
- `NodeGuardHooks`: what `acacia-node` installs: dimension lookups, the parent edge rule and `on_set_parent`.

## Flow

`run_frame` initializes phases on first use. When the frame updates, it swaps
event buffers, runs `EarlyUpdate`, ticks delayed destroys, then `FixedUpdate`
zero or more times from the accumulated delta, `Update` and `LateUpdate`;
when it renders, `PreRender`, `Render` and `PostRender`. An unrendered frame ends with
`end_unrendered_frame`, which runs only `PostRender`'s frame-end nodes, in its order.
Within a phase, conflicting accesses become edges in registration order and whole-world
barriers split declared systems into segments. With `parallel`, outside `wasm32`, a
non-serial phase runs each segment on `ReadyExecutor` (`src/schedule/executor/parallel.rs`):
on the schedule thread when its nodes cannot overlap or last ran for less than
`SYSTEM_HAND_OFF` each on average, else on the pool. Timings and samples drain in node
order, commands flush before each barrier. Otherwise systems run in order on the
calling thread.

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
   `set_component_enabled` disables an `EnableableComponent` in place. A flip on an inactive row changes
   no activity: its column is stamped, and `iter_inactive_enable_changes` names the inactive rows.
7. The first instance of a multi-instance component lives in the
   archetype; extras live in `MultiInstanceMap`, so ordinary queries see
   one instance.
8. `parallel` is off by default so a downstream switch can turn it off;
   `acacia-render` and `acacia-runtime` forward it.
9. No `unsafe` code: `forbid(unsafe_code)`, as the unsafe lint in
   `.config/just/lint.just` requires. `no_std` with `alloc` without `std`.
10. When a node's `Parent` and a `Children` list disagree, a pass that
    walks the list's owner places the node under it, once; a pass that
    reaches only the node places it from `Parent`.
11. A clone follows each component's `CLONE`; never anywhere in the
    subtree, or skip_entity on the root, refuses it. Once every copy
    exists, entities the copies hold that point inside the subtree are
    redirected to their copies. `snapshot` copies only copy components. `World::is_left_out_of_copies` names a skip_entity entity to a save.

## Dependencies

- Workspace: `acacia-binary` and `acacia-core` without default features,
  `acacia-derive`, `acacia-profiler` with `profiler`. External: `glam`,
  `hashbrown`, `serde`, `smallvec`, `thiserror`, `tracing`, `uuid`;
  `rayon` with `parallel`; `web-time` on `wasm32`.
- `acacia-ui-api` depends on it optionally, as `dependency_contract` allows. Dependents: about 150 crates, among them `acacia-app`, `acacia-node`,
  `acacia-render`, `acacia-events` (`ecs`) and `acacia-runtime`.

## Features

- `std` (default): timing clock (`web-time` on `wasm32`) and `std` deps.
- `parallel`: `rayon` executors and parallel queries.
- `authoring`: `acacia-binary` authoring support.
- `profiler`: per-system timings drained via `take_frame_timings`.
- `dimension-2d`, `dimension-3d`: the 2D and 3D transform modules.

## Testing

- `src/tests/`: per-module suites, with `ThreadCountingAllocator` from
  `acacia-benchmark-support`; `formal_safety_tests` with `parallel`.
- `tests/integration/main.rs` is the single libtest integration binary.
  It covers change detection, phase gating (`insta`), 2D transforms
  (`dimension-2d`), and trybuild clone diagnostics (`component_diagnostics`).
- `fast.ecs-tests` runs with `dimension-2d`.
- `formal.reachability.{ecs-schedule,ecs-transform-scale,benchmark-workloads}`
  compile the benches; `kani.classification` runs `src/proofs/`.

## Entry points

- `World::new`, `Schedule::new`, `Schedule::add_system`, `run_frame`; `Query`, `Commands`, `Res`, `ResMut`; `Component` derive.
- `script`: opt-in script surface re-exporting ECS, clone (`ComponentClone`, `MapEntities`), tag (`Tags`, `TagRegistry`, `TagId`, `TagError`, `TagQuery`), filter and transform (`Transform*`, `WorldTransform*`) types.
