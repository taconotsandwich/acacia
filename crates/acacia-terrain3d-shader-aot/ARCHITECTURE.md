# acacia-terrain3d-shader-aot

The 3D terrain package's shader group for player and editor bakes: it
hands `acacia-terrain`'s `TERRAIN_SHADER_VARIANTS` to the offline shader
compiler.

Package: `acacia-terrain3d`. Zone: tooling.

## Responsibilities

- Declares which shader sets the `acacia-terrain3d` package adds to a
  bake. Holds no shader source and compiles nothing itself.
- Build-time only; it is never in a game's dependency graph.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `SHADER_GROUPS` and `register` |
| `src/tests/` | Bake, selection and shading-ABI tests |

## Key types

- `SHADER_GROUPS`: one `ShaderGroup` named `acacia-terrain3d`, required
  by the `acacia-terrain3d` package.

## Invariants and decisions

1. Selecting `acacia-terrain3d` adds exactly `terrain_forward`,
   `terrain_gbuffer`, `terrain_shadow` and `terrain_debug`; an unrelated
   package selects nothing.
2. The terrain forward entry reaches the shared PBR shading functions and
   binds the same camera uniform layout as mesh lighting
   (`acacia_material::CameraUniforms`), so terrain lights like meshes.
3. The sets come from `acacia-terrain` built with `shader-authoring`, so
   the WGSL sources stay out of game builds of that crate.

## Dependencies

- `acacia-terrain` (`shader-authoring`, `render-3d`),
  `acacia-shader-groups`.
- Dependents: `acacia-build`, `acacia-editor-shaders`, `acacia-acceptance`.

## Testing

- `src/tests/mod.rs`: every variant bakes for wgpu and ash and emits MSL
  and SPIR-V with reflection; light records match the uploaded layout;
  package selection (invariant 1).
- `src/tests/pbr_shading.rs` holds invariant 2 with `naga`.
- Steps: `breadth.acacia-terrain3d-shader-aot`.

## Entry points

- `register`, called by `crates/acacia-build/src/package_shaders.rs` and
  `crates/acacia-editor-shaders/package_shaders.rs`.
