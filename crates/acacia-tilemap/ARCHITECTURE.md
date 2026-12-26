# acacia-tilemap

The tilemap domain: the 2D `Tilemap2D` layer drawn from a `Tileset2D` atlas in
render2d's painter pass, and the sparse, chunked 3D `Tilemap3D` grid of
mesh tiles drawn as render3d static instance batches. Both halves can
generate colliders and navigation sources from their tiles.

Package: `acacia-tilemap`, `acacia-tilemap3d`. Zone: runtime.

## Responsibilities

- Owns the tilemap components and assets, hydration, the cell layouts, the 2D
  draw, the 3D chunk batches, and colliders and navigation sources from tiles.
- A dedicated server takes the data plugins (`TilemapPlugin2D`, `TilemapPlugin3D`) alone, with
  `tilemap2d` or `tilemap3d`. They hold no GPU object: what `tilemap3d` links for the tile meshes,
  `acacia-mesh` and the `acacia-rhi` under it, is data and contract types only.
- Holds no C ABI (`acacia-tilemap2d-ffi`, `acacia-tilemap3d-ffi`), no importer (`acacia-tilemap2d-import`,
  `acacia-tilemap3d-import`) and no editor code (`acacia-tilemap2d-editor`, `acacia-tilemap3d-editor`).

## Layout

| Module | Responsibility |
|---|---|
| `grid` | The one cell math of every layout, 2D layers and the 3D horizontal plane: `TilemapStaggerAxis`, `TilemapStaggerIndex`, the isometric maps (`iso_grid_to_local`), cell centres, the cell holding a point, neighbours, outlines and edges |
| `tilemap`, `tile_data` | `Tilemap2D` and `TilemapProjection`; `TileCell2D`, the `TileData2D` asset and `TileData2DLoader`; cell tints, the tint palette, the layer color and `TilemapTintError` (`src/tilemap/tint.rs`); revision-stamped dirty marks for collision chunks and render rows (`src/tilemap/dirty_marks.rs`), the collision chunk (`src/tilemap/collision_dirty.rs`) |
| `tileset`, `loader` | `Tileset2D`, `TileDef2D`, `TileCollision2D`, `TileNavigation2D`, `TileNavigationShape2D` and their `Stored*` forms; `Tileset2DLoader` |
| `tilemap_animation`, `tilemap_animation_loader`, `tilemap_animation_serde` | `TilemapAnimationClip` (frames of `TileData2D` assets), `TilemapAnimator` and its tick, `TilemapAnimationClipLoader`, the animator's node descriptor |
| `tilemap_serde`, `hydration`, `hydration_shared`, `plugin` | The `Tilemap2D` node descriptor; `hydrate_tilemap_2d_tiles_system` over the 2D and 3D shared helper; `TilemapPlugin2D` |
| `visible_range`, `camera_viewport`, `frame_prep`, `sort` | `visible_tile_range`; `prepare_tilemap` and `prepare_tilemap_frame_system` into `TilemapPreparedFrame`, tile animation lookup tables (`src/frame_prep/animation.rs`); `encode_tilemap_sort_key` |
| `pipeline`, `render_resources`, `atlas_upload`, `gpu_frame`, `render_contributor`, `render_plugin` | Pipelines and bind group layouts, `TilemapRenderResources`, tileset atlas upload, `TilemapGpuPreparedFrame` and each tilemap's resident cell grid (`src/gpu_frame/cell_grid.rs`) and tint table (`src/gpu_frame/tint_table.rs`), `TILEMAP_DRAW_CONTRIBUTOR`, `TilemapRenderPlugin2D` |
| `collision`, `tile_merge`, `tile_geometry`, `navigation` | 2D colliders (`generate_tilemap_2d_colliders_system`), the greedy solid merge, shared tile outlines, `tilemap_navigation_sources_system` |
| `tilemap3d` | `Tilemap3D`, `TilemapCellLayout`, `TileCell3D`, `Chunk3D`, `TileData3D`, `CellOrientation`, `Tileset3D`, loaders, raycast (hexagonal prisms in `raycast/hexagonal.rs`), hydration, `TilemapPlugin3D`; `render` (`TilemapRenderPlugin3D`), `collision` (chunk trimeshes), `navigation` |
| `src/shaders/` | `tilemap.wgsl`; `build.rs` minifies it and the shared `shaders/common` modules into `OUT_DIR` |
| `src/script.rs`, `src/engine.rs` | `script::tilemap`/`tilemap2d`/`tilemap3d` re-exports; `engine::tilemap2d`/`tilemap3d` internal accessors, byte codecs, coordinate/raycast and check/apply hooks |

## Key types

- `Tilemap2D`: one layer (`Tileset2D` and `TileData2D` handles, cell bounds, row-major `TileCell2D`s,
  sort layer and order, `TilemapProjection` with stagger axis, index and hex side, tint palette,
  layer `color`, `revision`). With `render` it marks touched rows in a `DirtyHistory`.
- `TileCell2D`: packed `u64` (tile id, occupied, three flip bits, 8-bit tint index).
  `TileCell3D` holds an orientation index instead of flips.
- `TilemapPreparedFrame`: visible layers as `CollectedTilemap` (entity,
  info uniform with visible range, lookup tables, sort key) plus
  `TilemapUploadKeys`; never reads cells.
- `TilemapGpuPreparedFrame`: per-entity slot holding the full cell grid in a storage
  buffer (8 bytes per cell) and the 256-entry tint table while the entity has `Tilemap2D`.
- `Tilemap3D`, `TileData3D`: 16x16x16 `Chunk3D`s where set, square or hexagonal prism cells
  (`TilemapCellLayout`); edits stamp touched chunks. `Tileset3D` gives mesh parts, collision, nav.

## Flow

1. `TilemapPlugin2D`: `tilemap_animator_tick_system` (`Update`) swaps frame
   `TileData2D` (`set_tile_data_frame`). `PreRender` runs
   `hydrate_tilemap_2d_tiles_system`, then `generate_tilemap_2d_colliders_system`
   (`physics-2d`) and `tilemap_navigation_sources_system` (`navigation-2d`).
2. `TilemapRenderPlugin2D`, `PreRender`: build `TilemapRenderResources`,
   upload atlases into `SpriteAtlasTextures`, cull layers with
   `visible_tile_range`, sort, sync dirty rows to resident grids.
   `TILEMAP_DRAW_CONTRIBUTOR` repeats per camera job; render2d's painter
   pass draws 6 vertices per visible cell, reading the resident grid.
3. `TilemapPlugin3D` registers `MeshLoader` with its own loaders: a `Tileset3D` loads its tiles'
   meshes in every role and their materials only with `render-3d`. It runs `HYDRATE_TILEMAP3D_SET`,
   then `GENERATE_TILEMAP3D_COLLIDERS_SET` (`physics-3d`) and `GENERATE_TILEMAP3D_NAVIGATION_SET`
   (`navigation-3d`, updating `NavMeshSource3D` per chunk and area once assets finish loading).
   `TilemapRenderPlugin3D` runs `BUILD_TILEMAP3D_BATCHES_SET` after `PropagateTransforms`, before
   `UploadStaticInstances`: `StaticInstanceBatch` per chunk/tile/part.

## Invariants and decisions

1. Tile draws join render2d's painter pass via `RenderDrawRegistry2D`; the crate installs no render
   feature. `encode_tilemap_sort_key` matches sprites (opaque, depth 0), so layer and order share one scale.
2. Pipeline group 0 is `SpriteRenderResources`'s layout object (bind groups match by layout identity);
   `TilemapRenderResources` rebuilds on layout or target format changes.
3. Hydration applies each tile-data asset once (`TilemapHydrationState`, `Tilemap3DHydrationState`),
   keeping edits until the handle changes.
4. 2D collision dirties per 64x64 chunk (`TILEMAP_COLLISION_CHUNK_SIZE`) and greedy-merges inside a
   chunk; staggered and hexagonal runs are not convex, so their colliders and navigation outlines
   stay one per tile and 3D hex prisms never merge. 3D batches, colliders and navigation sources
   rebuild only chunks whose revision changed; a 3D hex raycast walks prism faces without skipping empty chunks.
5. Colliders are opt-in (require `Rigidbody2D` or `Rigidbody3D`); a loading tileset or mesh keeps
   them. A clone leaves collider children and their state out (`skip_entity`, `skip`) and builds its own.
6. Tile animation rewrites only UV and geometry lookup tables, keyed by
   `animation_step` on `Time::total_secs`; cell grids and colliders skip it.
7. Resident grids write in full on first upload, changed bounds (all rows marked) or a different
   `DirtyHistory` (such as a replaced or cloned component), else only dirty row runs. Grids over the
   storage binding limit warn once and skip drawing. The shader draws orthogonal ranges row-major,
   isometric ones back-to-front (`gx + gy`, `gy`, `gx`), staggered and hexagonal ones row by row
   (a column-staggered row's unshifted columns first), empty cells as degenerate triangles.
8. Encodings are canonical: reserved `TileCell2D` bits (44-63) fail, `TileData3D` chunks are sorted
   without empty ones, and `src/tests/fixtures/cell_orientations.txt` pins the 24 orientations shared
   with managed `CellOrientation` tests.
9. Pipelines come from `ShaderLibrary` in `ShaderVariantCache`;
   `TILEMAP_SHADER_SRC` compiles only with `shader-authoring`. Missing
   cache, `SpriteRenderResources` or `GpuDevice` skips pipeline builds.
10. `acacia-runtime` and `-ffi` crates use default features off; `acacia-script-cs` reaches this
    crate only via `-ffi` (`tilemap_managed_server_features_are_data_only`). `authoring`,
    `tilemap3d-authoring` and `shader-authoring` are tooling features no game edge turns on
    (`edge-feature-purity`).
11. `TileData3D::box_fill` reserves the chunks and cells of a script's fill before it changes anything,
    failing with `TilemapBoundsError3D::Allocation` when refused; `Overflow` reports bounds past `i32`.
12. A cell's tint indexes the palette (at most 256 colors, white first, white past its end). The slot's
    tint table holds palette times layer `color` in linear light, rebuilt when either changes, and the
    shader multiplies the texel by it. A tint edit marks its render row, never a collision chunk.

## Dependencies

- `acacia-core`, `acacia-ecs`, `acacia-app`, `acacia-loader`, `acacia-node`, `acacia-api-desc`,
  `acacia-binary`; `acacia-render2d`, `acacia-animation-core` for 2D; `acacia-gpu`, `acacia-rhi`,
  `acacia-render`, `acacia-shader`, `acacia-image` to draw 2D; `acacia-mesh` for 3D, `acacia-render3d` to draw it;
  `acacia-physics2d`, `acacia-physics3d`, `acacia-navigation`, `acacia-navigation2d`,
  `acacia-navigation3d`; `thiserror`; `acacia-wgsl-minify`.
- Dependents: `acacia-runtime`, `acacia` (`tilemap2d`, `tilemap3d`),
  `acacia-editor-manifest`, `acacia-build`, tilemap satellite crates,
  `acacia-rendering-editor` and `acacia-editor-test-support`.

## Features

- `render` (default) draws 2D and implies `tilemap2d`; `render-3d` draws
  `tilemap3d`. `acacia-runtime` enables `render`/`render-3d` for packages,
  and only `tilemap2d` or `tilemap3d` for internal server packages.
- `physics-2d`, `physics-3d`, `navigation-2d`, `navigation-3d`: enabled
  weakly by physics and navigation packages (`physics-2d` off by default).
- `authoring` (editor manifest, `acacia-runtime` `editor-host`,
  `acacia-tilemap2d-import`), `tilemap3d-authoring` (`acacia-tilemap3d-editor`,
  `acacia-tilemap3d-import`), `shader-authoring` (`acacia-tilemap2d-shader-aot`).

## Testing

- `src/tests/` mirrors modules (`proptest`), on `ThreadCountingAllocator` so fill tests can refuse
  an allocation; `tests/integration/main.rs` gates `collision_invalidation`, `end_to_end`,
  `headless_asset_server`, `navigation`, `shader_parse` and `tilemap3d` by feature. Benches:
  `collision_regeneration` (`physics-2d`, `tilemap-collision`) and `frame_prep` (`render`,
  `tilemap-frame-prep`) in `benchmarks.toml`.
- Steps: `breadth.acacia-tilemap` (`navigation-2d`), `breadth.acacia-tilemap.authoring` (`physics-2d` with authoring, no presentation), `tilemap.*` in
  `.config/just/verify/tilemap.just` (selects by module path and
  `isometric_cell_from_local_picks_the_containing_diamond` by full name), `gpu.tilemap-frame-upload`
  (`shader-authoring`, `gpu_frame`/`atlas_upload`),
  `formal.reachability.tilemap-collision-regeneration`, and
  `formal.reachability.benchmark-workloads`.
- `gpu.render-integration` runs the `render2d_frame::tilemap_cells` pixel tests, every projection and stagger.

## Entry points

- `TilemapPlugin2D`, `TilemapRenderPlugin2D`, `tilemap3d::{TilemapPlugin3D,TilemapRenderPlugin3D}` (`acacia-runtime`, editor manifest).
- `register_tilemap_{2d,animator}_descriptor`, `tilemap3d::register_tilemap_3d_descriptor`; `TILEMAP*_SHADER_VARIANTS`.
- `script`: `script::tilemap` (the stagger enums both share), `script::tilemap2d` and `script::tilemap3d`
  hold the script types and typed error enums; tileset definitions (`TileDef3D` and its parts) are
  authoring data and stay out. `engine` holds internal helpers, byte codecs, `new_tileset_3d`,
  check/apply hooks and the 2D cell coordinates and outlines editor picking and `-ffi` use.
