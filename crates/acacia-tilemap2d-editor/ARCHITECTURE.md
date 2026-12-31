# acacia-tilemap2d-editor

The editor side of 2D tilemaps: the 2D brush transform facade, 2D tile-data
and tileset handlers registered with `acacia-tilemap-editor`, and World View
integration for the `acacia-tilemap` package.

Package: `acacia-tilemap`. Zone: tooling.

## Responsibilities

- Defines `Tilemap2DTransform` (`flip_horizontal`, `flip_vertical`,
  `flip_diagonal`, `tint`) implementing `TilemapBrushTransform` for
  `TilemapDimension::D2`.
- Registers the 2D `TilemapDimensionHandler` with `acacia-tilemap-editor` so
  shared routes answer `TileData2D` codec and `GridLayout` queries, resolve
  `.tile-data` paths, and list imported `Tileset2D` tiles with atlas sprite
  thumbnail ids.
- Adds 2D tilemap plugins, asset preloading, cell-precise picking, the grid
  overlay and tile stats to the World View.
- Holds no tilemap runtime math: cells, projections, outlines and sort keys
  belong to `acacia-tilemap` and `acacia-tilemap-core`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register` and feature-gated module exports |
| `src/brush.rs` | `Tilemap2DTransform`, `Tilemap2DTransformError` |
| `src/host.rs` | `TilemapDimensionHandler` registration for `D2` |
| `src/tile_data.rs` | `TileData2D` codec, auto-tile solve/erase delegation and `GridLayout` targeting/preview queries |
| `src/tileset_tiles.rs` | Imported `Tileset2D` tile list, auto-tile sets/metadata and atlas `Sprite` previews |
| `src/world_view/` | `stages`, `assets` (a world with a `TilemapAnimator` is loaded again rather than moved), `picking`, `geometry`, `grid`, `stats` |

## Key types

- `Tilemap2DTransform`: 2D flip flags and tint palette index paired with
  `acacia_tilemap_editor::brush::TilemapBrush`.
- Private `TilemapDimensionHandler` and `WorldViewExtension` implementations
  registered into `EditorRegistry`.

## Invariants and decisions

1. Picking and paint targeting place a tilemap at its transform position
   only, ignoring rotation and scale, map local points through
   `GridLayout::cell_at` / `Tilemap2D::local_to_tile` for every projection
   (Orthogonal, Isometric, Staggered, Hexagonal), and read `PixelsPerUnit`
   from the live Viewport's ECS world (falling back to
   `DEFAULT_PIXELS_PER_UNIT` when headless or unset).
2. Box and stroke preview queries return individual cell outlines up to 64
   cells and switch to a single O(1) bounding polygon past 64 cells without
   enumerating cells.
3. Box erase intersects with existing `TileData2D` bounds before clearing
   cells; `set`, `setBatch`, `autoTileSet`, box fill and `resize` share one
   growth check that refuses bounds exceeding `MAX_EDITOR_TILE_DATA_CELLS`
   (4,194,304 cells) only when they also exceed the map's existing cell count,
   before allocating, and `Tilemap2DPaintTool` reports that error as a Console
   warning without leaving the tool. `autoTileSet` and `autoTileErase` load
   the imported `Tileset2D` and delegate directly to `acacia-tilemap`'s
   runtime solver (no second solver). The managed `EditorTileData2D` adapter
   buffers `SetTile` edits and flushes them in one `setBatch` query before
   any read, mutation or `ToBytes`.
4. `tileset_tiles` resolves each tile's palette thumbnail and name from the
   imported `StoredTextureAtlas`'s matching `StoredAtlasEntry` sprite id,
   falling back to `Tile {id}` and `AssetId::NIL` when absent. Undecodable
   tileset or atlas outputs report a `FailedLoad` for reimport and fail
   with an asset error.
5. `host` depends only on `acacia-tilemap/tilemap2d`, `acacia-ecs/std` and
   `acacia-render2d/asset-data` (no GPU or renderer crates).
6. Picking hits order by `encode_tilemap_sort_key` with atlas index 0, or by
   their place in the `SortingGroup` around the tilemap; the grid overlay
   skips views holding more than `MAX_GRID_CELLS` cells.

## Dependencies

- `acacia-editor-protocol` always; `acacia-tilemap-editor` (`plugin` or
  `host`), `acacia-tilemap`, `acacia-tilemap-core`, `acacia-render2d`,
  `acacia-asset`, `acacia-core`, `acacia-ecs`, `acacia-editor`,
  `acacia-loader`, `base64`, `glam`, `serde`, `serde_json`, `thiserror`
  behind `plugin`/`host`; plus `acacia-app`, `acacia-ecs/dimension-2d`,
  `acacia-editor-host`, `acacia-editor-theme`, `acacia-gpu` behind
  `world-view`.
- Dependents: `acacia-editor-app` (`host`, `world-view`), `acacia-editor-cli`
  (`host`), `acacia-editor-cdylib` (`host`), `acacia-editor-integration`,
  `acacia-world-view-integration`.

## Features

- `default = ["plugin"]`.
- `plugin`: `Tilemap2DTransform` facade for linked package editors.
- `host`: 2D `TilemapDimensionHandler` (`tile_data`, `tileset_tiles`).
- `world-view`: World View plugins, asset preloading, picking, grid overlay
  and tile stats.

## Testing

- `src/tests/brush.rs`: `Tilemap2DTransform` JSON round-trip and validation.
- `src/tests/tile_data.rs`: `TileData2D` codec, flips/tint, all four
  projections and bounded >64-cell box previews.
- `src/tests/host.rs`: 2D handler dispatch, path guards and atlas sprite
  preview resolution.
- `src/tests/world_view/{assets,geometry,grid,stats}.rs`: tile playback, picking, grid overlay and
  prepared-frame tile counts.
- `tests/integration/`: live managed `Tilemap2DPaintTool`, palette brush
  routes, projections, undo/redo, `Create/2D/Tilemap 2D` and dynamic package
  surface reload.
- `dotnet/Acacia/Editor/Tests/Tilemap2DToolTests.cs` and
  `EditorAssetsTests.Tilemap2D.cs`: managed codec, keys, palette and hex
  preview.
- Steps: `breadth.acacia-tilemap2d-editor`, `fast.dotnet-editor-tests`,
  `gpu.world-view`.

## Entry points

- `register`, called from `acacia-editor-app`, `acacia-editor-cli` and
  `acacia-editor-cdylib`.
