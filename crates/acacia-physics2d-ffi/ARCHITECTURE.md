# acacia-physics2d-ffi

The C ABI that C# scripts use for 2D physics: `extern "C"` exports over
the components, worlds and queries of `acacia-physics2d`.

Package: `acacia-physics2d`. Zone: runtime.

## Responsibilities

- Exports rigidbodies (component, velocity, forces, wake), colliders
  (circle, box, capsule, polygon, edge, props), joints, character
  controllers, gravity and scene queries; links Rapier only in tests.

## Layout

| Module | Responsibility |
|---|---|
| `rigidbody`, `colliders`, `extended_colliders`, `joints`, `character`, `gravity`, `queries` | The exports, grouped by the `api/` descriptor domains |
| `types`, `component_probe` | `Ffi*` to `acacia-physics2d` conversions and constants; the component-existence probe |
| `test_fixtures` | `acacia_physics2d_test_world_register_components` for the native test world |
| `ffi_types` | Includes `src/ffi_types_physics2d.rs`, written by `acacia-bindgen` from `api/*.toml` |

## Key types

- `DOMAIN_FFI_EXPORTS`: the `physics2d` export table.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`, one table for all six domains, because a crate
   gets exactly one.
2. During script dispatch, component setters and rigidbody velocity,
   force and wake calls defer through
   `script_commands::push_world_command` (existing `Rigidbody2D` and
   `CharacterController2D` setters route through
   `acacia_scripting_core::checked_write`); the rigidbody, velocity and
   gravity getters read the overlay first, so a script sees its own pending
   writes.
3. Every rigidbody call fails with `EntityDead` when the entity is gone and
   with `ComponentNotFound` when it has no `Rigidbody2D`; a setter never
   adds one. The component and the velocities work before the body is
   built, and a velocity nobody set reads as zero until then.
4. `FfiColliderProps2D` carries no material, and
   `acacia_collider_props2d_set` keeps the entity's existing one, so
   scripts never change friction, restitution or combine rules.

## Dependencies

- `acacia-physics2d`, `acacia-physics-core`, `acacia-ffi-abi`,
  `acacia-scripting-core`, `acacia-scripting-ffi`, `acacia-ecs`,
  `acacia-core`. Dependent: `acacia-runtime`.

## Testing

- `src/tests/` covers the probe and generated types; `tests/integration/`
  covers gravity and bodies before and after they are built (on Rapier),
  physics and rigidbody, and
  `domain_table_registers_every_no_mangle_export` holds invariant 1.
- Steps: `breadth.acacia-physics2d-ffi`, `isolation.physics2d-ffi-build`,
  `fast.bindgen-consistency`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`; `crates/acacia-bindgen/src/api_sources.rs`
  lists `api/` as the `physics2d` source.
- `register` installs the component probe;
  `crates/acacia-runtime/src/package_ffi.rs` calls it.
