# acacia-tilemap3d-editor

The editor side of 3D tilemaps: the `acacia-tilemap3d` package routes and
their host handlers, a Rust facade over the shared brush, the palette
page, and what 3D tilemaps add to the World View.

Package: `acacia-tilemap3d`. Zone: tooling.

## Responsibilities

- Declares the package routes and answers them in the editor host: the
  `TileData3D` query, a free tile data path, a tileset built from a
  model, the brush state and a tileset's tiles.
- Gives Rust editor plugins `Tilemap3DBrush` and ships `Palette.html`.
- Adds the 3D tilemap plugins, tile asset status and ray picking to the
  World View.
- Holds no tilemap logic or gestures: cells, raycasts and tilesets are
  `acacia-tilemap3d`'s, and the paint tool, palette overlay and creation menu
  are the managed editor's, in `dotnet/Acacia/Editor/Tilemap3D`.

## Layout

| Module | Responsibility |
|---|---|
| `routes` | `Tilemap3DRoute`: six authoring routes and the tileset asset route |
| `host` | The session and live package route handlers |
| `tile_data`, `tileset_tiles`, `tileset_from_model` | The `TileData3D` query, a tileset's tiles, a `Tileset3D` source from a model |
| `brush` | `Tilemap3DBrush`, `Tilemap3DBrushState`, `Tilemap3DPaintMode`, `Tilemap3DBrushError` |
| `src/world_view/` | `stages` (the plugins), `assets` (tile asset status), `picking` |
| `build.rs`, `editor-assets/` | Compiles the palette assets; `Palette.html` ships through `package_asset!` |

## Key types

- `Tilemap3DRoute`: the route group, split into two registry groups: the
  authoring routes at `order` 25, after the editor tool routes, and the
  tileset asset route at `order` 75, after the asset editing routes.
- `Tilemap3DBrush`: a handle to the session brush in an editor callback;
  reads and sets its tile, orientation, mode and floor, and subscribes to
  `Tilemap3DBrushChanged`.

## Invariants and decisions

1. The tile data query is a pure function of its request. The path route
   reads the session, and the tileset query opens the project named in the
   published snapshot. The model route needs `world-view`; the brush routes need
   a live editor and reach the managed `InvokeTilemap3DBrush` callback. A
   bare session answers both with a state error. A brush change raises
   `tilemap3dBrushChanged` without asking the tool.
2. One session brush serves the paint tool, the palette and the Rust and
   C# facades. Tile ids are at least -1, orientations below 24, and the
   floor axis one of `CellAxis::ALL`.
3. The tile data query decodes base64 `TileData3D` bytes, or authored
   source, runs one typed operation and returns a value or the encoded
   bytes. The managed editor's `EditorTileData3D` edits cells through it.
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

- `acacia-editor-protocol` always; `acacia-editor-rs`, `acacia-script-rs`,
  `serde`, `serde_json`, `thiserror` (`plugin`); `acacia-editor`,
  `acacia-asset`, `acacia-loader`, `base64` (`host`);
  `acacia-editor-host`, `acacia-ecs`, `acacia-mesh`, `acacia-node`
  (`world-view`); `acacia-tilemap3d` (default features off, plus
  `authoring` for `host` and `render-3d` for `world-view`);
  `acacia-editor-build` to build.
- Dependents: `acacia-editor-app` (`plugin`, `host`, `world-view`),
  `acacia-editor-cli` and `acacia-editor-cdylib` (`host`).

## Features

- `plugin` (default): `Tilemap3DBrush` and the palette.
- `routes`: the route specs alone. `host`: `routes` and their handlers.
- `world-view`: the World View stage, asset status and picking; with
  `host`, the tileset from a model. The node dependency uses the reference
  codec to read packed model instances.

## Testing

- `src/tests/host.rs`, `src/tests/brush.rs`: invariant 1 and the facade
  against a fake host.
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
- `Tilemap3DBrush::current` for editor plugins.
