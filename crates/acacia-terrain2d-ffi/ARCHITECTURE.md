# acacia-terrain2d-ffi

The C ABI that C# scripts use for the 2D spline terrain: `extern "C"`
exports over the `Terrain2D` component and the outline math of
`acacia-terrain`.

Package: `acacia-terrain2d`. Zone: runtime.

## Responsibilities

- Exports the control points, every `Terrain2D` property and the
  stateless `acacia_shape_outline_*` helpers. Holds no shape logic: points
  and outlines are `acacia-terrain`'s `terrain2d` and `outline`, and the
  winding test is `acacia-core`'s `Geometry2D`.

## Layout

| Module | Responsibility |
|---|---|
| `points`, `properties` | Point reads and edits, bounds and the outline of an entity's shape; one getter and setter per property |
| `outline` | `acacia_shape_outline_*` over caller-supplied points, with no entity |
| `access` | The shared read and write path for one entity's `Terrain2D` |
| `types`, `ffi_types` | `FfiShapePoint` conversions; `src/ffi_types_terrain2d.rs`, written by `acacia-bindgen` from `api/terrain2d.toml` |
| `component_probe`, `test_fixtures` | The component-existence probe; `acacia_terrain2d_test_world_attach` for the C# tests |

## Key types

- `FfiShapePoint`: one control point as C# lays it out.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`.
2. Writes go through `acacia_scripting_core::checked_write` with
   `acacia_terrain::engine::terrain2d::{check_terrain_2d, apply_terrain_2d}`:
   each edit copies, validates and rejects invalid shapes before mutation,
   and deferred flushes preserve errors instead of swallowing them.

## Dependencies

- `acacia-terrain` (`terrain2d`), `acacia-ffi-abi`,
  `acacia-scripting-core`, `acacia-scripting-ffi`, `acacia-ecs`,
  `acacia-loader`, `acacia-core`. Dependent: `acacia-runtime`.

## Testing

- `tests/integration/main.rs`: point writes mark the mesh dirty, deferred
  writes and their flush, argument errors, and
  `terrain2d_domain_table_registers_every_export` for invariant 1.
  `dotnet/Acacia/Engine/Tests/Terrain2DTests.cs` drives the exports from C#.
- Steps: `breadth.acacia-terrain2d-ffi`, `fast.bindgen-consistency`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register` installs the component probe; `acacia-runtime` calls it
  from `crates/acacia-runtime/src/package_ffi.rs`.
