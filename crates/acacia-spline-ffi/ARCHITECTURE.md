# acacia-spline-ffi

The C ABI that C# `Spline2D` and `Spline3D` call: stateless sampling over
the points a managed spline holds, and the copy of a node's spline
component the managed side takes.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Exports `acacia_spline2d_*` and `acacia_spline3d_*`: validate, length,
  sample by fraction or distance, closest point, split, and `get`, which
  copies an entity's spline component out.
- Owns the wire structs (`FfiSplinePoint2D`/`3D`, `FfiSplineSample2D`/`3D`,
  `FfiSplineNearest2D`/`3D`) and their descriptor, `api/spline.toml`.
- Lends domain `-ffi` crates whose components hold a spline the 2D point
  wire codec and `read_spline2d`.
- Holds no spline math: every call builds an `acacia-spline` spline and
  asks it.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | The wire structs and their codec, `read_spline2d`, the exports, `register` and the `domain_ffi_exports!` table |
| `api/spline.toml` | The bindgen descriptor of the exports and wire structs |

## Key types

- `FfiSplinePoint2D`, `FfiSplinePoint3D`: one point on the wire, its mode a
  `SplineTangentMode` discriminant; `decode` refuses an unknown mode,
  `encode` writes the padding as zero. The 2D pair is public for the
  domain `-ffi` crates.
- `FfiSplineSample3D`: carries its rotation as an `FfiQuat`, the
  wire form the other exports pass rotations in.

## Flow

A sampling call reads the caller's points through `read_spline2d` or its
3D counterpart, which decode each point and build the spline through
`with_points` (refusing non-finite values and too many points), then asks
the spline and writes the answer to the caller's slot. `get` reads the component from the bound world, writes its count and
closure, and copies the points when the caller's buffer holds them all.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`, with each `get` under its dimension.
2. A spline the caller cannot build is `InvalidArgument` with the
   `SplineError` text; a missing component is `ComponentNotFound`, a dead
   entity `EntityDead`, and a buffer too small for `get` or `split` is
   `InvalidArgument` after the count is written.
3. The export names, wire layouts and descriptor stem are those C# was
   generated against; bindgen orders descriptors by stem, so the
   descriptor's place in the generated files does not depend on this
   crate.

## Dependencies

- `acacia-core`, `acacia-spline`, `acacia-scripting-core` (`managed`),
  `acacia-ecs`, `acacia-ffi-abi`, `glam`.
- Dependents: `acacia-runtime` (with its `acacia-core` feature) and
  `acacia-terrain2d-ffi`.

## Features

- `dimension-2d`, `dimension-3d` (default): `acacia_spline2d_get` and
  `acacia_spline3d_get`, which read that dimension's component.

## Testing

- `src/tests/spline.rs`: sampling by fraction and distance, length,
  argument and point refusals, the shared 2D codec, closest point, split,
  3D rolls, the count-then-copy `get` of both components, and
  `the_spline_domain_table_registers_every_export` for invariant 1.
  `dotnet/Acacia/Engine/Tests/SplineTests.cs` drives the exports from C#.
- Steps: `breadth.acacia-spline-ffi`, `fast.bindgen-consistency`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register` retains the export table; `acacia-runtime` calls it from
  `crates/acacia-runtime/src/package_ffi.rs`.
