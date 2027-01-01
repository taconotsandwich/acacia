# acacia-physics-core

The physics pieces 2D and 3D share, written once over a vector type:
the collider, materials, joints, the character controller and its
solver, the force buffer, configuration checks, writeback helpers and the
`acacia.physics` inspection domain.

Package: `acacia-physics`. Zone: runtime.

## Responsibilities

- Owns the dimension-free components and resources that `acacia-physics2d`
  and `acacia-physics3d` instantiate with `Vector2` or `Vector3`, and the
  algorithms that need no physics engine: the character sweep-and-slide
  solver, joint break evaluation, parent-chain resolution.
- Owns the runtime inspection provider for both dimensions.
- Holds no physics engine, world, plugin or system. Rapier lives in
  `acacia-physics-rapier` and the `-rapier` dimension crates; scheduling
  lives in the dimension crates.

## Layout

| Module | Responsibility |
|---|---|
| `math` | `PhysicsVector`, sealed over `Vector2` and `Vector3`; it names each generic component per dimension (`COLLIDER_NAME`, `CHARACTER_CONTROLLER_NAME`, `JOINT_NAME`) and the resource its character motions queue in (`MotionBuffer`) |
| `collider`, `material`, `events` | `Collider<V, S>`: a dimension's shape `S` and the shared properties (trigger, friction, restitution, combine modes, filter, offset, density, contact skin) and `ColliderError`; `PhysicsMaterial` and its combine rules; `ContactPoint` |
| `joint` | `Joint<V, J>` over a dimension's joint kind, `JointMotor`, `JointError`, `evaluate_joint_break` |
| `joint_serde` | How a stored joint is written and checked, for the joint kinds of both dimensions: defaults, blank body ids, anchors, axes and limits |
| `engine` | The range checks the setters, the C ABI and the dimension crates share, `CheckShape` and `CheckJointKind`, the writes engine code makes past the setters, and `break_joint`, the one way to mark a joint broken |
| `character` | `CharacterController<V>`, `CharacterShape`, `CollisionFlags`, `CharacterMotionBuffer` and its resource types `CharacterMotionBuffer2D` and `CharacterMotionBuffer3D`, the `CharacterWorldQuery` trait and `resolve_character_motion`; with `native-scripts`, the script call `CharacterController::move_by` and `CharacterControllerError` |
| `force_buffer` | `ForceBuffer<V, T>` of `ForceEntry` commands, which each dimension wraps in a resource type of its own |
| `config` | `RigidbodyError` (what a rigidbody setter or script call refuses), `PhysicsError`, `validate_base_config` and the field checks, `fixed_update_delta`, `load_config_from_table`, `prepare_config_apply` |
| `sync`, `parent_transform_cache`, `writeback`, `backend` | `resolve_owning_body_by`; `PhysicsParentTransformCache`; `f32_slice_bits_equal`; `PhysicsLiveEntities` for a backend's dead-entity pass |
| `node_descriptors` | Builders for the node-file descriptors of the physics components (`physics_component_descriptor`, `collider_fields`, `common_rigidbody_fields`, `joint_fields`, ...) |
| `inspection` | `PhysicsInspectionState`, `PhysicsPhaseGuard`, `PhysicsInspectionProvider` and the `PhysicsInspection` payload |
| `src/script.rs` | Explicit opt-in script API re-exports: the error types and `JointMotor` |

## Key types

- `PhysicsVector`: the vector operations the shared code needs. Sealed,
  so the generic components exist only as their 2D and 3D instances.
- `CharacterWorldQuery<V>`: the two queries the character solver asks of
  a physics world, `depenetration` and `shape_cast`. Each dimension crate
  implements it over its world; `resolve_character_motion` holds the
  solver once.
- `PhysicsInspectionState`: the world resource holding per-dimension
  phase timings and a `PhysicsDimensionReader` per dimension.

## Flow

1. A dimension crate's character system aggregates a frame's motions
   (`CharacterMotionBuffer::aggregate_motions`) and calls
   `resolve_character_motion` per controller: a capped depenetration push,
   up to `max_iterations` shapecast-and-slide passes with stair stepping,
   then a snap to the ground when the motion does not rise.
   `update_character_controller_state` writes the result back.
2. Each dimension crate registers its world reader through
   `configure_physics_inspection` (`register_physics_2d_inspection`,
   `register_physics_3d_inspection`) and times each step phase with a
   `PhysicsPhaseGuard`; `PhysicsInspectionProvider::capture` encodes both
   dimensions' snapshots as one typed payload.

## Invariants and decisions

1. Depenetration moves a character at most `MAX_DEPENETRATION_PER_FRAME`
   per step, so a deep overlap resolves over several steps.
2. Ground snapping never runs for a rising motion, so a slow jump is not
   pulled back to the ground.
3. `resolve_owning_body_by` walks at most `MAX_PARENT_CHAIN_DEPTH`
   ancestors, so a cyclic or very deep hierarchy cannot hang the sync.
4. Writeback compares poses with `f32_slice_bits_equal`, by bits, so a
   change between `0.0` and `-0.0` is never skipped.
5. `validate_base_config` bounds the fixed timestep to 0.00001..0.1 and
   the solver iterations to 1..64; `fixed_update_delta` panics on an
   invalid configuration rather than step with it.
6. The inspection provider registers in the world with
   `register_provider` the first time `configure_physics_inspection` runs
   there, so a world serves it once a physics plugin has built.
7. `authoring` is a tooling feature no game-linked edge turns on
   (`edge-feature-purity`).
8. Components keep their fields private: a setter refuses what C# refuses
   with the error of its component, and a stored value is taken as it is.
   The collision flags, ground and velocity of a character controller are
   read-only outside the solver.
9. A clone redirects a `Joint`'s bodies and a `CharacterController`'s
   `ground_entity` to their copies when it copies them (`MapEntities`), so
   a joint inside a cloned subtree joins the copies.
10. A Rust script's `CharacterController::move_by` queues in the motion
   buffer of its dimension through `ScriptCtx` and refuses with
   `CharacterControllerError` what the C ABI refuses, in its order: a
   motion that is not finite, a dead node, no buffer. Each dimension's
   buffer is its own type because a script names a resource by its bare
   type name, which the shared buffer would give both.
11. `CharacterController<Vector2>` and `CharacterController<Vector3>` implement
    `CallAccess`: `move_by` writes the motion buffer of the dimension, so a
    declared script names the controller in `call_write`, and the buffers
    stay out of `script`.

## Dependencies

- `acacia-core`, `acacia-ecs`, `acacia-app` (settings errors),
  `acacia-binary` (settings tables, typed payloads), `acacia-api-desc`
  (descriptors), `acacia-inspection`; `acacia-script-host` with
  `native-scripts`.
- Dependents: `acacia-physics-rapier`, `acacia-physics2d`,
  `acacia-physics3d`, their `-rapier` and `-ffi` crates,
  `acacia-terrain` and `acacia-runtime`, which exposes the motion buffers
  to scripts.

## Features

- `authoring`: forwards `authoring` to `acacia-api-desc`, `acacia-app` and
  `acacia-binary`, and marks layer-mask descriptor fields with the
  `PhysicsLayers` picker and their defaults. Turned on by the `authoring`
  features of `acacia-physics2d` and `acacia-physics3d`.
- `native-scripts`: the character controller script call, through
  `acacia-script-host`. Turned on by `native-scripts` of
  `acacia-physics2d` and `acacia-physics3d`.

## Testing

- `src/tests/mod.rs` covers materials, components, buffers, configuration
  and the character solver without a backend; `src/tests/inspection.rs`
  drives the provider with both readers; `src/tests/clone.rs` clones
  joints and controllers with their entity references;
  `src/tests/character/script_world.rs` runs the script call in a
  `ScriptHarness`, from declared scripts too, written with `#[script]` of
  the `acacia-script-rs` dev-dependency.
- Steps: `breadth.acacia-physics-core`.

## Entry points

- None of its own; the dimension crates install its components and
  resources. `PhysicsInspectionProvider` is registered by the
  dimension plugins through `configure_physics_inspection`.
