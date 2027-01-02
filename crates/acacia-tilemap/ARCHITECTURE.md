# acacia-tilemap

The 2D tilemap domain: the `Tilemap2D` layer drawn from a `Tileset2D` atlas in
render2d's painter pass, with optional greedy-merged physics colliders, 2D
shadow occluders and 2D navigation sources from tiles.

Package: `acacia-tilemap`. Zone: runtime.

## Responsibilities

- Owns `Tilemap2D`, `TileData2D`, `Tileset2D`, `TilemapAnimationClip`,
  `TilemapAnimator`, their loaders and node descriptors, hydration, the 2D
  atlas draw and GPU cell grids, colliders, shadow occluders, navigation and
  the node instances of scene tiles.
- A dedicated server takes `TilemapPlugin2D` alone with `tilemap2d` (holding no
  GPU object).
- Holds no C ABI (`acacia-tilemap2d-ffi`), no importer
  (`acacia-tilemap2d-import`) and no editor code (`acacia-tilemap2d-editor`).

## Layout

| Module | Responsibility |
|---|---|
| `tilemap`, `tile_data` | `Tilemap2D` and `TilemapProjection`; `TileCell2D`, `TileData2D`, `TilemapBoundsError2D` and `TileData2DLoader`; cell tints, tint palette, layer color and `TilemapTintError` (`src/tilemap/tint.rs`); revision-stamped dirty marks (`src/tilemap/dirty_marks.rs`) and collision chunks (`src/tilemap/collision_dirty.rs`) |
| `tileset`, `loader`, `auto_tile` | `Tileset2D` (`auto_tile_sets`), `TileDef2D` (`auto_tile`, `scene`, `draw`), collision/navigation types, `TileOccluder2D` and `Stored*` forms; `Tileset2DLoader`; 2D flip-group peering transforms and `solve_auto_tiles_2d` / `apply_auto_tiles_2d` / `erase_auto_tiles_2d` |
| `tilemap_animation`, `tilemap_animation_loader`, `tilemap_animation_serde` | `TilemapAnimationClip` (frames of `TileData2D` assets), `TilemapAnimator` and its tick, `TilemapAnimationClipLoader`, the animator's node descriptor |
| `tilemap_serde`, `hydration`, `plugin` | The `Tilemap2D` node descriptor; `hydrate_tilemap_2d_tiles_system` over `acacia-tilemap-core`; `TilemapPlugin2D` |
| `visible_range`, `camera_viewport`, `frame_prep`, `sort` | `visible_tile_range`; `prepare_tilemap`, `prepare_tilemap_frame_system` into `TilemapPreparedFrame`, tile animation tables (`src/frame_prep/animation.rs`), depth-sorted draw slices (`src/frame_prep/slices.rs`); `encode_tilemap_sort_key` and `encode_tilemap_sort_key_with_depth` |
| `pipeline`, `render_resources`, `atlas_upload`, `gpu_frame`, `render_contributor`, `render_plugin` | Pipelines and bind group layouts (group 3 companion normal map under `LIT_TARGET`), `TilemapRenderResources` (nearest/linear samplers and neutral normal fallback), atlas and linear normal-map upload, `TilemapGpuPreparedFrame` with resident cell grid (`src/gpu_frame/cell_grid.rs`) and tint table (`src/gpu_frame/tint_table.rs`), `TILEMAP_DRAW_CONTRIBUTOR`, `TilemapRenderPlugin2D` |
| `scene_tiles` | `sync_tilemap_2d_scene_tiles_system`, `TilemapSceneTileChild2D`, `TilemapSceneTileState2D` over `acacia-tilemap-core`'s `SceneTileInstances` |
| `collision`, `occluder`, `tile_merge`, `tile_geometry`, `navigation` | 2D colliders (`generate_tilemap_2d_colliders_system`), 2D shadow occluders (`generate_tilemap_2d_occluders_system`), greedy solid merge, shared tile outlines, `tilemap_navigation_sources_system` |
| `src/shaders/` | `tilemap.wgsl`; `build.rs` minifies it and the shared `shaders/common` modules into `OUT_DIR` |
| `src/script.rs`, `src/engine.rs` | Opt-in `Acacia.Engine.Tilemap2D` script surface; `engine::tilemap2d` the loaded assets of a tilemap (`Tilemap2DHandles`), internal accessors, byte codecs, cell outlines and validated check/apply hooks |

## Key types

- `Tilemap2D`: one layer (`Tileset2D` and `TileData2D` handles, cell bounds,
  row-major `TileCell2D`s, sort layer and order, `TilemapProjection` with
  stagger axis, index and hex side, tint palette, layer `color`, `revision`).
  With `render` it marks touched rows in a `DirtyHistory`.
- `TileCell2D`: packed `u64` (tile id, occupied, three flip bits, 8-bit tint
  index).
- `TilemapPreparedFrame`: visible layers as `CollectedTilemap` (entity, info
  uniform with visible range, lookup tables, atlas filter mode, optional
  normal texture, sort key and depth-sorted `TilemapDrawSlice`s) plus
  `TilemapUploadKeys`; unsorted layers never read cells.
- `TilemapGpuPreparedFrame`: per-entity slot holding the full cell grid in a
  storage buffer (8 bytes per cell) and the 256-entry tint table while the
  entity has `Tilemap2D`.

## Flow

1. `TilemapPlugin2D`: `tilemap_animator_tick_system` (`Update`) swaps frame
   `TileData2D` (`set_tile_data_frame`). `PreRender` runs
   `hydrate_tilemap_2d_tiles_system` (`HydrateTilemap2D`), then
   `sync_tilemap_2d_scene_tiles_system` (`SyncTilemap2DSceneTiles`),
   `generate_tilemap_2d_occluders_system` (`GenerateTilemap2DOccluders`,
   `lighting-2d`, before `PropagateTransforms`), `generate_tilemap_2d_colliders_system`
   (`physics-2d`) and `tilemap_navigation_sources_system` (`navigation-2d`).
2. `TilemapRenderPlugin2D`, `PreRender`: build `TilemapRenderResources`,
   upload atlases into `SpriteAtlasTextures` and companion normal maps into
   `SpriteNormalMapBindings` (linear), cull layers with
   `visible_tile_range`, slice `YSort`/`IsometricSort` layers into vertex
   ranges, sort, sync dirty rows to resident grids.
   `TILEMAP_DRAW_CONTRIBUTOR` repeats per camera job; render2d's painter pass
   draws 6 vertices per visible cell (per slice when sorted), sampling the
   atlas with its `FilterMode` sampler and companion normals in lit passes.

## Invariants and decisions

1. Tile draws join render2d's painter pass via `RenderDrawRegistry2D`; the crate
   installs no render feature. Unsorted layers encode at depth `0`; layers
   with `YSort` or `IsometricSort` slice contiguous shader bands (rows,
   half-rows, isometric diagonals, or cells under a non-vertical projection)
   reusing one uniform and bind-group set so sprites interleave in sort order.
2. Pipeline group 0 matches `SpriteRenderResources`'s layout identity;
   `TilemapRenderResources` rebuilds on layout or format changes. Lit passes
   add group 3 (`normal_bgl`, linear normal map or 1x1 fallback), flip normals,
   discard empty `(a=0,rgb=0)` texels, and write `TilemapInfo::sort_layer`,
   the layer of an enclosing `SortingGroup`, unblended to `@location(1).a`.
3. Hydration applies each tile-data asset once (`TilemapHydrationState`),
   keeping edits until the handle changes.
4. 2D collision and shadow occluders dirty per 64x64 chunk
   (`TILEMAP_COLLISION_CHUNK_SIZE`) and greedy-merge inside a chunk;
   staggered and hexagonal runs are not convex, so their colliders,
   occluders and navigation outlines stay one per tile. A tile edit replaces
   only colliders whose tiles changed (`TilemapColliderState`). An occluder
   chunk over a quarter of `MAX_SHADOW_EDGES_2D` warns once per rebuild.
5. Colliders are opt-in (require `Rigidbody2D`), while occluders emit for
   every active tilemap with tile occluders and despawn on removal or
   disable; a clone skips generated children and state and builds its own.
6. Tile animation rewrites only UV and geometry lookup tables, keyed by
   `animation_step` on `Time::elapsed_time`; cell grids and colliders skip it.
7. Resident grids write in full on first upload, changed bounds (all rows
   marked) or a different `DirtyHistory`, else only dirty row runs. Grids over
   the storage binding limit warn once and skip drawing. The shader draws
   orthogonal ranges row-major, isometric ones back-to-front (`gx + gy`, `gy`,
   `gx`), staggered and hexagonal ones row by row, empty cells as degenerate
   triangles.
8. Reserved `TileCell2D` bits (44-63) fail decoding.
9. Pipelines come from `ShaderLibrary` in `ShaderVariantCache`;
   `TILEMAP_SHADER_SRC` compiles only with `shader-authoring`. Missing cache,
   `SpriteRenderResources` or `GpuDevice` skips pipeline builds.
10. `acacia-runtime` and `acacia-tilemap2d-ffi` use default features off;
    `acacia-script-cs` reaches this crate only via `-ffi`
    (`tilemap_managed_server_features_are_data_only`). `authoring` and
    `shader-authoring` are tooling features no game edge turns on
    (`edge-feature-purity`).
11. A cell's tint indexes the palette (at most 256 colors, white first, white
    past its end). The slot's tint table holds palette times layer `color` in
    linear light, rebuilt when either changes, and the shader multiplies the
    texel by it. A tint edit marks its render row, never a collision chunk.
12. A tile with `scene` spawns that node asset once per cell, a child of the tilemap at the cell centre, turned by the cell's flips as tile shapes are; `Tilemap2D::instance_at` reads it. `set_tile` and bounds changes list the edited cells, so a sync visits only those and an unedited tilemap costs one check and no write. The instance stays while tile and flips stay, a destroyed one (despawn observer) is not spawned again until the tile changes, a layout or tileset change respawns all, and a scene still loading spawns when it arrives. Instances are left out of clones and saves (`skip_entity`).
13. A tile with `draw` off gets a zero geometry entry, so it draws nothing and does not animate; its collision, navigation and occluder stay.

## Dependencies

- `acacia-tilemap-core`, `acacia-core`, `acacia-ecs`, `acacia-app`, `acacia-loader`, `acacia-node`, `acacia-api-desc`, `acacia-binary`;
  `acacia-render2d`, `acacia-animation-core` (`tilemap2d`); `acacia-gpu`, `acacia-rhi`, `acacia-render`, `acacia-shader`, `acacia-image` (`render`);
  `acacia-physics2d`, `acacia-light2d`, `acacia-navigation`, `acacia-navigation2d`, `thiserror`, `acacia-wgsl-minify`.
- Dependents: `acacia-runtime`, `acacia`, `acacia-editor-manifest`, `acacia-build`, `acacia-import`, 2D tilemap satellite crates,
  `acacia-rendering-editor` and `acacia-editor-test-support`.

## Features

- `render` (default) draws 2D (`tilemap2d`); `acacia-runtime` enables `render`
  or `tilemap2d` (`internal-server-tilemap`). `physics-2d`, `navigation-2d`,
  `lighting-2d`: enabled weakly by their engine packages. `authoring` and
  `shader-authoring`: editor, import and shader AOT.

## Testing

- `src/tests/` mirrors modules (`proptest`), on `ThreadCountingAllocator`;
  `tests/integration/main.rs` gates `collision_invalidation`, `end_to_end`,
  `headless_asset_server`, `navigation` and `shader_parse` by feature. Benches:
  `collision_regeneration` (`physics-2d`, `tilemap-collision`) and `frame_prep`
  (`render`, `tilemap-frame-prep`) in `benchmarks.toml`, square cells beside
  hexagonal ones.
- Steps: `breadth.acacia-tilemap` (`navigation-2d`),
  `breadth.acacia-tilemap.authoring` (`physics-2d,authoring`), `tilemap.*` in
  `.config/just/verify/tilemap.just` (`isometric_cell_from_local_picks_the_containing_diamond`
  by full name), `gpu.tilemap-frame-upload`, `gpu.render-integration`,
  `formal.reachability.tilemap-collision-regeneration`, and
  `formal.reachability.benchmark-workloads`.

## Entry points

- `TilemapPlugin2D`, `TilemapRenderPlugin2D` (`acacia-runtime`, editor manifest); `register_tilemap_{2d,animator}_descriptor`; `TILEMAP*_SHADER_VARIANTS`.
- `script`: `Acacia.Engine.Tilemap2D` script types (`acacia::tilemap2d`);
  `engine::tilemap2d`: internal helpers, codecs, check/apply hooks and outlines.
