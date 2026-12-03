# acacia-line

3D line and trail renderers: the `LineRenderer3D` and `TrailRenderer3D`
components, the CPU ribbon mesh generator they share, and the render
feature that draws the ribbons as depth-tested transparent geometry.

Package: `acacia-rendering3d`. Zone: runtime.

## Responsibilities

- Owns `LineRendererData` (authored polyline points, width and colour
  gradients, corners, end caps, loop, `LineAlignment`, `TextureMode`) and
  `TrailRendererData` (points recorded as the entity moves, aged out over
  `time`).
- Generates ribbon meshes on the CPU (`generate_ribbon_with_options`).
- Collects the meshes into back-to-front `LineDrawLists`, streams them
  to the GPU (`LineGpuResources`) and draws them in one pass of
  `LineRenderFeature`.

## Layout

| Module | Responsibility |
|---|---|
| `types` | `LineAlignment` (view-facing or along local Z) and `TextureMode` |
| `mesh_gen` | `RibbonVertex`, `RibbonOptions`, ribbon generation |
| `line_renderer` | `LineRendererData`, `LineMeshCache`, mesh rebuilds |
| `trail_renderer` | `TrailRendererData`, `TrailRingBuffer`, sampling, eviction and rebuilds |
| `draw` | `LineDrawCommand`, `LineDrawLists`, `line_renderer_collect_draws` |
| `gpu` | The inline ribbon shader (`LINE_SHADER`), `LineGpuResources`, `LineRenderTarget`, `prepare_line_gpu_resources` |
| `render_feature`, `plugin` | `LineRenderFeature`; `LinePlugin` |
| `shader_registry` | `VARIANT_SETS`, with `shader-authoring` |

## Key types

- `LineMeshCache`: the generated mesh with a generation counter and the
  inputs it was built from.
- `TrailRingBuffer`: a ring of trail points that doubles when full;
  points are recorded past `min_vertex_distance` and evicted by age, the
  oldest one interpolated.
- `LineRenderFeature` (`LINE_RENDER_FEATURE_ID`): writes the colour target
  of `LineRenderTarget` (`hdr` by default) and reads the scene depth,
  writing one when the graph has none.

## Flow

1. `PreRender`: line meshes rebuild, trails clear deactivated entities,
   sample and rebuild, then `line_renderer_collect_draws` gathers every
   mesh into sorted draw lists.
2. `ensure_line_render_feature` inserts the feature before temporal AA
   or tone mapping, else before composite, else at the end, when the
   pipeline lacks it.
3. `prepare_line_gpu_resources` rebuilds its GPU resources when formats
   or sample count change and streams the main 3D camera's view and
   draws.
4. The `line_ribbons` pass draws the uploaded ribbons.

## Invariants and decisions

1. A mesh rebuilds only when its component is dirty or its inputs
   (points, transform, camera position) change, and a frame drawing what
   the one before drew writes nothing to the GPU.
2. Line colours are display-referred: uploaded as authored, unaffected
   by camera exposure.
3. Without a main 3D camera the draws are cleared, not drawn from a
   stale view.
4. The ribbon shader is an inline constant, so its variant set names
   `src/gpu.rs` as its root.

## Dependencies

- `acacia-render`, `acacia-render3d` (cameras), `acacia-material`
  (`SortKey`), `acacia-gpu`, `acacia-rhi`, `acacia-shader`, `acacia-ecs`,
  `acacia-app`, `acacia-core`; `glam`, `bytemuck`.
- Dependents: `acacia-runtime` (with `acacia-rendering3d`),
  `acacia-rendering3d-ffi`, `acacia-rendering3d-editor`, the rendering3d,
  environment3d and vfx `-shader-aot` crates, `acacia`,
  `acacia-acceptance`.

## Features

- `shader-authoring`: `shader_registry`. `server` gates nothing.

## Testing

- `src/tests/` covers ribbon generation, the components, draws, the
  feature's placement and the GPU resources. `tests/integration/`:
  `shader_registry`.
- Steps: `breadth.acacia-line`, `breadth.acacia-line.shader`.

## Entry points

- `LinePlugin`, added by `acacia-runtime` and the rendering3d World View.
