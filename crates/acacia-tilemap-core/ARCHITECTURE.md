# acacia-tilemap-core

Shared dimension-neutral tilemap grid math, stagger settings, and cell-data
hydration used by both `acacia-tilemap` (2D) and `acacia-tilemap3d` (3D).

Package: none. Zone: runtime.

## Responsibilities

- Owns the cell geometry of square, isometric, staggered and hexagonal grids
  (`GridKind`, `GridLayout`, `CellEdges`, `Stagger`, `TilemapStaggerAxis`,
  `TilemapStaggerIndex`, `iso_grid_to_local`, `iso_local_to_grid`) and their
  `DescriptorField` encodings.
- Owns `HydratableTilemap` and `hydrate_tilemaps`, the shared component
  hydration pass that applies a loaded tile-data asset once per handle and
  preserves subsequent runtime cell edits.
- Selects neither `dimension-2d` nor `dimension-3d` on any dependency and
  forbids unsafe code.

## Layout

| Module | Responsibility |
|---|---|
| `grid`, `src/grid/fields.rs` | `TilemapStaggerAxis`, `TilemapStaggerIndex`, `Stagger`, `GridKind`, `CellEdges`, `GridLayout`, `MAX_NEIGHBORS`, `iso_grid_to_local`, `iso_local_to_grid`, and the string-enum `DescriptorField` implementations |
| `hydration` | `HydratableTilemap` trait and `hydrate_tilemaps` world pass |
| `engine`, `script` | Engine-internal grid/hydration exports; opt-in `Acacia.Engine.Tilemap` script exports (`TilemapStaggerAxis`, `TilemapStaggerIndex`) |

## Key types

- `TilemapStaggerAxis`, `TilemapStaggerIndex`: stagger configuration shared by
  2D staggered/hexagonal layers and 3D hexagonal tilemaps.
- `GridLayout`: cell centres, bounding-box offsets and corners, point-to-cell
  lookup (`cell_at`), counter-clockwise cell outlines, and convex cell edges.
- `HydratableTilemap`: marker-guarded hydration contract implemented by
  `Tilemap2D` and `Tilemap3D`.

## Invariants and decisions

1. No dependency enables default features that select a world dimension, so
   2D-only and 3D-only builds link this crate without pulling the opposite
   dimension into their graph (`dimension_contract`).
2. Local space is +Y up: square cells place `(0, 0)`'s min corner at the
   origin and grow rows up, while isometric, staggered and hexagonal layouts
   centre `(0, 0)` on the origin and grow rows down-screen, matching Tiled.
3. `hydrate_tilemaps` records the applied `AssetId` on the entity's marker
   component so runtime cell edits persist until the tile-data handle changes.

## Dependencies

- `acacia-api-desc`, `acacia-binary`, `acacia-core`, `acacia-ecs`,
  `acacia-loader`, `acacia-node` (all with default features off and `std`
  enabled), `glam`.
- Must not depend on `acacia-tilemap`, `acacia-tilemap3d` or any 2D/3D
  rendering, physics or navigation crate.
- Dependents: `acacia-tilemap`, `acacia-tilemap3d`, `acacia-tilemap2d-ffi`,
  `acacia-tilemap3d-ffi`, `acacia-tilemap2d-import`,
  `acacia-tilemap2d-editor`, `acacia-rendering-editor`, `acacia`.

## Testing

- `src/tests/grid/mod.rs`: `proptest` suites verifying cell centres, outlines,
  `cell_at` round-trips, isometric mappings, and neighbour symmetry across all
  grid layouts and stagger combinations.
- Step: `breadth.acacia-tilemap-core`.

## Entry points

- `iso_grid_to_local`, `iso_local_to_grid`.
- `engine`: `GridKind`, `GridLayout`, `CellEdges`, `Stagger`, `MAX_NEIGHBORS`,
  `HydratableTilemap`, `hydrate_tilemaps`.
- `script`: `TilemapStaggerAxis`, `TilemapStaggerIndex` (`acacia::tilemap`).
