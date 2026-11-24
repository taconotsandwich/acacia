# acacia-tilemap

The tilemap domain: the 2D `Tilemap2D` layer drawn from a `Tileset` atlas in
render2d's painter pass, and the sparse, chunked 3D `Tilemap3D` grid of
mesh tiles drawn as render3d static instance batches. Both halves can
generate colliders and navigation sources from their tiles.

Package: `acacia-tilemap`, `acacia-tilemap3d`. Zone: runtime.

## Responsibilities

- Owns the tilemap components and assets, hydration, the 2D draw, the 3D
  chunk batches, and colliders and navigation sources from tiles.
- The data plugins (`TilemapPlugin`, `TilemapPlugin3D`) hold no GPU type,
  so a dedicated server takes `tilemap2d` or `tilemap3d` alone.
- Holds no C ABI (`acacia-tilemap-ffi`, `acacia-tilemap3d-ffi`), no
  importer (`acacia-tilemap-import`, `acacia-tilemap3d-import`) and no
  editor code (`acacia-tilemap2d-editor`, `acacia-tilemap-editor`).

## Layout

| Module | Responsibility |
|---|---|
| `tilemap`, `tile_data` | `Tilemap2D`, `Projection` and the isometric maps (`iso_grid_to_local`); `TileCell`, the `TileData` asset and `TileDataLoader`; per-chunk collision dirtiness (`src/tilemap/collision_dirty.rs`) |
| `tileset`, `loader` | `Tileset`, `TileDef`, `TileCollision`, `TileNavigation` and their `Stored*` forms; `TilesetLoader` |
| `tilemap_animation`, `tilemap_animation_loader`, `tilemap_animation_serde` | `AnimationClip` (frames of `TileData` assets), `TilemapAnimator` and its tick, `AnimationClipLoader`, the animator's node descriptor |
| `tilemap_serde`, `hydration`, `hydration_shared`, `plugin` | The `Tilemap2D` node descriptor; `hydrate_tilemap_tiles_system` over the 2D and 3D shared helper; `TilemapPlugin` |
| `visible_range`, `camera_viewport`, `frame_prep`, `sort` | `visible_tile_range`; `prepare_tilemap` and `prepare_tilemap_frame_system` into `TilemapPreparedFrame`, tile animation lookup tables (`src/frame_prep/animation.rs`); `encode_tilemap_sort_key` |
| `pipeline`, `render_resources`, `atlas_upload`, `gpu_frame`, `render_contributor`, `render_plugin` | Pipelines and bind group layouts, `TilemapRenderResources`, tileset atlas upload, `TilemapGpuPreparedFrame`, `TILEMAP_DRAW_CONTRIBUTOR`, `TilemapRenderPlugin` |
| `collision`, `tile_merge`, `tile_geometry`, `navigation` | 2D colliders (`generate_tilemap_colliders_system`), the greedy solid merge, shared tile outlines, `tilemap_navigation_sources_system` |
| `tilemap3d` | `Tilemap3D`, `TileCell3D`, `Chunk3D`, `TileData3D`, `CellOrientation`, `Tileset3D`, loaders, raycast, hydration, `TilemapPlugin3D`; `render` (`TilemapRenderPlugin3D`), `collision` (chunk trimeshes), `navigation` |
| `src/shaders/` | `tilemap.wgsl`; `build.rs` minifies it and the shared `shaders/common` modules into `OUT_DIR` |

## Key types

- `Tilemap2D`: one layer: `Tileset` and `TileData` handles, cell bounds,
  dense row-major `TileCell`s, sort layer and order, a `Projection`, and a
  `revision` every edit bumps.
- `TileCell`: a packed `u64`, tile id in the low 32 bits, then occupied and
  three flip bits. `TileCell3D` holds an orientation index instead of flips.
- `TilemapPreparedFrame`: each visible layer's `CollectedTilemap` (info
  uniform, packed cells, lookup tables, sort key) with `TilemapUploadKeys`,
  so `TilemapGpuPreparedFrame` re-uploads only what changed.
- `Tilemap3D` and `TileData3D`: cells in 16x16x16 `Chunk3D`s, only where
  set; an edit stamps the chunks it touched with the data's revision.
  `Tileset3D` gives each tile mesh parts, collision and a navigation source.

## Flow

1. `TilemapPlugin`: `tilemap_animator_tick_system` (`Update`) swaps an
   animated layer's `TileData` (`Tilemap2D::set_tile_data_frame`). In
   `PreRender`, `hydrate_tilemap_tiles_system` copies loaded cells in, then
   `generate_tilemap_colliders_system` (`physics-2d`) and
   `tilemap_navigation_sources_system` (`navigation-2d`) follow revisions.
2. `TilemapRenderPlugin`, `PreRender`: build `TilemapRenderResources`,
   upload atlases into render2d's `SpriteAtlasTextures`, cull each layer
   with `visible_tile_range`, pack, sort and upload. The contributor's
   prepare hook repeats this per camera job; render2d's painter pass sorts
   the draws with sprites, six vertices per visible cell.
3. `TilemapPlugin3D`: `HYDRATE_TILEMAP3D_SET`, then
   `GENERATE_TILEMAP3D_COLLIDERS_SET` (`physics-3d`).
   `TilemapRenderPlugin3D` runs `BUILD_TILEMAP3D_BATCHES_SET` after
   `PropagateTransforms`, before `PrepareStaticInstanceLayout`: one
   `StaticInstanceBatch` per chunk, tile and part.

## Invariants and decisions

1. Tile draws join render2d's one painter pass through
   `RenderDrawRegistry2D`; the crate installs no render feature.
   `encode_tilemap_sort_key` is the sprite encoding, opaque at depth 0, so
   layer and order mean the same for sprites and tiles.
2. Pipeline group 0 is the sprite renderer's own layout object from
   `SpriteRenderResources`, since a bind group is valid only for its
   layout; `TilemapRenderResources` rebuilds when it or the format changes.
3. Hydration applies each tile-data asset once and records it
   (`TilemapHydrationState`, `Tilemap3DHydrationState`), so runtime edits
   stay until the handle names another asset.
4. 2D collision is dirtied per 64x64 chunk (`TILEMAP_COLLISION_CHUNK_SIZE`)
   and the greedy merge stays inside a chunk, so an edit never changes
   another chunk's geometry. 3D batches and colliders rebuild only chunks
   whose revision changed.
5. Colliders are opt-in: only a tilemap entity with a `Rigidbody2D` or
   `Rigidbody3D` gets them. A tileset or mesh still loading keeps the
   colliders already there.
6. Tile animation rewrites only the UV and geometry lookup tables, keyed by
   `animation_step` on one clock (`Time::total_secs`); cell packing and
   colliders never see it.
7. Encodings are canonical: reserved `TileCell` bits are rejected, and
   `TileData3D` chunks are sorted with empty ones left out.
   `src/tests/fixtures/cell_orientations.txt` pins the 24 orientations; the
   managed `CellOrientation` tests read the same file.
8. Pipelines come from the baked `ShaderLibrary` in `ShaderVariantCache`;
   `TILEMAP_SHADER_SRC` compiles in only with `shader-authoring`. Without
   that cache, `SpriteRenderResources` or a `GpuDevice`, no pipeline builds.
9. `acacia-runtime` and the `-ffi` crates take this crate with default
   features off, and `acacia-script-cs` reaches it only through the `-ffi`
   crates (`tilemap_managed_server_features_are_data_only`). `authoring`,
   `tilemap3d-authoring` and `shader-authoring` are tooling features no
   game edge turns on (`edge-feature-purity`).

## Dependencies

- `acacia-core`, `acacia-ecs`, `acacia-app`, `acacia-loader`, `acacia-node`,
  `acacia-api-desc`, `acacia-binary`; `acacia-render2d`, `acacia-animation2d`
  for 2D; `acacia-gpu`, `acacia-rhi`, `acacia-render`, `acacia-shader`,
  `acacia-image` to draw 2D; `acacia-render3d`, `acacia-mesh` for 3D;
  `acacia-physics2d`, `acacia-physics3d`, `acacia-navigation`,
  `acacia-navigation2d`, `acacia-navigation3d`; `acacia-wgsl-minify`.
- Dependents: `acacia-runtime`, `acacia` (as `tilemap2d`, `tilemap3d`),
  `acacia-editor-manifest`, `acacia-build`, the tilemap satellite crates,
  `acacia-rendering-editor`, `acacia-editor-test-support`,
  `acacia-acceptance`.

## Features

- `render` (default) draws 2D and implies `tilemap2d`, the 2D data half;
  `render-3d` draws `tilemap3d`, the 3D half. `acacia-runtime` turns on
  `render` and `render-3d` for the packages, and only `tilemap2d` or
  `tilemap3d` for `internal-server-tilemap` and `internal-server-tilemap3d`.
- `physics-2d`, `physics-3d`, `navigation-2d`, `navigation-3d`: turned on
  weakly by the physics and navigation packages. `physics-2d` is off by
  default so 2D rendering alone does not link 2D physics.
- `authoring`: the serializers, for the editor manifest,
  `acacia-runtime`'s `editor-host` and `acacia-tilemap-import`.
  `tilemap3d-authoring`: the 3D ones alone, for `acacia-tilemap-editor` and
  `acacia-tilemap3d-import`. `shader-authoring`: the WGSL source and
  variant sets, for `acacia-tilemap-shader-aot`.

## Testing

- `src/tests/` mirrors the modules, with `proptest`.
  `tests/integration/main.rs` gates a module per feature set.
  `benches/collision_regeneration.rs` is `tilemap-collision` and
  `benches/frame_prep.rs` (`render`, a panning camera over indie, AA and
  AAA maps) is `tilemap-frame-prep` in `benchmarks.toml`.
- Steps: `breadth.acacia-tilemap` (`navigation-2d`); the `tilemap.*` steps
  in `.config/just/verify/tilemap.just` select this crate's tests by module
  path (`isometric_cell_from_local_picks_the_containing_diamond` by full
  name), so a rename breaks its step; `gpu.tilemap-frame-upload`
  (`shader-authoring`, the `gpu_frame` and `atlas_upload` modules' tests
  on an adapter), `formal.reachability.tilemap-collision-regeneration`.

## Entry points

- `TilemapPlugin`, `TilemapRenderPlugin`, `tilemap3d::TilemapPlugin3D` and
  `tilemap3d::TilemapRenderPlugin3D`, added by `acacia-runtime`, the editor
  manifest and the World Views.
- `register_tilemap_descriptor`, `register_tilemap_animator_descriptor` and
  `tilemap3d::register_tilemap3d_descriptor`, called by `acacia-build`.
- `TILEMAP_SHADER_VARIANTS`, `TILEMAP_DISPLAY_SHADER_VARIANTS` and
  `TILEMAP_LIT_SHADER_VARIANTS` for `acacia-tilemap-shader-aot`.
