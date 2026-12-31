# acacia-tilemap3d-editor

The editor side of 3D tilemaps: the 3D dimension handler plugged into
`acacia-tilemap-editor`, the 3D model-to-tileset route, the 3D brush
transform facade, and what 3D tilemaps add to the World View.

Package: `acacia-tilemap3d`. Zone: tooling.

## Responsibilities

- Registers a `TilemapDimensionHandler` for `TilemapDimension::D3` with
  `acacia-tilemap-editor` so the shared `TileData.Query`,
  `Tilemap.ResolveTileDataPath` and `Tileset.GetTiles` routes answer 3D
  requests.
- Declares and answers `Acacia.Editor.Session.Tileset3D.FromSelectedModel`.
- Provides `Tilemap3DTransform` implementing `TilemapBrushTransform` for
  linked package editors using `acacia-tilemap-editor::brush::TilemapBrush`.
- Adds the 3D tilemap plugins, tile asset status and ray picking to the
  World View.
- Holds no shared brush, palette or stroke logic: shared brush, routes and
  palette assets live in `acacia-tilemap-editor`, and the shared managed
  tool, brush, stroke and palette live in `dotnet/Acacia/Editor/Tilemap`,
  while the 3D targeting, transform, preview and creation menu live in
  `dotnet/Acacia/Editor/Tilemap3D`.

## Layout

| Module | Responsibility |
|---|---|
| `routes` | `Tilemap3DRoute`: `Tileset3D.FromSelectedModel` at order 26 |
| `host` | The `acacia-tilemap3d` route handler and `TilemapDimension::D3` handler |
| `tile_data`, `tileset_tiles`, `tileset_from_model` | The `TileData3D` query, a `Tileset3D`'s tiles envelope, a `Tileset3D` source from a model |
| `brush` | `Tilemap3DTransform` and `Tilemap3DTransformError` |
| `src/world_view/` | `stages` (the plugins), `assets` (tile asset status), `picking` |

## Key types

- `Tilemap3DRoute`: the 3D-only route group registered at `order` 26,
  after the shared tilemap authoring routes at `order` 25.
- `Tilemap3DTransform`: `orientation`, `floor_axis` and `floor_level`
  serialized with `TilemapBrush::state_with_transform` and
  `TilemapBrush::set_with_transform`.

## Invariants and decisions

1. The tile data query runs typed operations (loading the imported `Tileset3D`
   for `autoTileSet`/`autoTileErase` through `acacia-tilemap3d`'s runtime
   solver). The tileset query opens the project named in the published
   snapshot and returns a JSON object with `tiles` (including per-tile
   `autoTile`) and `autoTileSets`. The model route needs `world-view`; a bare
   session answers it with a state error.
2. Orientations stay below 24 and the floor axis is one of `CellAxis::ALL`.
3. The tile data query decodes base64 `TileData3D` bytes, or authored
   source, runs one typed operation (including batched `setBatch` cell
   writes) and returns a value or the encoded bytes. Box fills exceeding
   `MAX_EDITOR_FILL_CELLS` (4,194,304 cells) are refused before allocating
   chunks, and `Tilemap3DPaintTool` reports that error as a Console warning.
   The managed editor's `EditorTileData3D` buffers `SetTile` calls and
   flushes them in one `setBatch` query before any read, mutation or
   `ToBytes`.
4. A tileset from a model takes the selected imported model, reads its
   meshes through the registered `ModelMeshReader`, and makes one tile
   per mesh node with its transformed part. It returns a unique
   `-tileset3d.acaciadata` path beside the model and the source; the
   caller writes it.
5. A tileset's tiles load through `Tileset3DLoader`, as at runtime, so the
   route reports validated mesh parts. Model node reads and tileset reads
   dispatched through the session report undecodable outputs to the
   editor state for reimport. Queries through the published snapshot
   return the decode error without changing session state.
6. The World View stage adds `MeshPlugin` with the tilemap plugins, since
   the viewport registers no mesh loader. Picking keeps the nearest
   `Tilemap3D` ray hit among active tilemaps.
7. `plugin` runs in the editor's script runtime; the editor CLI and the
   editor cdylib link only `host`.

## Dependencies

- `acacia-editor-protocol` always; `acacia-tilemap-editor` (`plugin` or
  `host`), `serde`, `serde_json`, `thiserror` (`plugin`); `acacia-editor`,
  `acacia-asset`, `acacia-loader`, `base64` (`host`);
  `acacia-editor-host`, `acacia-ecs`, `acacia-mesh`, `acacia-node`
  (`world-view`); `acacia-tilemap3d` (default features off, plus
  `authoring` for `host` and `render-3d` for `world-view`).
- Dependents: `acacia-editor-app` (`plugin`, `host`, `world-view`),
  `acacia-editor-cli` and `acacia-editor-cdylib` (`host`).

## Features

- `plugin` (default): `Tilemap3DTransform` over `acacia-tilemap-editor/plugin`.
- `routes`: the 3D-only route spec alone. `host`: `routes`, the 3D
  dimension handler and `Tileset3D.FromSelectedModel` handler.
- `world-view`: the World View stage, asset status and picking; with
  `host`, the tileset from a model. The node dependency uses the reference
  codec to read packed model instances.

## Testing

- `src/tests/host.rs`, `src/tests/brush.rs`: invariant 1 through the shared
  host and `Tilemap3DTransform` through `TilemapBrush`.
- `tests/integration/` (`host`, `world-view`) drives a live editor host
  and the managed paint tool: strokes, box fill and erase, undo, the
  creation menu, the tileset from a model, and the package's surfaces
  reloading when the enabled packages change.
- `acacia-editor-integration` runs `tilemap_palette`,
  `acacia-world-view-integration` runs `world_view_rendering_tilemap3d`,
  and `acacia-editor-cli` runs `route_registry`.
- Steps: `breadth.acacia-tilemap3d-editor` (`host`, `world-view`),
  `coreclr.editor-tilemap-palette`, `gpu.world-view`,
  `replay.route-inventory-snapshot`.

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`,
  `crates/acacia-editor-cli/src/package_editors.rs` and
  `crates/acacia-editor-cdylib/src/lib.rs`.
- `Tilemap3DTransform`, paired with `acacia_tilemap_editor::brush::TilemapBrush`.
