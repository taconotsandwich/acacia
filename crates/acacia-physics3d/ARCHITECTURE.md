# acacia-physics3d

The engine-facing 3D physics API: components, events, queries, the world
facade, debug drawing and the systems that sync ECS state into a backend,
step it and write poses back. The backend sits behind the
`PhysicsBackend3D` trait.

Package: `acacia-physics3d`. Zone: runtime.

## Responsibilities

- Owns the 3D physics components (`Rigidbody3D`, `Collider3D`, `Joint3D`, `CharacterController3D`), their
  events, query types, node-file descriptors and the `physics3d` settings.
- Owns the systems and the debug-draw resources; `PhysicsPlugin3D` in
  `acacia-physics3d-rapier` schedules them and supplies the backend.
- Holds no physics engine and no plugin. Nothing here names a Rapier type.

## Layout

| Module | Responsibility |
|---|---|
| `backend` | `PhysicsBackend3D`, the object-safe backend contract |
| `components` | `Rigidbody3D`, `Collider3D` with its `ColliderShape3D` (sphere, box, capsule, cylinder, cone, convex hull, mesh, heightfield), `Joint3D` with its `JointKind3D`, `CharacterController3D` |
| `components::rigidbody::script_world` | With `native-scripts`, the `Rigidbody3D` calls of Rust scripts: velocities, forces, kinematic moves, mass, center of mass, sleep |
| `events` | `CollisionEvent3D`, `TriggerEvent3D`, `JointBrokenEvent3D`, `ContactPoint3D` |
| `queries` | `PhysicsQueryFilter3D`, `QueryTriggerMode3D`, `PhysicsHit3D`, `PhysicsOverlap3D`; shape casts and depenetration take a `ColliderShape3D` |
| `resources` | `PhysicsWorld3D`, `PhysicsSettings3D`, `ForceBuffer3D`, `PhysicsParentTransformCache3D`, `PhysicsDebugConfig` and `DebugDrawBuffer`, `register_physics_3d_inspection` |
| `systems` | cleanup, sync, step, joints, writeback, publish, character, debug draw |
| `engine` | Pure `check_*` and infallible `apply_*` write helpers for `Rigidbody3D`, what an unbuilt body reads as its mass and center of mass, field-offset probes, `register_teleport_hook_3d` hooking the bodies of teleported nodes into `acacia_ecs::engine::TransformTeleportHooks`, the constructors of the events and query results a backend answers with, and `resolve_query_filter_3d`, the `QueryTriggerMode3D::UseGlobal` rule |
| `node_descriptors` | `register_rigidbody_descriptor_3d`, `register_collider_descriptor_3d`, `register_joint_descriptor_3d`, `register_character_controller_descriptor_3d` |
| `script_world` (`native-scripts`) | `Physics3D`, the Rust script twin of the C# `Physics3D` statics: gravity, debug drawing and the scene queries, reached through `ScriptCtx` resources |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `PhysicsBackend3D`: `Send + Sync`, object-safe, and spoken entirely in
  engine types (`Entity`, `Vector3`, `Quaternion`, this crate's components,
  queries and events). A backend's own handles never cross it.
- `PhysicsWorld3D`: the one 3D world, a facade over
  `Box<dyn PhysicsBackend3D>` built with `from_backend`. It holds the
  pending joint-broken events, what was asked of bodies the backend has
  not built (velocities, kinematic targets, sleep) and the kinematic
  targets of built bodies until the next sync; `step` takes the whole
  `PhysicsSettings3D`.
- `PhysicsSettings3D`: the `physics3d` settings table (gravity, fixed
  timestep, solver iterations, velocity cap, sleep thresholds, CCD,
  whether queries hit triggers), validated through `acacia-physics-core`.

## Flow

1. `physics_cleanup_3d` hands the backend the active rigidbodies, bare colliders and joints as
   `PhysicsLiveEntities`: the bodies and joints of every other entity go, a despawned one's among
   them, and disabled colliders go while their body stays. What is kept for an unbuilt body stays as
   long as the entity has its `Rigidbody3D`, active or not.
2. `physics_sync_3d` rebuilds colliders that changed, creates or updates bodies and hands each its collider, a
   rebuilt one too, attaches each child collider to the nearest ancestor body found with
   `resolve_owning_body_by`, and makes a static body for a collider with no ancestor body. A body built here starts with
   what was kept for it, and a built body is asked again for the kinematic
   target set since the last sync. `joint_sync_3d` inserts active joints
   and removes deactivated ones.
3. `physics_step_3d` applies `ForceBuffer3D` and steps the world at the
   configured fixed delta.
4. `joint_break_check_3d` breaks joints past their force or torque
   thresholds.
5. `cache_parent_transforms` keeps the pose of each body's parent only;
   `physics_writeback_3d` writes non-static world and local poses back.
6. `physics_publish_events_3d` drains the world's events into ECS events
   and, when the resource exists, the `EngineEventQueue`.
7. `physics_debug_draw` fills `DebugDrawBuffer` when
   `PhysicsDebugConfig` is enabled, for the shapes its flags select.

## Invariants and decisions

1. Adding a backend means adding a crate: this crate defines the contract
   and never depends on an engine.
2. There is no default backend, so a build without a backend crate has
   no `PhysicsWorld3D`.
3. 3D physics has one world. Unlike 2D there is no world id on
   `Rigidbody3D` and no script-driven stepping.
4. A broken joint's constraint is removed and its component is marked
   broken through `acacia_physics_core::engine::break_joint`, the only
   way to break one; `joint_sync_3d` never reinserts a broken joint.
5. `ColliderShape3D`, `JointKind3D` and `PhysicsDebugFlags` are `#[non_exhaustive]`, so a shape, kind or
   flag can be added without breaking a match outside this crate.
6. Writeback compares poses by bits and leaves an unmoved body's
   transforms untouched, so change filters and transform propagation pass
   it by.
7. A velocity set before the body is built is kept in `PhysicsWorld3D`,
   not in `ForceBuffer3D`: it must read back, and the step drains forces.
   `linear_velocity` and `angular_velocity` give `None` while nothing is
   set, because the world can't tell an unbuilt body from no body. The
   static body of a bare collider doesn't count as built: it stands in
   while the entity's rigidbody is disabled.
8. `authoring` is a tooling feature no game-linked edge turns on
   (`edge-feature-purity`).
9. `CollisionEvent3D` holds the contact normals, the tangent impulse and `relative_velocity` from `entity_a`'s side;
   C# turns them around for `entity_b`. The velocity is `entity_b`'s minus `entity_a`'s as the step began, in
   `f32_4..6` of the engine event.
10. A Rust script's `Rigidbody3D` call writes `PhysicsWorld3D` or `ForceBuffer3D` at once, through `ScriptCtx`, and
    refuses with `RigidbodyError` what the C ABI refuses. `ForceBuffer3D` is a type of its own, not an alias of the
    shared buffer, because a script reaches a resource by its bare type name and the 2D buffer would share it.
11. The sync sets each active body's pose from its transform every step, dropping the kinematic target a backend
    holds, so `PhysicsWorld3D` keeps a built body's `move_position` and `move_rotation` and asks again once after the
    sync, from the pose a transform write gave it.
12. A query's `QueryTriggerMode3D::UseGlobal` resolves in one place, `engine::resolve_query_filter_3d`, which the C
    ABI and `Physics3D` both call. Without a `PhysicsWorld3D` a `Physics3D` query answers no hit, no overlap or
    `false`, as the C ABI answers C#.
13. `Physics3D` and `Rigidbody3D` implement `CallAccess` with what their calls reach, so a declared script names
    them in `call_read` (the calls taking `&ScriptCtx`) or `call_write` (all of them), and the physics resources
    stay out of `script`: a script reaches the world only through the calls.

## Dependencies

- `acacia-physics-core` (generic components, character solver, config
  checks, inspection), `acacia-core`, `acacia-ecs`, `acacia-events`,
  `acacia-app` (settings), `acacia-node` and `acacia-api-desc`
  (descriptors), `acacia-binary`; `acacia-script-host` with
  `native-scripts`.
- Dependents: `acacia-physics3d-rapier`, `acacia-physics3d-ffi`,
  `acacia-animation3d`, `acacia-animation3d-ffi`, `acacia-particles3d`,
  `acacia-tilemap3d`, `acacia-terrain`, `acacia-water`,
  `acacia-audio-event`, `acacia-runtime`, `acacia`, `acacia-build`,
  `acacia-editor-manifest`.

## Features

- `authoring`: forwards `authoring` to `acacia-api-desc`, `acacia-app`, `acacia-binary`, `acacia-node` and
  `acacia-physics-core`, and implements `AuthoringSettingsProvider` for `PhysicsSettings3D`. Turned on by the
  `editor-host` feature of `acacia-runtime` and by `acacia-editor-manifest`.
- `native-scripts`: the `Rigidbody3D` and `Physics3D` script calls, and the `CharacterController3D` one of
  `acacia-physics-core`. Turned on by the `script` feature of `acacia` and, for the tests, the self edge.

## Testing

- Unit tests under `src/tests/` (components, events, node descriptors, queries, settings, debug, world, character,
  cleanup, sync, step, writeback, publish) run without a real backend; the rigidbody script calls and `Physics3D` run
  in a `ScriptHarness` over the `test_support` backend, which keeps hand-built bodies and colliders and records the
  queries, cleanups and synced colliders it is given, and from declared scripts written with `#[script]` of the
  `acacia-script-rs` dev-dependency.
  Backend-driven tests live in `acacia-physics3d-rapier`.
- Steps: `physics.3d-api`, `isolation.editor-runtime-3d-check`,
  `tilemap.tilemap3d-physics`, `tilemap.tilemap3d-collision`,
  `fast.runtime-plugin-dylib-scripts`.

## Entry points

- The public systems, scheduled by `PhysicsPlugin3D` in `acacia-physics3d-rapier`.
- The four descriptor functions listed under Layout, for a node component registry.
- `script`: opt-in script surface re-exporting 3D physics components, events, `ContactPoint3D`,
  queries and debug flags, and with `native-scripts` `Physics3D`.
