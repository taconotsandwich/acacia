# acacia-physics2d-rapier

The Rapier backend for 2D physics: `RapierBackend2D` implements
`PhysicsBackend2D` over the shared `RapierCore`, and `PhysicsPlugin2D`
installs the 2D physics resources and schedules the systems of
`acacia-physics2d`.

Package: `acacia-physics2d`. Zone: runtime.

## Responsibilities

- Owns the translation from `acacia-physics2d` components into `rapier2d`
  bodies, colliders and joints, and from Rapier results back into engine
  events and query hits.
- Owns the 2D plugin: components, settings, resources, events and the
  system order.
- Keeps Rapier types out of `acacia-physics2d`; Rapier handles are
  visible only through `RapierBackend2D`'s own methods.

## Layout

| Module | Responsibility |
|---|---|
| `backend` | `RapierBackend2D`, its inherent Rapier-handle helpers, and Kani proof modules |
| `backend::builders` | Body, collider and joint builders, interaction-group mapping, mass override and polygon checks |
| `backend::physics_backend` | `PhysicsBackend2D` implementation for `RapierBackend2D` (`core` for body, kinematic `move_position`/`move_rotation`, collider, joint and event methods; `queries` for raycast, shapecast, overlap and depenetration helpers) |
| `plugin` | `PhysicsPlugin2D` and `try_register_node_components` |
| `src/proofs/` | Kani proofs for the layer-to-group mapping and the query predicate, compiled only under `cfg(kani)` |

## Key types

- `RapierBackend2D`: a `RapierCore` from `acacia-physics-rapier` plus
  the collision and trigger events of the last step, waiting to be
  drained by `PhysicsWorld2D`.
- `PhysicsPlugin2D`: the only plugin of the 2D physics package.

## Flow

1. `PhysicsPlugin2D::build` registers the components and node descriptors,
   installs `register_previous_pose_reader_2d`, registers `PhysicsSettings2D`
   as settings, and builds `PhysicsWorlds2D` with a factory that makes a
   `RapierBackend2D` per world. World 0 exists from the start.
2. It adds the force buffer, routing, parent-transform and scratch
   resources, registers the 2D inspection reader and the three event
   types.
3. In `FixedUpdate` the sets run in order: `PhysicsCleanup2D`,
   `PhysicsSync2D` (bodies, then joints), `PhysicsStep2D`,
   `PhysicsJointBreak2D`, `PhysicsParentTransformCache2D`,
   `PhysicsWriteback2D`, `PhysicsPublishEvents2D`. In `Update`,
   `CharacterMove2D` moves character controllers.

## Invariants and decisions

1. Building the plugin twice is a no-op: it returns when
   `PhysicsWorlds2D` exists.
2. Node descriptors go into the app's `NodeComponentRegistry`, which the
   plugin inserts when the app has none.
3. A polygon with fewer than three finite vertices, a self-intersecting
   outline or no area is skipped with a warning. A concave polygon is
   decomposed into convex parts; winding is normalized first.
4. An edge collider is a polyline and must pass `is_valid_edge`. A
   `ColliderShape2D` this backend does not know is skipped with a
   warning. A query with a shape Rapier refuses hits nothing and pushes
   by zero.
5. A child collider sits at its collider offset plus its local pose.
6. The Kani proofs check that collision layers map to Rapier groups as
   `CollisionFilter::allows` decides, and that query filtering matches
   the membership predicate.
7. Syncing a tracked body borrows it or its collider mutably only when
   the pose, the settings or the collision groups differ: Rapier goes
   over every mutably borrowed body and collider again in its next step.
8. Forces from `ForceBuffer2D` last one step: `RapierCore::step_pipeline`
   clears them.

## Dependencies

- `acacia-physics2d` (the contract and systems), `acacia-physics-rapier`
  with `2d` (the shared core), `acacia-physics-core`, `acacia-core`,
  `acacia-ecs`, `acacia-app`, `acacia-node`, `rapier2d`. The benchmark
  uses `acacia-benchmark-support` and `criterion`.
- Dependents: `acacia-physics2d-ffi`, `acacia-physics2d-editor`,
  `acacia-runtime`, `acacia`, `acacia-editor-manifest`.

## Testing

- `src/tests/backend/` drives the backend directly (classification,
  core, polygons); `src/tests/plugin/` and `src/tests/system_tests/` run full
  apps (dynamics, velocities set before the body exists, events, layers,
  queries, writeback, joints, characters, static colliders, inspection
  capture).
- `tests/integration/physics2d_phase_gate.rs` is the phase-gate suite;
  its event sequences and gravity trace are `insta` snapshots under
  `tests/integration/physics2d_phase_gate_cases/snapshots/`.
- `benches/physics2d_frame.rs` (`physics2d-frame` in `benchmarks.toml`)
  counts the instructions of whole frames through `PhysicsPlugin2D`:
  resting and touching stacks, bodies on the move, a swapped wave, events
  read by a system, characters, and batches of raycasts and overlaps. It
  fails when a frame started a thread, so its counts never depend on the
  number of cores.
- Steps: `physics.2d-rapier`; `kani.classification` runs
  `contact_group_mapping` and `query_membership_predicate` by path.

## Entry points

- `PhysicsPlugin2D`, added by `acacia-runtime` and
  `acacia-editor-manifest` for the `acacia-physics2d` package and
  re-exported by `acacia`.
