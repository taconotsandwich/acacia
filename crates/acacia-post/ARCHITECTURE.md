# acacia-post

Post-processing render features: the dimension-neutral fullscreen effects
(bloom, colour grading, anti-aliasing, tone mapping, swapchain composite)
and, behind `post3d`, the passes that read 3D depth and history.

Package: `acacia-post`. Zone: runtime.

## Responsibilities

- Owns the post `AcaciaRenderFeature`s, their configs, settings schemas
  (`settings_schema`, `apply_settings`) and GPU passes, and the descriptors
  and constructors of the dimension-neutral ones authored pipelines name
  (`register_authored_feature_constructors`).
- Behind `post3d`: depth copy, the Hi-Z pyramid, GTAO (`AcaciaSsaoFeature`),
  screen-space reflections, froxel volumetric fog and its depth-aware
  apply, depth of field, motion blur, temporal anti-aliasing and the
  exposure meter, with the per-view history they keep.
- Owns the zone overrides of the post looks; `install_fullscreen_pipelines`
  registers them.
- Each feature names the render pass event and order it draws at; adds no
  features itself: `acacia-material` adds the 3D chain and `acacia-runtime`
  the 2D-only one.

## Layout

| Module | Responsibility |
|---|---|
| `bloom`, `color_grading`, `tonemap`, `anti_aliasing`, `composite` | Shared effects: bloom, colour matrix, ACES tone map, FXAA filter, and `AcaciaCompositeFeature` (authored on public `RenderGraph` verbs via `blit`) |
| `setting_input` | Clamps a value a script sets to its schema range and drops one that is not finite |
| `fullscreen` | `FullscreenPipelineRes` (tone map and composite pipelines per target format), `install_fullscreen_pipelines` (also installs `RenderGraphCompositeBlitHook` and zone overrides), shared fullscreen pass builders |
| `zone` | The crate-private `ZoneOverrides`, and `BloomOverride`, `ColorGradingOverride`, `TonemapOverride`; `DepthOfFieldOverride`, `MotionBlurOverride` with `post3d` |
| `authored_features` | Descriptors and constructors for `acacia::bloom`, `acacia::color_grading`, `acacia::tonemap`, `acacia::anti_aliasing`, `acacia::composite`, each zone override checked as its effect's blendable subset |
| `pipeline_cache` | `PostPipelineCell`, a build-once pipeline slot keyed by `PostPipelineKey` |
| `uniforms`, `shader_package` | Uniform structs encoded with `encase`; baked package lookup |
| `depth_copy`, `hiz` | `AcaciaDepthCopyFeature`, `AcaciaHiZBuildFeature` (conservative max-depth pyramid via `cs_down_max` with `COPY_SRC` for occlusion culling) |
| `ssao`, `ssao_temporal`, `ssr`, `ssr_temporal`, `temporal` | GTAO (`ssao::resources`) and SSR (`ssr::{resources, build, history::AcaciaSsrSceneHistoryFeature}`) passes, their per-view temporal state and reprojection |
| `volumetric`, `atmosphere_apply` | `AcaciaVolumetricFeature` (`volumetric::{resources, pipelines, integrate, build, warmup, uniforms}`), `build_atmosphere_apply` |
| `dof`, `motion_blur`, `temporal_aa` | `AcaciaDepthOfFieldFeature`, `AcaciaMotionBlurFeature`, `AcaciaTemporalAntiAliasingFeature` |
| `exposure` | `AcaciaExposureMeterFeature`, `LuminanceHistogram`, `LuminanceMeter`, the frame-end readback and adaptation systems |
| `camera_effect_availability` | `CameraEffectAvailability`: lens effects off for one view camera |
| `shader_registry` | `VARIANT_SETS`, `SHARED_VARIANT_SETS`, `POST3D_VARIANT_SETS` (with `shader-authoring`) |
| `src/script.rs`, `engine` | Explicit opt-in script API re-exports; the C ABI's write helper for `AntiAliasing` |

## Key types

- `AcaciaBloomFeature`, `AcaciaColorGradingFeature`, `AcaciaTonemapFeature`,
  `AcaciaAntiAliasingFeature`, `AcaciaCompositeFeature`: the shared engine chain from `hdr`
  through `ldr` to the frame. `new()` holds the default settings, and each feature's config stays crate-internal.
- `AcaciaTemporalAntiAliasingFeature`: jitters the projection and resolves scene colour
  against the view's history into `TEMPORAL_HDR`.
- `SsrTemporalState`, `SsaoTemporalState`: history textures and the
  previous view-projection, held in each view's `ViewState`.
- `LuminanceMeter`: a ring of `LUMINANCE_READBACK_FRAMES` readback
  buffers per view.

## Invariants and decisions

1. Only `post3d` pulls in `acacia-render3d` and `acacia-light3d`, so a
   2D-only game links no 3D rendering; `isolation.post-featureless-build`
   builds the crate without it.
2. Pipelines come from baked packages in the `ShaderVariantCache`
   library. The tone map and composite pipelines are built once by
   `install_fullscreen_pipelines`, which panics on a rejected package and
   leaves a world without a GPU untouched; the per-frame features build
   theirs once in a `PostPipelineCell` and rebuild only when the device,
   f16 support, target format or sample count changes.
3. The SSAO, SSR and bloom kernels are single-sourced over a half-type
   alias; f16 or f32 is chosen by `GpuDevice::supports_f16`, and each form
   is its own registered variant set, pinned byte for byte by
   `tests/integration/shader_registry.rs`.
4. Temporal state lives in the view's state, never globally: each camera
   view resolves against its own previous frame.
5. SSR never blends into scene colour: it yields specular radiance and a
   confidence that opaque lighting consumes.
6. Exposure readback never waits for the GPU. `read_back_view_luminance`
   reads histograms one to three frames old at frame end, and
   `adapt_camera_exposure` adapts each Automatic camera to its newest
   view measurement; the tone map applies no exposure of its own.
7. Effective per-view post settings layer with precedence `renderer < CameraRenderOverrides < Zone`.
   A zone blends its overrides into the camera-layered settings of the view being built;
   `enabled` flips at a blend factor of 0.5, and a zone alone cannot add a shared effect
   that neither the renderer nor `CameraRenderOverrides` enables.
   Each evaluation binds the override type at the registry's current
   epoch, so a registration another package commits later never leaves
   the zones unresolved.
8. Uniform uploads are cleared before encoding, and their Rust structs
   are checked against the WGSL structs through naga. Volumetric shadows
   share `cascade_biased_depth` and `local_project_biased_depth` in
   `shaders/light/shadow_types.wgsl` so directional, spot and point depth
   biases act in metres.
9. `shader-authoring` is a tooling feature no game-linked edge turns on
   (`edge-feature-purity`). The crate forbids `unsafe`.
10. The composite blits `ldr` via `shaders/common/upscale.wgsl` (applying the graph's `OutputUpscale` filter and `source_uv`): `acacia-render`'s output
    stage shows the finished frame at `Graphics` brightness and through the color vision filter, once. `AntiAliasing`
    lies between a renderer's mode and a camera's; it switches any enabled anti-aliasing feature (including one authored
    with `None`, gated per output via `draws_in_output`) and smooths `ldr` before composite.

## Dependencies

- `acacia-render` (graph, filters, view history, motion), `acacia-gpu`,
  `acacia-rhi`, `acacia-shader`, `acacia-zone`, `acacia-ecs`,
  `acacia-core`, `acacia-binary`, `acacia-derive`; `glam`, `encase`,
  `tracing`; `acacia-wgsl-minify` to build. With `post3d`:
  `acacia-render3d` (`Camera3D`, exposure settings) and
  `acacia-light3d` (shadow uniforms, the prefiltered environment).
- `dependency_contract` keeps it out of `acacia-zone` and
  `acacia-zone-editor`.
- Dependents: `acacia-material` and `acacia-rendering3d-editor` (with
  `post3d`), `acacia-runtime`, `acacia`, `acacia-build`, `acacia-editor-manifest`,
  `acacia-rendering-ffi` (`post`) and the post, tilemap and vfx `-shader-aot` crates.

## Features

- `post3d`: the depth-consuming and temporal passes and their
  dependencies on `acacia-render3d` and `acacia-light3d`.
- `shader-authoring`: compiles `shader_registry` and turns on
  `acacia-shader/authoring`; on in the `-shader-aot` crates.

## Testing

- `src/tests/` mirrors the modules: configs and zone blending, uniform
  bytes and layouts, pipeline cache reuse, exposure histograms and
  adaptation, temporal history and reprojection, SSR result readiness,
  the Hi-Z mip layout, and the passes each feature builds.
- `tests/integration/`: CPU ports of the WGSL math (froxel coverage, the
  GTAO kernel, SSR rays, SSAO and SSR reprojection) and
  `shader_registry` (every variant validates, unique keys).
- `src/tests/gpu/` exercises post GPU passes directly on a real device
  (atmosphere apply warmup, depth-of-field depth view, luminance meter
  slots, fullscreen composite format lookup, persistent texture usage,
  volumetric warmup and shadow gating, and SSR Hi-Z and temporal
  reflections).
- GPU pixel tests of these passes also run in `acacia-post-shader-aot` and
  `acacia-rendering3d-shader-aot`.
- Steps: `breadth.acacia-post` (with `post3d`),
  `breadth.acacia-post.shader`, `gpu.post-passes`,
  `isolation.post-featureless-build`.

## Entry points

- `register_authored_feature_constructors` and `install_fullscreen_pipelines`,
  wired by `acacia-runtime` when the `acacia-post` package is on (`acacia-build`
  calls the first to bake renderers); the World
  View of `acacia-rendering3d-editor` calls both, and `acacia-editor-manifest`
  calls the second for the zone overrides.
- The `post3d` features, `prepare_ssr_output`, `install_exposure_meter`,
  `read_back_view_luminance` and `adapt_camera_exposure`, wired by the
  `acacia-material` plugins.
- `script`: opt-in script surface re-exporting post-processing modes and zone override types.
