# acacia-terrain3d-import

The asset-pipeline importers for 3D terrain tiles: one takes pre-encoded
`.terrain-tile` files, the other turns a terrain source image into tiles
through `acacia-terrain-import`.

Package: `acacia-terrain3d`. Zone: tooling.

## Responsibilities

- Registers `TerrainTileImporter` and supplies the terrain half of
  `acacia-rendering-import`'s image importer.
- Maps importer settings and source paths onto `acacia-terrain-import`
  and writes its bytes as typed `TerrainTileData` outputs. Holds no conversion
  logic.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register` and `terrain_image_importer` |
| `src/terrain_data_importer.rs` | `TerrainTileImporter`, `TerrainSourceImageImporter`, split output |

## Key types

- `TerrainTileImporter`: the `terrain-tile` importer of the
  `acacia-terrain3d` package, `ImportStage::Source`, algorithm
  `TERRAIN_TILE_IMPORTER_ALGORITHM`, no settings.
- `TerrainSourceImageImporter`: the crate-private
  `acacia_rendering_import::TerrainImageImporter` that the image importer
  calls for images whose kind is terrain.

## Flow

1. Analyze declares the splatmaps, hole mask and detail map, resolved
   next to the heightmap, as source inputs, so editing one reimports.
2. Execute loads the images, resolves the R32 range for `R32Float` only,
   and runs `import_tile`.
3. One tile is written with `acacia_import_core::typed::write_payload`.
   With `split` above 1, tile (0, 0) is the primary output and the rest
   are subassets whose fragment names the tile coordinate, offset
   by the settings' tile coordinates.

## Invariants and decisions

1. The tile importer copies the source unchanged and rejects any
   extension but `terrain-tile`; its output is typed as `TerrainTileData`.
2. A split import has exactly one primary output, keyed by the source
   asset id, as the import pipeline requires.

## Dependencies

- `acacia-terrain-import`, `acacia-terrain` (`source`),
  `acacia-rendering-import`, `acacia-import-core`,
  `acacia-import-support`, `acacia-asset` (`authoring`), `acacia-core`,
  `glam`, `image`.
- Dependent: `acacia-import` (its `acacia-terrain3d` feature).

## Testing

- `src/tests/terrain_data_importer/mod.rs`: an R32 source import matches
  a direct `import_tile`; tile files are typed for the runtime loader.
- Steps: `breadth.acacia-terrain3d-import`.

## Entry points

- `register` and `terrain_image_importer`, called by
  `crates/acacia-import/src/worker/builtins/packages.rs` when the terrain
  package is on; without it the image importer has no terrain half.
