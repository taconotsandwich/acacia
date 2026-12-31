# acacia-terrain3d-editor

The editor side of 3D terrain: asset creation for `acacia.terrain.terraindata`
assets and their initial `.terrain-tile` grids, the undoable
`Acacia.Editor.Session.Terrain3D.ApplyBrush` route and host handler, and the
Asset Browser Create menu entry in the editor shell.

Package: `acacia-terrain3d`. Zone: tooling.

## Responsibilities

- Declares `Acacia.Editor.Session.Terrain3D.ApplyBrush` (`routes`) and serves
  it on `EditorSession` (`host`).
- Registers `NewAssetProvider` and `NewAssetTemplateProvider` for `"terrain3d"`
  in the editor registry (`host`).
- Creates a ready-to-stream flat 4 x 4 grid of 64 m `r16_unorm` terrain tiles
  and the referencing `.acaciadata` asset in one journaled undo step so undo
  removes all 17 files and redo restores all 17 files with identical `AssetId`s.
- Converts world-space brush edits through the target node's 3D world transform
  chain and `WorldOriginXZ`, applies height, smooth, flatten, paint, and hole
  operations seamlessly across tile borders, rebuilds heightmap mips and
  border-continuous normals, and commits all affected `.terrain-tile` files in
  one atomic `AssetFilesystemOperation`.
- Exposes the `"New 3D Terrain"` Asset Browser Create item when the open project
  enables `acacia-terrain3d` (`shell`).
- Holds no terrain runtime streaming, sampling, rendering, or import logic:
  encoding and sampling live in `acacia-terrain`, and importing lives in
  `acacia-terrain3d-import`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `PACKAGE`, `PLUGIN_NAME`, `register` |
| `src/routes.rs` | `Terrain3DRoute::ApplyBrush`, `PACKAGE_ROUTES` (order 23), `UNDOABLE_TERRAIN3D_ROUTES` |
| `src/host.rs` (`host`) | `PackageRouteHandler` argument parsing, Play refusal, dispatch to `brush::apply_brush` |
| `src/brush/` (`host`) | `BrushCommand`, `BrushOperation`, `PLAY_REFUSAL_MESSAGE`, world-to-local transform conversion, multi-tile seamless sculpt/paint/hole execution and atomic commit |
| `src/create.rs` (`host`) | Default 4 x 4 x 64 m constants, exact stored-height helper, flat tile encoder, TOML formatter, `create_terrain3d_asset`, `NEW_ASSET`, `NEW_TEMPLATE` |
| `src/shell.rs` (`shell`) | `ASSET_CREATE_ITEMS` slice entry emitting `("asset:terrain3d", "New 3D Terrain")` |
| `build.rs` | Exports `acacia_*` symbols from Linux test binaries for CoreCLR integration tests |

## Key types

- `Terrain3DRoute`: route group registered at `order` 23 (and in
  `UndoableRoutes`), exposing `Acacia.Editor.Session.Terrain3D.ApplyBrush`.
- `BrushCommand`, `BrushOperation`: validated world-space brush parameters for
  `setHeight`, `addHeight`, `smooth`, `flatten`, `paint`, and `setHole`.
- `NEW_ASSET` (`NewAssetProvider`) and `NEW_TEMPLATE`
  (`NewAssetTemplateProvider`): package registry entries for `"terrain3d"`
  creation under `assets/terrains/`.

## Flow

1. Creation: `EditorSession::create_and_select_asset` calls
   `create_terrain3d_asset`, which writes and imports all 16 flat
   `.terrain-tile` files and `assets/terrains/<stem>.acaciadata` in one
   `ImportTransaction` via `create_project_assets_journaled`.
2. Brush editing: `Acacia.Editor.Session.Terrain3D.ApplyBrush` refuses Play
   mode with `PLAY_REFUSAL_MESSAGE`, resolves the node's 3D world transform
   chain and `TerrainData` asset from `ProjectImportStore`, loads every
   overlapping `.terrain-tile` (plus border neighbors for cross-tile smooth
   and normal baking), applies the brush, rebuilds mips and border-continuous
   normals, and commits all changed tiles atomically through
   `rewrite_project_assets_journaled`.

## Invariants and decisions

1. Creation and editing refuse a project that does not enable `acacia-terrain3d`.
2. Every brush edit refuses Play mode with `PLAY_REFUSAL_MESSAGE` and works
   again immediately once Play stops without reloading.
3. Multi-tile edits are all-or-nothing: a missing or corrupt tile file errors
   naming it without modifying sibling tiles, and a brush touching zero
   authored tiles is an error.
4. World-space brush position, radius, and vertical height/delta convert once
   in Rust through the full 3D node transform chain plus `WorldOriginXZ`;
   zero, singular, or non-finite scales are refused.
5. Cross-border height and smooth edits evaluate on global integer vertex
   indices and bake normals with `NeighborHeightmaps` so shared tile seams
   have zero height or normal steps.
6. `host` never pulls in `acacia-editor-ui` or the script runtime, so
   `acacia-editor-cli` and `acacia-editor-cdylib` stay headless.
7. No `unsafe` code (`forbid(unsafe_code)`).

## Dependencies

- Always `acacia-editor-protocol`.
- With `host`: `acacia-asset` (`authoring`), `acacia-binary`, `acacia-core`,
  `acacia-editor`, `acacia-terrain` (`terrain3d`, `authoring`), `glam`.
- With `shell`: `host`, `acacia-editor-ui`, `linkme`.
- Dependents: `acacia-editor-app` (`host`, `shell`), `acacia-editor-cli`
  (`host`), `acacia-editor-cdylib` (`host`).

## Features

- No default features; `register` then adds nothing.
- `routes`: route specifications and undoable-route registration.
- `host`: `routes`, terrain creation, and `ApplyBrush` host handler.
- `shell`: `host` plus the Asset Browser Create menu entry.

## Testing

- `tests/integration/` (needs `host`): package linkage (`linkage`), 4 x 4
  creation with ID-preserving undo/redo and rename/delete reference warnings
  (`authoring`), full `ApplyBrush` contract (`brush_editing`), and C# Play +
  packed-bundle height-sampling proofs (`csharp_proofs`).
- Steps: `breadth.acacia-terrain3d-editor` (`host`, `shell`, `import-worker`,
  `dotnet-toolchain`), `replay.route-inventory-snapshot`.

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`,
  `crates/acacia-editor-cli/src/package_editors.rs`, and
  `crates/acacia-editor-cdylib/src/lib.rs`.
- `brush::apply_brush`, `brush::PLAY_REFUSAL_MESSAGE`,
  `create::create_terrain3d_asset`, `create::build_flat_tile_bytes`,
  `create::exact_stored_height`, `create::exact_default_flat_height`.
