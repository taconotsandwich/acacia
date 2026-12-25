# acacia-terrain

The terrain domain: the 3D heightmap terrain (`Terrain3D`, streamed tiles, clipmap
rendering, colliders, sampling, brushes) and the 2D spline terrain (`Terrain2D`, a
shape mesh drawn from a `ShapeProfile`). The two halves share the crate and nothing else.

Package: `acacia-terrain2d`, `acacia-terrain3d`. Zone: runtime.

## Responsibilities

- Owns the terrain components, the `TerrainData` and `TerrainTileData` assets and
  the tile codec, tile streaming, sampling, colliders, the GPU storage and
  render features, the authoring tools, and the whole 2D shape terrain.
- `terrain3d` links no GPU or render crate, so a dedicated server takes
  the CPU core alone; `render-3d` and `render-2d` add the drawing.
- Holds no C ABI, importer or editor code: those are the terrain `-ffi`,
  `-import` and `-editor` crates.

## Layout

| Module | Responsibility |
|---|---|
| `components`, `data`, `layer`, `hole_mask`, `heightmap` | `Terrain3D`, `TerrainTile`, `TerrainStreamingSource`, `StreamingConfig`, `TileState`, `TexelRect`; the `TerrainData` and `TerrainTileData` assets; `TerrainLayer`; `HoleMask`; `write_heights_region` |
| `tile_loader` | `loader::TerrainTileDataLoader`, the typed-payload codec in `payload`, the heightmap mip chain in `mips` and the derived data and baked normal map in `derived` (`rebuild_derived_tile_data`) |
| `streaming` | Tile spawning, `evaluate_tile_transition`, `terrain_streaming_system_with_sources`, the memory budget, `despawn_orphaned_terrain_tiles_system`, `TerrainGpuReleaseQueue` |
| `query`, `blend`, `clipmap` | Height, normal, splat and hole sampling and `raycast_terrain`; `TerrainSurface`, one terrain's surface over its tile children; `height_blend`; clipmap ring math (`compute_clipmap_state`) |
| `physics`, `node_descriptor`, `plugin` | `TerrainCollider` and `sync_terrain_colliders_system` (`physics-3d`); node-file descriptors of `Terrain3D` and `TerrainStreamingSource`; `TerrainPlugin3D` |
| `loader`, `stored` | `TerrainDirectoryLoader` for `*.acaciadata/` directories holding `terrain.toml`, and its `Stored*` types (`source`); its `[physics.collision_filter]` table is the tile colliders' `CollisionFilter` |
| `authoring` | `TerrainBrush`, the `TerrainTool` sculpt tools, `PaintTool`, `HoleTool`, `NoiseTool`, `StampTool`, `UndoStack`, `BrushGizmo`, `persist_tile_edits_system` |
| `gpu_storage`, `upload`, `upload_system`, `layer_upload`, `render`, `forward`, `pipeline`, `render_resources`, `grid_mesh`, `view_buffer`, `debug`, `render_plugin` | `TerrainGpuStorage` (texture arrays and slot map per terrain), tile and layer uploads; forward, G-buffer, shadow and debug LOD features and pipelines, `ClipmapGridMesh`, per-view uniforms, `TerrainRenderSettings`, `TerrainRenderPlugin3D` |
| `terrain2d` | `Terrain2D`, `ShapePointStyle`, the private `outline` flattening, the `point_values` codec, `ShapeProfile` and `ShapeProfileLoader`, `ShapeMesh` (fill, edges, corners), `ShapeMeshCache`, the collider sync, `TerrainRenderPlugin2D`, `SHAPE_SHADER_VARIANTS` |
| `src/shaders/` | `terrain/*.wgsl` (3D) and `terrain2d.wgsl`; `build.rs` minifies them and the shared `shaders/` modules they include into `OUT_DIR` |
| `src/script.rs`, `src/engine.rs`, `tile_content`, `src/script_world.rs` | `script::terrain2d`/`terrain3d` re-exports; `engine::terrain2d`/`terrain3d` validated check/apply hooks, asset accessors and the script tile writes (`check_tile_content`, `fill_script_tile`, `replace_tile_content`, `release_script_tile`); `TerrainTileContent`, `TerrainTileError`; the `ScriptCtx` twins (`native-scripts`) |

## Key types

- `Terrain3D`: the root component. It names a `TerrainData` handle and
  caches its grid and tile size, so streaming and clipmap math run before
  the asset loads. Tiles are `TerrainTile` children, one per grid cell,
  which a clone leaves out (`clone = skip_entity`) for the copy to stream.
- `TerrainData` and `TerrainTileData`: the header (grid, tile size, height
  range, up to `MAX_LAYERS` layers, `tile_path_prefix`) and one tile's
  payload (heightmap and mips, splatmaps, `HoleMask`, normal map).
- `TileState`: `Unloaded`, `Loading`, `Loaded`, `Active`; the legal edges
  are in `TileState::can_transition_to`.
- `Terrain2D` and `ShapeProfile`: a `Spline2D` with a `ShapePointStyle` per
  point in a `SplineData`, and the asset holding the fill texture, edge
  sprites per angle range and corner sprites. `ShapeMeshCache` holds the mesh.

## Flow

1. `TerrainPlugin3D`, `EarlyUpdate`: `despawn_orphaned_terrain_tiles_system`;
   streaming around every active `TerrainStreamingSource` spawns the tile
   children, loads tiles in range through `TerrainData::tile_asset_key`
   (capped by `max_concurrent_loads`), unloads past the hysteresis band
   and enforces `memory_budget_mb`; then `persist_tile_edits_system`
   (`authoring`) and `sync_terrain_colliders_system` (`physics-3d`).
2. `TerrainRenderPlugin3D`, `PreRender`: drain the release queue, allocate
   `TerrainGpuStorage`, upload active tiles (whole, or the `dirty_region`
   an edit left) and layer textures, build grid meshes. The features draw
   the clipmap rings around the camera from the texture arrays.
3. An edit (`acacia-terrain3d-ffi` running the `authoring` tools) swaps an
   edited `TerrainTileData` copy into its handle and marks `dirty_region`; the
   upload clears it and latches `pending_collider_rebuild`, `pending_save`.
4. 2D, `PreRender`: `rebuild_terrain_2d_mesh_system` rebuilds a
   `ShapeMeshCache` once its profile and sprites have loaded and its inputs
   changed; `sync_terrain_2d_collider_system` (`physics-2d`) rewrites the
   collider from the outline. `TERRAIN2D_DRAW_CONTRIBUTOR` draws the shapes
   in the render2d pass with sprites.

## Invariants and decisions

1. Sizes are capped so a hostile asset cannot drive a huge allocation:
   `MAX_RESOLUTION`, `MAX_GRID_AXIS`, `MAX_CLIPMAP_LEVELS`, and
   `MIN_BASE_RESOLUTION` through `MAX_BASE_RESOLUTION`. Heightmaps are
   `2^n + 1` texels wide (`is_power_of_two_plus_one_resolution`), so
   neighbouring tiles share edges.
2. Every tile state change passes `TileState::can_transition_to`.
   Streaming leaves tiles a script created (`TerrainTile::scripted`) alone.
3. Streaming never touches GPU types: eviction queues the slot on
   `TerrainGpuReleaseQueue`, which `TerrainPlugin3D` installs only with
   `render-3d`, so a server's eviction records nothing.
4. An encoded tile carries its complete mip chain and normal map, and
   decoding validates every resolution and payload length.
5. `height_blend` is the CPU twin of `height_blend` in
   `src/shaders/terrain/terrain_fragment.wgsl`; change both. Holes discard
   in the shaders; the collider writes `HOLE_SENTINEL_HEIGHT` there.
6. Tile edits reach disk on a background thread, only with `auto_save` on and
   `TerrainData::tile_path_prefix` set. `auto_save` is off by default and
   crate-private: the node file (`AutoSave`) and `engine::terrain3d` set it.
7. Pipelines come from the baked `ShaderLibrary`; WGSL sources compile in
   only with `shader-authoring`. Without an `AcaciaRenderer` the 3D render
   plugin warns and registers no feature.
8. `ShapeMesh::build` is pure and emits texel coordinates, so a mesh
   builds before its textures are resident. The 2D collider sync never
   adds a collider: it rewrites the `Edge`, or for a closed shape the
   `Polygon`, the entity carries, and warns once otherwise.
   `Terrain2D` keeps one style per point; its closed outline winds counterclockwise.
9. `authoring` and `shader-authoring` are tooling features no game edge
   turns on (`edge-feature-purity`). `terrain2d` selects only
   `dimension-2d`, `terrain3d` only `dimension-3d`, and each gate forwards
   only its own dimension (`dependency_contract`).

## Dependencies

- `acacia-binary` always; `acacia-core`, `acacia-ecs`, `acacia-app`,
  `acacia-loader`, `acacia-node`, `acacia-api-desc`, `acacia-curve`,
  `acacia-spline`, `acacia-image` for the CPU halves; `acacia-render2d` for
  2D sprites; `acacia-gpu`, `acacia-rhi`, `acacia-render`,
  `acacia-render3d`, `acacia-material`, `acacia-light3d`, `acacia-gizmos`,
  `acacia-shader` to draw; `acacia-physics2d`, `acacia-physics3d` for
  colliders; `acacia-paths` for persistence; `acacia-script-host` for the
  script twins; `acacia-wgsl-minify` to build.
- Dependents: `acacia-runtime` and `acacia` (as `acacia-terrain-runtime`,
  re-exported as `terrain3d` and `terrain2d`), `acacia-editor-manifest`,
  `acacia-build`, `acacia-import`, the terrain satellite crates and
  `acacia-rendering-editor`.

## Features

- No default. `terrain3d`, `terrain2d`: the CPU halves; `render-3d`,
  `render-2d` add drawing. `acacia-runtime` turns on `render-3d` and
  `render-2d` for its terrain packages and only the CPU halves for
  `internal-server-terrain2d` and `internal-server-terrain3d`.
- `physics-2d`, `physics-3d`: collider sync, weakly on with physics.
- `authoring`: brush tools, persistence and the tile encoder, for the
  editor manifest, `acacia-terrain3d-import`, `acacia-terrain3d-ffi` and
  `acacia-runtime`'s `editor-host` and `internal-terrain-authoring`.
- `source`: `TerrainDirectoryLoader`, for the importers.
  `shader-authoring`: WGSL sources and variant sets, for `-shader-aot`.
  `native-scripts`: the `ScriptCtx` twins, on through the facade's `script`.

## Testing

- `src/tests/` mirrors the modules, with `src/tests/gpu/mod.rs` exercising GPU
  storage, tile/layer uploads and the shadow view on a live device. Tile
  codec snapshots cover the typed-payload envelope and encoded terrain data.
  `tests/integration/main.rs` gates a module per feature set. In `benches/`,
  `terrain-hot-paths` counts tile data and `terrain-frame` streaming frames.
- Steps: the `breadth.acacia-terrain.runtime`, `.terrain2d` and `.render-2d`
  variants; `.authoring`, `.physics`, `.physics-render`, `.shader` and
  `.source` pick integration modules by name, so renaming one breaks its
  step. Also `gpu.terrain-render3d`, `isolation.terrain-featureless-build`,
  `isolation.terrain-runtime-build`, `formal.reachability.{terrain-hot-paths,benchmark-workloads}`.

## Entry points

- `TerrainPlugin3D`, `TerrainRenderPlugin3D`, `terrain2d::{TerrainPlugin2D,TerrainRenderPlugin2D}` (`acacia-runtime`, editor manifest).
- `register_terrain_descriptor`, `terrain2d::register_terrain_2d_descriptor` (`acacia-build`); `TERRAIN_SHADER_VARIANTS`, `terrain2d::SHAPE_SHADER_VARIANTS`.
- `script`: the script API, split as C# splits `Terrain2D` and `Terrain3D`: `script::terrain2d` (`terrain2d`) holds the shape terrain node, `ShapePointStyle` and `TerrainError`, `script::terrain3d` (`terrain3d`) the heightmap terrain node, data assets, `StreamingConfig` and streaming source. `Terrain3D`'s collider material and `collision_filter` (an `acacia_ecs::CollisionFilter`) read the loaded `TerrainData`, the values the C ABI's `acacia_terrain3d_get_physics` returns. With `native-scripts`, `Terrain3D::of`, the samples, `is_hole`, `raycast` and the tile writes take the context and the node first, read the world only by name through `ScriptCtx`, and run `TerrainSurface` and the `engine::terrain3d` tile functions the C ABI runs. A tile create fills the cell's `TerrainTile` child streaming spawned, and returns `NotSpawned` before there is one; the C ABI spawns it.
