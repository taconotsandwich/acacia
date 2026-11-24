# acacia-shader-test-support

Shared test helpers for `acacia-shader-aot` and the packages' `-shader-aot`
crates: corpus bake and emission assertions,
cached shader libraries, a portable GPU and render fixtures.

Package: `acacia-rendering`. Zone: dev.

## Responsibilities

- Gives every `-shader-aot` crate the same corpus checks, so each package
  proves its shaders validate, bake for wgpu and Ash, and emit MSL and
  SPIR-V with reflection.
- Holds GPU fixture code that several test crates include by path.
- Must stay out of the shipped runtime graph (see Invariants).

## Layout

The `graph-authoring` feature exposes `src/graph_authoring.rs` for building,
baking and installing graph materials in GPU scenes.

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `shared_library`, `portable_gpu`, `shader_backend`, `loaded`, `texture`, `ResolveFeature`, `set_names` |
| `corpus` | `assert_registries_bake!`, `assert_registries_emit!`, `assert_wgpu_library`, `assert_ash_library`, `artifact_directory`, JSON round-trip asserts |
| `emission` | `find_reflection!` and `binding_at!` over an emission report |
| `graph_authoring` (`graph-authoring`) | Shader Graph fixtures (`graph_of`, `glowing_blue_graph`, `unlit_blue_graph`) and `bake_graph`, which compiles one through `acacia-material`'s `ShaderGraphCompiler` to a `BakedGraph` that loads its published material |
| `material_authoring` (`material-authoring`) | `load_material`: compiles a material shader and an instance of it, bakes the shader as a project build does and loads them through the app's asset server; `surface` |
| `light_layout` | `LIGHT_RECORD_SIZE` and `light_declaring_sets`: every declared `GpuLight3D` matches the uploaded layout |
| `reachability` | `reached_functions` from a WGSL entry point, and `SHADING_FUNCTIONS` |
| `src/fixtures/` | Lighting, readback, capture, sky and compute kernel fixtures; not modules of this crate |

## Key types

- `ResolveFeature`: an empty `AcaciaRenderFeature` that requests jitter, for
  jittered-camera tests.

## Invariants and decisions

1. `shared_library` bakes once per backend and registry identity (crate
   name, set slice address and length) per test process, because a
   bake is the slow part of every shader test.
2. The corpus macros take the `acacia-shader-aot` path as an argument, so
   the expansion names the caller's own dependency.
3. `src/fixtures/*.rs` are included with `#[path]` by the integration
   tests of `acacia-rendering-shader-aot`, `acacia-rendering3d-shader-aot`,
   `acacia-environment-shader-aot`, `acacia-post-shader-aot` and
   `acacia-render-integration`, which supply the crates the fixtures use.
4. `absent_from_shipped_runtime_graph` in `acacia-shader-aot` checks that
   the crate is unreachable from `acacia-runtime` and
   `acacia-engine-packages` over normal edges.

## Dependencies

- `acacia-shader-aot` and `acacia-shader-groups` to bake;
  `acacia-shader` (`authoring`), `acacia-gpu` (`editor-backend`),
  `acacia-gpu-test-support`, `acacia-rhi-wgpu`, `acacia-rhi-ash`,
  `acacia-render`, `acacia-loader` and `acacia-ecs` for GPU fixtures.
- With `material-authoring`: `acacia-material` (`shader-authoring`),
  `acacia-rendering-shader-aot` to compile material descriptors,
  `acacia-binary`, `acacia-image` and `acacia-app`.
- With `graph-authoring`, which adds `material-authoring`:
  `acacia-material` and `acacia-shader` with their `graph-authoring`
  features, and `acacia-graph`.
- Dependents (dev only): `acacia-shader-aot`, `acacia-render-integration`
  and every package's `-shader-aot` crate.

## Testing

- `src/tests/mod.rs`: a selected fixture group validates and bakes for
  both backends; its emission round-trips every artifact and reflection.
- Step: `breadth.acacia-shader-test-support`.

## Entry points

None.
