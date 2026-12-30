# acacia-terrain3d-import

The asset-pipeline importers, source-image conversion library and CLI for
3D terrains: bakes `.acaciadata` `acacia.terrain.terraindata` assets,
converts heightmap, splatmap, hole-mask and detail images into typed
`.terrain-tile` payloads for `acacia-terrain`'s `TerrainTileDataLoader`, and
imports pre-encoded `.terrain-tile` files.

Package: `acacia-terrain3d`. Zone: tooling.

## Responsibilities

- Registers `TerrainDataImporter` (typed `.acaciadata`) and
  `TerrainTileImporter` (`.terrain-tile`), and supplies the terrain half of
  `acacia-rendering-import`'s image importer.
- Decodes and validates terrain source images, builds one
  `TerrainTileData`, derives its mips and normal map, encodes it, and
  splits master images into `N x N` edge-sharing tile grids. The asset
  importer and the CLI share this one conversion path (`tile_import`).
- Holds no runtime format: `TerrainData`, `StoredTerrainData`,
  `TerrainTileData`, `encode_tile` and `rebuild_derived_tile_data` belong to
  `acacia-terrain`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register`, `terrain_image_importer` and `pub mod tile_import` |
| `src/terrain_asset_importer.rs` | `TerrainDataImporter` (`TypedDataImporter` for `acacia.terrain.terraindata`) |
| `src/terrain_data_importer.rs` | `TerrainTileImporter`, `TerrainSourceImageImporter`, split output |
| `src/tile_import.rs` | `import_tile`, per-map encoders, `split_master_image`, `resolve_r32_height_range`, `ImportError` |
| `src/main.rs` | The `acacia-terrain3d-import` `clap` CLI: one tile, or `--split` |

## Key types

- `TerrainDataImporter`: `TypedDataImporter` for `acacia.terrain.terraindata`
  `.acaciadata` files; resolves layer texture and tile references during
  analysis and emits only layer textures as output dependencies so runtime
  streaming loads tiles on demand.
- `TerrainTileImporter`: the `terrain-tile` importer of the
  `acacia-terrain3d` package, algorithm
  `TERRAIN_TILE_IMPORTER_ALGORITHM`, no settings.
- `TerrainSourceImageImporter`: the crate-private
  `acacia_rendering_import::TerrainImageImporter` that the image importer
  calls for images whose kind is terrain.
- `TileImportInput`: decoded images plus tile coordinate, resolution,
  `HeightmapFormat`, parent height range, tile size and optional R32
  range.
- `ImportError`: every decode, size, range and encode failure.

## Flow

1. Analyze declares the splatmaps, hole mask and detail map, resolved
   next to the heightmap, as source inputs, so editing one reimports.
2. Execute loads the images, resolves the R32 range for `R32Float` only,
   and runs `tile_import::import_tile` (which runs
   `rebuild_derived_tile_data` before `encode_tile`).
3. One tile is written with `acacia_import_core::typed::write_payload`.
   With `split` above 1, tile (0, 0) is the primary output and the rest
   are subassets whose fragment names the tile coordinate, offset by the
   settings' tile coordinates.

## Invariants and decisions

1. Resolution checks match the runtime loader: at least 2, at most
   `MAX_RESOLUTION`, and `is_power_of_two_plus_one_resolution`. A split is
   at most `MAX_GRID_AXIS`, and its master must be
   `1 + split * (resolution - 1)` pixels a side, so neighbours share edges.
2. Source conventions: 8-bit heights scale by 257 to 16-bit, colour
   sources read red; `R32Float` writes absolute heights unless an R32
   range remaps them, and that range is both ends or none. A hole is a
   pixel above the threshold (default 127). At most four splatmaps.
3. The tile importer copies the source unchanged and rejects any
   extension but `terrain-tile`; its output is typed as `TerrainTileData`.
4. A split import has exactly one primary output, keyed by the source
   asset id, as the import pipeline requires.
5. Conversion functions take decoded images and return bytes; only
   `load_image`, the importer and the CLI touch disk.

## Dependencies

- `acacia-terrain` (`terrain3d`, `authoring`), `acacia-binary`,
  `acacia-rendering-import`, `acacia-import-core`, `acacia-import-support`,
  `acacia-asset` (`authoring`), `acacia-core`, `clap`, `glam`, `image`,
  `serde`, `thiserror`.
- Dependent: `acacia-import` (its `acacia-terrain3d` feature).

## Testing

- `src/tests/terrain_asset_importer/mod.rs`: `TerrainDataImporter` round
  trips through `TerrainDataLoader`, omits tiles from output dependencies
  while keeping them in analysis dependencies, and rejects invalid entries.
- `src/tests/terrain_data_importer/mod.rs`: an R32 source import matches
  a direct `import_tile`; tile files are typed for the runtime loader.
- `src/tests/tile_import/mod.rs`: format encoding, mask thresholds,
  resolution and split rejection, R32 range pairing, settings limits
  against the runtime loader, and decode round trips.
- Steps: `breadth.acacia-terrain3d-import`.

## Entry points

- `register` and `terrain_image_importer`, called by
  `crates/acacia-import/src/worker/builtins/packages.rs` when the terrain
  package is on; without it the image importer has no terrain half.
- The `acacia-terrain3d-import` binary; with `--split` it writes one file
  per tile, its name suffixed with the tile coordinate, and ignores
  `--tile-x` and `--tile-y`.
