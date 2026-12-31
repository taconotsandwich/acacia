# acacia-terrain3d-editor

The editor side of 3D terrain: asset creation for `acacia.terrain.terraindata`
assets and their initial `.terrain-tile` grids, plus the Asset Browser Create
menu entry in the editor shell.

Package: `acacia-terrain3d`. Zone: tooling.

## Responsibilities

- Registers `NewAssetProvider` and `NewAssetTemplateProvider` for `"terrain3d"`
  in the editor registry (`host`).
- Creates a ready-to-stream flat 4 x 4 grid of 64 m `r16_unorm` terrain tiles
  and the referencing `.acaciadata` asset in one journaled undo step so undo
  removes all 17 files and redo restores all 17 files with identical `AssetId`s.
- Exposes the `"New 3D Terrain"` Asset Browser Create item when the open project
  enables `acacia-terrain3d` (`shell`).
- Holds no terrain runtime streaming, sampling, rendering, or import logic:
  encoding and sampling live in `acacia-terrain`, and importing lives in
  `acacia-terrain3d-import`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `PACKAGE`, `PLUGIN_NAME`, `register` |
| `src/create.rs` (`host`) | Default 4 x 4 x 64 m constants, exact stored-height helper, flat tile encoder, TOML formatter, `create_terrain3d_asset`, `NEW_ASSET`, `NEW_TEMPLATE` |
| `src/shell.rs` (`shell`) | `ASSET_CREATE_ITEMS` slice entry emitting `("asset:terrain3d", "New 3D Terrain")` |
| `build.rs` | Exports `acacia_*` symbols from Linux test binaries for CoreCLR integration tests |

## Key types

- `NEW_ASSET` (`NewAssetProvider`) and `NEW_TEMPLATE`
  (`NewAssetTemplateProvider`): package registry entries for `"terrain3d"`
  creation under `assets/terrains/`.

## Flow

Editor hosts call `register` with their `EditorRegistry`. Under `host` it adds
`NEW_ASSET` and `NEW_TEMPLATE`. When the user chooses `"New 3D Terrain"` from
the Asset Browser Create menu (registered in `ASSET_CREATE_ITEMS` under
`shell`), `EditorSession::create_and_select_asset` dispatches to
`create_terrain3d_asset`. That builds all 16 flat `.terrain-tile` payloads
(`assets/terrains/<stem>/<stem>-x<x>-y<y>.terrain-tile`), writes and imports
them in one `ImportTransaction` via `create_project_assets_journaled`, writes
`assets/terrains/<stem>.acaciadata` referencing the 16 assigned `AssetId`s in
the same transaction, and commits one `AssetFilesystemOperation` to the edit
journal.

## Invariants and decisions

1. Creation refuses a project that does not enable `acacia-terrain3d`.
2. A new terrain is always 4 x 4 tiles of 64 m (256 m total), height range
   `-100.0..100.0`, 65 x 65 `r16_unorm`, so streaming and seams are exercised
   immediately.
3. All 17 files commit in one undo step; undo removes every tile file and the
   `.acaciadata` file, and redo restores them with the exact same `AssetId`s.
4. `host` never pulls in `acacia-editor-ui` or the script runtime, so
   `acacia-editor-cli` stays headless.
5. No `unsafe` code (`forbid(unsafe_code)`).

## Dependencies

- Always `acacia-editor-protocol`.
- With `host`: `acacia-core`, `acacia-editor`, `acacia-terrain` (`terrain3d`,
  `authoring`), `glam`.
- With `shell`: `host`, `acacia-editor-ui`, `linkme`.
- Dependents: `acacia-editor-app` (`host`, `shell`), `acacia-editor-cli`
  (`host`).

## Features

- No default features; `register` then adds nothing.
- `host`: terrain creation logic and editor registry providers.
- `shell`: `host` plus the Asset Browser Create menu entry.

## Testing

- `tests/integration/` (needs `host`): package linkage (`linkage`), 4 x 4
  creation with ID-preserving undo/redo and rename/delete reference warnings
  (`authoring`), and C# Play + packed-bundle height-sampling proofs
  (`csharp_proofs`).
- Steps: `breadth.acacia-terrain3d-editor` (`host`, `shell`, `import-worker`,
  `dotnet-toolchain`).

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs` and
  `crates/acacia-editor-cli/src/package_editors.rs`.
- `create::create_terrain3d_asset`, `create::build_flat_tile_bytes`,
  `create::exact_stored_height`, `create::exact_default_flat_height`.
