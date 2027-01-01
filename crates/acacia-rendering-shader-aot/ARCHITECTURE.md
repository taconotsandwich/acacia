# acacia-rendering-shader-aot

The rendering package's build-time shader library: its shader group for
player bakes, the material shader and instance compilers, and the shared
disk-cached project shader and material compiler.

Package: `acacia-rendering`. Zone: tooling.

## Responsibilities

- Registers the `acacia-render/shared` group (`SHADER_GROUPS`, the
  gizmo, depth and packed-colour resolve, keyed sort and filter shaders
  of `acacia-render`'s `SHARED_VARIANT_SETS`) and the crate registry of
  `VARIANT_SETS`.
- Declares the inputs a material shader lists in its WGSL, validates the
  result with naga and packs material instance values.
- Compiles project `.wgsl`, `MaterialShader` and `MaterialInstance` across backends with
  a content-verified per-unit disk cache into the project `ShaderLibrary`.
- Composes the WGSL of an authored PBR or unlit surface material with the
  engine pass of the caller's `SurfaceShaderContracts`.
- Holds no runtime code; `acacia-render` holds the material types.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `SHADER_GROUPS`, `register`, `compile_material_shader_descriptor`, `compile_material_instance_descriptor`, `MaterialShaderCompileError`, `MaterialInstanceCompileError`, re-exports from `project` |
| `material_shader` | Header and schema checks, passes, their tags and entry points (`src/material_shader/passes.rs`), reserved bindings per `MaterialShaderDomain`, public and WGSL property names, samplers, binding visibility and coverage, digests |
| `declared_inputs` | `declare_material_inputs`: the value struct, textures and samplers a descriptor lists, declared in its `.wgsl` with `acacia_shader`'s `MaterialInputs`; `DeclaredInputsError` for an invalid list or materials of one `.wgsl` whose lists differ |
| `material_instance` | Surface state and property overrides written into uniform words and texture bindings, and the value digest |
| `surfaces` | `SurfaceShaderContracts`; which project `.wgsl` a material shader declares as a surface (`SurfaceProviders`); the program, contract and material ABI digests |
| `project` | Public request, output and state types, `project_material_compiler_stamp`, `compile_project_materials` |
| `src/project/cache.rs` | Framed per-unit disk cache under `<cache_dir>` (`shaders/v0`, `material-shaders/v0`, `material-instances/v0`), SHA-256 verification and atomic replacement |
| `src/project/shaders.rs` | `.wgsl` `#import` preprocessing per variant, cache lookup per variant and backend, one group 3 layout across the variants of a surface, parallel dirty compilation via `std::thread::scope`, compute gate, package combination and `last_good` checks |
| `src/project/materials.rs` | `MaterialShader` and `MaterialInstance` descriptor decoding, caching, compilation, runtime dependency extraction and digest-compatible `last_good` checks |

## Key types

- `SHADER_GROUPS`: the one `ShaderGroup`, `acacia-render/shared`,
  required by the `acacia-rendering` package.
- `MaterialShaderDomain`: whether a material shader's passes draw a 3D
  scene, UI, or 2D sprites (never mixed), which fixes its material group
  (`@group(1)` for UI, `@group(2)` for 2D sprites, `@group(3)` for 3D)
  and reserved bindings. Passes tagged `ui` draw UI, passes tagged
  `sprite` draw 2D sprites, and every other tag draws the 3D scene.
- Pass tags: a tag is an identifier and an untagged pass is opaque. The
  built-in tags keep their contracts (opaque, transparent, UI and sprite
  passes need a fragment entry; transparent ones blend; opaque, shadow
  and depth-only ones do not; sprite passes disallow depth writes). Any
  other tag compiles as authored and keeps its name on the baked pass.
- `ProjectMaterialCompileRequest` and `ProjectMaterialCompileOutput`:
  inputs, cache directory, backend list, `surface_contracts`, `allow_compute`,
  `include_editor_only`, `isolate_failures`, `PreviousProjectMaterialState`
  and cancellation controls; yields per-asset `CompiledAssetOutput`, the
  project `ShaderLibrary`, `compilation_stamp` and
  `ProjectMaterialCompileStats`.
- `SurfaceShaderContracts`: the engine pass, variants and reserved names of PBR
  and of unlit surfaces. It is `None` for a project without the package that
  owns the passes, where a surface material is an error.
- `PreviousFailedInput`: previous failure digest, source path and
  diagnostic message used to skip unchanged failing inputs.

## Flow

1. `compile_project_materials` checks cancellation, validates backend
   and input uniqueness, and computes `compilation_stamp` (marking all
   inputs `BuildOnly` when `backends` is empty).
2. The material shaders decide which `.wgsl` is a surface. Each project
   `.wgsl` is preprocessed in memory per variant (a surface has those of its
   contract, any other shader the plain one), which gives the program digest
   and the cache key per variant and backend. Cache hits load single-backend
   artifacts directly without running naga; dirty shaders compile in
   parallel across threads and write content-verified cache files before
   combining backend artifacts.
3. `MaterialShader`s compile against ready project `.wgsl` sources, then
   `MaterialInstance`s compile against ready `MaterialShader`s, each
   hitting the disk cache when its descriptor and upstream digest match.
4. With `isolate_failures`, broken assets record `Failed` and preserve
   `last_good` only when upstream digests, requested backends and
   `allow_compute` match; without it, every failure aggregates into one
   error.

## Invariants and decisions

1. A binding outside the material group must be the public ABI resource
   at that slot (`acacia_camera`, `acacia_light_buffer`,
   `acacia_atmosphere_transmittance`, `acacia_instances` for 3D scenes;
   the `acacia_ui` bindings for UI; `acacia_sprite_view`,
   `acacia_sprite_texture`, `acacia_sprite_sampler` for 2D sprites); any
   other is an error. A test composes every file under `shaders/public/`
   and requires it to pass. Material shaders have no compute entry points.
2. A compiled `MaterialShader` carries the ABI, interface and descriptor
   digests, and a `MaterialInstance` the descriptor digest of its shader
   and a SHA-256 value digest. Downstream `last_good` outputs are kept
   only when their stored digests match the active upstream outputs.
3. The contracts are part of the compilation stamp and of every surface's
   digests, so a changed engine pass recompiles the surfaces that use it. A
   `.wgsl` declared both PBR and unlit fails, and a surface keeps its
   `last_good` only with every variant.
4. An instance may override only properties its shader declares, and
   both descriptors must match `MATERIAL_SHADER_SCHEMA` and
   `MATERIAL_INSTANCE_SCHEMA`.
5. Disk cache files carry a magic header, version, key digest, payload
   length and SHA-256 footer written through `acacia_paths::durable_fs::replace`.
   Corrupt or truncated files are discarded and recomputed cleanly.
6. Process cancellation and deadlines abort even when `isolate_failures`
   is true, and compute shaders are rejected whenever `allow_compute` is
   false, including on cache hits. Off macOS, a Metal target skips
   `xcrun` fingerprinting so include-only `.wgsl` files succeed as
   `BuildOnly`, while runnable `.wgsl` shaders abort naming Metal and
   `xcrun`.
7. The crate stays out of every shipped runtime graph; the test
   `absent_from_shipped_runtime_graph` in
   `crates/acacia-shader-aot/tests/integration/runtime_graph.rs` checks it.

## Dependencies

- `acacia-render` (`shader-authoring`), `acacia-shader-aot`,
  `acacia-shader-groups`, `acacia-shader` (`authoring`, `compute`),
  `acacia-gpu` (`compute`), `acacia-rhi`, `acacia-binary` (`authoring`),
  `acacia-paths`, `acacia-process-supervisor`, `acacia-value`,
  `acacia-core`; `naga`, `serde_json`, `sha2`, `thiserror`.
- Dependents: `acacia-import` (behind its `shader-compiler` feature),
  `acacia-build` and `acacia-editor-shaders` (through their
  `package_shaders.rs`), and the other `-shader-aot` crates, which
  register this group in their tests.

## Testing

- `src/tests/`: registry validation, baking and emission for every
  backend, group selection by package, the material compilers, and
  `src/tests/project/` (`mod.rs`, `fixtures.rs`, `failures.rs`, `surfaces.rs`) covering
  end-to-end compilation, disk-cache hits, `#import` invalidation, backend
  subsets, corruption recovery, failure isolation, strict aggregation,
  compute gating and Metal on macOS.
- `tests/integration/` runs render graphs on a GPU: `frame_passes`
  (`filters`, `keyed_sort`, `selection_outline`), `kept_passes`,
  `graph_volumes`, `msaa_depth`; `compute_storage` dispatches project
  compute shaders, whose inputs have no numbers, and checks same-frame
  readback ordering for both script and registry handles.
- Steps: `breadth.acacia-rendering-shader-aot`, `gpu.frame-passes`,
  `gpu.kept-passes`, `gpu.graph-volumes`, `gpu.compute-storage-textures`,
  `gpu.msaa-depth`.

## Entry points

- `register`, called by `acacia-build` and `acacia-editor-shaders`.
- `compile_material_shader_descriptor`,
  `compile_material_instance_descriptor`, `compile_project_materials` and
  `project_material_compiler_stamp`.
