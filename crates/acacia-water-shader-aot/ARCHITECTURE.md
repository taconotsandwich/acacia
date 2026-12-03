# acacia-water-shader-aot

The `acacia-water` package's shader groups for player bakes: the wave
cascade, scene copy and surface shaders that `acacia-water` declares.

Package: `acacia-water`. Zone: tooling.

## Responsibilities

- Declares `SHADER_GROUPS`: one group, `acacia-water`, required by the
  `acacia-water` package, over `acacia_water::shader_registry::variant_sets`.
- `register` adds that registry and group to a `ShaderRegistry`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `SHADER_GROUPS` and `register`; `#![forbid(unsafe_code)]` |
| `tests/integration/main.rs` | Bake and emit checks, layout check, package selection |
| `tests/integration/metal_abi.rs` | Threadgroup memory of the FFT entry points on Metal |

## Key types

- `SHADER_GROUPS`: the `ShaderGroup` list a player bake selects from.

## Invariants and decisions

1. Never enters the shipped runtime graph: `absent_from_shipped_runtime_graph`
   in `crates/acacia-shader-aot/tests/integration/runtime_graph.rs`.
2. Selecting `acacia-water` yields exactly `water_cascades`,
   `water_scene` and `water_surface`, four variants, and no other draw
   shaders; selecting no package or an unrelated one yields none.
3. On Metal, the cascade shader's FFT entry points `rows` and `columns`
   each declare and allocate two threadgroup arguments; `evolve` uses
   none.
4. The crate holds no shader source; the variant sets and their WGSL
   stay in `acacia-water`, which it depends on with `shader-authoring`.

## Dependencies

- `acacia-water` (`shader-authoring`), `acacia-shader-groups`.
- Dependents: `acacia-build`, `acacia-editor-shaders`,
  `acacia-rendering3d-shader-aot` and `acacia-acceptance`, through their
  `acacia-water` features.

## Testing

- `tests/integration/main.rs`: every variant bakes for wgpu and ash and
  emits MSL and SPIR-V; light records match the uploaded layout.
- `tests/integration/metal_abi.rs`: the threadgroup memory check above.
- `acacia-rendering3d-shader-aot` registers this crate's groups to draw
  water in `gpu.motion-vectors` and `gpu.render3d-lights`.
- Steps: `breadth.acacia-water-shader-aot`.

## Entry points

- `register`, called from `crates/acacia-build/src/package_shaders.rs`
  and `crates/acacia-editor-shaders/package_shaders.rs`, both generated
  by `just packages sync --write`.
