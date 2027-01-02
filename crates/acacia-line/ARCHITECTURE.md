# acacia-line

3D line and trail renderers: the `LineRenderer` and `TrailRenderer`
components, the ribbon points they share, and the render feature whose
vertex shader expands those points into depth-tested transparent ribbons.

Package: `acacia-rendering3d`. Zone: runtime.

## Responsibilities

- Owns `LineRenderer` (authored polyline points, width and colour
  gradients, corners, end caps, loop, `LineAlignment`, `TextureMode`) and
  `TrailRenderer` (points recorded as the entity moves, aged out over
  `time`).
- Keeps each component's `LineRibbon`: world positions with width, colour
  and distance along the line, and the params the shader expands them by.
- Collects the ribbons into back-to-front `LineDrawLists`, keeps a GPU
  copy of each (`LineGpuResources`) and draws them in one pass of
  `AcaciaLineRenderFeature`, building every vertex from `vertex_index` in
  `shaders/line/ribbon.wgsl`.

## Layout

| Module | Responsibility |
|---|---|
| `types` | `LineAlignment` (view-facing or along local Z), `TextureMode` and `LineRendererError`, why either component refused a value |
| `ribbon` | `LineRibbon`: the points and params a ribbon is drawn from, their GPU layout and vertex count |
| `line_renderer` | `LineRenderer`, ribbon rebuilds from world points |
| `trail_renderer` | `TrailRenderer`, `TrailRingBuffer`, sampling, eviction and rebuilds |
| `draw` | `LineSource`, `LineDrawCommand`, `LineDrawLists`, `line_renderer_collect_draws` |
| `gpu` | `LineGpuResources` (pipeline, per-ribbon buffers, the view of each output), `LineRenderTarget`, `prepare_line_gpu_resources` |
| `render_feature`, `plugin` | `AcaciaLineRenderFeature`; `LinePlugin` |
| `node_descriptors` | `register_line_renderer_descriptor` and `register_trail_renderer_descriptor`: how the two components are written in a node file and edited in the inspector |
| `shader_registry` | `VARIANT_SETS`, with `shader-authoring` |
| `src/script.rs`, `src/engine.rs` | Opt-in script re-exports; engine state (`LineRendererState`, `TrailRendererState`), wire conversions and `check_*`/`apply_*` writes |

The shader is `shaders/line/line.wgsl`, which imports the expansion in
`shaders/line/ribbon.wgsl` and `shaders/common/view_uniform.wgsl`.

## Key types

- `LineRibbon`: a ribbon's points and params, and a revision taken from
  a process-wide counter on every rebuild or clear, so a GPU copy keyed
  by entity and `LineSource` never mistakes a replaced component's points
  for its own.
- `TrailRingBuffer`: an `acacia-core` `RingBuffer` of trail points that
  doubles its capacity when full;
  points are recorded past `min_vertex_distance` and evicted by age, the
  oldest one interpolated.
- `AcaciaLineRenderFeature` (`LINE_RENDER_FEATURE_ID`): writes the colour target
  of `LineRenderTarget` (`hdr` by default) and reads the scene depth,
  writing one when the graph has none.

## Flow

1. `PreRender`: line ribbons rebuild, trails clear deactivated entities,
   sample and rebuild, then `line_renderer_collect_draws` names every
   non-empty ribbon in draw lists sorted back to front from the main
   camera.
2. `ensure_line_render_feature` adds the feature once the pipeline exists
   and lacks it. It draws at `AfterTransparents`, order 500: after the
   depth-tested gizmos, before temporal AA and tone mapping.
3. `prepare_line_gpu_resources` rebuilds the pipeline when formats or
   sample count change, writes each drawn ribbon whose revision its GPU
   copy lacks, and drops the copies of ribbons the frame does not draw.
4. Before each output is drawn, the `RenderOutputPreparers` hook streams
   the view of the camera drawing it, and the `line_ribbons` pass draws
   each ribbon's vertex count from its own buffer.

## Invariants and decisions

1. A line's ribbon rebuilds only when its component is dirty or its
   world points or shape change; the camera is no input. A trail's
   ribbon rebuilds every frame it has two points or more.
2. The GPU copy of a ribbon is written only when its revision changes,
   and an output viewed from where the one before was viewed writes no
   view, so a still frame of still lines writes nothing to the GPU.
3. `LineAlignment::View` ribbons face the camera of the output being
   drawn, not the main camera; an output without a 3D camera draws no
   ribbons rather than a stale view.
4. Line and trail colours are sRGB: `RibbonShape` holds their linear
   light, in which the ribbon blends them. They are display-referred,
   unaffected by camera exposure.
5. `LinePoint` and `LineParams` are laid out as `ribbon.wgsl` reads them:
   nine floats a point after 32 bytes of params, whose flags hold
   TransformZ alignment in bit 0, the texture mode in bits 1 and 2 and a
   closed loop in bit 3. Corner fans and caps stop at 64 sections.
6. A stored component passes the checks a script write passes; `LinePlugin`
   registers the descriptors where the app has a node component registry.

## Dependencies

- `acacia-render` (`RenderOutputPreparers`), `acacia-render3d`
  (cameras), `acacia-material` (`SortKey`), `acacia-gpu`, `acacia-rhi`,
  `acacia-shader`, `acacia-ecs`, `acacia-app`, `acacia-core`,
  `acacia-node`, `acacia-api-desc`, `acacia-binary` (descriptors); `glam`,
  `bytemuck`, `thiserror`.
- Dependents: `acacia-runtime` (with `acacia-rendering3d`),
  `acacia-rendering3d-ffi`, `acacia-rendering3d-editor`, `acacia-import`,
  `acacia-build`, `acacia-editor-manifest` (descriptors), the rendering3d,
  environment3d and vfx `-shader-aot` crates, and `acacia`.

## Features

- `authoring`: the editor's schema of the descriptors.
- `shader-authoring`: `shader_registry`. `server` gates nothing.

## Testing

- `src/tests/` covers the ribbon's points, params and GPU layout, the
  components, their node descriptors, draws, the feature's placement and each output's view.
  `tests/integration/`: `shader_registry`.
- The shader's expansion is read back on the GPU against a CPU reference
  generator in `acacia-rendering3d-shader-aot`
  (`render3d_bindings::render3d::line_ribbons`).
- Steps: `breadth.acacia-line`, `breadth.acacia-line.shader`.

## Entry points

- `LinePlugin`, added by `acacia-runtime` and the rendering3d World View.
- `script`: opt-in script surface re-exporting `LineRenderer`, `TrailRenderer`, `LineAlignment`, `TextureMode` and `LineRendererError`.
