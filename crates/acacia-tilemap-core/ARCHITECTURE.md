# acacia-tilemap-core

Shared dimension-neutral tilemap grid math, stagger settings, auto-tile data
and validation, cell-data hydration and scene-tile records used by both `acacia-tilemap` (2D)
and `acacia-tilemap3d` (3D).

Package: none. Zone: runtime.

## Responsibilities

- Owns the cell geometry of square, isometric, staggered and hexagonal grids
  (`GridKind`, `GridLayout`, `CellEdges`, `Stagger`, `TilemapStaggerAxis`,
  `TilemapStaggerIndex`, `iso_grid_to_local`, `iso_local_to_grid`) and their
  `DescriptorField` encodings.
- Owns the shared auto-tile data model (`AutoTileMode`, `AutoTileTerrain`,
  `AutoTileTransforms`, `AutoTileSet`, `AutoTile`), its `Stored*` TOML/AVAL
  counterparts, `AutoTileValidationError`, `AutoTileError`,
  `AutoTileFfiError`, and strict validation (`validate_stored_auto_tiles`,
  `validate_runtime_auto_tiles`).
- Owns `HydratableTilemap` and `hydrate_tilemaps`, the shared component
  hydration pass that applies a loaded tile-data asset once per handle and
  preserves subsequent runtime cell edits.
- Owns `SceneTileInstances`, the per-cell record of the node instances a
  tilemap spawns for tiles that name a node asset, and `spawn_scene_tile`,
  which spawns one through `acacia-node`.
- Selects neither `dimension-2d` nor `dimension-3d` on any dependency and
  forbids unsafe code.

## Layout

| Module | Responsibility |
|---|---|
| `auto_tile`, `auto_tile_solver` | `AutoTileMode`, `AutoTileTerrain`, `AutoTileTransforms`, `AutoTileSet`, `AutoTile`, `StoredAutoTile*`, `AutoTileValidationError`, `AutoTileError`, `validate_{stored,runtime}_auto_tiles`, and the shared centered/boundary matcher, scorer, and deterministic SplitMix64 candidate selector |
| `grid`, `src/grid/fields.rs` | `TilemapStaggerAxis`, `TilemapStaggerIndex`, `Stagger`, `GridKind`, `CellEdges`, `GridLayout`, `MAX_NEIGHBORS`, `iso_grid_to_local`, `iso_local_to_grid`, and the string-enum `DescriptorField` implementations |
| `hydration` | `HydratableTilemap` trait and `hydrate_tilemaps` world pass |
| `scene_tiles` | `SceneTileInstances`, `SceneTileKey`, `SceneTileEdits`, `SceneTileError`, `spawn_scene_tile`, `report_scene_tile_refusal` |
| `engine`, `script` | Engine-internal grid/auto-tile/hydration exports; opt-in `Acacia.Engine.Tilemap` script exports (`TilemapStaggerAxis`, `TilemapStaggerIndex`, `AutoTileError`) |

## Key types

- `TilemapStaggerAxis`, `TilemapStaggerIndex`: stagger configuration shared by
  2D staggered/hexagonal layers and 3D hexagonal tilemaps.
- `GridLayout`: cell centres, bounding-box offsets and corners, point-to-cell
  lookup (`cell_at`), counter-clockwise cell outlines, and convex cell edges.
- `AutoTileSet`, `AutoTile`, `AutoTileError`: shared terrain-set definitions,
  peering metadata (`8` slots for 4-sided grids, `6` for hexagonal, plus
  3D-only `above`/`below`), and script error variants.
- `HydratableTilemap`: marker-guarded hydration contract implemented by
  `Tilemap2D` and `Tilemap3D`.
- `SceneTileInstances<K>`: by cell, the key an instance was spawned for and
  whether it waits for its scene, lives or is gone, plus the cells edited
  since the last sync.

## Invariants and decisions

1. No dependency enables default features that select a world dimension, so
   2D-only and 3D-only builds link this crate without pulling the opposite
   dimension into their graph (`dimension_contract`).
2. Local space is +Y up: square cells place `(0, 0)`'s min corner at the
   origin and grow rows up, while isometric, staggered and hexagonal layouts
   centre `(0, 0)` on the origin and grow rows down-screen, matching Tiled.
3. `hydrate_tilemaps` records the applied `AssetId` on the entity's marker
   component so runtime cell edits persist until the tile-data handle changes.
4. `StoredAutoTile.peering` encodes empty slots as `-1` (`i16`) so TOML
   tilesets round-trip without `null` array entries. Validation enforces at
   most 255 terrains per set, finite `0..=1` terrain colors, valid indices,
   finite positive weights, `above`/`below` absent in 2D, unused peering slots
   empty, and uniform peering length (`6` or `8`) and center-terrain presence
   within each set.
5. A scene-tile record outlives its instance: a destroyed or refused
   instance leaves the cell gone, and nothing spawns there until the cell's
   key changes. A clone of the record is empty and asks for a full pass.
6. `spawn_scene_tile` refuses a scene when the tilemap or an ancestor is an
   instance of it (`NodeInstanceSource`), so a scene holding its own tilemap
   stops at one level, and a scene without exactly one root. Refusals are
   reported once per asset through `AssetServer::report_failure_once`.

## Dependencies

- `acacia-api-desc`, `acacia-binary`, `acacia-core`, `acacia-ecs`,
  `acacia-loader`, `acacia-node` (all with default features off and `std`
  enabled), `glam`, `serde`, `thiserror`.
- Must not depend on `acacia-tilemap`, `acacia-tilemap3d` or any 2D/3D
  rendering, physics or navigation crate.
- Dependents: `acacia-tilemap`, `acacia-tilemap3d`, `acacia-tilemap2d-ffi`,
  `acacia-tilemap3d-ffi`, `acacia-tilemap2d-import`,
  `acacia-tilemap2d-editor`, `acacia-rendering-editor`, `acacia`.

## Testing

- `src/tests/grid/mod.rs`: `proptest` suites verifying cell centres, outlines,
  `cell_at` round-trips, isometric mappings, and neighbour symmetry across all
  grid layouts and stagger combinations.
- `src/tests/auto_tile.rs`: TOML round-trips, defaults, and strict validation
  checks for 2D/3D, 4-sided/hex, bounds, colors, weights, and mixed sets.
- `src/tests/scene_tiles.rs`: record transitions, edit lists, and spawning,
  refusing and recursion checks against a node world.
- Step: `breadth.acacia-tilemap-core`.

## Entry points

- `iso_grid_to_local`, `iso_local_to_grid`.
- `engine`: `GridKind`, `GridLayout`, `CellEdges`, `Stagger`, `MAX_NEIGHBORS`,
  `HydratableTilemap`, `hydrate_tilemaps`, `AutoTileFfiError`,
  `validate_stored_auto_tiles`, `validate_runtime_auto_tiles`,
  `SceneTileInstances`, `spawn_scene_tile`.
- `script`: `TilemapStaggerAxis`, `TilemapStaggerIndex`, `AutoTileError`
  (`acacia::tilemap`).
