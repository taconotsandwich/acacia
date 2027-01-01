# acacia-physics2d

The engine-facing 2D physics API: components, events, queries, the world
registry and the systems that sync ECS state into a backend, step it and
write poses back. The backend itself sits behind the `PhysicsBackend2D`
trait.

Package: `acacia-physics2d`. Zone: runtime.

## Responsibilities

- Owns the 2D physics components (`Rigidbody2D`, `Collider2D`, `Joint2D`, `CharacterController2D`), their events,
  query types, node-file descriptors and the `physics2d` settings.
- Owns the systems; `PhysicsPlugin2D` in `acacia-physics2d-rapier` schedules them and supplies the backend.
- Holds no physics engine and no plugin. Nothing here names a Rapier type.

## Layout

| Module | Responsibility |
|---|---|
| `backend` | `PhysicsBackend2D`, the object-safe backend contract (including kinematic `move_position` and `move_rotation`) |
| `components` | `Rigidbody2D` and `WorldId2D`, `Collider2D` with its `ColliderShape2D` (Circle, Box, Capsule, Polygon, Edge), `Joint2D` with its `JointKind2D`, `CharacterController2D`, `Interpolation`, `PrevWorldTransform2D` |
| `components::rigidbody::script_world` | With `native-scripts`, the `Rigidbody2D` calls of Rust scripts: velocities, forces, waking |
| `events` | `CollisionEvent2D`, `TriggerEvent2D`, `JointBrokenEvent2D`, `ContactPoint2D` |
| `queries` | `PhysicsQueryFilter2D`, `QueryTriggerMode2D`, `PhysicsHit2D`, `PhysicsOverlap2D`; shape casts and depenetration take a `ColliderShape2D` |
| `resources` | `PhysicsWorld2D`, `PhysicsWorlds2D`, `PhysicsBackendFactory2D`, `PhysicsSettings2D`, `ForceBuffer2D`, `PhysicsRoutingCache2D`, `PhysicsParentTransformCache2D`, `register_physics_2d_inspection` |
| `systems` | cleanup, sync (scheduled and exclusive), step, joints, writeback, publish, character |
| `app_ext` | `AppPhysicsExt2D` (script-driven stepping) |
| `engine` | Pure `check_*` and infallible `apply_*` write helpers for `Rigidbody2D`, `register_previous_pose_reader_2d` hooking `PrevWorldTransform2D` into `acacia_ecs::engine::PreviousPoseReader2D` and `TransformTeleportHooks2D` (resetting interpolation and backend bodies on 2D teleport), `is_valid_edge`, the `CollisionEvent2D` backend constructor, and the gravity rule: `gravity_2d`, `apply_set_gravity_2d` and `apply_set_settings_gravity_2d` |
| `node_descriptors` | `register_rigidbody_descriptor_2d` and the collider, joint and character-controller descriptors |
| `script_world` (`native-scripts`) | `Physics2D`, the Rust script twin of the C# `Physics2D` statics: each world's gravity and scene queries, reached through `ScriptCtx` resources |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `PhysicsBackend2D`: `Send + Sync`, object-safe, and spoken entirely in
  engine types (`Entity`, `Vector2`, `f32` angles, this crate's components,
  queries and events). A backend's own handles never cross it.
- `PhysicsWorld2D`: a facade over `Box<dyn PhysicsBackend2D>`, built with
  `from_backend`; it carries the world's gravity, its pending joint break
  events and the velocities set on bodies the backend has not built.
- `PhysicsWorlds2D`: maps `WorldId2D` to worlds. `get_or_default` mints a
  missing world through the injected `PhysicsBackendFactory2D`;
  `step_all` steps every world. Every walk goes in id order, so the events
  of several worlds are published in the same order on every run.
- `PhysicsSettings2D`: the `physics2d` settings table (gravity, fixed
  timestep, `SimulationMode2D`, solver iterations), validated through
  `acacia-physics-core`.

## Flow

1. `physics_cleanup_2d` collects the active rigidbodies, bare colliders
   and joints and drops every backend object whose entity is not among
   them. It moves the velocities kept for an unbuilt body to the world its
   `Rigidbody2D` names, and drops them once the entity has none.
2. `physics_sync_2d` snapshots rigidbodies and colliders, releasing its
   query borrows before it mutates `PhysicsWorlds2D`. A body whose
   `world` changed leaves its old world. A child collider attaches to the
   nearest ancestor body found with `resolve_owning_body_by`; a collider
   with no ancestor body becomes a static body in `WorldId2D(0)`. A body
   built here starts with the velocities kept for it.
   `joint_sync_2d` inserts joints.
3. `physics_step_2d` drains `ForceBuffer2D`, routes each force to its
   body's world, and steps every world at the configured fixed delta.
4. `joint_break_check_2d` estimates force as impulse over dt and breaks
   joints past their thresholds.
5. `cache_parent_transforms_2d` keeps the pose of each body's parent only;
   `physics_writeback_2d` writes non-static world and local poses back.
6. `physics_publish_events_2d` drains every world's events into ECS
   events and, when the resource exists, the `EngineEventQueue`.

In `SimulationMode2D::Script`, `physics_step_2d` does nothing; the game
calls `physics_2d_simulate`, which runs the exclusive cleanup, sync,
force routing, step, writeback and publish once at the given dt.

## Invariants and decisions

1. Adding a backend means adding a crate: this crate defines the contract
   and never depends on an engine.
2. There is no default backend. Worlds exist only through a factory, so a
   build without a backend crate cannot step.
3. `physics_2d_simulate` warns and does nothing unless the mode is Script,
   so a world is never stepped twice in one tick.
4. A joint lives in its bodies' world; a joint whose bodies sit in two
   worlds is skipped with a warning. A broken joint's constraint is
   removed and its component is marked broken through
   `acacia_physics_core::engine::break_joint` before the event is sent.
   `ColliderShape2D` and `JointKind2D` are `#[non_exhaustive]`.
5. `CollisionEvent2D` orders `entity_a` and `entity_b` by id, sends Stay
   while a body of the pair is awake, and carries a scalar tangent impulse and
   `relative_velocity`, `entity_b`'s body velocity minus `entity_a`'s as
   the step began. The engine event carries the velocity in `f32_2..3`;
   C# gives each receiver the other node's velocity relative to its own.
6. `inspection_snapshot` sorts worlds by id, so inspection output does
   not depend on map order.
7. Writeback leaves an unmoved body's transforms untouched, so change
   filters and transform propagation pass it by.
8. A velocity set before the body is built is kept in `PhysicsWorld2D`,
   not in `ForceBuffer2D`: it must read back, and the step drains forces.
   `linear_velocity` and `angular_velocity` give `None` while nothing is
   set, because the world can't tell an unbuilt body from no body. The
   static body of a bare collider doesn't count as built: it stands in
   while the entity's rigidbody is disabled.
9. `authoring` is a tooling feature no game-linked edge turns on
   (`edge-feature-purity`).
10. A Rust script's `Rigidbody2D` call writes `PhysicsWorlds2D` or `ForceBuffer2D` through `ScriptCtx` and refuses
    with `RigidbodyError` what the C ABI refuses. `ForceBuffer2D` is its own type because a script names a resource by
    its bare type name, which 3D would share.
11. A world's gravity is its own once it exists; applying `PhysicsSettings2D` updates `default_gravity` and world 0 if
    present, and setting world 0's gravity writes `PhysicsSettings2D` and `default_gravity` through `engine` (used by
    the C ABI and `Physics2D`). A `Physics2D` query of a missing world answers no hit, no overlap or `false`.
12. `Physics2D` and `Rigidbody2D` implement `CallAccess` with what their calls reach, so a declared script names
    them in `call_read` (the calls taking `&ScriptCtx`) or `call_write` (all of them), and the physics resources
    stay out of `script`: a script reaches the worlds only through the calls.

## Dependencies

- `acacia-physics-core` (generic components, character solver, config checks, inspection), `acacia-core`, `acacia-ecs`,
  `acacia-events`, `acacia-app` (settings), `acacia-node` and `acacia-api-desc` (descriptors), `acacia-binary`;
  `acacia-script-host` with `native-scripts`.
- Dependents: `acacia-physics2d-rapier`, `acacia-physics2d-ffi`, `acacia-navigation2d`, `acacia-particles2d`,
  `acacia-tilemap`, `acacia-terrain2d`, `acacia-audio-event`, `acacia-runtime`, `acacia`, `acacia-build`,
  `acacia-editor-manifest`.

## Features

- `authoring`: forwards `authoring` to `acacia-api-desc`, `acacia-app`, `acacia-binary`, `acacia-node` and
  `acacia-physics-core`; implements `AuthoringSettingsProvider` for `PhysicsSettings2D`. Turned on by the
  `editor-host` feature of `acacia-runtime` and by `acacia-editor-manifest`.
- `native-scripts`: the `Rigidbody2D` and `Physics2D` script calls, and the `CharacterController2D` one of
  `acacia-physics-core`. Turned on by the `script` feature of `acacia` and, for the tests, the self edge.

## Testing

- Unit tests under `src/tests/` (components, events, node descriptors, queries, settings, world, sync, character,
  publish) run without a real backend; the rigidbody script calls and `Physics2D` run in a `ScriptHarness` over the
  `test_support` backend, which keeps hand-built bodies and records the queries it is asked, and from declared
  scripts written with `#[script]` of the `acacia-script-rs` dev-dependency. Backend-driven tests live in
  `acacia-physics2d-rapier`.
- Steps: `physics.2d-api`, `isolation.editor-runtime-2d-check`, `tilemap.collision-invalidation`,
  `tilemap.collision-integration`, `formal.reachability.tilemap-collision-regeneration`.

## Entry points

- `AppPhysicsExt2D` on `App`.
- The public systems, scheduled by `PhysicsPlugin2D` in `acacia-physics2d-rapier`.
- `register_rigidbody_descriptor_2d` and its sibling descriptor functions, for a node component registry.
- `script`: opt-in script surface re-exporting 2D physics components, events, `ContactPoint2D`, `ColliderShape2D`,
  `JointKind2D`, `JointMotor`, `PhysicsLayerMask` and query types, and with `native-scripts` `Physics2D`,
  `RigidbodyError` and `CharacterControllerError`.
