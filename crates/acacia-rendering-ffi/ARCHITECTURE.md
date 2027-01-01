# acacia-rendering-ffi

The C ABI that C# scripts use for the shared renderer: runtime textures
and render textures, screen captures, the color vision filter, the render
pipeline's features, scoped `RenderGraph` / `RasterPassBuilder` /
`ComputePassBuilder` construction, the current render zones and the
graphics adapter snapshot, plus helpers the other rendering `-ffi` crates
build on.

Package: `acacia-rendering`. Zone: runtime.

## Responsibilities

- Exports RuntimeTexture creation, pixel access and sampling state over
  `RuntimeTextureRegistry`, render textures over `RuntimeRenderTextureRegistry`, and
  `acacia_graphics_blit` from any `FfiTextureRef` into a render texture on the GPU.
- Exports screen captures (`acacia_screen_capture_request`, poll, size,
  data, release) over `acacia-render`'s `ScreenCaptureRequests`.
- Exports runtime renderer feature control (`acacia_renderer_*`), addressed
  by `(kind, renderer)`, `acacia_renderer_get_setting_info` (native
  `SettingSchema`), `acacia_render_pipeline_apply_config` (routed through
  `assemble_renderers`), `acacia_render_feature_register` (host-driven
  script render feature registration), active-frame pipeline control and
  culling (`acacia_render_pipeline_frame_render_cameras`, `_render_camera`,
  `_begin_graph`, `_execute_graph`, `_abort_graph`, `_cull` over
  `enter_render_pipeline_frame`), pipeline lifecycle event callbacks
  (`acacia_render_pipeline_events_set_callback`, `_event_get_camera`),
  scoped render graph and pass builders (`acacia_render_graph_*`,
  `acacia_render_graph_context_*`, `acacia_raster_pass_*`,
  `acacia_compute_pass_*` over `enter_render_graph`).
- Exports `acacia_render_zones_get` for the output being drawn,
  `acacia_screen_size_get` over `ScreenSize`, `acacia_graphics_snapshot`,
  the active backend and adapter as JSON, `acacia_graphics_get_device_limits`
  (`FfiGraphicsDeviceLimits`) over `GpuDevice::limits()`,
  `acacia_graphics_get_active_msaa_sample_count` over `RenderTargetSettings`, and `acacia_graphics_get_*`/`_set_*` for render scale, MSAA sample count,
  brightness and quality level (-1 for automatic selection) over `acacia-render`'s
  `Graphics` and `CameraRenderers`. With `post`, which the post package turns on,
  `acacia_anti_aliasing_get_mode`/`_set_mode` over `acacia-post`'s `AntiAliasing`
  (-1 for each renderer's mode).
- Exports `acacia_color_vision_{get,set}_{deficiency,mode,strength}` over
  `acacia-render`'s `ColorVision` (deferred overlay writes; enums as their
  index in `ALL`, and -1 for each option the render pipeline settings
  choose).
- Exports `acacia_text_renderer_*` (`FfiTextRenderer`, deferred overlay
  writes, component probe 65) over `acacia-render`'s `TextRenderer`,
  `acacia_camera_render_overrides_*` (deferred overlay writes, component
  probe 86) over `CameraRenderOverrides`, and registers `"acacia.text.font"`,
  `"acacia.material.materialinstance"` and `"acacia.render.rendertexture"` as
  requested assets.
- Answers loaded-asset queries for `Texture` handles.
- Shares code with sibling `-ffi` crates: `RemovedGpuResources`, the
  `readback_error` of every readback and capture export, the `rendering_error` of the 3D renderer exports,
  and the generic particle system exports the 2D and 3D particle `-ffi` crates instantiate.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | The `domain_ffi_exports!` table; `register` |
| `texture` | RuntimeTexture lifecycle, pixels, properties, image upload; render textures; blit |
| `camera_overrides` | `acacia_camera_render_overrides_*` reads and writes of an existing component, with deferred script overlay |
| `text_renderer` | `FfiTextRenderer` and `acacia_text_renderer_*` reads and writes of an existing component, with deferred script overlay |
| `screen_capture`, `render_zones`, `graphics`, `graphics_options`, `color_vision` | Captures, zone query handles, adapter snapshot, `Graphics` options, quality level and `ScreenSize`, the color vision filter |
| `render_pipeline` | `acacia_renderer_*` feature and schema accessors, `acacia_render_pipeline_apply_config`, active-frame scope, culling and C ABI (`frame.rs`), lifecycle event callbacks (`events.rs`), scoped `RenderGraph` / `RasterPassBuilder` / `ComputePassBuilder` / feature registration (`render_graph.rs`) |
| `gpu_resources`, `readback_error`, `rendering_error` | `GpuResourcesMask` and `RemovedGpuResources`; `readback_call`, which keeps a call's `ReadbackError` for `acacia_readback_last_error`; `rendering_call`, which keeps the number of any other rendering error for `acacia_rendering_last_error` |
| `particle_system`, `particle_system_testkit` | Shared particle exports; their shared test suite |
| `registration`, `loaded_asset` | `register` and the `Texture` loaded-asset query |

## Key types

- `RemovedGpuResources`: takes the selected GPU stores out of the world
  and puts them back on drop, panics included.
- `ParticleSystemMeta` and `ParticleSystemTestSuite`: the 2D and 3D
  particle crates' messages and test vtable.

## Invariants and decisions

1. `acacia_render_pipeline_apply_config` calls `acacia_render::config::apply_authored_config`,
   routing through `assemble_renderers` so package construction, rendering-path
   shaping, device drops, slot validation, settings hooks and runtime override
   replay all share one path.
2. Runtime feature edits (`acacia_renderer_*`) validate and record overrides
   on `CameraRenderers` through `acacia_render::config`, leaving the live
   renderer untouched on error and surviving subsequent assembly calls.
3. Without `ScreenCaptureRequests` and `ReadbackRegistry`, capture calls
   return `InternalError` instead of creating them.
4. `enter_render_pipeline_frame` and `enter_render_graph` bind active scopes on
   thread-local stacks with RAII guards that pop on unwind and reject
   out-of-scope or nested pass calls with `StatusCode::NotReady`.
5. The descriptors (texture, screen capture, color vision, render
   pipeline, render zones, graphics) live in the core catalog, `crates/acacia-bindgen/api`,
   from which `acacia-bindgen` writes the C header, `ffi_retain.rs`, web
   bridge and P/Invokes.
6. Runtime and render texture creation, from a size or an image, checks
   sides against the world's `GpuDevice` limits, or `GraphicsLimits`
   defaults without one, through the `acacia-gpu` registries, and a refused
   size is `InvalidArgument` with the registry's reason as the last error. One slot holds the number of every
   rendering error: each export runs in `rendering_call`, which clears it, and C# reads it as the error of the type it called.
7. `acacia_runtime_texture_destroy` and `acacia_screen_capture_release`
   destroy immediately when a world is bound, while
   `acacia_runtime_render_texture_destroy` defers bound destroys onto
   `DroppedHandles` for `TextureRelease` so a render texture disposed after
   a same-frame readback request stays alive until copied; with no world
   bound (such as the CLR finalizer thread), all three route known registry
   handles through `queue_finalized` onto their owning registry's
   `DroppedHandles` (returning `Ok` if queued or if that registry already
   dropped, and `InternalError` for unknown handles).
8. No export attaches or removes a `TextRenderer` or `CameraRenderOverrides`:
   reads and writes return `ComponentNotFound` without the component, and a
   deferred write whose component is gone at the flush is dropped.

## Dependencies

- `acacia-render`, `acacia-gpu`, `acacia-rhi`, `acacia-image`,
  `acacia-vfx`, `acacia-zone`, `acacia-ffi-abi`, `acacia-scripting-core`,
  `acacia-scripting-ffi`, `acacia-app`, `acacia-ecs`, `glam`; optional `acacia-post` (`post`).
- Dependents: `acacia-runtime`, the rendering 2D and 3D, particles 2D
  and 3D and compute `-ffi` crates and `acacia-ui`.

## Features

- `dimension-2d`, `dimension-3d`: zone queries in
  `acacia_render_zones_get`.
- `particle-test-support`: `particle_system_testkit`, for the particle
  `-ffi` crates' tests.
- `post`: the anti-aliasing option exports over `acacia-post`; the post
  package's runtime entries turn it on.

## Testing

- `src/tests/`: texture creation refusals, image upload, pixel access,
  blit refusals, `TextRenderer` and `CameraRenderOverrides` writes and
  deferred overlay, captures, the color vision filter, zones, the
  snapshot, pipeline building, features, frame scope, scoped `RenderGraph`
  / pass builders / feature registration, `RemovedGpuResources`, particle
  system helpers, loaded-asset queries, and asset request id checks.
- `tests/integration/readback.rs`: GPU screen capture readback, image
  texture upload/oversize rejection, GPU `acacia_graphics_blit` over all
  four `TextureRef` kinds and sRGB format conversion, real-GPU device limits
  parity and lowered active MSAA count, and active-frame camera, render graph
  execution and unwind-recovery coverage through the FFI surface.
- Steps: `breadth.acacia-rendering-ffi`, `gpu.rendering-ffi-readback`;
  `fast.bindgen-consistency` checks the generated bindings.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register`, called from `crates/acacia-runtime/src/package_ffi.rs`
  under the `acacia-rendering` feature.
