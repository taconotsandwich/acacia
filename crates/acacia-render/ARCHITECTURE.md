# acacia-render

The dimension-neutral renderer: the per-frame render graph, the
`AcaciaRenderFeature` pipelines that fill it, the one render system that
renders the cameras of every kind, and the camera, view, material and
settings vocabulary the renderer crates share.

Package: `acacia-rendering`. Zone: runtime.

## Responsibilities

- Owns `RenderGraph` (script-safe typed handles, pass builders, descriptors,
  history/import verbs) over `engine::RhiRenderGraph` (compiled DAG allocated
  from `acacia-gpu` pools and submitted).
- Owns `AcaciaRenderFeature`, `AcaciaRenderer`, `CameraRenderers`, authored
  `AcaciaRendererConfig` and the registry of feature descriptors and
  constructors packages fill; it names no package's feature.
- Owns the frame loop (`render_pipeline_system`): frame steps and passes, each
  kind's cameras, one graph per output, view history, captures and failures.
- Owns shared GPU work: multisampled depth resolve, blur, colour-matrix
  and shadow filters, the device-ordered `KeyedSort`, and (`immediate`)
  gizmo draw features and the editor's selection outline.
- No scene features: sprites, meshes, lighting, post and UI plug in via `AcaciaRenderFeature`, `RenderOutputPreparers` and kind cameras (`KindCameras`).

## Layout

| Module | Responsibility |
|---|---|
| `render_graph` | Script-safe `RenderGraph`, `RenderGraphContext`, `GraphTextureHandle`, `GraphBufferHandle`, `GraphTextureDesc`, `GraphTextureSize`, `GraphBufferDesc`, `RasterPassBuilder`, `ComputePassBuilder`, whose setters take the `ComputeInput`s of shaders the pass dispatches, pass descriptors, with clears and blit tints as exact linear `Vector4` numbers (`ClearDesc`, `BlitDesc`, `BlurDesc`, `RendererListDesc`, `RenderStateBlock`, `RenderSortCriteria`, `DrawMeshDesc`, `ComputeDispatchDesc`, `PrimitiveTopology`), and native execution hooks (`RenderGraphMaterialExecutor`, `RenderGraphCompositeBlitHook`, `RenderGraphComputeBridge`, whose `RenderGraphComputeInvocation` names each texture write after its graph texture) |
| `graph`, `builder`, `pass`, `resource`, `context` | Engine-only `RhiRenderGraph` (including per-output composited 2D view via `set_layer_2d_view`), `PassBuilder` declarations (including `write_depth_matching`), `PassDescriptor`, `VirtualResourceDesc` and `ResourceSizing`, the pass contexts and `RenderResources` |
| `compile`, `debug` | `CompiledGraph`: topological order, dead-pass elimination, read and orphan-writer checks, lifetimes, recording schedule, depth resolves; DOT export |
| `execute`, `allocator`, `persistent_buffer` | Allocation (`ResourceAllocations`), pass recording (`src/execute/record.rs`) via `acacia_ecs::schedule::ReadyExecutor`, ordered submission, kept textures |
| `timestamp_frame`, `gpu_profiler` | Per-pass GPU timestamps (`GpuPassRecorder`, `profile_gpu_submission`); `GpuProfiler` with `profiler-gpu` |
| `feature`, `pipeline` | Unified `AcaciaRenderFeature` (14 script-safe methods including `add_passes`/`add_frame_passes`), engine-only `NativeRenderFeature`, `RenderPassEvent`, `PipelineSlot`, `RenderingPath`, `RenderingPaths`, `PipelineWarmupError`; `AcaciaRenderer` (`add_feature`, `add_script_feature`), `CameraRenderers`, renderer warm-up |
| `config` | `AcaciaRendererConfig` (with its kind's `settings` and `drawn_pass_tags`), `RenderConfigError`, `FeatureSettingError`, `RenderFeatureDescriptor` (`with_drawn_pass_tags`), `RenderFeatureConstructorRegistry` (`register_drawn_pass_tags`), `settings`, `compile_authored_renderer`, merging, `apply_authored_pipeline`, `apply_authored_config`, `assemble_default_renderers`, `assemble_renderers`, `apply_renderer_settings`, `RenderFeatureDiagnostic`, runtime overrides; with `authoring`: `compile_project_renderers`, `ProjectRendererCompileError`, `check_renderers_on_webgpu` |
| `driver`, `frame_passes`, `frame_target`, `frame_views`, `culling`, `pipeline_events`, `output_stage` | `render_pipeline_system`, `drive_render_pipeline`, `RenderFrame`, `AcaciaRenderPipeline`, `AcaciaRenderPipelineFrame` (`cull`), `CullingParams`, `CullingResults`, `KindCuller`, `RenderPipelineEvents`/`RenderPipelineEvent`/`RenderPipelineEventKind`, `RenderPipelineCallback`, `RenderPipelineHost`, `RenderPipelineOverridePolicy`, `RenderPipelineDiagnostics`, `RenderGraphExecuteError`, `RenderOutputDescriptor` (`OutputUpscale`, `OutputUpscaleFilter`), `KindCameras`, `draws_scene`; `FrameTarget`, `FrameTargetError`; `FrameRenderViews`; the crate-private output stage |
| `camera`, `camera_overrides`, `camera_rect`, `camera_source`, `zones`, `screen`, `capabilities` | `CameraRef`, camera viewports, targets, `WindowMainCameraProvider`/`window_main_camera` and current camera/view; `CameraRenderOverrides` (`CurrentCameraRenderOverrides`, `CameraOverrideFeatureCache`, `acacia.render.CameraRenderOverrides` descriptor); `CameraSourceKind`; `CurrentRenderZones`; `ScreenSize`; `MultiviewSupport` |
| `view_history`, `jitter`, `motion`, `reactive`, `convergence` | What a view carries between frames; projection jitter; the motion and reactive textures; `RenderConvergence` |
| `capture`, `scene_color`, `screen_capture` | `SCENE_COLOR_GRAPH_TEXTURE`, capture outputs, `ScreenCaptureRequests` |
| `depth_resolve`, `filters`, `keyed_sort`, `immediate`, `world_text` | `DepthResolveGpu`; `FilterGpu`, `FilterGpuError` and pass helpers; `KeyedSort`, deterministic 1–4-word bitonic sort (`KeyedSortLayout`, `KeyedSortPass`); `AcaciaImmediateDepthFeature`, `AcaciaImmediateOverlayFeature` (a 2D view draws all of `batch_2d` and `Overlay` shapes of `batch_3d`; a 3D view draws `Overlay` shapes of `batch_3d` and, when `RhiRenderGraph::set_layer_2d_view` publishes a composited `Camera2D` layer, all of `batch_2d` and 2D labels through that layer's projection, viewport and mask; both draw gizmo labels via `WorldTextGpu`), `AcaciaSelectionOutlineFeature` (`src/immediate/outline.rs`, `shaders/render/selection_outline.wgsl`); `TextRenderer` (`acacia.render.TextRenderer`, SDF/smooth/pixel raster modes and pixel-grid snapping), `FontAssets`, `WorldTextDrawList` (prepared from each text's shape, kept in `WorldTextShapes` until its text, font, size, wrap width or the font system's fonts change), `WorldTextGpu`, `AcaciaWorldTextFeature` (`shaders/render/world_text.wgsl`) |
| `material`, `render_texture_asset`, `texture_upload`, `texture_resolve`, `cookie_atlas` | `Material`, the type an `AssetRef` names a material by; explicit passes and PBR/unlit surface `MaterialShader` and `MaterialInstance` records (fields crate-private, read via `engine::material_instance_*`), whose colors are sRGB (`MaterialShader::linear_uniform_words` turns them into what a GPU buffer holds), `MaterialSurfaceError`, `MaterialPropertyValueError`, and loaders; `MaterialBindingLayout`, the keys and kinds a shader or built-in kind binds under its signature (`material_binding_signature` hashes a domain and each kind and name), with `MaterialLayoutError` for an unknown or colliding key; `MaterialPassTag` (`OPAQUE`, `TRANSPARENT`, `SHADOW`, `DEPTH_ONLY`, `UI`, `SPRITE`; untagged is opaque), and with `authoring` `material_pass_tag_diagnostics`, checking built-in tags plus renderer/feature/registry `drawn_pass_tags`; `RenderTexture` (script type, the `RenderAsset` texture seal), `TargetTextureError`, `CameraTargetTexture`, `AssetTargets` and `resolve_camera_target`; mip-chain and RGBA8 texture uploads; `resolve_sampled` turns a `TextureRef` into a sampled `GpuTextureId`, `resolve_rgba8_pixels` reads CPU RGBA8 `ResolvedTexturePixels` for asset and runtime refs (`TextureResolveError`), and `texture_asset_handle` gives the loader handle a consumer holds an imported texture asset by; `CookieAtlas` (`LIGHT_COOKIE_ATLAS_SIZE`, `LIGHT_COOKIE_MAX_SLOT_SIZE`, `COOKIE_ATLAS_IDLE_EVICT_FRAMES`, `CookieAtlasPacker`), the shared shelf-packed `Rgba16Float` light-cookie and IES atlas (up to 9 full-size 512x512 cookies with 1 px padding) with aspect-preserving downscale, transactional repacking, change-stamp caching and idle eviction |
| `settings`, `target_settings`, `graphics`, `graphics_blit`, `color_vision`, `sort_layers`, `sort_key`, `environment_effects` | `AcaciaRenderPipelineAsset` with its `AcaciaRenderQualityLevel`s (`src/settings/quality_level.rs`), `RenderTargetSettings`, whose sample count `fit_render_target_to_device` lowers to one the device has after each writer, for their formats and the `MultisampledTargetFormats` plugins register for what else their passes attach beside the frame depth; `Graphics` (`MsaaSampleCount`, `GraphicsDeviceLimits`, whose buffer size is the largest a shader can use, `GraphicsError`), the runtime render scale, sample count and brightness laid over them; `GraphicsBlitQueue` and `blit_texture_to_runtime_render_texture` (GPU blit over `record_color_matrix`, drained before `ComputeDispatch`); `ColorVision` (`ColorVisionError`), the runtime color vision choice over the asset's `ColorVisionFilter` (`ColorVisionDeficiency`, `ColorVisionMode`); `SortLayers` (names to `acacia_app::SortLayer`); the `u128` sprite sort key, packing a `SortLayer` and a biased `SortOrder`; `EnvironmentEffects` |
| `shader_registry` | `VARIANT_SETS` and `SHARED_VARIANT_SETS`, with `shader-authoring` |
| `script_feature` | `AcaciaRenderCamera`, `RegisteredScriptFeatures`, `ScriptFeatureCallback`, `ScriptFeatureHost`, `install_script_feature_host`, `register_render_feature`, `register_host_render_feature` |
| `src/script.rs`, `src/engine.rs` | Explicit opt-in script API re-exports (`RenderGraph`, handles, builders, descriptors); engine-only `RhiRenderGraph`, execution hooks, raw graph imports (`render_graph_import_texture`, `render_graph_import_buffer`), viewport, authoring, sampler and validated `TextRenderer` write helpers |

## Key types

- `RenderGraph` / `engine::RhiRenderGraph`: rebuilt for every output; script
  passes lower into `RhiRenderGraph`. Frame graphs (`RhiRenderGraph::frame_scoped`)
  have no output and keep every pass.
- `AcaciaRenderFeature` / `engine::NativeRenderFeature`: unified feature trait (`add_passes`, `add_frame_passes`, `rendering_paths`, jitter, `reads_motion`, on-demand/per-frame flags) plus engine-only `requires`, `produces`, `warm`, `draws_in_output`, `required_by`, `supported_on`, `clusters_lights`, settings.
- `AcaciaRenderer`: one renderer's features, placed by `(RenderPassEvent, order, id)` (or insertion order). `CameraRenderers` holds baked and kind renderers, each renderer's `CameraSourceKind` and quality level; bad/wrong-kind camera renderer ids fall back to the kind's default, log once per `(camera, id)` after assembly, and expose the resolved id to passes, script features and view history.
- `RenderFrame`: internal frame driver whose `render_output` draws one camera output.
- `AcaciaRenderPipeline` / `AcaciaRenderPipelineFrame`: narrow script frame trait and handle (`cameras`, `cull`, `render_cameras`, `render_camera`, `execute_graph`) invoked through `RenderPipelineHost`, with `RenderPipelineOverridePolicy` fallback, `RenderPipelineDiagnostics`, and `RenderPipelineEvents` lifecycle hooks (`BeginFrameRendering`, `EndFrameRendering`, `BeginCameraRendering`, `EndCameraRendering`).
- `FrameTarget`: the texture a frame draws into (`FrameTargetKind`) and render status/failure record.
- `ViewHistoryStore`: per `ViewKey` (camera, kind, target) state across frames; `CurrentViewHistory` during an output.

## Flow

1. `RenderCorePlugin` registers the settings, resources (`FontSystem`, `GlyphAtlas` with its frame end when it
   inserts it, `FontAssets`, `WorldTextDrawList`, `Graphics`, `ColorVision`), `TextRenderer` descriptor, scene font collector,
   asset loaders (`FontLoader` among them), a `Camera2D` initializer adding `AcaciaImmediateOverlayFeature` (`immediate`, non-`server`), and requires an image loader. `EarlyUpdate` assembles renderers, rebuilds `RenderTargetSettings` once
   `Graphics` changes them and fits them to the device, and prepares depth resolve, filter and immediate GPU state; `LateUpdate` syncs font
   assets; `PreRender` begins the frame target, prepares zones, and shapes `TextRenderer` and gizmo labels into `WorldTextDrawList` after `PropagateTransforms` and `COLLECT_GIZMOS_SET`; frame end (`PostRender` or `end_unrendered_frame`) drains dropped `ReadbackRegistry` handles (`ReadbackRelease`).
2. `render_pipeline_system` calls `drive_render_pipeline` (skips without `FrameTarget`; records missing device, graph, renderer or unassembled `CameraRenderers`). Prepare plans zones, `CameraRenderers::register_kind_cameras` cameras and frame steps. `begin` runs frame passes; when `RenderPipelineHost` is installed its `AcaciaRenderPipeline::render` drives `AcaciaRenderPipelineFrame` (falling back to `render_cameras` with a `RenderPipelineDiagnostics` record under `FallbackToDefault`), else `render_cameras` plans outputs, runs before-camera steps and renders each camera through its kind.
3. Per output, `render_output` validates the renderer against the target,
   sets extents (scaled within the device's widest texture), sample count and clears, begins the view history (with
   jitter), installs the zones, runs the `RenderOutputPreparers` of the
   features drawn, builds the graph, warms the renderer and executes it.
4. Execution compiles (or reuses) the plan, allocates via `TexturePool`
   and `BufferPool` alias scopes, records every live pass with depth
   resolves, and submits packets in topological order. Kept textures
   pass to view history; other owned handles return to the pools.
5. After `EndFrameRendering` the output stage draws a window's, game view's or test target's frame through the color vision filter and `Graphics` brightness, once, while one changes it: the outputs drew into a stage texture of the target's size and format, so its input is `FRAME_TARGET_GRAPH_OUTPUT` as the last pass that writes it left it, such as `acacia-render2d`'s `sprites_upscale` of a virtual resolution, bars included. Render textures, editor viewports, picking and thumbnails go straight to their target.
   Then `ScreenCaptureRequests` are fulfilled from a target that shows the screen. At frame end, views no output rendered are dropped, along with unused camera override instances, unused stage textures, and bad-renderer dedup entries of despawned cameras.

## Invariants and decisions

1. A pass is live if it writes or reads the output, is kept
   (`PassBuilder::keep`, `RenderGraph::keep_texture`), has side effects
   (`set_side_effect`) or feeds a live pass; an unread write in a pruned
   pass fails with `OrphanWriter` instead of silently dropping work.
2. A later writer of a resource waits for every reader since the previous
   writer. Passes may record in parallel (`parallel`), but they submit in
   one topological order, the same as serial recording.
3. Sampling multisampled depth inserts a nearest-sample resolve before
   it; missing `DepthResolveGpu` fails with `DepthResolveUnavailable`.
4. Features live downstream: packages register descriptors with constructors, kind renderers, baseline hooks (`CameraRenderers::register_baseline_hook`), renderer settings schemas and settings hooks; players and World Views call `assemble_renderers`, reconciling baseline pipelines before merging and replaying `CameraRenderers::record_kind_post_assembly` edits and runtime feature overrides on each call. Later registrations log `RegisteredAfterAssembly`. An entry's `event` and `order` override its feature's; missing events fail with `MissingFeatureEvent`. Present single-kind descriptors decide construction kind and 2D hosting (`MissingCamera2DHost`); defaults yield via `with_yields_to`. Assembly runs at `CameraRenderers::set_quality_level`, else automatically at the last qualifying level or none; levels only override set defaults, substitutions and target values.
5. A setting outside its schema's keys, kinds, ranges or members is a `FeatureSettingError`; a valid block reaches the feature through `apply_settings`. A zone override holds only its feature's blendable fields (`with_zone_override`).
6. A failed output records its error on the `FrameTarget` and a lost
   device skips the work; neither panics.
7. Non-capture outputs honour an explicit `RenderOutputDescriptor::render_extent` over `render_scale`, clamped aspect-preservingly to `max_texture_dimension_2d`, propagate `OutputUpscale` (`Linear`, `Nearest`, `SharpBilinear` and `source_uv`) to output blits (`shaders/common/upscale.wgsl`), and crop `CurrentRenderView` via `OutputUpscale::crop_view_projection` when passes target the graph output directly; captures crop overscanned views to the visible window, render at full scale, and never jitter.
8. `dependency_contract` (`runtime_facing_crates_exclude_the_editor`)
   keeps `acacia-editor`, `acacia-editor-host` and `acacia-editor-app` out.
9. The compiled-plan cache keeps up to 8 graph shapes, evicting LRU.
10. `PassBuilder` declaring methods return `VirtualResourceId` handles
   captured at build time; `RenderResources` offers no lookup by name.
11. Transient resources with disjoint pass lifetimes share pooled handles
    within a frame (extended past `depth_resolves`); kept textures never
    retire for reuse and imported resources never alias.
12. `CameraSourceKind`, `RenderingPath`, `RenderPassEvent` (saved by name), `ColorVisionDeficiency` and `ColorVisionMode` are `#[non_exhaustive]`, as are `MsaaSampleCount`, `GraphicsError`, `ColorVisionError`, `TargetTextureError` and `TextRendererError`.
    The errors `RenderConfigError`, `PipelineValidationError`, `FeatureSettingError` are
    engine-internal, grow by variant; the C ABI has one error-code table, C# adds codes.
13. Cameras render by priority, the earlier `CameraSourceKind` first at a tie;
    only the first kind's are main (`is_main_camera`), while `window_main_camera` picks the last base window camera across kinds by `(priority, CameraSourceKind)`; without one, the default output leads.
14. Public culling masks are `acacia_app::RenderLayerMask` and public sort fields `acacia_app::SortLayer` and `SortOrder`; `CurrentRenderCamera`, sort keys and GPU data keep the raw bits.
15. Render target settings layer pipeline settings < quality level < `Graphics`; every writer lays `Graphics` over.

## Dependencies

- `acacia-gpu` and `acacia-rhi` for devices and resources, `acacia-shader`, `acacia-ecs`,
  `acacia-app`, `acacia-core`, `acacia-loader`, `acacia-node`, `acacia-binary`, `acacia-value`,
  `acacia-image`, `acacia-text`, `acacia-zone`, `acacia-api-desc`; optional `acacia-gizmos`,
  `acacia-asset`, `acacia-profiler`; `acacia-wgsl-minify` in `build.rs`.
- Dependents: render and feature crates (`acacia-render2d`, `acacia-render3d`, `acacia-material`,
  `acacia-post`, `acacia-light2d`, `acacia-line`, `acacia-ui-paint`, ...), their `-ffi`, `-editor`
  and `-shader-aot` crates, `acacia-world-hydrate`, `acacia-winit`, `acacia-runtime`, `acacia-build`.

## Features

- `immediate`: adds `GizmosPlugin` (without `server`), the immediate draw features and the
  selection outline; `acacia-runtime`'s `acacia-rendering` turns it on.
- `parallel`: `acacia-ecs/parallel` for concurrent pass recording through `ReadyExecutor`.
- `authoring`: TOML and project renderer compilation; tooling only.
- `shader-authoring`: `shader_registry`, for the `-shader-aot` crates.
- `profiler` (`acacia-runtime`'s turns it on): at `Detailed` detail, the thread that runs the render system records
  a CPU span per stage (`render.camera`, `render.output.warm`, `render.graph.record`, ...), the `render.graphs` count
  of submitted graphs and the `gpu.pso_*` gauges; pass-recording workers add none. `profiler-gpu`: per-pass GPU timing.
- `server` to `acacia-gizmos`; `dimension-2d`, `dimension-3d` to `acacia-ecs` and `acacia-zone`.

## Testing

- `src/tests/` mirrors modules; GPU tests use `acacia-gpu-test-support` (`src/tests/allocator/reuse.rs`:
  alias reuse, kept/`take_texture`, resolve lifetimes). Mock-device tests (`lib.rs`
  `timestamp_test_support`) cover timestamps, uploads, captures, `keyed_sort`, depth resolves, execute, the output stage,
  CPU spans (`src/tests/driver/cpu_spans.rs`, with `profiler`) and
  `src/tests/allocator/usage_and_memory.rs` (MSAA usage, `MemoryIntent`, buffer `COPY_SRC`).
- `tests/integration/`: `advanced_dag_acyclic`, `render_graph_phase_gate`
  (`insta` snapshot), `shader_registry` (`shader-authoring`).
- `benches/world_text_prepare.rs` counts `world_text_prepare_system` over still and rewritten `TextRenderer` plates.
- Steps: `breadth.acacia-render` (GPU), `breadth.acacia-render.shader`, `gpu.render-{allocator,execute,phase-gate,timestamps}`, `isolation.render-{cpu-span,timestamp}-tests`.

## Entry points

- `RenderCorePlugin`, `render_pipeline_system`, `drive_render_pipeline`, `install_render_pipeline`, `install_render_pipeline_host`, `clear_render_pipeline_host`, `install_render_pipeline_event_host`, `clear_render_pipeline_event_host`, `config::{assemble_default_renderers, assemble_renderers, apply_authored_config}`; `RenderFeatureConstructorRegistry::{ensure_in, register_feature, register_renderer_settings}`, `RenderOutputPreparers::{register, register_frame, register_before_cameras}`, `CameraRenderers::{renderer_mut, is_assembled, insert_kind, remove_kind, register_baseline_hook, record_kind_post_assembly, register_kind_cameras, register_kind_culler, register_kind_settings, set_quality_level}`; `script_feature::{install_script_feature_host, register_render_feature, register_host_render_feature}`.
- `script`: opt-in script surface re-exporting `AcaciaRenderFeature`, `RenderingPaths`, `RenderGraph`, `RenderGraphContext`, handles, builders, descriptors, `RenderGraphError`, `CameraRef`, camera types, `CameraRenderOverrides`, `CullingParams`, `CullingResults`, `RenderPipelineEvents`, `RenderPipelineEvent`, `RenderPipelineEventKind`, sampler, `ScreenSize`, `SortLayerSettings`, `TargetTextureError`, `TextRenderer`, `TextRendererError`, `Graphics`, `GraphicsDeviceLimits`, `GraphicsError`, `MsaaSampleCount`, `ColorVision`, `ColorVisionError` and its enums, `RenderPassEvent`, `Material`, `MaterialInstance`, `MaterialPassTag`, `AcaciaRenderPipeline`, `AcaciaRenderPipelineFrame`, `AcaciaRenderCamera` and the asset types `AcaciaRenderer2D` and `AcaciaRenderer3D` a camera names its renderer by.
