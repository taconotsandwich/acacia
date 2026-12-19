# acacia-rendering-ffi

The C ABI that C# scripts use for the shared renderer: runtime textures
and render textures, screen captures, the render pipeline's features,
the current render zones and the graphics adapter snapshot, plus helpers
the other rendering `-ffi` crates build on.

Package: `acacia-rendering`. Zone: runtime.

## Responsibilities

- Exports RuntimeTexture creation, pixel access and sampling state over
  `RuntimeTextureRegistry`, render textures over `RenderTextureRegistry`, and
  `acacia_graphics_blit` between them.
- Exports screen captures (`acacia_screen_capture_request`, poll, size,
  data, release) over `acacia-render`'s `ScreenCaptureRequests`.
- Exports the live pipeline's feature list and switches,
  `acacia_render_pipeline_apply_config`, which replaces the pipeline from
  a baked binary `AcaciaRendererConfig`, and the quality level the
  `CameraRenderers` draw at (`acacia_render_pipeline_get_quality_level`,
  `_set_quality_level`, with -1 for the asset's own settings).
- Exports `acacia_render_zones_get` for the output being drawn, and
  `acacia_graphics_snapshot`, the active backend and adapter as JSON.
- Answers loaded-asset queries for `Texture` handles.
- Shares code with sibling `-ffi` crates: `RemovedGpuResources`,
  `register_pipeline_prepare_hook`, and the generic particle system
  exports the 2D and 3D particle `-ffi` crates instantiate.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | The `domain_ffi_exports!` table; `register` |
| `texture` | RuntimeTexture lifecycle, pixels, properties, image upload; render textures; blit |
| `screen_capture`, `render_zones`, `graphics` | Captures, zone query handles, adapter snapshot |
| `render_pipeline` | Feature accessors, `acacia_render_pipeline_apply_config`, the quality level (`src/render_pipeline/quality.rs`), pipeline building (`src/render_pipeline/builder.rs`), prepare hooks |
| `gpu_resources` | `GpuResourcesMask` and `RemovedGpuResources` |
| `particle_system`, `particle_system_testkit` | Shared particle exports; their shared test suite |
| `registration`, `loaded_asset` | `register` and the `Texture` loaded-asset query |

## Key types

- `RemovedGpuResources`: takes the selected GPU stores out of the world
  and puts them back on drop, panics included.
- `PipelinePrepareHook` / `PipelinePrepareError`: a package's validation of a
  pipeline replacement, returning the `PipelineApply` that completes it or a
  typed error preserving its cause.
- `ParticleSystemMeta` and `ParticleSystemTestSuite`: the 2D and 3D
  particle crates' messages and test vtable.

## Invariants and decisions

1. A pipeline replacement constructs features only through the world's
   `RenderFeatureConstructorRegistry`, so a script cannot build a feature
   whose package is not in the composition. Features a plugin added to
   the replaced pipeline outside the config vocabulary are carried over.
   Each feature lands at the event and order its entry or itself names.
2. Every prepare hook validates before any applies; one failure leaves
   the pipeline as it was and returns `InvalidArgument`.
3. Without `ScreenCaptureRequests` and `ReadbackRegistry`, capture calls
   return `InternalError` instead of creating them.
4. The descriptors (texture, screen capture, render pipeline, render
   zones, graphics) live in the core catalog, `crates/acacia-bindgen/api`,
   from which `acacia-bindgen` writes the C header and P/Invokes.

## Dependencies

- `acacia-render`, `acacia-gpu`, `acacia-rhi`, `acacia-image`,
  `acacia-vfx`, `acacia-zone`, `acacia-ffi-abi`, `acacia-scripting-core`,
  `acacia-scripting-ffi`, `acacia-ecs`.
- Dependents: `acacia-runtime`, the rendering 2D and 3D, particles 2D
  and 3D and compute `-ffi` crates and `acacia-ui`.

## Features

- `dimension-2d`, `dimension-3d`: zone queries in
  `acacia_render_zones_get`.
- `particle-test-support`: `particle_system_testkit`, for the particle
  `-ffi` crates' tests.

## Testing

- `src/tests/`: texture image upload, pixel access, blit helpers,
  captures, zones, the snapshot, pipeline building and features,
  `RemovedGpuResources`, particle system helpers, loaded-asset queries,
  and that `Texture` and `Shader` requests resolve to their declared ids.
- `tests/integration/readback.rs`: GPU screen capture readback and image
  texture upload/oversize rejection through the FFI surface.
- Steps: `breadth.acacia-rendering-ffi`, `gpu.rendering-ffi-readback`;
  `fast.bindgen-consistency` checks the generated bindings.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register`, called from `crates/acacia-runtime/src/package_ffi.rs`
  under the `acacia-rendering` feature.
