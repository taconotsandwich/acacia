# acacia-terrain2d-shader-aot

The 2D terrain package's shader group for player and editor bakes: it
hands `acacia-terrain`'s `SHAPE_SHADER_VARIANTS` to the offline shader
compiler.

Package: `acacia-terrain2d`. Zone: tooling.

## Responsibilities

- Declares which shader sets the `acacia-terrain2d` package adds to a
  bake. Holds no shader source and compiles nothing itself.
- Build-time only; it is never in a game's dependency graph.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `SHADER_GROUPS` and `register` |
| `src/tests/` | Bake and selection tests |

## Key types

- `SHADER_GROUPS`: one `ShaderGroup` named `acacia-terrain2d`, required
  by the `acacia-terrain2d` package, holding the shape painter variants.

## Invariants and decisions

1. Selecting `acacia-terrain2d` on top of the 2D rendering packages adds
   exactly the `terrain2d` set and its four painter variants; an
   unrelated package selects nothing.
2. The sets come from `acacia-terrain` built with `shader-authoring`, so
   the WGSL sources stay out of game builds of that crate.

## Dependencies

- `acacia-terrain` (`shader-authoring`, `terrain2d`),
  `acacia-shader-groups`; `acacia-light2d` and `acacia-render2d` with
  `acacia-lighting2d`.
- Dependents: `acacia-build`, `acacia-editor-shaders`, `acacia-acceptance`.

## Features

- `acacia-lighting2d`: links 2D lighting and the terrain renderer for the
  GPU integration test, which requires it.

## Testing

- `src/tests/`: every variant bakes for wgpu and ash and emits MSL and
  SPIR-V with reflection; light records match the uploaded layout;
  package selection (invariant 1).
- `tests/integration/terrain2d.rs` draws a shape through the baked
  library on a GPU: the fill sits below the top edge, and a lit target
  uses the normal map.
- Steps: `breadth.acacia-terrain2d-shader-aot`, `gpu.terrain2d`.

## Entry points

- `register`, called by `crates/acacia-build/src/package_shaders.rs` and
  `crates/acacia-editor-shaders/package_shaders.rs`.
