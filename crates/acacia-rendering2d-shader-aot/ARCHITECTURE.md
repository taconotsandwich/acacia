# acacia-rendering2d-shader-aot

The 2D rendering package's shader groups for player bakes: they name the
sprite shaders `acacia-render2d` feeds to the GPU, so a build bakes the
unlit set for 2D projects and the lit sets only with 2D lighting.

Package: `acacia-rendering2d`. Zone: tooling.

## Responsibilities

- Declares two groups (`SHADER_GROUPS`): `acacia-render2d` over
  `SPRITE_SHADER_VARIANTS` (the `sprite` and `sprite_cull` sets), and
  `acacia-render2d/light2d` over `SPRITE_LIT_SHADER_VARIANTS` (the
  `sprite_lit` and `sprite_world_lit` sets).
- Adds `acacia-render2d`'s `RENDER2D_SHADER_VARIANTS` registry and both
  groups to a `ShaderRegistry` (`register`).
- Holds no runtime code.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `SHADER_GROUPS` and `register` |

## Key types

- `SHADER_GROUPS`: the unlit group, required by `acacia-rendering2d`,
  and the lit group, required by `acacia-lighting2d`.

## Invariants and decisions

1. The lit sprite shaders live in `acacia-render2d`, but their group
   requires `acacia-lighting2d`, so a project without 2D lighting bakes
   no lit variant.
2. A minimal 2D project (`acacia-core`, `acacia-rendering`,
   `acacia-rendering2d`) selects `sprite`, `sprite_cull` and
   `acacia-render`'s `SHARED_VARIANT_SETS`, without the lit sprite or 3D
   sets.
3. The crate stays out of every shipped runtime graph; the test
   `absent_from_shipped_runtime_graph` in
   `crates/acacia-shader-aot/tests/integration/runtime_graph.rs` checks it.

## Dependencies

- `acacia-render2d` (`shader-authoring`, default features off),
  `acacia-shader-groups`.
- Dependents: `acacia-build`, `acacia-editor-shaders`, the tilemap,
  terrain2d and rendering3d `-shader-aot` crates (in their tests),
  `acacia-acceptance`.

## Testing

- `src/tests/`: the registry validates, bakes for wgpu and ash, emits MSL
  and SPIR-V with reflection, light records match the uploaded layout,
  and package selection, including the minimal 2D set and the lit sets.
- Steps: `breadth.acacia-rendering2d-shader-aot`.

## Entry points

- `register`, called from `crates/acacia-build/src/package_shaders.rs`
  and `crates/acacia-editor-shaders/package_shaders.rs`.
