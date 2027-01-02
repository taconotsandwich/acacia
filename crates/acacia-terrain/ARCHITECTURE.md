# acacia-terrain

The 3D heightmap terrain domain: `Terrain3D`, streamed tiles, clipmap
rendering, heightfield colliders, surface sampling and raycasts, and brush
authoring tools.

Package: `acacia-terrain3d`. Zone: runtime.

## Responsibilities

- Owns the 3D terrain components, the `TerrainData` and `TerrainTileData`
  assets and the tile codec, tile streaming, sampling, colliders, GPU storage,
  render features and authoring tools.
- `terrain3d` links no GPU or render crate, so a dedicated server takes the CPU
  core alone; `render-3d` adds drawing.
- Holds no C ABI, importer or 2D spline terrain code: those live in
  `acacia-terrain3d-ffi`, `acacia-terrain3d-import` and `acacia-terrain2d`.

## Layout

| Module | Responsibility |
|---|---|
| `components`, `data`, `layer`, `hole_mask`, `heightmap` | `Terrain3D`, `TerrainTile`, `TerrainStreamingSource`, `StreamingConfig`, `TileState`, `TexelRect`; the `TerrainData` and `TerrainTileData` assets; `TerrainLayer`; `HoleMask`; `write_heights_region` |
| `tile_loader` | `loader::TerrainTileDataLoader`, the typed-payload codec in `payload`, the heightmap mip chain in `mips` and the derived data and border-aware baked normal map in `derived` (`rebuild_derived_tile_data`, `rebuild_derived_tile_data_with_neighbors`, `NeighborHeightmaps`) |
| `streaming` | Tile spawning, `evaluate_tile_transition`, `terrain_streaming_system_with_sources`, the memory budget, `despawn_orphaned_terrain_tiles_system`, `TerrainGpuReleaseQueue` |
| `query`, `blend`, `clipmap` | Height, normal, splat and hole sampling and `raycast_terrain`; `TerrainSurface`, one terrain's surface over its tile children; `height_blend`; clipmap ring math (`compute_clipmap_state`) |
| `physics`, `node_descriptor`, `plugin` | `TerrainCollider` and `sync_terrain_colliders_system` (`physics-3d`); node-file descriptors of `Terrain3D` and `TerrainStreamingSource`; `TerrainPlugin3D` |
| `data_loader`, `stored` | `TerrainDataLoader` for baked `acacia.terrain.terraindata` `AVAL` payloads, and its `Stored*` types (`terrain3d`); `[physics.collision_filter]` sets the tile colliders' `CollisionFilter` |
| `authoring` | `TerrainBrush`, the `TerrainTool` sculpt tools, `PaintTool`, `HoleTool`, `NoiseTool`, `StampTool`, `crop_heightmap`, `BrushGizmo` |
| `gpu_storage`, `upload`, `upload_system`, `layer_upload`, `render`, `forward`, `pipeline`, `render_resources`, `grid_mesh`, `view_buffer`, `debug`, `render_plugin` | `TerrainGpuStorage` (texture arrays and slot map per terrain), tile and layer uploads; forward, G-buffer, shadow (using `acacia_light3d::engine::shadow_depth_bias_state` with a bounded bias-keyed pipeline cache) and debug LOD features and pipelines, `ClipmapGridMesh`, per-view uniforms, `TerrainRenderSettings`, `TerrainRenderPlugin3D` |
| `src/shaders/` | `terrain/*.wgsl`; `build.rs` minifies them and the shared `shaders/` modules they include into `OUT_DIR` |
| `src/script.rs`, `src/engine.rs`, `tile_content`, `src/script_world.rs` | `script` re-exports; `engine::terrain3d` the loaded asset of a terrain (`TerrainDataHandle`), validated check/apply hooks, asset accessors and script tile writes (`check_tile_content`, `fill_script_tile`, `replace_tile_content`, `release_script_tile`); `TerrainTileContent`, `TerrainTileError`; `Terrain3DError`, what a `Terrain3D` setter refuses; `TerrainHit`; `ScriptCtx` twins (`native-scripts`) |

## Key types

- `Terrain3D`: the root component. It names a `TerrainData` handle and caches
  grid and tile size from the loaded asset. Tiles are `TerrainTile` children,
  one per grid cell, which a clone leaves out (`clone = skip_entity`) for the
  copy to stream.
- `TerrainData` and `TerrainTileData`: the header (grid, tile size, height
  range, up to `MAX_LAYERS` layers, authored tile `AssetId` map) and one tile's
  payload (heightmap and mips, splatmaps, `HoleMask`, normal map).
- `TileState`: `Unloaded`, `Loading`, `Loaded`, `Active`; the legal edges are
  in `TileState::can_transition_to`.

## Flow

1. `TerrainPlugin3D`, `EarlyUpdate`: `despawn_orphaned_terrain_tiles_system`;
   streaming around every active `TerrainStreamingSource` syncs cached grid
   and tile size from `TerrainData`, spawns the tile children, loads tiles in
   range by `AssetId` (capped by `max_concurrent_loads`), unloads past the
   hysteresis band and enforces `memory_budget_mb`; then
   `sync_terrain_colliders_system` (`physics-3d`). Streaming skips a terrain
   while all a pass reads, listed in `src/streaming/settled.rs`, stands.
2. `TerrainRenderPlugin3D`, `PreRender`: drain the release queue, allocate
   `TerrainGpuStorage`, upload active tiles (whole, on `Arc::ptr_eq` reload, or
   the `dirty_region` an edit left) and layer textures resolved through
   `AssetServer::canonical_handle` with `Arc::ptr_eq` reload detection, build
   grid meshes. The features draw the clipmap rings around the camera from the
   texture arrays.
3. `sync_terrain_colliders_system` retains the built `Arc<TerrainTileData>` and
   `Arc<TerrainData>` inputs per collider so tile and `TerrainData` reloads
   rebuild colliders without `render-3d`. An authoring edit swaps an edited
   `TerrainTileData` copy into its handle and marks `dirty_region`, which the
   upload clears, latching `pending_collider_rebuild`.

## Invariants and decisions

1. Sizes are capped so a hostile asset cannot drive a huge allocation:
   `MAX_RESOLUTION`, `MAX_GRID_AXIS`, `MAX_CLIPMAP_LEVELS`, and
   `MIN_BASE_RESOLUTION` through `MAX_BASE_RESOLUTION`. Heightmaps are
   `2^n + 1` texels wide (`is_power_of_two_plus_one_resolution`), so
   neighbouring tiles share edges.
2. Every tile state change passes `TileState::can_transition_to`. Absent cells
   stay `Unloaded`; failed handles stay latched without consuming a load slot
   so reimport retries them in place. Streaming and `TerrainData` reloads leave
   script-created tiles (`TerrainTile::scripted`) alone, logging one warning if
   a reloaded asset lists a cell a script already filled.
3. Streaming never touches GPU types: eviction queues the slot on
   `TerrainGpuReleaseQueue`, which `TerrainPlugin3D` installs only with
   `render-3d`, so a server's eviction records nothing.
4. An encoded tile carries its complete mip chain and normal map, and decoding
   validates every resolution and payload length.
5. `height_blend` is the CPU twin of `height_blend` in
   `src/shaders/terrain/terrain_fragment.wgsl`; change both. Holes discard in
   the shaders; the collider writes `HOLE_SENTINEL_HEIGHT` there. Each
   terrain passes its entity's `RenderLayers` mask in `TerrainFrameUniform`
   to forward shading and packs it inline into G-buffer `albedo.zw` under
   `SHADING_MODEL_INLINE_LAYERS` so deferred direct lighting filters it
   without an `InstanceTable` row.
6. Pipelines come from the baked `ShaderLibrary`; WGSL sources compile in only
   with `shader-authoring`. Without an `AcaciaRenderer` the 3D render plugin
   warns and registers no feature.
7. `authoring` and `shader-authoring` are tooling features no game edge turns
   on (`edge-feature-purity`). `terrain3d` selects only `dimension-3d`
   (`dependency_contract`).
8. Each loaded entry of `TerrainGpuStorage`'s tile slot map packs
   `(uploaded_mip << 24) | slot`, with `SLOT_MAP_UNLOADED` (`u32::MAX`) for
   absent tiles. G-buffer, forward, shadow and debug shaders share
   `lookup_tile_slot` and `sample_height_multitile` in `terrain_common.wgsl`
   so every pass reads each tile's own slot and resident heightmap mip.

## Dependencies

- `acacia-binary` always; `acacia-core`, `acacia-ecs`, `acacia-app`,
  `acacia-loader`, `acacia-node`, `acacia-api-desc`, `acacia-curve`,
  `acacia-image` for the CPU core; `acacia-gpu`, `acacia-rhi`, `acacia-render`,
  `acacia-render3d`, `acacia-material`, `acacia-light3d`, `acacia-gizmos`,
  `acacia-shader` to draw; `acacia-physics3d` for colliders;
  `acacia-script-host` for script twins; `acacia-wgsl-minify` in `build.rs`.
- Dependents: `acacia-runtime` and `acacia` (as `acacia-terrain-runtime`,
  re-exported as `terrain3d`), `acacia-editor-manifest`, `acacia-build`,
  `acacia-import`, `acacia-terrain3d-ffi`, `acacia-terrain3d-import`,
  `acacia-terrain3d-shader-aot` and `acacia-render-integration`.

## Features

- No default. `terrain3d`: the CPU core; `render-3d`: GPU drawing.
  `acacia-runtime` turns on `render-3d` for `acacia-terrain3d` and only
  `terrain3d` for `internal-server-terrain3d`.
- `physics-3d`: collider sync, weakly on with `acacia-physics3d`.
- `authoring`: brush tools and the tile encoder, for the editor manifest,
  `acacia-terrain3d-editor`, `acacia-terrain3d-import` and `acacia-runtime`'s
  `editor-host`.
- `shader-authoring`: WGSL sources and variant sets, for `-shader-aot`.
  `native-scripts`: `ScriptCtx` twins, on through the facade's `script`.

## Testing

- `src/tests/` mirrors the modules, with `src/tests/gpu/mod.rs` exercising GPU
  storage, tile/layer uploads and the shadow view on a live device. Tile codec
  snapshots cover the typed-payload envelope and encoded terrain data.
  `tests/integration/main.rs` gates a module per feature set; `benches/` holds
  `terrain_hot_paths.rs` (`terrain-hot-paths`) and `terrain_frame.rs` (`terrain-frame`).
- Steps: `breadth.acacia-terrain.runtime`, `.authoring`, `.physics`,
  `.physics-render`, `.shader`, `gpu.terrain-render3d`,
  `isolation.terrain-{featureless,runtime}-build`, and
  `formal.reachability.{terrain-hot-paths,benchmark-workloads}`.

## Entry points

- `TerrainPlugin3D`, `TerrainRenderPlugin3D` (`acacia-runtime`, editor
  manifest); `register_terrain_descriptor` (`acacia-import`);
  `TERRAIN_SHADER_VARIANTS` (`acacia-terrain3d-shader-aot`).
- `script`: the 3D heightmap terrain node, data assets, `StreamingConfig`,
  `TerrainStreamingSource`, `TerrainTileContent` and `TerrainTileError`,
  re-exported as `acacia::terrain3d`. With `native-scripts`, `Terrain3D::of`,
  the samples, `is_hole`, `raycast` and the tile writes take the context and
  the node first, read the world only by name through `ScriptCtx`, and run
  `TerrainSurface` and the `engine::terrain3d` tile functions the C ABI runs.
