# acacia-tilemap2d-shader-aot

The 2D tilemap package's shader groups for player and editor bakes, over
`acacia-tilemap`'s tilemap shader sets.

Package: `acacia-tilemap`. Zone: tooling.

## Responsibilities

- Declares which tilemap shader sets a bake adds for the `acacia-tilemap`
  package; holds no shader source and compiles nothing itself.
- Build-time only; it is never in a game's dependency graph.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `SHADER_GROUPS` and `register` |

## Key types

- `SHADER_GROUPS`: `acacia-tilemap`, with `TILEMAP_DISPLAY_SHADER_VARIANTS`,
  and `acacia-tilemap/light2d`, with `TILEMAP_LIT_SHADER_VARIANTS`. Both
  pick from `TILEMAP_SHADER_VARIANTS`, the registry `register` adds.

## Invariants and decisions

1. Selecting `acacia-tilemap` over the 2D rendering packages adds exactly
   the `tilemap` set; an unrelated package selects nothing.
2. The lit set (`tilemap_lit`) needs both `acacia-tilemap` and
   `acacia-lighting2d`, so a player without 2D lighting bakes no lit tiles.
3. The sets come from `acacia-tilemap` built with `shader-authoring`, so
   the WGSL stays out of game builds of that crate.
4. The 3D tilemap adds no shaders: its chunks draw through the 3D static
   instance batches with the material shaders.

## Dependencies

- `acacia-tilemap` (`shader-authoring`, default features off),
  `acacia-shader-groups`.
- Dependents: `acacia-build` and `acacia-editor-shaders`.

## Features

- `acacia-tilemap3d`: `acacia-tilemap3d` (`render-3d`) and the 3D render crates, for the integration test only.

## Testing

- `src/tests/mod.rs`: the sets bake for wgpu and ash, emit MSL and SPIR-V
  with reflection, and match the light layout; invariants 1 and 2.
- `tests/integration/tilemap3d_frame.rs` draws a 3D tilemap floor on the
  GPU: one unlit draw per chunk and tile part, cells turned by their
  orientation, and a cleared cell leaving its pixels empty.
- Steps: `breadth.acacia-tilemap2d-shader-aot`, `gpu.tilemap3d`.

## Entry points

- `register`, called by `crates/acacia-build/src/package_shaders.rs`,
  `crates/acacia-editor-shaders/package_shaders.rs` and
  `crates/acacia-render-integration/tests/integration/package_shaders.rs`.
