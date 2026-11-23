# acacia-ui-paint

Turns painted UI into draw lists of batches, clips and layers, uploads
them to the GPU and draws them through render features in overlay,
camera and world space.

Package: `acacia-ui`. Zone: runtime.

## Responsibilities

- Holds the frame records paint emits (`UIDrawList`, `ClipTree`,
  `UILayerTree`, instance types) and builds them with no device.
- Owns the GPU side: pipelines, per-frame buffers, image textures, the
  smooth and pixelated text atlas bindings and the material cache, all filled by
  `ui_gpu_upload_system`.
- Implements the UI render features and registers their descriptors
  and constructors for the authored `acacia::ui_overlay`, `acacia::ui_screen_camera` and
  `acacia::ui_world_space` features.
- Computes world-space canvas transforms and raster pixel metrics against
  `acacia-render` views, and registers UI features onto renderer assembly
  order.
- Takes per-frame images from package-owned dynamic sources, and catalog
  images by key or asset id through package `UIImageResolver`s.

## Layout

| Module | Responsibility |
|---|---|
| `src/batch.rs`, `src/batcher.rs` | `UIDrawList`, `UIBatch`, canvas draw entries, `build_draw_list` |
| `src/paint_list.rs`, `src/painter.rs` | `PaintList` and the `UIPainter` clip stack |
| `src/instance.rs` | CPU and GPU instance records for rects, text, shadows, images, gradients |
| `src/clip.rs`, `src/clip/` | `ClipTree`, `ClipShape`, clip mask uniforms |
| `src/layer.rs`, `src/layer/` | the layer graph, effects, layer plans and surface sizes |
| `src/gradient.rs`, `src/gradient/` | `NormalizedGradient` and gradient lines |
| `src/dynamic_source.rs`, `src/dynamic_source/` | dynamic image sources, admission (NV12 as one multiplanar texture or as R8/RG8 plane views the exchange validated) and frame pumps |
| `src/upload.rs`, `src/upload/` | `ui_gpu_upload_system`, image fit, gradients, text, resolvers (`UIImageResolveContext::claim`), wrong-type image warnings |
| `src/gpu_buffers.rs`, `src/gpu_buffers/` | `UIGpuBuffers`: frame slots, `AssetId`-deduplicated and `TextureStore`-bound image entries, `acacia-render` RGBA8 dynamic uploads, exchange `SampledTexture` lending with per-slot bind group reuse, planar and path data |
| `src/pipeline.rs`, `src/pipeline/` | `UIPipelines`, layouts, blend and stencil flavours |
| `src/feature.rs`, `src/feature/` | overlay, screen-camera and world features, backdrop, stencil cuts |
| `src/renderer.rs` | world canvas transform, raster pixel metrics, assembly-order UI feature registration |
| `src/authored_features.rs` | `register_authored_feature_constructors` |
| `src/material/` | explicit-pass UI material loading, GPU pipelines, uniform packing and `UIMaterialGpuCache`, whose buffers hold `MaterialShader::linear_uniform_words`; draws the pass tagged `MaterialPassTag::UI` and skips every other tag |
| `src/image_metrics.rs`, `src/image_coverage.rs` | natural image sizes and alpha coverage for hit tests |
| `src/pixel_grid.rs`, `src/color.rs` | canvas-to-pixel snapping, sRGB conversion |
| `src/shader_registry.rs` | `VARIANT_SETS` for the eight UI shaders |

## Key types

- `UIDrawList`: one frame's batches, clip tree, layer tree and instance
  arrays; `UIOverlayDrawList`, `UIScreenCameraDrawList` and
  `UIWorldSpaceDrawList` hold the canvas entries for each space.
- `UIBatch`: a kind, an instance range, a `ClipId`, an optional image
  source and sampler, and a `view_slot`.
- `ClipTree` / `ClipId`: nested frame clips read by draw and hit tests.
- `UILayerTree` / `UILayerPlan`: subtrees drawn into a surface of their
  own and the steps that composite them back. `UILayerHandles` holds
  the graph handles of each isolated layer's surface, declared when the
  pass is built.
- `UIGpuBuffers`, `UIPipelines`: device residency and pipelines.
- `UIDynamicImageSources`, `UIDynamicFramePumps`, `UIImageResolvers`:
  package pixels in, and packages that turn a catalog image into UVs.

## Flow

1. `acacia-ui-draw` walks the mounted tree and writes batches and
   canvas entries into the draw lists.
2. `ui_gpu_upload_system` ensures pipelines for every target format,
   works out the layer plans, resolves images and writes instances,
   view matrices and composite uniforms into the frame slot.
3. The UI render features add passes; `prepare_world_ui_passes` feeds the 2D pass,
   and `AcaciaUIWorldSpaceFeature` interleaves `WorldTextDrawList` otherwise, cropping `CurrentRenderView` to the graph's `OutputUpscale` when targeting the graph output. `ui_overlay` sizes its stencil attachment to match its color target (`write_depth_matching`), and screen-space passes into intermediate targets (such as `"ldr"`) invert the graph's `native_output_rect` and `OutputUpscale` `source_uv` to map window-pixel `screen_rect`s into target pixels.

## Invariants and decisions

1. Nothing upstream of upload names a device. A world with no renderer
   still mounts, lays out and paints into its draw lists;
   `ui_gpu_upload_system` returns with no `GpuDevice` or shader cache.
2. Clips are nested once per frame in `ClipTree`; batches carry a
   `ClipId`. The same shape under the same parent is one node. A
   rectangular chain draws with a scissor; a shaped clip keeps its
   bounding rectangle for the scissor and its own shape for coverage,
   so the scissor is only ever too generous.
3. A batch's transform goes into a view matrix named by `view_slot`;
   instances stay axis aligned, so a box that only turns is never
   tessellated again. Slot zero is the canvas's untransformed view.
4. The layer plan is computed in the upload and again when the render
   graph is built, from the same draw list, so slots and buffer sizes
   come from one calculation. An effect states only how far outside
   its subtree it reads; the layer tree sizes the surface.
5. `UIDynamicSourceId` is a window plus a mounted element; `admit` settles
   CPU checks first. Single-plane texture sources refuse two-plane views
   with `UnsupportedFormat`, while `UIDynamicSourceFormat::Nv12` shares
   `SampledTexture` (`mark_lent` + `mark_sampled`) via `NV12_YUV` variants.
6. `UIGradient` in `acacia-ui-api` stays the only gradient description;
   paint stores only `NormalizedGradient`, with positions resolved.
7. A change of target formats rebuilds `UIPipelines`, and every bind
   group is rebuilt with the layout it belongs to.
8. `acacia::ui_overlay` composites directly under a 3D renderer and
   targets the graph output under a 2D one; camera and world UI test
   scene depth only under a 3D renderer.
9. Upload puts box edges on device pixels: rect, gradient, nine-slice
   and fitted image edges go to the nearest pixel edge of their batch's
   grid (`whole_pixel_edge`), so fractional boxes that meet share one
   pixel edge; glyphs stay fractional (pixelated text snaps x too) and a line's rects take its baseline offset.

## Dependencies

- `acacia-render`, `acacia-gpu`, `acacia-rhi`, `acacia-shader`: render
  graph, device and shader library.
- `acacia-ui-api` (style and element records), `acacia-text` (glyph
  atlas), `acacia-image`, `acacia-loader`, `acacia-window`, `acacia-ecs`,
  `acacia-app` (canvas sort layer and order), `acacia-core`, `acacia-value`, `bytemuck`, `glam`, `thiserror`.
- `build.rs` mirrors the minified `shaders/` into `OUT_DIR`.
- Dependents: `acacia-ui`, `acacia-ui-draw`, `acacia-ui-mount`,
  `acacia-ui-input`, `acacia-ui-ffi`, `acacia-ui-editor`,
  `acacia-ui-shader-aot`, `acacia-render2d`, `acacia-runtime`,
  `acacia-editor-app`, `acacia-rendering-editor`, `acacia-tween`,
  `acacia-vfx` and `acacia-video`.

## Features

- `dimension-2d`, `dimension-3d`: world canvases read
  `WorldTransform2D` or `WorldTransform3D` placements; without the
  feature that placement resolves to none. Turned on by the matching
  `acacia-ui` features, which `acacia-runtime` and `acacia` forward.
- `authoring`: turns on `acacia-render/authoring`; `acacia-ui/authoring` on.
- `shader-authoring`: exposes `shader_registry` and its integration
  test; turned on by `acacia-ui-shader-aot` and the breadth row.

## Testing

- `src/tests/<module>/`: unit tests per module, including clip nesting,
  batching, layer planning, composite scissors, gradient colour spaces,
  dynamic admission, image fit, wrong-type image warnings and box edges on device pixels.
- `tests/integration/layer_graph.rs`: isolated layers get a surface and
  a pass, blurs split in two passes, only blends that read the backdrop
  copy it, and the layered graph executes on a device.
- `tests/integration/shader_registry.rs`: every variant validates.
- Device tests return early with no adapter; `gpu.ui-layer-graph` and
  `gpu.ui-view-slots` (`gpu_buffers::tests::`) set `ACACIA_REQUIRE_GPU`.
  `gpu.ui-pixels` in `acacia-ui-shader-aot` covers pixel output.
- Steps: `breadth.acacia-ui-paint`, `gpu.ui-layer-graph`, `gpu.ui-view-slots`.

## Entry points

- `ui_gpu_upload_system`, `register_ui_image_loader`,
  `install_authored_feature_constructors` and `insert_ui_features`,
  called from `crates/acacia-ui/src/plugin.rs`.
- `prepare_world_ui_passes`, called from the 2D render feature in
  `acacia-render2d`.
