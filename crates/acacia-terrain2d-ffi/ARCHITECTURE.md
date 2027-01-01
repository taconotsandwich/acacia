# acacia-terrain2d-ffi

The C ABI that C# scripts use for the 2D spline terrain: `extern "C"`
exports over the `Terrain2D` component, its spline and point styles, and
the outline and split style a terrain gives a spline.

Package: `acacia-terrain2d`. Zone: runtime.

## Responsibilities

- Exports the spline and its point styles, every `Terrain2D` property and
  the stateless `acacia_terrain2d_compute_outline` and
  `acacia_terrain2d_split_style`. Holds no shape logic: the terrain is
  `acacia-terrain2d`'s `Terrain2D`, and spline points cross the ABI as
  `acacia-spline-ffi`'s `FfiSplinePoint2D`, read with its
  `read_spline2d`.

## Layout

| Module | Responsibility |
|---|---|
| `points`, `properties` | Spline and point reads and edits, bounds and the outline of an entity's shape; one getter and setter per property |
| `outline` | The outline and split style of a caller-supplied spline, with no entity |
| `access` | The shared read and write path for one entity's `Terrain2D` |
| `types` | `FfiShapePointStyle` and the readers of borrowed splines and styles |
| `component_probe`, `test_fixtures` | The component-existence probe; `acacia_terrain2d_test_world_attach` for the C# tests |

## Key types

- `FfiShapePointStyle`: one point's style as C# lays it out, declared in
  `api/terrain2d.toml` beside the hand-written struct, as
  `FfiSplinePoint2D` is.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`.
2. Writes go through `acacia_scripting_core::checked_write` with
   `acacia_terrain2d::engine::{check_terrain_2d, apply_terrain_2d}`:
   each edit copies, validates and rejects invalid shapes before mutation,
   and deferred flushes preserve errors instead of swallowing them.
   `acacia_terrain2d_last_error` names the `Terrain2DError` of a refusal.
3. A spline and its styles cross together with one count, so the two
   stay the same length; a closed flag or corner flag other than zero or
   one is refused.

## Dependencies

- `acacia-terrain2d`, `acacia-spline`, `acacia-spline-ffi`,
  `acacia-ffi-abi`, `acacia-scripting-core`, `acacia-scripting-ffi`,
  `acacia-ecs`, `acacia-loader`, `acacia-app`, `acacia-core`. Dependent:
  `acacia-runtime`.

## Testing

- `tests/integration/main.rs`: spline writes mark the mesh dirty, deferred
  writes and their flush, argument errors and invariant 3, the outline and
  split style, and `terrain2d_domain_table_registers_every_export` for
  invariant 1.
  `dotnet/Acacia/Engine/Tests/Terrain2DTests.cs` drives the exports from C#.
- Steps: `breadth.acacia-terrain2d-ffi`, `fast.bindgen-consistency`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register` registers requested assets, installs the component probe and
  retains the export table; `acacia-runtime` calls it from
  `crates/acacia-runtime/src/package_ffi.rs`.
