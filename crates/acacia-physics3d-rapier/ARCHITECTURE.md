# acacia-physics3d-rapier

The Rapier backend for 3D physics: `RapierBackend3D` implements
`PhysicsBackend3D` over the shared `RapierCore`, and `PhysicsPlugin3D`
installs the 3D physics resources and schedules the systems of
`acacia-physics3d`.

Package: `acacia-physics3d`. Zone: runtime.

## Responsibilities

- Owns the translation from `acacia-physics3d` components into `rapier3d`
  bodies, colliders and joints, and from Rapier results back into engine
  events and query hits.
- Owns the 3D plugin: components, settings, resources, events and the
  system order.
- Keeps Rapier types out of `acacia-physics3d`; Rapier handles are
  visible only through `RapierBackend3D`'s own methods.

## Layout

| Module | Responsibility |
|---|---|
| `backend` | `RapierBackend3D` and its inherent Rapier-handle helpers; `builders` builds Rapier bodies, colliders and joints from the engine components (`build_rapier_body`, `build_rapier_collider`, `build_rapier_joint`) |
| `backend::physics_backend` | `PhysicsBackend3D` implementation for `RapierBackend3D` |
| `backend::events`, `backend::query` | Contact and trigger event building; raycasts, shapecasts, overlaps and depenetration |
| `plugin` | `PhysicsPlugin3D` and `try_register_node_components` |
| `src/proofs/` | Kani proofs for the layer-to-group mapping and the query predicate, compiled only under `cfg(kani)` |
| `examples/tier_stress.rs` | Tier-sized frames on the headless physics stack, timed by the scheduler profiler |

## Key types

- `RapierBackend3D`: a `RapierCore` from `acacia-physics-rapier` plus
  the collision and trigger events of the last step, waiting to be
  drained by `PhysicsWorld3D`.
- `PhysicsPlugin3D`: the only plugin of the 3D physics package.

## Flow

1. `PhysicsPlugin3D::build` registers the components and node
   descriptors, inserts a `PhysicsWorld3D` over a `RapierBackend3D`,
   registers `PhysicsSettings3D` as settings, adds the force, parent
   transform, character and debug-draw resources, registers the 3D
   inspection reader and the three event types.
2. In `FixedUpdate` the sets run in order: `PhysicsCleanup3D`,
   `PhysicsSync3D` (bodies, then joints), `PhysicsStep3D`,
   `PhysicsJointBreak3D`, `PhysicsParentTransformCache3D`,
   `PhysicsWriteback3D`, `PhysicsPublishEvents3D`. In `Update`,
   `CharacterMove` moves character controllers; in `PreRender`,
   `PhysicsDebugDraw3D` fills the debug buffer.
3. Each step copies the configured timestep, solver iterations and CCD
   switch into Rapier's integration parameters, then steps through
   `RapierCore::step_pipeline`, which clears the forces and torques the
   bodies took into the step.

## Invariants and decisions

1. Building the plugin twice is a no-op: it returns when
   `PhysicsWorld3D` exists.
2. Syncing a tracked body writes to Rapier only when its pose or settings
   differ, so a resting body is not woken every step. Its collider takes
   its collision groups from the collider it is synced with; synced with
   none, the body loses its collider.
3. A trimesh on a non-static body is decomposed into convex parts; a
   heightfield on a non-static body is refused with an error. A convex
   hull or trimesh Rapier rejects, and a `ColliderShape3D` this backend
   does not know, fall back to a sphere of radius 0.5 with a warning.
   A child collider sits at its collider offset plus its local pose.
4. Forces from `ForceBuffer3D` last one step.
5. The Kani proofs check that collision layers map to Rapier groups as
   `CollisionFilter::allows` decides, and that query filtering matches
   the membership predicate.

## Dependencies

- `acacia-physics3d` (the contract and systems), `acacia-physics-rapier`
  with `3d` (the shared core), `acacia-physics-core`, `acacia-core`,
  `acacia-ecs`, `acacia-app`, `acacia-node`, `rapier3d`. The benchmark
  and the example use `acacia-benchmark-support`, the benchmark `criterion`.
- Dependents: `acacia-physics3d-ffi`, `acacia-runtime`, `acacia`,
  `acacia-editor-manifest`.

## Features

- `parallel`: turns on threaded phase execution in `acacia-ecs`.
- `parallel-pipeline`: Rapier's parallel pipeline, through
  `parallel-pipeline-3d` of `acacia-physics-rapier` and the `parallel`
  feature of `rapier3d`.
- `profiler`: turns on the `acacia-ecs` profiler. The `tier_stress`
  example needs `parallel` and `profiler`.

## Testing

- `src/tests/backend/` drives the backend directly (bodies,
  classification, events, queries); `src/tests/plugin/` and
  `src/tests/system_tests/` run full apps (forces, motion set before the
  body exists, kinematic moves of built bodies, enablement, events,
  writeback, sync, step, cleanup, joints, characters, static colliders).
- `tests/integration/physics_phase_gate.rs` is the phase-gate suite; its
  collision sequence and gravity trace are `insta` snapshots under
  `tests/integration/physics_phase_gate_cases/snapshots/`.
- `benches/physics3d_frame.rs` (`physics3d-frame` in `benchmarks.toml`)
  counts the instructions of whole frames through `PhysicsPlugin3D`:
  resting and touching stacks, bodies on the move, a swapped wave, events
  read by a system, characters, and batches of raycasts and overlaps. It
  fails when a frame started a thread, so its counts never depend on the
  number of cores.
- Steps: `physics.3d-rapier`; `kani.classification` runs
  `contact_group_mapping` and `query_membership_predicate` by path;
  `formal.reachability.benchmark-workloads` compiles the example.

## Entry points

- `PhysicsPlugin3D`, added by `acacia-runtime` and
  `acacia-editor-manifest` for the `acacia-physics3d` package and
  re-exported by `acacia`.
