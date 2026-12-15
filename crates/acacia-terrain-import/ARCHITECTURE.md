# acacia-terrain-import

Converts terrain source images (heightmap, splatmaps, hole mask, detail
density) into the typed `.terrain-tile` payload that `acacia-terrain`'s
`TerrainTileDataLoader` reads, as a library and the `acacia-terrain-import` CLI.

Package: `acacia-terrain3d`. Zone: tooling.

## Responsibilities

- Decodes and checks source images, builds one `TerrainTileData`, derives its
  mips and normal map, and encodes it. The importer and the CLI share this
  one path.
- Splits a master image into an `N x N` grid of edge-sharing tiles.
- Holds no tile format: `TerrainTileData`, `encode_tile` and
  `rebuild_derived_tile_data` are `acacia-terrain`'s.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `import_tile`, `encode_heightmap_image` and the other per-map encoders, `split_master_image`, `resolve_r32_height_range`, `terrain_image_import_settings`, `ImportError` |
| `src/main.rs` | The `clap` CLI: one tile, or `--split` |
| `src/tests/lib/` | Library tests |

## Key types

- `TileImportInput`: decoded images plus tile coordinate, resolution,
  `HeightmapFormat`, the parent height range and tile size (to bake
  normals) and the optional R32 range.
- `ImportError`: every decode, size, range and encode failure.

## Invariants and decisions

1. Resolution checks match the runtime loader: at least 2, at most
   `MAX_RESOLUTION`, and `is_power_of_two_plus_one_resolution`. A split is
   at most `MAX_GRID_AXIS`, and its master must be
   `1 + split * (resolution - 1)` pixels a side, so neighbours share edges.
2. `import_tile` runs `rebuild_derived_tile_data` before `encode_tile`,
   so every written tile carries its mip chain and normal map.
3. Source conventions: 8-bit heights scale by 257 to 16-bit, colour
   sources read red; `R32Float` writes absolute heights unless an R32 range
   remaps them, and that range is both ends or none. A hole is a pixel
   above the threshold (default 127). At most four splatmaps.
4. Conversion functions take decoded images and return bytes; only
   `load_image` and the CLI touch disk.

## Dependencies

- `acacia-terrain` (`terrain3d`, `authoring`: the tile encoder without
  GPU code), `acacia-import-support`, `acacia-core`, `clap`, `glam`,
  `image`, `thiserror`.
- Dependent: `acacia-terrain3d-import`.

## Testing

- `src/tests/lib/mod.rs`: format encoding, mask thresholds, resolution and
  split rejection, R32 range pairing, settings limits against the runtime
  loader, and decode round trips.
- Steps: `breadth.acacia-terrain-import`.

## Entry points

- The `acacia-terrain-import` binary; with `--split` it writes one file
  per tile, its name suffixed with the tile coordinate, and ignores
  `--tile-x` and `--tile-y`.
- `import_tile`, `load_image`, `split_master_image` and
  `resolve_r32_height_range`, called by `acacia-terrain3d-import`.
