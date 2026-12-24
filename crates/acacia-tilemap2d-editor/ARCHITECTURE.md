# acacia-tilemap2d-editor

The editor side of 2D tilemaps: what the `acacia-tilemap` package adds to
the World View, registered with the editor host so the host itself knows
nothing of tilemaps.

Package: `acacia-tilemap`. Zone: tooling.

## Responsibilities

- Adds the tilemap plugins to the World View's app.
- Preloads the tilesets and cell data the world's `Tilemap2D`s name and
  counts them until they load.
- Picks tilemaps in the World View's 2D layer and asks for a 2D surface
  while the world holds any `Tilemap2D`.
- Draws the grid overlay: the cell outlines of every selected `Tilemap2D`
  in the 2D view.
- Fills the tile counters of the viewport's debug and startup stats.
- Holds no tilemap logic: cells, projection and sort keys are
  `acacia-tilemap`'s.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register` |
| `src/world_view/` | `stages` (the app plugins), `assets` (preload and load status), `picking` and `geometry` (the 2D hit test and the cell outlines), `grid` (the grid overlay), `stats` (tile counters) |

## Key types

- The crate's types are private `WorldViewExtension` implementations,
  each registered for the `acacia-tilemap` package through a
  `WorldViewExtensionProvider` or `WorldViewAppStage`.

## Invariants and decisions

1. Picking places a tilemap at its transform position only, ignoring
   rotation and scale, and hits only an occupied cell, so an empty cell
   of a higher layer falls through to what draws beneath it.
2. `world_to_cell` maps a point to a cell through
   `Tilemap2D::local_to_tile`, the inverse the renderer and collider
   placement use, for every projection and stagger. It lives in
   `geometry`, apart from the picker.
3. Hits order by `encode_tilemap_sort_key` with atlas index 0, since
   picking has no frame's atlas table.
4. Output counters sample `TilemapPreparedFrame` after the render plugins
   prepare it, and only for a `Camera2D` view. The prepared frame holds
   each layer's visible range, not its cells, so the occupied count reads
   each prepared entity's `Tilemap2D` through
   `CollectedTilemap::occupied_cell_count`.
5. Every World View hook is behind `world-view`; without it `register`
   adds nothing.
6. The grid overlay outlines, in the guide color, the cells of a selected
   tilemap's bounds around the 2D view's corners, through
   `engine::tilemap2d::tilemap_2d_tile_outline`. A view holding more than
   `MAX_GRID_CELLS` of them draws no grid, since the lines would crowd
   closer than the cells' pixels.

## Dependencies

- `acacia-editor-protocol` always; `acacia-editor-host`,
  `acacia-editor-theme` (the guide color), `acacia-tilemap`, `acacia-app`,
  `acacia-core`, `acacia-ecs`, `acacia-gpu`, `acacia-loader`,
  `acacia-render2d` and `glam` with `world-view`.
- Dependents: `acacia-editor-app` (`world-view`).

## Features

- `world-view`: the plugins, asset preloading, picking, the 2D surface,
  the grid overlay and the tile stats.

## Testing

- `src/tests/world_view/geometry.rs`: `world_to_cell` round trips every
  cell centre for every projection and stagger, resolves isometric diamond
  and hexagon edges and signed cells, and rejects out-of-bounds and
  degenerate input; `grid_edges` outlines the cells a view reaches and
  none past `MAX_GRID_CELLS`.
- `src/tests/world_view/grid.rs`: the overlay draws a selected tilemap's
  hexagons in the 2D view and nothing for an unselected one or the 3D
  view.
- `src/tests/world_view/stats.rs`: the output counters count each
  prepared tilemap's visible cells and the occupied cells of its range,
  and no occupied cells for an entity without a `Tilemap2D`.
- `acacia-world-view-integration` holds `world_view_rendering_tilemap`
  and `world_view_tilemap_rendering3d`.
- Steps: `breadth.acacia-tilemap2d-editor` (`world-view`),
  `gpu.world-view`.

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`.
