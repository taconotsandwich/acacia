# acacia-terrain2d

The 2D spline terrain: `Terrain2D`, its per-point `ShapePointStyle`, the
`ShapeProfile` asset, pure shape-mesh generation (fill, angle-ranged edge
strips and corners), optional 2D collider synchronization and the 2D pass draw
contributor.

Package: `acacia-terrain2d`. Zone: runtime.

## Responsibilities

- Owns `Terrain2D`, `ShapePointStyle`, the `ShapeProfile` asset and
  `ShapeProfileLoader`, pure `ShapeMesh` construction, `ShapeMeshCache`
  rebuilding, optional 2D collider sync (`physics-2d`), and GPU drawing in the
  `acacia-render2d` painter pass (`render-2d`).
- Links no GPU or render crate unless `render-2d` is enabled, so dedicated
  servers, importers and build tools take the CPU core alone.
- Holds no C ABI, editor routes or offline shader compiler: those live in
  `acacia-terrain2d-ffi`, `acacia-terrain2d-editor` and
  `acacia-terrain2d-shader-aot`.

## Layout

| Module | Responsibility |
|---|---|
| `component`, `point_style`, `descriptor`, `point_values` | `Terrain2D`, `Terrain2DError`, `ShapePointStyle`, node-file descriptor registration and the `Points`/`Closed` table codec |
| `outline`, `profile` | Private spline flattening and winding normalization; `ShapeProfile`, `ShapeCornerKind`, `StoredShapeProfile` and `ShapeProfileLoader` |
| `mesh`, `fill`, `edges`, `corners`, `mesh_cache` | `ShapeMesh`, `ShapeEdgeBatch`, `ShapeVertex`, `ShapeMeshSettings`; `ShapeMeshCache` and `rebuild_terrain_2d_mesh_system` |
| `collider`, `plugin` | `sync_terrain_2d_collider_system` (`physics-2d`); `TerrainPlugin2D` |
| `render`, `render_pipeline`, `render_resources`, `render_upload`, `shaders` | `TERRAIN2D_DRAW_CONTRIBUTOR`, `TerrainRenderPlugin2D` (`render-2d`); `SHAPE_SHADER_VARIANTS` (`shader-authoring`) and `src/shaders/terrain2d.wgsl` minified by `build.rs` |
| `src/engine.rs`, `src/script.rs` | Validated `check_terrain_2d`/`apply_terrain_2d` hooks, `ShapeProfile` helpers and the loaded profile of a terrain (`Terrain2DProfileHandle`); opt-in script API re-exports |

## Key types

- `Terrain2D` and `ShapePointStyle`: a `Spline2D` paired with one style per
  point in a `SplineData`, plus mesh, UV, sort and collider settings.
- `ShapeProfile`: fill texture and normal map, angle-ranged edge sprite lists,
  and corner sprites by `ShapeCornerKind`.
- `ShapeMesh` and `ShapeMeshCache`: local-space fill and edge/corner batches
  with texel coordinates, cached per active `Terrain2D`.

## Flow

1. `TerrainPlugin2D` registers `Terrain2D`, `ShapeMeshCache` and
   `ShapeProfileLoader` (plus `acacia-render2d`'s sprite and atlas data
   loaders) and schedules `rebuild_terrain_2d_mesh_system` (and
   `sync_terrain_2d_collider_system` with `physics-2d`) in `PreRender`.
2. `rebuild_terrain_2d_mesh_system` rebuilds a terrain's `ShapeMeshCache` once
   its profile and referenced sprites have loaded and its inputs changed;
   `sync_terrain_2d_collider_system` updates the entity's 2D collider from the
   flattened outline.
3. With `render-2d`, `TerrainRenderPlugin2D` registers
   `TERRAIN2D_DRAW_CONTRIBUTOR` with `RenderDrawRegistry2D` and uploads active
   visible shapes in `PreRender` so shapes interleave with sprites by sort key.

## Invariants and decisions

1. `ShapeMesh::build` is pure and emits texel coordinates, so meshes build
   before GPU textures are resident. Closed outlines normalize to
   counterclockwise winding while preserving each authored segment's starting
   sprite variant.
2. `Terrain2D` keeps exactly one valid `ShapePointStyle` per spline point;
   `engine::{check_terrain_2d, apply_terrain_2d}` reject out-of-range detail,
   angle, pixel density, non-finite settings or mismatched point styles before
   mutation.
3. The 2D collider sync never adds a collider: it rewrites the `Edge` (or, for
   a closed shape, the `Polygon`) already on the entity, preserving trigger,
   surface and filter fields, and warns once on an incompatible collider shape.
4. `authoring` and `shader-authoring` are tooling features no game-linkable
   edge turns on (`edge-feature-purity`). The crate commits exclusively to
   `dimension-2d` and `#![forbid(unsafe_code)]`.
5. Lit `terrain2d.wgsl` passes carry `Terrain2D::sort_layer`, or the layer
   of the `SortingGroup` around it, in `ShapeUniform::material.y`, discard
   zero-alpha fragments, and write the layer into `@location(1).a` without
   blending. Its draws carry their entity, so the group sorts them.

## Dependencies

- `acacia-api-desc`, `acacia-app`, `acacia-binary`, `acacia-core`,
  `acacia-ecs`, `acacia-loader`, `acacia-node`, `acacia-render2d`
  (`asset-data`), `acacia-spline` (2D only), `earcutr`, `glam`, `serde`,
  `thiserror`, `tracing`; optional `acacia-physics2d` (`physics-2d`), and
  `acacia-gpu`, `acacia-image`, `acacia-render`, `acacia-rhi`, `acacia-shader`,
  `bytemuck` (`render-2d`); `acacia-wgsl-minify` in `build.rs`;
  `acacia-benchmark-support` and `criterion` in `[dev-dependencies]`.
- Dependents: `acacia-runtime`, `acacia`, `acacia-editor-manifest`,
  `acacia-build`, `acacia-import`, `acacia-terrain2d-ffi`,
  `acacia-terrain2d-editor`, `acacia-terrain2d-shader-aot`,
  `acacia-rendering-editor` (`terrain2d-test-support`), and the editor, physics
  and World View integration test crates.

## Features

- No default (CPU core). `render-2d`: GPU upload and painter draw contributor.
  `physics-2d`: collider sync, weakly enabled by `acacia-physics2d`.
  `authoring`: node descriptor encoding and defaults. `shader-authoring`:
  `SHAPE_SHADER_VARIANTS` for offline shader baking and validation.

## Testing

- `src/tests/` covers `ShapeMeshCache` invalidation and point edits, collider
  sync, fill/edge/corner mesh building, outline flattening, `ShapeProfile`
  decoding and draw collection.
- `tests/integration/main.rs` covers node-file round-trips (`terrain2d`,
  `authoring`), headless asset dependency loading (`terrain2d_assets`, without
  `render-2d`) and WGSL variant validation (`terrain2d_shaders`,
  `shader-authoring`).
- `benches/terrain2d_frame.rs` (`terrain2d-frame` in `benchmarks.toml`) counts
  still and edited 2D shape frames through `TerrainPlugin2D`.
- Steps: `breadth.acacia-terrain2d.headless`,
  `breadth.acacia-terrain2d.render`, and
  `formal.reachability.benchmark-workloads`.

## Entry points

- `TerrainPlugin2D`, `TerrainRenderPlugin2D` (`acacia-runtime`,
  `acacia-editor-manifest`, `acacia-terrain2d-editor`).
- `register_terrain_2d_descriptor` (`acacia-import`); `SHAPE_SHADER_VARIANTS`
  (`acacia-terrain2d-shader-aot`).
- `script`: `Terrain2D`, `ShapePointStyle`, `ShapeProfile`, `ShapeCornerKind`
  and `Terrain2DError`, re-exported as `acacia::terrain2d`.
