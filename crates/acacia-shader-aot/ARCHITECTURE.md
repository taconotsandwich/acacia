# acacia-shader-aot

The offline shader compiler: it composes and naga-validates every
engine shader variant, compiles each to wgpu WGSL, Vulkan SPIR-V and a
Metal library, and packs them into the `ShaderLibrary` a player or the
editor embeds. It also validates and composes a project's own shaders.

Package: `acacia-rendering`. Zone: tooling.

## Responsibilities

- `validate_registries`: composes and validates every variant of every
  registered crate, without a GPU, and reports all failures at once.
- `build_shader_library`, `build_player_shader_library` and
  `compile_prepared_variant`: per-backend artifacts, ABI records and
  digests in one `ShaderLibrary` or per-variant `ShaderArtifactPackage`,
  with `shader_asset_for_variant`, `compiler_fingerprint` and
  `metal_toolchain_fingerprint`.
- `emit_registries`: MSL and SPIR-V for every variant with bind-layout
  reflection, for the per-package corpus tests.
- Project shaders: `validate_wgsl_source`, `preprocess_project_shader`,
  `compose_project_shader_variant`, the composition of an authored surface
  with an engine pass, and the public `@acacia/` modules in `shaders/public/`.
- A build tool, kept out of the shipped runtime graph (see Invariants).

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `validate_registries`, `CorpusReport`, `CorpusError`, `sha256_hash_field` |
| `selection` | `player_shader_registries`: the groups an enabled package set selects |
| `emit` | `emit_registries`, `write_artifact_tree`, `EmitTarget`, `EmissionReport`, `EmissionError` |
| `src/emit/reflect.rs` | `VariantReflection`: bindings per group in WebGPU bind-layout terms, as snake_case JSON |
| `src/emit/backends.rs` | Fixed naga options: `parse_and_validate`, `resolve_overrides`, `emit_msl`, `assign_msl_resource_slots`, `emit_spirv` |
| `src/emit/vulkan_spirv.rs`, `src/emit/spirv/` | `legalize`: the SPIR-V rewrites Vulkan requires |
| `package` | `build_shader_library`, `build_player_shader_library`, `compile_prepared_variant`, `shader_asset_for_variant`, `compiler_fingerprint`, `metal_toolchain_fingerprint`, `ShaderLibraryBuildError`, `BuiltProjectShader` |
| `src/package/metadata.rs` | `prepare_variant`, `PreparedVariant`, `EntryMetadata`, `VariantPrepareError`: entry points, interface digest and a project compute shader's reflected `ComputeShaderMetadata`, whose 2D storage textures must be write-only |
| `src/package/ash.rs`, `src/package/metal.rs` | SPIR-V per variant; linked `.metallib`, `MetalEmitError`, and toolchain probe through `xcrun` |
| `project` | `ProjectShaderSource`, `ProjectShaderError`, `preprocess_project_shader`, `compose_project_shader`, `compose_project_shader_variant`, `validate_wgsl_source`, `project_shader_abi_digest`, `PUBLIC_SHADER_IMPORT_PREFIX` |
| `src/project/surface.rs` | The composition root of a surface shader, its contract checks and `validate_surface_material_layout` |
| `src/project/lit_sprite.rs` | The `LitSpriteCoverage` entry points added to a sprite shader that takes the public vertex output: its color, its normal or a flat one, and its sort layer |

## Key types

- `CorpusReport`: per crate (`CrateCorpusReport`) the set and variant
  counts and a `VariantRecord` per variant. `CorpusError` holds every
  `CorpusFailure`.
- `PreparedVariant`: a composed, validated variant with its entries,
  overrides and interface digest; the input to every backend.
- `EmitTarget`: `Msl` or `SpirV`. `EmissionReport` carries the
  `EmittedArtifact`s and `VariantReflection`s; `EmissionError` lists
  every failing variant and target pair.
- `ProjectShaderSource`: a project shader's key, path, source and optional
  `SurfaceShaderContract`. `BuiltProjectShader` pairs the key with the plain
  variant's `Shader` asset (`None` when the shader has no entry points).
- `ShaderLibraryBuildError`: `Process` for a cancelled or failed tool
  run, `Other` for every build finding.

## Flow

1. Each `-shader-aot` crate's `register` adds its `CrateRegistry` and
   `SHADER_GROUPS` to a `ShaderRegistry` (`acacia-shader-groups`).
2. `acacia-build` runs `validate_registries`, selects groups via
   `player_shader_registries` and calls `build_player_shader_library`;
   `acacia-editor-shaders` calls `build_shader_library` from `build.rs`;
   `acacia-rendering-shader-aot` calls `compile_prepared_variant` per
   project shader.
3. Each variant is prepared once, then built per requested backend: Wgpu
   keeps composed WGSL with `WgpuBackendAbi`; Ash emits and legalizes
   SPIR-V; Metal emits MSL, compiles AIR and links `.metallib` via `xcrun`.
4. Artifacts, sorted by backend, become one `ShaderArtifactPackage` per
   `VariantKey` in the `ShaderLibrary`.

## Invariants and decisions

1. Failures aggregate: `validate_registries` and `emit_registries` keep
   going past a broken set, so one run reports the full damage.
2. Emission and packaging share `src/emit/backends.rs`, so the MSL and
   SPIR-V a library ships are the ones the corpus tests check. The naga
   options follow wgpu's Metal and Vulkan defaults: bounds checks and
   zero-initialized workgroup memory, MSL 2.4, SPIR-V 1.3.
3. Metal slots are deterministic: `assign_msl_resource_slots` orders
   bindings by group and binding and counts buffers, textures and
   samplers separately, the sizes buffer on the next free buffer slot,
   so a backend re-derives them without a pipeline layout.
4. Ash and Metal packages reject pipeline overrides: a precompiled
   module has nowhere to specialize them, so they must become
   build-time variants. Emission resolves overrides to their WGSL
   defaults, as wgpu does.
5. Metal variants share one linked library and symbol namespace, so
   generated symbols carry the variant's entry-point namespace as a
   prefix; SPIR-V modules are isolated and keep their names.
6. Vulkan legality: `legalize` turns a scalar `SampleMask` into the
   one-element array Vulkan requires and clones aggregate types so
   workgroup variables get implicit layout while storage keeps explicit
   layout. Workgroup zero-init uses naga's polyfill, so no module needs
   `VK_KHR_zero_initialize_workgroup_memory`.
7. Digests are SHA-256 over length-prefixed fields (`sha256_hash_field`),
   each under its own label, such as `acacia-project-shader-abi-v1`.
8. A player library is consistent: project keys and paths are unique
   and non-empty, project paths never use the reserved `@acacia/`
   prefix, a content variant that repeats an engine variant must
   compose to the same WGSL, and any duplicate `VariantKey` fails. A surface
   shader declares no engine binding, entry point or variant flag, and its
   variants share one group 3 layout. Every other project shader passes
   `number_compute_inputs` before it is validated.
9. `build_player_shader_library` and `compile_prepared_variant` check
   their deadline and `should_cancel`, and `xcrun` runs through
   `acacia-process-supervisor` under the same deadline. `compiler_fingerprint`
   and `metal_toolchain_fingerprint` cache SHA-256 digests per process.
10. The crate stays out of the shipped runtime graph:
    `absent_from_shipped_runtime_graph` fails if it, `acacia-shader-groups`,
    `acacia-shader-test-support` or any `-shader-aot` crate is reachable from
    `acacia-runtime` or `acacia-engine-packages` over normal edges.

## Dependencies

- `acacia-shader` (`authoring`, `compute`), `acacia-shader-groups`,
  `acacia-gpu` (`compute`), `acacia-rhi`, `acacia-rhi-wgpu`,
  `acacia-rhi-ash`, `acacia-rhi-metal` (`authoring`),
  `acacia-process-supervisor`.
- `naga`, `rspirv`, `spirv`, `sha2`, `serde_json`, `tempfile`, `thiserror`.
- Dependents: `acacia-build`, `acacia-editor-shaders` (build), every
  `-shader-aot` crate and `acacia-shader-test-support`; dev-dependency of
  `acacia-light2d`, `acacia-environment`, `acacia-vfx` and `acacia-water`.

## Features

- `test-support`: makes `package` and `package::metal` public, so tests
  can call `emit_variant` and count a kernel's threadgroup arguments with
  `threadgroup_argument_count`. `acacia-water-shader-aot` turns it on.

## Testing

- `src/tests/` mirrors the modules (`#[path]`).
  `src/tests/package/metal_control.rs` drives a fake `xcrun` (unix only);
  real Metal linking and toolchain probes run on macOS.
- `tests/integration/runtime_graph.rs`: the runtime graph guard.
- `examples/generate_compute_fixtures.rs` rebakes compute fixtures for
  `gpu.acacia-gpu-library`.
- Steps: `breadth.acacia-shader-aot`;
  `formal.reachability.benchmark-workloads`.

## Entry points

- `validate_registries`, `player_shader_registries`, `build_player_shader_library`,
  `build_shader_library`, `compile_prepared_variant`, `shader_asset_for_variant`,
  `compiler_fingerprint`, `metal_toolchain_fingerprint`, `preprocess_project_shader`,
  `compose_project_shader_variant` and `validate_surface_material_layout`.
- The `generate_compute_fixtures` example.
