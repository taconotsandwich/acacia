# acacia-environment-shader-aot

The `acacia-environment3d` package's shader groups for player bakes, over
the atmosphere, sky, capture and cloud shaders of `acacia-environment`.

Package: `acacia-environment3d`. Zone: tooling.

## Responsibilities

- Declares `SHADER_GROUPS`: one group, `acacia-environment`, required by
  `acacia-environment3d`, over `acacia_environment::shader_registry::variant_sets`.
- `register` adds that registry and group to a `ShaderRegistry`.
- Hosts GPU lighting tests that need the environment beside the 3D renderer.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `SHADER_GROUPS` and `register`; `#![forbid(unsafe_code)]` |
| `tests/integration/main.rs` | Bake and emit checks, layout check, package selection |
| `tests/integration/lighting/` | Direct and indirect lighting on the GPU against CPU references |

## Key types

- `SHADER_GROUPS`: the `ShaderGroup` list a player bake selects from.

## Invariants and decisions

1. Never enters the shipped runtime graph: `absent_from_shipped_runtime_graph`
   in `crates/acacia-shader-aot/tests/integration/runtime_graph.rs`.
2. Selecting `acacia-environment3d` yields exactly thirteen variant sets
   (atmosphere tables, sky view, aerial volume, physical sky, sky
   capture, clouds and cloud shadows) and no other draw shaders;
   selecting no package or an unrelated one yields none.
3. Holds no shader source; the variant sets and WGSL stay in
   `acacia-environment`, depended on with `shader-authoring`.

## Dependencies

- `acacia-environment` (`shader-authoring`), `acacia-shader-groups`.
- Dependents: `acacia-build` and `acacia-editor-shaders`, through their
  `acacia-environment3d` features.

## Testing

- `tests/integration/main.rs`: every variant bakes for wgpu and ash and
  emits MSL and SPIR-V; light records match the uploaded layout.
- `lighting::direct`: rect, disc and sized point, spot and directional
  lights on the forward and deferred paths against CPU integration;
  direct light layer-mask filtering across paths and light kinds; light
  clusters; cloud shadows on the sun.
- `lighting::indirect`: lightmaps, the probe-volume atlas, baked and
  realtime reflection probes, SSR misses and sky spherical harmonics.
- Steps: `breadth.acacia-environment-shader-aot`,
  `gpu.lighting-direct`, `gpu.lighting-indirect`.

## Entry points

- `register`, called from `crates/acacia-build/src/package_shaders.rs`
  and `crates/acacia-editor-shaders/package_shaders.rs`, both generated
  by `just packages sync --write`.
