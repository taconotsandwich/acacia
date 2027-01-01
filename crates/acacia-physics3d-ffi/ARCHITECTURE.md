# acacia-physics3d-ffi

The C ABI that C# scripts use for 3D physics: `extern "C"` exports over
the components, world and queries of `acacia-physics3d`.

Package: `acacia-physics3d`. Zone: runtime.

## Responsibilities

- Exports rigidbodies, colliders, joints, character controllers, scene
  queries, gravity and debug drawing. Holds no physics of its own and
  links Rapier only in its tests.

## Layout

| Module | Responsibility |
|---|---|
| `rigidbody`, `collider`, `joints`, `character`, `physics_query`, `physics_debug` | The exports of one `api/` descriptor domain each |
| `conversions`, `overlays`, `component_probe` | `Ffi*` to `acacia-physics3d` types; a script's pending joint writes; the component-existence probe |
| `ffi_types` | Includes `src/ffi_types_physics3d.rs`, written by `acacia-bindgen` from `api/*.toml` |

## Key types

- `DOMAIN_FFI_EXPORTS`: the `physics3d` export table.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`, one table for all six domains.
2. A setter called during script dispatch defers through
   `script_commands::push_world_command` (existing `Rigidbody3D`,
   `CharacterController3D`, `Collider3D` and `PhysicsDebugConfig` setters
   route through `acacia_scripting_core::checked_write`); rigidbody,
   collider, joint and gravity getters read the overlay first, so a script
   sees its own pending writes.
3. Every rigidbody call fails with `EntityDead` when the entity is gone and
   with `ComponentNotFound` when it has no `Rigidbody3D`; a setter never
   adds one. The component and the velocities work before the body is
   built, and a velocity nobody set reads as zero until then.
4. Collider and joint calls fail the same way when the entity has no
   `Collider3D` or `Joint3D`; a joint write keeps `broken`. A shape or
   joint kind with no C ABI form reads back as `Unsupported`, and a
   shape's points, indices and heights are read with the counts
   `acacia_collider3d_get_shape` reports. `collider::ShapeArgs` reads a C
   ABI shape for the collider and for the shape cast and depenetration
   queries.
5. A query's filter resolves `UseGlobal` through
   `acacia_physics3d::engine::resolve_query_filter_3d`, the rule the Rust
   script `Physics3D` follows too.
6. A query that fills a buffer writes what fits and answers the full count.

## Dependencies

- `acacia-physics3d`, `acacia-physics-core`, `acacia-ffi-abi`,
  `acacia-scripting-core`, `acacia-scripting-ffi`, `acacia-ecs`,
  `acacia-core`. Dependent: `acacia-runtime`.

## Testing

- `tests/integration/`, a module per domain; `live_rigidbody`,
  `unbuilt_rigidbody`, `plugin_joint` and `physics_query` run on Rapier, and
  `domain_table_registers_every_no_mangle_export` holds invariant 1.
- `tests/rigidbody_lookup.rs` hosts CoreCLR via `acacia-script-cs::test_harness`
  to verify that managed lookup resolves the registered native `Rigidbody3D`
  and that a script can set it before its body is built.
- Steps: `breadth.acacia-physics3d-ffi`,
  `isolation.physics3d-ffi-build`, `fast.bindgen-consistency`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register` installs the component probe and retains the export table;
  `acacia-runtime` calls it from `crates/acacia-runtime/src/package_ffi.rs`.
