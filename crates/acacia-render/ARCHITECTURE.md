# acacia-render

The dimension-neutral renderer: the per-frame render graph, the
`RenderFeature` pipelines that fill it, the frame and output driver every
2D and 3D render system runs through, and the camera, view, material and
settings vocabulary the renderer crates share.

Package: `acacia-rendering`. Zone: runtime.

## Responsibilities

- Owns `RenderGraph`: passes declared by the resources they read and
  write, compiled, allocated from the `acacia-gpu` pools and submitted.
- Owns `RenderFeature`, `RenderPipeline` and `CameraRenderers`, and the
  authored renderer configuration (`PipelineConfig`) with the registry
  through which packages construct their features.
- Owns the frame driver (`drive_render_pipeline`): frame passes, one graph
  per camera output, view history, screen captures and render failures.
- Owns shared GPU work every renderer needs: the multisampled depth
  resolve, the blur, colour-matrix and shadow filters, and, with
  `immediate`, the gizmo draw features and the editor's selection
  outline (`SelectionOutlineFeature`).
- Implements no scene feature: sprites, meshes, lighting, post and UI
  plug in through `RenderFeature`, `RenderOutputPreparers` and
  `InterleavedCameraJobs`.

## Layout

| Module | Responsibility |
|---|---|
| `graph`, `builder`, `pass`, `resource`, `context` | `RenderGraph`, `PassBuilder` declarations, `PassDescriptor`, `VirtualResourceDesc` and `ResourceSizing`, the pass contexts and `RenderResources` |
| `compile`, `debug` | `CompiledGraph`: topological order, dead-pass elimination, read and orphan-writer checks, lifetimes, recording schedule, depth resolves; DOT export |
| `execute`, `allocator`, `persistent_buffer` | Allocation (`ResourceAllocations`), pass recording (`src/execute/record.rs`, `src/execute/schedule.rs`), ordered submission, kept textures |
| `timestamp_frame`, `gpu_profiler` | Per-pass GPU timestamps; `GpuProfiler` with `profiler-gpu` |
| `feature`, `pipeline` | `RenderFeature`, `PipelineSlot`, `RenderingPath`; `RenderPipeline`, `CameraRenderers`, pipeline warm-up |
| `config` | `PipelineConfig`, the authored feature catalog, `compile_authored_renderer`, merging, `RenderFeatureConstructorRegistry`, `apply_authored_pipeline`; `compile_project_renderers` with `authoring` |
| `driver`, `frame_passes`, `frame_target`, `frame_views` | `drive_render_pipeline`, `RenderPipelineFrame`, `RenderOutputDescriptor`, `PlannedOutput`; `FrameTarget`; `FrameRenderViews` |
| `camera`, `camera_rect`, `camera_source`, `zones`, `screen`, `capabilities` | Camera viewports, targets and the current camera and view; `CameraSourceKind`; the output's zone query (`CurrentRenderZones`); `ScreenSize`; `MultiviewSupport` |
| `view_history`, `jitter`, `motion`, `reactive`, `convergence` | What a view carries between frames; projection jitter; the motion and reactive textures; `RenderConvergence` |
| `capture`, `scene_color`, `screen_capture` | `SCENE_COLOR_GRAPH_TEXTURE`, capture outputs, `ScreenCaptureRequests` |
| `depth_resolve`, `filters`, `immediate` | `DepthResolveGpu`; `FilterGpu`; `ImmediateDepthFeature` and `ImmediateOverlayFeature`; `SelectionOutlineFeature`, which draws the `SelectionOutline` resource's shapes into a mask depth-tested against the scene, then rings the mask over the frame target (`src/immediate/outline.rs`, `shaders/render/selection_outline.wgsl`) |
| `material`, `render_texture_asset`, `texture_upload` | Material shader and instance records and loaders; `RenderTextureAsset`; mip-chain uploads |
| `settings`, `target_settings`, `sort_layers`, `sort_key`, `environment_effects` | `RenderPipelineSettings`, `RenderTargetSettings`, `SortLayers`; the `u128` sprite sort key; `EnvironmentEffects` |
| `shader_registry` | `VARIANT_SETS` and `SHARED_VARIANT_SETS`, with `shader-authoring` |

## Key types

- `RenderGraph`: rebuilt for every output. A frame graph
  (`RenderGraph::frame_scoped`) has no output and keeps every pass.
- `RenderFeature`: adds passes in `build` and frame passes in
  `build_frame`, declares `requires` and `produces` slots, and says
  whether it jitters, reads motion or draws once per frame or on demand.
- `RenderPipeline`: the ordered features of the live renderer.
  `CameraRenderers` holds the pipelines of other baked renderers and of
  camera kinds; an output draws with its renderer's, else its kind's,
  else the live pipeline.
- `RenderPipelineFrame`: one frame of a render system; `render_output`
  draws one camera output.
- `FrameTarget`: the texture a frame draws into (`FrameTargetKind`) and
  the record of whether it rendered or why it failed.
- `ViewHistoryStore`: per `ViewKey` (camera, kind, target) state across
  frames; `CurrentViewHistory` during an output.

## Flow

1. `RenderCorePlugin` registers the settings, resources and asset
   loaders. `EarlyUpdate` prepares the depth resolve, filter and
   immediate GPU state once a device exists; `PreRender` begins the
   frame target and prepares zones after `PropagateTransforms`.
2. A render system (`render_pipeline_system`, `render2d_pipeline_system`
   in `acacia-render2d`, `render3d_pipeline_system` in `acacia-material`)
   calls `drive_render_pipeline`. Without a `FrameTarget` it does
   nothing; without `GpuDevice`, `RenderGraph` or `RenderPipeline` it
   records a failure. It runs the caller's prepare step, then
   `RenderPipelineFrame::begin` runs every pipeline's frame passes once.
3. Per output, `render_output` validates the pipeline against the target,
   sets extents, sample count and clears, begins the view history (with
   jitter), installs the zones, runs the `RenderOutputPreparers` of the
   features drawn, builds the graph, warms pipelines and executes it.
4. Execution compiles (or reuses) the plan, allocates from `TexturePool`
   and `BufferPool`, records every live pass, inserting depth resolves,
   and submits the packets in topological order. Kept textures return to
   the view history; the rest go back to the pools.
5. `ScreenCaptureRequests` are fulfilled from a target that shows the
   screen. At frame end, views no output rendered are dropped.

## Invariants and decisions

1. A pass is live only if it writes the output, reads it, is kept
   (`PassBuilder::keep`, `RenderGraph::keep_texture`) or has side effects
   (`set_side_effect`), or feeds a live pass. A pruned pass whose write
   nothing reads fails compilation with `OrphanWriter`, so an unconsumed
   feature is a reported error, not silently dropped work.
2. A later writer of a resource waits for every reader since the previous
   writer. Passes may record in parallel (`parallel`), but they submit in
   one topological order, the same as serial recording.
3. A pass sampling a multisampled depth gets a nearest-sample resolve
   inserted before it; without `DepthResolveGpu` that is
   `DepthResolveUnavailable`, never a wrong read.
4. Concrete features live downstream, so the crate never names one:
   packages register constructors, and every player applies a baked
   renderer through `apply_authored_pipeline`.
5. A failed output records its error on the `FrameTarget` and a lost
   device skips the work; neither panics.
6. Captures render at full scale and never jitter.
7. `dependency_contract` (`runtime_facing_crates_exclude_the_editor`)
   keeps `acacia-editor`, `acacia-editor-host` and `acacia-editor-app` out.

## Dependencies

- `acacia-gpu` and `acacia-rhi` for devices and resources, `acacia-shader`,
  `acacia-ecs`, `acacia-app`, `acacia-core`, `acacia-loader`, `acacia-node`,
  `acacia-binary`, `acacia-value`, `acacia-image`, `acacia-zone`,
  `acacia-api-desc`; optional `acacia-gizmos`, `acacia-asset`,
  `acacia-profiler`; `acacia-wgsl-minify` in `build.rs`.
- Dependents: every renderer and render-feature crate (`acacia-render2d`,
  `acacia-render3d`, `acacia-material`, `acacia-post`, `acacia-light2d`,
  `acacia-line`, `acacia-ui-paint`, ...) and their `-ffi`, `-editor` and
  `-shader-aot` crates, `acacia-winit`, `acacia-runtime`, `acacia-build`.

## Features

- `immediate`: adds `GizmosPlugin` (without `server`), the immediate
  draw features and the selection outline; `acacia-runtime`'s
  `acacia-rendering` turns it on.
- `parallel`: records independent passes concurrently through `rayon`;
  forwarded by `acacia-runtime`'s `parallel`.
- `authoring`: TOML and project renderer compilation; tooling only.
- `shader-authoring`: `shader_registry`, for the `-shader-aot` crates.
- `profiler`, `profiler-gpu`, `profiler-tracy`, `profiler-tracy-gpu`:
  per-pass GPU timing and Tracy zones.
- `server` to `acacia-gpu` and `acacia-gizmos`; `dimension-2d` and
  `dimension-3d` to `acacia-zone`.

## Testing

- `src/tests/` mirrors the modules; GPU tests use
  `acacia-gpu-test-support`. The timestamp, texture-upload and capture
  tests open a `GpuDevice` on `acacia-gpu`'s mock backend, which `lib.rs`
  includes as `timestamp_test_support`. `tests/integration/`:
  `advanced_dag_acyclic`, `render_graph_phase_gate` (an `insta`
  snapshot of the pass order), `shader_registry` (`shader-authoring`).
- Steps: `breadth.acacia-render` (needs a GPU adapter),
  `breadth.acacia-render.shader`, `gpu.render-allocator`,
  `gpu.render-execute`, `gpu.render-phase-gate`,
  `gpu.render-timestamps`, `isolation.render-timestamp-tests`.

## Entry points

- `RenderCorePlugin`; `render_pipeline_system` and `drive_render_pipeline`.
- `RenderFeatureConstructorRegistry::ensure_in` and
  `RenderOutputPreparers::register` for feature packages.
