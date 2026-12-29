# acacia-tilemap-editor

Shared tilemap editor core for 2D and 3D tilemaps: the dimension-neutral
stroke state machine, paint modes, session brush facade, palette UI page,
and dimension-parameterized editor routes and host router.

Package: `acacia-tilemap`, `acacia-tilemap3d`. Zone: tooling.

## Responsibilities

- Declares the shared tilemap routes (`TileData.Query`,
  `Tilemap.ResolveTileDataPath`, `TilemapBrush.*`, `Tileset.GetTiles`)
  parameterized by `dimension` (`"2d"` or `"3d"`).
- Routes `TileData.Query`, `Tilemap.ResolveTileDataPath` and
  `Tileset.GetTiles` to registered `TilemapDimensionHandler` entries in
  `EditorRegistry`, and forwards brush routes to the managed
  `InvokeTilemapBrush` callback.
- Provides the generic `TilemapStroke` accumulator and `TilemapTargeting`
  trait, `TilemapPaintMode`, `TilemapBrush`, `TilemapBrushState` and
  `TilemapBrushTransform` for Rust editor plugins.
- Compiles and embeds the shared `Palette.html` / `Palette.css` document.
- Names neither `acacia-tilemap` nor `acacia-tilemap3d` and carries no
  dimension feature flags, so a 2D-only build links no 3D editor code and
  vice versa.

## Layout

| Module | Responsibility |
|---|---|
| `dimension` | `TilemapDimension` (`D2`, `D3`) wire parsing and formatting |
| `brush` | `TilemapPaintMode`, `TilemapBrush`, `TilemapBrushState`, `TilemapBrushTransform`, `TilemapBrushError` |
| `stroke` | `TilemapTargeting`, `TilemapStroke`, `TilemapStrokeSnapshot`, `TilemapStrokePreview` |
| `routes` | `TilemapRoute`: five authoring routes at order 25 and the tileset route at order 75 |
| `host` | `TilemapDimensionHandler`, session `PackageRouteHandler` and live `PackageLiveRouteHandler` |
| `build.rs`, `editor-assets/` | Compiles `Palette.html` and `Palette.css` into embedded `package://acacia-tilemap-editor/Palette.html` |

## Key types

- `TilemapDimension`: canonical `"2d"` / `"3d"` route and registry selector.
- `TilemapPaintMode`: `Paint`, `Erase`, `Pick`, `BoxFill`, `BoxErase` and
  `AutoTile`.
- `TilemapBrush`: session brush facade in an editor callback; reads and sets
  shared state with optional typed `TilemapBrushTransform` state and
  subscribes to `TilemapBrushChanged`.
- `TilemapStroke`: generic drag, box and committed-preview accumulator over
  `BTreeSet` for deterministic cell order.
- `TilemapDimensionHandler`: registry hook that `acacia-tilemap2d-editor`
  and `acacia-tilemap3d-editor` register for their dimension.

## Invariants and decisions

1. Co-owned by `acacia-tilemap` and `acacia-tilemap3d` through
   `ALLOWED_SHARED_CRATES` in `acacia-engine-packages`. Routes carry
   `RouteRequirement::AnyEnginePackage(&["acacia-tilemap", "acacia-tilemap3d"])`
   so either package enables them without pulling in the other.
2. Dimension-specific operations fail with `EditorHostErrorKind::State` when
   no handler is registered for the requested dimension, and
   `EditorHostErrorKind::InvalidArguments` for any unknown dimension string.
3. One session brush serves both 2D and 3D paint tools, the palette and both
   language facades. Tile, auto-tile set and auto-tile terrain indices must
   be at least -1. Brush changes raise `tilemapBrushChanged`.
4. `plugin` runs in the editor's script runtime; `acacia-editor-cli` and
   `acacia-editor-cdylib` link only `host` with default features off.

## Dependencies

- `acacia-editor-protocol` always; `acacia-editor-rs`, `acacia-script-rs`,
  `serde`, `serde_json`, `thiserror` (`plugin`); `acacia-asset`,
  `acacia-editor` (`host`); `acacia-editor-build` to build.
- Must not depend on `acacia-tilemap`, `acacia-tilemap3d` or either
  dimension's renderer or editor crate (`crate-ownership-closure` and
  dimension isolation).
- Dependents: `acacia-tilemap2d-editor`, `acacia-tilemap3d-editor`,
  `acacia-editor-app`, `acacia-editor-cli`, `acacia-editor-cdylib`,
  `acacia-editor-integration`.

## Features

- `plugin` (default): `TilemapBrush` and the compiled palette document.
- `routes`: route specs alone.
- `host`: `routes`, `TilemapDimensionHandler` and the session and live route
  handlers.

## Testing

- `src/tests/stroke.rs`, `src/tests/brush.rs`, `src/tests/host.rs`: generic
  stroke collection, box bounds, secondary erase, brush facade validation,
  transform round-trip, and dimension-parameterized host routing.
- Steps: `breadth.acacia-tilemap-editor` (`host`),
  `coreclr.editor-tilemap-palette`, `replay.route-inventory-snapshot`.

## Entry points

- `register`, called from generated `package_editors.rs` in
  `acacia-editor-app` and `acacia-editor-cli` and from
  `acacia-editor-cdylib`.
- `TilemapBrush::current` for Rust editor plugins.
