# acacia-rendering-script

The Rust script surface of the rendering package for texture owners:
`RuntimeTexture`, `RuntimeRenderTexture` and `RenderTextureDescriptor`, the
twins of the C# classes in `Acacia.Engine.Rendering`. They are owning
handles into the registries that `acacia-gpu` owns.

Package: `acacia-rendering`. Zone: runtime.

## Responsibilities

- `RuntimeTexture::new`, pixel reads and writes (`set_pixel`, `get_pixel`,
  `set_pixels`, `get_pixels`), `apply`, `set_filter_mode` and
  `set_wrap_mode` run against `RuntimeTextureRegistry`.
- `RuntimeRenderTexture::new`, `create_hdr` and `create_ldr` run against
  `RuntimeRenderTextureRegistry::create_checked` with `RenderTextureDescriptor`.
- `CameraRefScriptExt` extends `acacia_render::CameraRef` with checked
  `CameraRef::from_entity(ctx, entity)` over `acacia_render::is_camera_target`.
- `GraphicsScriptExt` extends `acacia_render::Graphics` with
  `Graphics::blit` (validating handles and asset readiness and enqueueing
  into `GraphicsBlitQueue` for host execution before `ComputeDispatch`),
  `Graphics::quality_level` / `set_quality_level` over `CameraRenderers`,
  `Graphics::active_msaa_sample_count` over `RenderTargetSettings`, and
  `Graphics::device_limits` over `GpuDevice`.
- `RenderGraphScriptExt` extends `acacia_render::render_graph::RenderGraph`
  with `import_texture(name, &RuntimeRenderTexture)` over
  `acacia_render::engine::render_graph_import_texture`.
- Implements `From<&RuntimeTexture>` and `From<&RuntimeRenderTexture>` for
  `acacia_core::TextureRef`.
- `ScreenCapture::request` and `ScreenCaptureRequest` (`done`, `has_error`,
  `width`, `height`, `get_pixels`, `to_texture`, `release`, `Drop`) run
  against `ScreenCaptureRequests`, `ReadbackRegistry` and
  `RuntimeTextureRegistry`.
- Each owner implements `CallAccess`, so a declared-access script names it
  in `call_read` or `call_write`.
- Carries each texture's immutable width, height, format and sample count
  plus the registry's `DroppedHandles` list, and makes no GPU calls.

## Layout

| Module | Responsibility |
|---|---|
| `runtime_texture` | `RuntimeTexture`, `From<&RuntimeTexture> for TextureRef`, `Drop` |
| `runtime_render_texture` | `RenderTextureDescriptor`, `RuntimeRenderTexture`, `From<&RuntimeRenderTexture> for TextureRef`, `Drop` |
| `screen_capture` | `ScreenCapture`, `ScreenCaptureRequest`, `Drop` |
| `camera_ref_ext` | Sealed `CameraRefScriptExt` adding `CameraRef::from_entity` over `is_camera_target` |
| `graphics_ext` | Sealed `GraphicsScriptExt` adding `Graphics::blit` over `GraphicsBlitQueue`, `quality_level` / `set_quality_level` over `CameraRenderers`, `active_msaa_sample_count` over `RenderTargetSettings`, and `device_limits` over `GpuDevice` |
| `render_graph_ext` | Sealed `RenderGraphScriptExt` adding `RenderGraph::import_texture(name, &RuntimeRenderTexture)` |
| `error` | `RuntimeTextureError`, `RuntimeRenderTextureError` and `ScreenCaptureError` |
| `src/engine.rs` | Seal trait plus engine-only handle, format and sample count accessors |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `RuntimeTexture`, `RuntimeRenderTexture`, `ScreenCaptureRequest`: owning script
  handles over `RuntimeTextureEntry`, `RuntimeRenderTextureEntry` and
  `ReadbackEntry`.
- `ScreenCapture`: entry point requesting a frame capture into
  `ScreenCaptureRequests`.
- `RenderTextureDescriptor`: value struct with `width`, `height`, `format`,
  `is_hdr`, `hdr` and `ldr`.
- `RuntimeTextureError`, `RuntimeRenderTextureError`, `ScreenCaptureError`:
  failures returned without panicking.

## Invariants and decisions

1. Every call reaches the world through `ScriptCtx::resource` and
   `resource_mut`, which resolve the registries by name. Nothing reads a
   static of the calling image or takes the whole `World`, so a plugin
   image runs the same calls as the host.
2. Dropping an owner pushes its handle onto the registry's
   `DroppedHandles`; `GpuPlugin` destroys texture entries in
   `Phase::PostRender` and `RenderCorePlugin` drains dropped readbacks
   before fulfilling captures and in `Phase::PostRender`.
3. `RuntimeTexture::apply` marks the CPU buffer dirty without submitting a
   GPU upload; host consumers upload when they resolve the texture.
4. `acacia-rendering-script` lives outside `acacia-gpu` because
   `acacia-script-host` with `ui` reaches `acacia-gpu` through
   `acacia-ui-mount`, so `acacia-gpu` cannot depend on it in turn.
5. `RuntimeRenderTexture` and `RuntimeTexture` expose only members matching the
   C# classes; format and sample count accessors needed by other engine
   crates stay in `src/engine.rs`.

## Dependencies

- `acacia-core` for `Color`, `TextureRef`, `TextureWrapMode` and the
  `engine` reference constructors; `acacia-ecs` for `ScriptCtx` borrows;
  `acacia-gpu` for the registries, `DroppedHandles`, `TextureFormat`,
  `TextureFilterMode` and error types; `acacia-render` for `Graphics`,
  `GraphicsError`, `RenderGraph`, `RenderTextureHandle`, `RenderGraphError`,
  `RenderTexture`, `GraphicsBlitQueue` and `engine::render_graph_import_texture`;
  `acacia-rhi` for `Handle`; `acacia-script-host` (`std`) for `ScriptCtx` and `CallAccess`.
  External: `thiserror`. Dev: `acacia-script-host` (`test-harness`) and
  `acacia-script-rs`.
- Dependents: `acacia` under `acacia-rendering`, and `acacia-compute`.

## Testing

- `src/tests/runtime_texture.rs`, `src/tests/runtime_render_texture.rs`,
  `src/tests/screen_capture.rs`, `src/tests/camera_ref_ext.rs`,
  `src/tests/graphics_ext.rs` and `src/tests/render_graph_ext.rs` run in a
  `ScriptHarness` with the registries inserted, checking creation refusals,
  pixel round trips, screen capture lifecycle and drop cleanup, `CameraRef`
  validation, `TextureRef` conversions, queued `Graphics::blit` order and
  refusals, `RenderGraph::import_texture`, `Drop` pushing to
  `DroppedHandles`, and declared-access scripts.
- Steps: `breadth.acacia-rendering-script`.

## Entry points

- `script`: `CameraRefScriptExt`, `GraphicsScriptExt`, `RenderGraphScriptExt`,
  `RuntimeTexture`, `RuntimeRenderTexture`, `RenderTextureDescriptor`, `ScreenCapture`,
  `ScreenCaptureRequest`, `RuntimeTextureError`, `RuntimeRenderTextureError` and
  `ScreenCaptureError`, re-exported by the `rendering` module of `acacia`.
- The host exposes `RuntimeTextureRegistry`, `RuntimeRenderTextureRegistry`,
  `ReadbackRegistry`, `ScreenCaptureRequests`, `GraphicsBlitQueue`,
  `CameraRenderers`, `RenderTargetSettings` and `GpuDevice` in
  `acacia-runtime`'s `build_resource_access_registry`.
