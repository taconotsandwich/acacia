# acacia-physics2d-ffi

The C ABI that C# scripts use for 2D physics: `extern "C"` exports over
the components, worlds and queries of `acacia-physics2d`.

Package: `acacia-physics2d`. Zone: runtime.

## Responsibilities

- Exports rigidbodies (component, velocity, forces, wake), the
  `Collider2D` properties and shape, `Joint2D`, character controllers,
  gravity and scene queries; links Rapier only in tests.

## Layout

| Module | Responsibility |
|---|---|
| `rigidbody`, `collider`, `joints`, `character`, `gravity`, `queries` | The exports, grouped by the `api/` descriptor domains; `collider::ShapeArgs` reads a C ABI shape for the collider and the shape queries |
| `types`, `overlays`, `component_probe` | The rigidbody conversions and interpolation constants; a script's pending joint writes; the component-existence probe |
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
   `script_commands::push_world_command` (existing `Rigidbody2D`,
   `CharacterController2D` and `Collider2D` setters route through
   `acacia_scripting_core::checked_write`); the rigidbody, velocity,
   collider, joint and gravity getters read the overlay first, so a script
   sees its own pending writes.
3. Every rigidbody call fails with `EntityDead` when the entity is gone and
   with `ComponentNotFound` when it has no `Rigidbody2D`; a setter never
   adds one. The component and the velocities work before the body is
   built, and a velocity nobody set reads as zero until then.
4. Collider and joint calls fail with `EntityDead` when the entity is
   gone and with `ComponentNotFound` when it has no `Collider2D` or
   `Joint2D`; a setter never adds one, and a joint write keeps `broken`.
5. A shape or joint kind with no C ABI form reads back as `Unsupported`.
   A shape's points are read with the count `acacia_collider2d_get_shape`
   reports; any other count is refused and writes nothing.
6. Gravity reads and writes go through the `acacia_physics2d::engine`
   gravity rule, which the Rust script `Physics2D` follows too; the
   overlay that shows a script its deferred write stays here.
7. A query that fills a buffer writes what fits and answers the full count.

## Dependencies

- `acacia-physics2d`, `acacia-physics-core`, `acacia-ffi-abi`,
  `acacia-scripting-core`, `acacia-scripting-ffi`, `acacia-ecs`,
  `acacia-core`. Dependent: `acacia-runtime`.

## Testing

- `src/tests/` covers the probe, the overlays and generated types; `tests/integration/`
  covers gravity and bodies before and after they are built (on Rapier),
  physics and rigidbody, and
  `domain_table_registers_every_no_mangle_export` holds invariant 1.
- Steps: `breadth.acacia-physics2d-ffi`, `isolation.physics2d-ffi-build`,
  `fast.bindgen-consistency`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`; `crates/acacia-bindgen/src/api_sources.rs`
  lists `api/` as the `physics2d` source.
- `register` installs the component probe and retains the export table;
  `crates/acacia-runtime/src/package_ffi.rs` calls it.
