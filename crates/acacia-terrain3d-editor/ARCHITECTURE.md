# acacia-terrain3d-editor

The editor side of 3D terrain: asset creation for `acacia.terrain.terraindata`
assets and their initial `.terrain-tile` grids, the undoable
`Acacia.Editor.Session.Terrain3D.ApplyBrush` and read-only
`Acacia.Editor.Session.Terrain3D.Query` routes, the Asset Browser Create menu
entry, and World View rendering, refresh, and picking integration.

Package: `acacia-terrain3d`. Zone: tooling.

## Responsibilities

- Declares `Acacia.Editor.Session.Terrain3D.ApplyBrush` and
  `Acacia.Editor.Session.Terrain3D.Query` (`routes`) and serves both on
  `EditorSession` and `EditorPanelSnapshot` (`host`).
- Registers `NewAssetProvider` and `NewAssetTemplateProvider` for `"terrain3d"`
  in the editor registry (`host`).
- Creates a ready-to-stream flat 4 x 4 grid of 64 m `r16_unorm` terrain tiles
  and the referencing `.acaciadata` asset in one journaled undo step so undo
  removes all 17 files and redo restores all 17 files with identical `AssetId`s.
- Converts world-space brush edits and raycast queries through the target
  node's 3D world transform chain and `WorldOriginXZ`, applies height, smooth,
  flatten, paint, and hole operations seamlessly across tile borders, rebuilds
  heightmap mips and border-continuous normals, and commits all affected
  `.terrain-tile` files in one atomic `AssetFilesystemOperation`.
- Exposes the `"New 3D Terrain"` Asset Browser Create item when the open project
  enables `acacia-terrain3d` (`shell`).
- Installs `TerrainPlugin3D` and `TerrainRenderPlugin3D` into the World View
  app, manages the transient editor camera `TerrainStreamingSource`, refreshes
  only changed or removed terrain assets, and picks active `Terrain3D` surfaces
  ignoring holes (`world-view`).
- Holds no terrain runtime streaming, sampling, rendering, or import logic:
  encoding and sampling live in `acacia-terrain`, and importing lives in
  `acacia-terrain3d-import`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `PACKAGE`, `PLUGIN_NAME`, `register` |
| `src/routes.rs` | `Terrain3DRoute::{ApplyBrush, Query}`, `PACKAGE_ROUTES` (order 23), `UNDOABLE_TERRAIN3D_ROUTES` |
| `src/raycast.rs` (`host`, `world-view`) | Shared `TerrainWorldRaycastHit` and AABB-clipped world-space `raycast_terrain_world` |
| `src/host.rs` (`host`) | `PackageRouteHandler` argument parsing, snapshot query dispatch, Play refusal, dispatch to `brush` |
| `src/brush/` (`host`) | `BrushCommand`, `BrushOperation`, `TerrainQuery`, `PLAY_REFUSAL_MESSAGE`, transform conversion, multi-tile sculpt/paint/hole editing and snapshot raycast queries |
| `src/create.rs` (`host`) | Default 4 x 4 x 64 m constants, exact stored-height helper, flat tile encoder, TOML formatter, `create_terrain3d_asset`, `NEW_ASSET`, `NEW_TEMPLATE` |
| `src/shell.rs` (`shell`) | `ASSET_CREATE_ITEMS` slice entry emitting `("asset:terrain3d", "New 3D Terrain")` |
| `src/world_view/` (`world-view`) | `TERRAIN3D_APP` stage (order 75), `TERRAIN3D_ASSETS` extension (order 35), `TERRAIN3D_PICKING` extension (order 85) |
| `build.rs` | Exports `acacia_*` symbols from Linux test binaries for CoreCLR integration tests |

## Key types

- `Terrain3DRoute`: route group registered at `order` 23 (with `ApplyBrush` in
  `UndoableRoutes`), exposing `Terrain3D.ApplyBrush` and `Terrain3D.Query`.
- `BrushCommand`, `BrushOperation`, `TerrainQuery`: validated world-space brush
  and raycast parameters.
- `TerrainWorldRaycastHit`: world-space ray intersection (`position`, `normal`,
  `distance`, `height`) shared by `world_view::picking` and `Terrain3D.Query`.
- `NEW_ASSET` (`NewAssetProvider`) and `NEW_TEMPLATE`
  (`NewAssetTemplateProvider`): package registry entries for `"terrain3d"`
  creation under `assets/terrains/`.

## Flow

1. Creation: `EditorSession::create_and_select_asset` calls
   `create_terrain3d_asset`, writing and importing 16 flat `.terrain-tile`
   files and `assets/terrains/<stem>.acaciadata` in one `ImportTransaction` via
   `create_project_assets_journaled`.
2. Brush editing and queries: `ApplyBrush` refuses Play mode with
   `PLAY_REFUSAL_MESSAGE`, resolves the node's 3D world transform chain and
   `TerrainData` asset from `ProjectImportStore`, edits overlapping tiles with
   border-continuous normals, and commits atomically through
   `rewrite_project_assets_journaled`. `Query` evaluates `raycast_terrain_world`
   read-only from the published `EditorPanelSnapshot`.
3. World View: `TERRAIN3D_APP` installs `TerrainPlugin3D` and
   `TerrainRenderPlugin3D`; `TERRAIN3D_ASSETS` attaches
   `TerrainStreamingSource` to the editor camera on `WorldViewSurface::Editor`,
   detaches it on `Runtime`, counts pending tile loads and GPU uploads, and
   reloads only tiles listed in `changed` or `removed`; `TERRAIN3D_PICKING`
   returns the nearest terrain hit along the pick ray.

## Invariants and decisions

1. Creation, editing, and queries refuse projects without `acacia-terrain3d`;
   the `world-view` feature is enabled only when `acacia-terrain3d` is linked.
2. Every brush edit refuses Play mode with `PLAY_REFUSAL_MESSAGE` and works
   again immediately once Play stops without reloading.
3. Multi-tile edits are all-or-nothing: a missing or corrupt tile file errors
   naming it without modifying sibling tiles, and a brush touching zero
   authored tiles is an error.
4. World-space brush edits, queries, and viewport picking share one world-to-
   terrain-local conversion (`WorldTransform3D` chain plus `WorldOriginXZ`);
   zero, singular, or non-finite scales are refused and terrain holes never hit.
5. Cross-border height and smooth edits evaluate on global integer vertex
   indices and bake normals with `NeighborHeightmaps` so shared tile seams
   have zero height or normal steps.
6. The transient editor camera `TerrainStreamingSource` lives only on the
   editor camera entity, is absent from authored scene data, and causes zero
   ECS writes on idle frames; `refresh_assets` touches only changed or removed
   terrain assets.
7. `host` never pulls in `acacia-editor-ui` or the script runtime, so
   `acacia-editor-cli` and `acacia-editor-cdylib` stay headless.
8. No `unsafe` code (`forbid(unsafe_code)`).

## Dependencies

- Always `acacia-editor-protocol`.
- With `host`: `acacia-asset` (`authoring`), `acacia-binary`, `acacia-core`,
  `acacia-editor`, `acacia-terrain` (`terrain3d`, `authoring`), `glam`.
- With `shell`: `host`, `acacia-editor-ui`, `linkme`.
- With `world-view`: `acacia-asset`, `acacia-core`, `acacia-ecs` (`std`,
  `dimension-3d`), `acacia-editor-host`, `acacia-loader` (`std`),
  `acacia-render3d`, `acacia-terrain` (`terrain3d`, `render-3d`), `glam`.
- Dependents: `acacia-editor-app` (`host`, `shell`, `world-view`),
  `acacia-editor-cli` (`host`), `acacia-editor-cdylib` (`host`),
  `acacia-world-view-integration` (`routes`, `host`, `world-view`).

## Features

- No default features; `register` then adds nothing.
- `routes`: route specifications and undoable-route registration.
- `host`: `routes`, terrain creation, `ApplyBrush`, and `Query` host handlers.
- `shell`: `host` plus the Asset Browser Create menu entry.
- `world-view`: World View plugins, streaming source, refresh, and picking.

## Testing

- `tests/integration/` (needs `host`): package linkage and `world-view`
  isolation (`linkage`), 4 x 4 creation with ID-preserving undo/redo
  (`authoring`), `ApplyBrush` contract (`brush_editing`), `Query` and
  `AbortOperationScope` rollback (`brush_query`), and C# Play + packed-bundle
  height-sampling proofs (`csharp_proofs`).
- Steps: `breadth.acacia-terrain3d-editor` (`host`, `shell`, `world-view`,
  `import-worker`, `dotnet-toolchain`), `gpu.world-view-rendering-terrain3d`,
  `replay.route-inventory-snapshot`.

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`,
  `crates/acacia-editor-cli/src/package_editors.rs`, and
  `crates/acacia-editor-cdylib/src/lib.rs`.
- `brush::apply_brush`, `brush::PLAY_REFUSAL_MESSAGE`,
  `raycast::raycast_terrain_world`, `create::create_terrain3d_asset`,
  `create::build_flat_tile_bytes`, `create::exact_stored_height`,
  `create::exact_default_flat_height`.
