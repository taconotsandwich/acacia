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
- Fills the tile counters of the viewport's debug and startup stats.
- Holds no tilemap logic: cells, projection and sort keys are
  `acacia-tilemap`'s.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register` |
| `src/world_view/` | `stages` (the app plugins), `assets` (preload and load status), `picking` and `geometry` (the 2D hit test), `stats` (tile counters) |

## Key types

- The crate's types are private `WorldViewExtension` implementations,
  each registered for the `acacia-tilemap` package through a
  `WorldViewExtensionProvider` or `WorldViewAppStage`.

## Invariants and decisions

1. Picking places a tilemap at its transform position only, ignoring
   rotation and scale, and hits only an occupied cell, so an empty cell
   of a higher layer falls through to what draws beneath it.
2. `world_to_cell` maps a point to a cell through
   `Projection::cell_from_local`, the inverse the renderer and collider
   placement use, for both projections. It lives in `geometry`, apart
   from the picker.
3. Hits order by `encode_tilemap_sort_key` with atlas index 0, since
   picking has no frame's atlas table.
4. Output counters sample `TilemapPreparedFrame` after the render plugins
   prepare it, and only for a `Camera2D` view. The prepared frame holds
   each layer's visible range, not its cells, so the occupied count reads
   each prepared entity's `Tilemap2D` through
   `CollectedTilemap::occupied_cell_count`.
5. Every World View hook is behind `world-view`; without it `register`
   adds nothing.

## Dependencies

- `acacia-editor-protocol` always; `acacia-editor-host`, `acacia-tilemap`,
  `acacia-app`, `acacia-core`, `acacia-ecs`, `acacia-gpu`,
  `acacia-loader`, `acacia-render2d` and `glam` with
  `world-view`.
- Dependents: `acacia-editor-app` (`world-view`), `acacia-acceptance`.

## Features

- `world-view`: the plugins, asset preloading, picking, the 2D surface
  and the tile stats.

## Testing

- `src/tests/world_view/geometry.rs`: `world_to_cell` round trips every
  cell centre for both projections, resolves isometric diamond edges and
  signed cells, and rejects out-of-bounds and degenerate input.
- `src/tests/world_view/stats.rs`: the output counters count each
  prepared tilemap's visible cells and the occupied cells of its range,
  and no occupied cells for an entity without a `Tilemap2D`.
- The acceptance modules `world_view_rendering_tilemap` and
  `world_view_tilemap_rendering3d`, under `world-view-tilemap-tests`.
- Steps: `breadth.acacia-tilemap2d-editor` (`world-view`),
  `gpu.host-viewport-model`.

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`
  and, in acceptance, `crates/acacia-acceptance/src/linked_packages.rs`.
