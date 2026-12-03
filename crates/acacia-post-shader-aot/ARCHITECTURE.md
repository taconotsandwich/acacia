# acacia-post-shader-aot

The `acacia-post` package's shader groups for player bakes, and the GPU
tests that run its post passes through real render graphs.

Package: `acacia-post`. Zone: tooling.

## Responsibilities

- Registers the crate registry of `acacia-post`'s `VARIANT_SETS` and two
  `ShaderGroup`s (`SHADER_GROUPS`) that pick which post shaders a player
  bake ships. Holds no runtime code: the features and WGSL are in
  `acacia-post`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `SHADER_GROUPS` and `register` |
| `src/tests/` | Bake, emit, light-layout and group-selection checks |
| `tests/integration/` | Emission and reflection, capture outputs, post filters, output sizing |

## Key types

- `SHADER_GROUPS`: `acacia-post/shared` (`SHARED_VARIANT_SETS`: bloom,
  anti-aliasing, tonemap, composite), required by the `acacia-post`
  package; `acacia-post/post3d` (`POST3D_VARIANT_SETS`: depth copy, Hi-Z,
  SSAO, SSR, TAA, motion blur, depth of field, exposure histogram,
  volumetric fog, atmosphere), required by `acacia-rendering3d`.

## Invariants and decisions

1. The depth-consuming passes ship only when the 3D render path does, so a
   2D game with post effects bakes no SSAO or SSR.
2. `volumetric_scatter` declares `GpuLight3D` in its uploaded layout.
3. The crate stays out of the shipped runtime graph; the test
   `absent_from_shipped_runtime_graph` in
   `crates/acacia-shader-aot/tests/integration/runtime_graph.rs` checks it.

## Dependencies

- `acacia-post` (`shader-authoring`), `acacia-shader-groups`.
- Dependents: `acacia-build` and `acacia-editor-shaders` behind their
  `acacia-post` feature, `acacia-acceptance`, and the rendering3d and vfx
  `-shader-aot` crates, which register these groups in their fixtures.

## Testing

- `src/tests/`: the registry bakes for wgpu and ash, emits MSL and SPIR-V
  with reflection, and selects groups by package.
- `tests/integration/`: bloom entry points and the `depth_copy` storage
  format; captures at their own size, colour grading against an HDR
  reference and bloom energy (`capture_outputs`); post at native size
  while scene and depth stay scaled (`output_sizing`).
- Steps: `breadth.acacia-post-shader-aot`, `gpu.capture-outputs`,
  `gpu.output-sizing`.

## Entry points

- `register`, called by `acacia-build` and `acacia-editor-shaders`.
