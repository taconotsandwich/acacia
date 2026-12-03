# acacia-terrain2d-ffi

The C ABI that C# scripts use for the 2D spline terrain: `extern "C"`
exports over the `Terrain2D` component and the outline math of
`acacia-terrain`.

Package: `acacia-terrain2d`. Zone: runtime.

## Responsibilities

- Exports the control points, every `Terrain2D` property and the
  stateless `acacia_shape_outline_*` helpers. Holds no shape logic: points
  and outlines are `acacia-terrain`'s `terrain2d` and `outline`.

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
2. A write edits a copy, runs `Terrain2D::validate` and refuses an
   invalid shape before anything changes. During script dispatch it is
   recorded in the overlay and queued with `push_world_command`, which
   reapplies the change to the current component, so a later read in the
   same callback sees it and consecutive callbacks do not lose writes.

## Dependencies

- `acacia-terrain` (`terrain2d`), `acacia-scripting-core`,
  `acacia-scripting-ffi`, `acacia-ecs`, `acacia-loader`, `acacia-core`;
  `acacia-ffi-abi` on Windows MSVC. Dependent: `acacia-script-cs`.

## Testing

- `tests/integration/main.rs`: point writes mark the mesh dirty, deferred
  writes and their flush, argument errors, and
  `terrain2d_domain_table_registers_every_export` for invariant 1.
  `dotnet/Acacia/Engine/Tests/Terrain2DTests.cs` drives the exports from C#.
- Steps: `breadth.acacia-terrain2d-ffi`, `fast.bindgen-consistency`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register` installs the component probe; `acacia-script-cs` calls it
  from `crates/acacia-script-cs/src/package_ffi.rs`.
