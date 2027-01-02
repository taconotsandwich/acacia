# acacia-tilemap3d

The 3D tilemap domain: the sparse, chunked `Tilemap3D` grid of mesh tiles drawn
as `acacia-render3d` static instance batches, with optional per-chunk physics
colliders, 3D navmesh sources and the node instances of scene tiles.

Package: `acacia-tilemap3d`. Zone: runtime.

## Responsibilities

- Owns `Tilemap3D`, `TileData3D`, `Tileset3D`, their loaders and node
  descriptor, 24-way `CellOrientation`, square and hexagonal cell coordinate
  mapping and raycasts, hydration, `TilemapPlugin3D`, `TilemapRenderPlugin3D`,
  chunk trimesh collider generation, `NavMeshSource3D` generation and the
  scene-tile instance sync.
- A dedicated server links the crate with default features off (`TilemapPlugin3D`
  alone, taking `acacia-mesh`'s `asset-data` surface without `acacia-rhi` or
  `acacia-render3d`).
- Holds no C ABI (`acacia-tilemap3d-ffi`), no importer
  (`acacia-tilemap3d-import`) and no editor code (`acacia-tilemap3d-editor`).

## Layout

| Module | Responsibility |
|---|---|
| `cells`, `tile_data` | `TileCell3D`, 16x16x16 `Chunk3D`, `TileData3D`, `TilemapBoundsError3D`, `TileData3DLoader` |
| `orientation`, `coordinates`, `raycast` | `CellAxis`, `CellOrientation`, `TilePlacement`, square and hexagonal 3D cell transforms, `CellHit` and hexagonal prism raycasts (`src/raycast/hexagonal.rs`) |
| `tilemap`, `tileset`, `tileset_loader`, `auto_tile` | `Tilemap3D` (`auto_tile_seed`, `set_auto_tile*`, `erase_auto_tile*`), `TilemapCellLayout`, `Tilemap3DSettingError`; `Tileset3D`, `TileDef3D` (`auto_tile`, `scene`, `draw`) and `Tileset3DLoader`; 3D `+Y` rotation peering and `solve_auto_tiles_3d` / `apply_auto_tiles_3d` / `erase_auto_tiles_3d` |
| `serde`, `hydration`, `plugin` | `Tilemap3D` node descriptor (`register_tilemap_3d_descriptor`), `hydrate_tilemap_3d_cells_system` over `acacia-tilemap-core`, `TilemapPlugin3D` |
| `meshes`, `render`, `render_plugin` | Tile part mesh resolution, `Tilemap3DRenderCache`, `build_tilemap_3d_batches_system`, `TilemapRenderPlugin3D` |
| `scene_tiles` | `sync_tilemap_3d_scene_tiles_system`, `TilemapSceneTileChild3D`, `TilemapSceneTileState3D` over `acacia-tilemap-core`'s `SceneTileInstances` |
| `collision`, `navigation` | Chunk trimesh colliders (`generate_tilemap_3d_colliders_system`) and `NavMeshSource3D` triangle surfaces (`tilemap_3d_navigation_sources_system`) |
| `engine`, `script` | The loaded assets of a tilemap (`Tilemap3DHandles`), engine-internal accessors, byte codecs, raycast/world helpers and validated check/apply hooks; opt-in `Acacia.Engine.Tilemap3D` script surface |

## Key types

- `Tilemap3D` and `TileData3D`: sparse 16x16x16 `Chunk3D` storage over square
  or hexagonal prism cells (`TilemapCellLayout`); edits stamp touched chunk
  revisions.
- `CellOrientation`: the 24 axis-aligned cell rotations.
- `Tileset3D`: mesh tile parts, collision shapes, navigation area sources and
  validated `AutoTileSet` / per-tile `AutoTile` peering (including `above` and
  `below`).

## Flow

`TilemapPlugin3D` registers `MeshLoader` alongside `Tileset3DLoader` and
`TileData3DLoader` so tile meshes load in every role while materials load only
under `render-3d`. `PreRender` runs `HYDRATE_TILEMAP3D_SET`, then
`SYNC_TILEMAP3D_SCENE_TILES_SET` (before `PropagateTransforms`),
`GENERATE_TILEMAP3D_COLLIDERS_SET` (`physics-3d`) and
`GENERATE_TILEMAP3D_NAVIGATION_SET` (`navigation-3d`, writing `NavMeshSource3D`
once assets finish loading). `TilemapRenderPlugin3D` (`render-3d`) runs
`BUILD_TILEMAP3D_BATCHES_SET` after `PropagateTransforms` and before
`UploadStaticInstances`, emitting one `StaticInstanceBatch` per chunk, tile and
part with combined `ShadowCastingMode` (`Off` wins, else non-`On` map mode, else
tile mode) and `receive_shadows` instance flags.

## Invariants and decisions

1. `TileData3D` chunks stay sorted without empty chunks, and
   `src/tests/fixtures/cell_orientations.txt` pins the 24 orientations shared
   with managed `CellOrientation` tests.
2. Batches, chunk colliders and navigation sources rebuild only chunks whose
   revision changed; hexagonal prism raycasts walk prism faces without skipping
   empty chunks, and hexagonal prism colliders never greedy-merge.
3. Colliders are opt-in (require `Rigidbody3D`); a loading tileset or mesh
   preserves existing colliders and navigation sources, and cloning skips
   collider children and state so the clone builds its own.
4. `TileData3D::box_fill` reserves chunks and cells before mutating, returning
   `TilemapBoundsError3D::Allocation` on allocation refusal and `Overflow` past
   `i32`.
5. A tile with `scene` spawns that node asset once per cell, a child of the
   tilemap at `tile_placement`; `Tilemap3D::instance_at` reads it. `set_tile`
   and auto-tile writes list their cells and the other edits mark all, so a
   sync visits only edited cells and an unedited tilemap costs one check and
   no write. The instance stays while tile and orientation stay, a destroyed
   one (despawn observer) is not spawned again until the tile changes, a
   setting or tileset change respawns all, and a scene still loading spawns
   when it arrives. Instances are left out of clones and saves. A scene tile
   may have no parts; a tile with `draw` off adds no batch.
6. `authoring` is a tooling feature no game edge turns on
   (`edge-feature-purity`). The crate forbids unsafe code.

## Dependencies

- `acacia-tilemap-core`, `acacia-core`, `acacia-ecs`, `acacia-app`,
  `acacia-loader`, `acacia-node`, `acacia-api-desc`, `acacia-binary`,
  `acacia-mesh` (`asset-data`); optional `acacia-render3d` (`render-3d`),
  `acacia-physics3d` (`physics-3d`), `acacia-navigation` and
  `acacia-navigation3d` (`navigation-3d`), `bytemuck`, `toml`; `glam`, `serde`,
  `thiserror`.
- Must not depend on 2D domain crates (`dimension_contract`).
- Dependents: `acacia-runtime`, `acacia`, `acacia-editor-manifest`,
  `acacia-build`, `acacia-import`, `acacia-tilemap3d-ffi`,
  `acacia-tilemap3d-import`, `acacia-tilemap3d-editor`,
  `acacia-rendering-editor`.

## Features

- `render-3d` (default): `TilemapRenderPlugin3D` and material dependency loading.
- `physics-3d`, `navigation-3d`: enabled weakly by `acacia-physics3d` and
  `acacia-navigation3d`.
- `authoring`: TOML and node-file authoring (`acacia-editor-manifest`,
  `acacia-tilemap3d-import`, `acacia-tilemap3d-editor`).

## Testing

- `src/tests/tilemap3d/` (`proptest`, `ThreadCountingAllocator`) and
  `tests/integration/tilemap3d.rs` (node hydration under `authoring`).
- Steps: `breadth.acacia-tilemap3d`, `tilemap.tilemap3d`,
  `tilemap.tilemap3d-physics`, `tilemap.tilemap3d-navigation`,
  `tilemap.tilemap3d-node`, `net.runtime-server-tilemap3d-physics`,
  `net.runtime-server-tilemap3d-navigation`, `gpu.tilemap3d`.

## Entry points

- `TilemapPlugin3D`, `TilemapRenderPlugin3D`, `register_tilemap_3d_descriptor`.
- `engine`: internal accessors, `TileData3D` byte codecs, `new_tileset_3d`,
  world raycast/coordinate helpers and validated setting hooks.
- `script`: `Acacia.Engine.Tilemap3D` script types (`acacia::tilemap3d`).
