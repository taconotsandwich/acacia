# acacia-shader

The shader runtime and its authoring front end: the baked
`ShaderLibrary` a game ships, the `Shader` asset that names one of its
variants and the cache that turns variants into GPU modules, plus,
behind features, the WGSL preprocessor, variant composition and the
shader graph compiler that build tools use.

Package: `acacia-rendering`. Zone: runtime.

## Responsibilities

- Runtime: decodes a baked `ShaderLibrary`, loads `Shader` assets,
  creates GPU shader modules per `VariantKey` and keeps the pipelines
  renderers build per target.
- Authoring (`authoring`): resolves `#import`, `#ifdef`, `#else`,
  `#endif` and `#define`, composes and validates variant sets with naga,
  maps diagnostics to source files, declares material and compute inputs, encodes libraries and assets.
- Graph authoring (`graph-authoring`): compiles shader graphs to WGSL.
- Never compiles WGSL at runtime; `acacia-shader-aot` makes the artifacts.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `ShaderPlugin` and the public surface |
| `asset` | `Shader`, `ShaderLoader`, `ShaderCodecError`; the `ACSA` asset codec in `src/asset/codec.rs` (the key and, with `compute`, kernels, uniforms, buffers, sampled and storage textures) and its `SHADER_ASSET_VERSION` |
| `engine`, `src/script.rs` | Building and reading a `Shader` (`new_shader`, `shader_key`, `shader_compute`, `shader_compute_package`, `encode_shader`, `decode_shader`); the script re-export of `Shader` |
| `variant_cache`, `target_pipelines` | `VariantKey`, `ShaderLibrary`, `ShaderLibraryError`, `ShaderVariantCache`; `TargetPipelines`, `PipelineBatch` |
| `library_codec`, `lit_sprite` | The `ACSL` library codec and `EMPTY_SHADER_LIBRARY`; `LitSpriteCoverage`, which names the lit 2D entry points `acacia-shader-aot` adds to a sprite shader |
| `byte_codec`, `error` | Binary cursor over `acacia_binary::binary_io`; `ShaderError` |
| `preprocessor`, `source_provider`, `source_map` | `preprocess`, `ShaderSourceProvider`, `InMemorySourceProvider`, `SourceMap` (`authoring`) |
| `material_inputs`, `reserved_names`, `wgsl_text` | `MaterialInputs` declares a material's value struct, textures and samplers after a surface or shader source, `MaterialInputError`; the names WGSL and GLSL reserve; reading WGSL as text without its comments (`authoring`) |
| `compute_inputs` | `number_compute_inputs` gives each input of a project compute shader its `@group` and `@binding` in source order and refuses authored ones (`AuthoredComputeBinding`), clear of those of engine files (`authoring`) |
| `registry` | `ShaderVariantSet`, `SurfaceShaderContract`, `compose_variant`, `validate_variant_set`, `validate_composed_wgsl`, `content_key` (`authoring`) |
| `graph_authoring`, `graph_reflection` | `compile_shader_graph` and `CompiledShaderGraph` for the `acacia.shader` graph domain; `graph_authoring::subgraphs` inlines the Shader Subgraphs a graph uses, read through the compile context, and `compile_shader_subgraph` and `shader_subgraph_interface` read a subgraph's `ShaderSubgraphInterface`; `ShaderGraphReflection`: a compiled graph's master (with the `ShaderGraphPbrLobes` of a PBR one), uniforms and textures with their WGSL names and wrap modes (`graph-authoring`) |
| `graph_compiler` | Private lowering: `validate`, `sort`, `dce`, `emit`, then `preprocess` behind the surface contract's engine sources and naga validation; `GraphMaterialLayout` for bind group 3 |

## Key types

- `ShaderLibrary`: baked `VariantKey` to `ShaderArtifactPackage` map (one
  artifact per backend). `merge_from` merges another library atomically;
  a duplicate key is `ShaderLibraryError::DuplicateVariant`.
- `VariantKey`: a shader name and its sorted define set.
- `Shader`: the runtime asset and the twin of C# `ShaderAsset`. It holds
  a `VariantKey` and, with `compute`, its `ComputeShaderMetadata`; it
  carries no source. Engine crates build and read it through `engine`.
- `ShaderVariantCache`: the resource mapping `VariantKey` to
  `GpuShaderModuleId`. `get_or_create` builds the module through
  `ShaderModuleStore` and rebuilds one whose handle went stale; `clear`
  destroys them all; `replace_library` swaps the library and destroys
  only entries whose baked package changed or disappeared, with the pipelines built from them.
- `TargetPipelines`: a renderer's pipelines by target, built on first
  use; a compiling target is asked for again, a failed one never.
- `ShaderVariantSet`: a root source, its includes and its define sets;
  `validate_variant_set` yields one `ComposedVariant` per define set.
- `SurfaceShaderContract`: the engine pass an authored surface composes with, the define
  sets it bakes and the flags it may not declare.
- `SourceMap`: composed-output lines back to file and line, so
  `VariantValidationError` points at the authored file.
- `CompiledShaderGraph`: `compile_shader_graph`'s result: the surface provider its
  master's contract composes (`sample_pbr_surface` or `sample_unlit_surface` and the
  material's bindings, importing nothing), its `ShaderGraphReflection`, never an asset,
  and each authored element's WGSL name. Each extension lobe of a PBR graph whose
  output-node inputs an edge feeds is on, as its `material_has_*` hook answers, and its
  unfed inputs take the built-in PBR material's defaults.

## Flow

1. Each package's `-shader-aot` crate declares `ShaderVariantSet`s.
   `acacia-shader-aot` validates them with `validate_variant_set`,
   compiles each variant per backend and builds a `ShaderLibrary`,
   written with its `encode`.
2. `acacia-runtime` embeds the library at `ACACIA_SHADER_LIBRARY_PATH`,
   decodes it and installs `ShaderPlugin`; `acacia-editor-shaders`
   decodes the editor library from `ACACIA_EDITOR_SHADER_LIBRARY_PATH`.
3. `ShaderPlugin` registers `ShaderLoader` and adds `ShaderVariantCache`.
   Renderers resolve a `Shader` asset's key through the cache.

## Invariants and decisions

1. The runtime never sees WGSL source. `ShaderLoader` takes the `wgsl`
   extension but decodes only baked `ACSA` bytes;
   `raw_wgsl_cannot_enter_the_runtime_asset_loader` checks it. Without
   `authoring` the crate has no naga and no preprocessor.
2. The codecs are strict: magic and version checked, duplicate defines
   and trailing bytes rejected, and a declared LZ4 body larger than
   `MAX_LZ4_EXPANSION` times its input refused. Without `compute`, an
   asset with compute metadata fails to decode rather than lose it.
3. Library encoding is deterministic: variants in key order, artifacts sorted by backend, payloads and
   backend ABIs interned once in a blob table. The body is LZ4-compressed only when that is smaller.
4. `crates/acacia-runtime/build.rs` hand-copies `EMPTY_SHADER_LIBRARY` for the
   fallback library when `ACACIA_SHADER_LIBRARY_PATH` is unset, so it stays
   readable without the encoder; a codec test pins the bytes.
5. Authoring code stays out of games. `edge-feature-purity` forbids
   crates reachable from `acacia` or `acacia-runtime` from enabling
   `authoring`, `graph-authoring` or a renderer's `shader-authoring` on
   first-party edges. `acacia-dev-policy`
   (`dependency_contract::boundaries`) pins the `graph-authoring` gates.
6. `graph_compiler` depends only on this crate's preprocessor and naga.
   Generated graphs resolve `#import` from `GENERATED_ROOT_PATH`, beside
   the hand-written shaders.
7. `EmitCtx::emit_node` is pinned at complexity 159 in `LEGACY_OVER_CEILING`
   (`fast.complexity`): any change to its complexity fails until it drops
   under the ceiling and the entry is deleted.
8. `ShaderPlugin` panics unless `AssetLoaderPlugin` is installed first.

## Dependencies

- `acacia-gpu` (no default features) for `ShaderArtifactPackage`,
  `ShaderModuleStore` and compute metadata; `acacia-rhi`;
  `acacia-loader` for assets; `acacia-app` and `acacia-ecs` for the
  plugin; `acacia-binary`; `acacia-core`; `lz4_flex`.
- Optional: `naga` and `xxhash-rust` (`authoring`), `acacia-graph`
  (`graph-authoring`).
- Must not depend on `acacia-material` (cycle).
- Dependents: `acacia-runtime`, `acacia`, `acacia-compute`, the renderer
  crates, every `-shader-aot` crate, `acacia-build`, `acacia-editor-shaders`,
  `acacia-graph-editor`, `acacia-rendering-editor` and the rendering FFI crates.

## Features

- `authoring`: naga, the preprocessor, variant composition and the
  encoders. On in `acacia-shader-aot`, every `-shader-aot` crate,
  `acacia-shader-groups` and `acacia-shader-test-support`; renderer crates
  forward it as their own `shader-authoring`, which their `-shader-aot`
  crate turns on.
- `compute`: compute metadata on `Shader` (`acacia-gpu/compute`). On in
  `acacia-shader-aot`, `acacia-compute`, `acacia-compute-ffi` and the
  `acacia-compute` feature of `acacia-runtime`.
- `graph-authoring`: `authoring` plus `graph_authoring`, `graph_compiler`
  and `graph_reflection`. On in `acacia-material` (`graph-authoring`) and
  `acacia-rendering-editor`.

## Testing

- `src/tests/` mirrors the modules; the `variant_cache` tests build modules
  on a `GpuTestHarness` device, so `breadth.acacia-shader` needs an adapter.
- `tests/integration/main.rs`: `graph_authoring` (`graph-authoring`),
  and `shader_phase_gate` (`authoring` and `compute`): baked assets through the registered loader and plugin.
- Steps: `breadth.acacia-shader`, `breadth.acacia-shader.graph`,
  `breadth.acacia-shader.phase`, `gpu.shader-variant-cache` (runs
  `variant_cache::tests::`) and `fast.complexity`.

## Entry points

- `ShaderPlugin::new`, installed by `acacia-runtime` and the editor.
- `compile_shader_graph`, `compile_shader_subgraph` and `shader_graph_domain`, called by
  `acacia-material`'s `ShaderGraphCompiler` and by `acacia-rendering-editor`'s schema validation.
- `script`: `Shader`, re-exported by the `rendering` module of `acacia`.
