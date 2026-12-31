# acacia-tilemap2d-import

The asset-pipeline importers for 2D tilemaps: tileset descriptors over a
source image, Tiled maps and tilesets, and pre-encoded tile data, baked
into the `Tileset2D`, `TileData2D` and node outputs `acacia-tilemap` loads.

Package: `acacia-tilemap`. Zone: tooling.

## Responsibilities

- Registers three importers: `TilesetImporter` (`tilesetimport`),
  `TiledMapImporter` (`tmx`, `tmj`) and `TileDataImporter` (`tile-data`).
- Parses Tiled maps and tilesets in both their XML and JSON forms.
- Slices a tileset image into tiles, packs the atlas texture, bakes an
  optional companion normal map as a linear straight-alpha texture, and emits
  its sprites, `TextureAtlas` and `Tileset2D`.
- Holds no tile format: `Tileset2D`, `TileData2D`, `TileCell2D` and the stored
  tileset types are `acacia-tilemap`'s.

## Layout

| Module | Responsibility |
|---|---|
| `tileset_importer` | `TilesetImporter`: grid, explicit or Tiled-metadata slicing of a sibling image |
| `tileset_settings`, `tileset_slicing` | The `.tilesetimport` schema and its layered merge (`merge_with_defaults`); `slice_grid`, `slice_explicit`, `to_stored_tileset` |
| `tiled_map` (`tmx`, `tmj`, `common`), `tiled_tileset` (`tsx`, `tsj`), `tiled_object` | Tiled parsers into `TiledMap`, `TiledTileset` and `TiledObject` |
| `tiled_tileset_emit` | One Tiled tileset's texture, sprites, atlas and `Tileset2D`, for both importers |
| `tiled_map_importer` | `TiledMapImporter`; `tilesets`, `tile_layers` and `validation` |
| `tile_data_importer` | `TileDataImporter` |
| `scene_tiles` | The scene and draw a tile names in a descriptor or a Tiled tile property, declared in analysis and stored on the tileset |

## Key types

- `TilesetImporter`, `TiledMapImporter`: aggregate importers. Their
  analysis declares the sibling image or the Tiled tileset files and
  images as source inputs, so editing one reimports.
- `TileDataImporter`: a source importer that checks `TileData2D` bytes and
  copies them unchanged.
- `TilesetImportSettings`: the merged descriptor; the active platform's
  table overrides `[texture]` and `[tileset]`, which override defaults.

## Flow

1. A Tiled map is parsed by content (JSON or XML; base64 layer data may be
   zlib, gzip or zstd compressed) and checked by `validate_supported_map`.
2. Each embedded or external tileset is emitted under subasset keys named
   by its first GID, with a fixed texture baseline; a sibling `<stem>_n` or
   `<stem>_normal` image (or `[texture] normal_map` on `.tilesetimport`)
   emits a linear normal-map subasset recorded on `StoredTileset2D.normal_atlas`
   and as an analysis source input.
3. Each tile layer is split by tileset: one `TileData2D` per layer and
   tileset pair that has cells, keeping Tiled's flip flags in `TileCell2D`.
4. The primary output is a packed node file: a root, one `Tilemap2D` child
   per tile layer slice, and one child per object, with a `Collider2D` for
   boxes, circles, polygons and polylines. A layer's `tintcolor`
   (`#RRGGBB` or `#AARRGGBB`) is the `Color` of its slices; a layer
   without one leaves the field out, so it reads as white.

## Invariants and decisions

1. Orthogonal, isometric, staggered and hexagonal maps import, each to
   the `TilemapProjection` of its name; `staggeraxis`, `staggerindex` and
   `hexsidelength` land on the `Tilemap2D`, with Tiled's defaults when
   absent. Infinite maps, hidden or translucent layers, hidden objects,
   the hexagonal 120-degree rotation flag, which `TileCell2D` cannot hold,
   flipped tile objects and non-circular ellipses fail the import.
2. Orthogonal rows are reversed for the engine's +Y-up grid; isometric,
   staggered and hexagonal rows keep their order, as those projections map
   rows down-screen, so the stagger index keeps naming the same rows.
3. Every GID in a tile layer must resolve to a tileset, or the import
   fails.
4. Node and subasset ids derive from the source asset id and fixed
   fragments, so an unchanged reimport keeps every id and hash.
5. Tiled tile collision objects become tile collision, objects of class
   `navigation` become navigation polygons, and objects of class `occluder`
   become 2D shadow occluder polygons; an unsupported or degenerate shape
   is skipped with a warning. Object properties are not emitted. Tiled
   `wangsets` (`corner`, `edge`, `mixed`), `<transformations>`, and tile
   `probability` emit into `StoredTileset2D.auto_tile_sets` and per-tile
   `StoredAutoTile` (boundary sets in Acacia peering order); a tile listed in
   multiple Wang sets keeps the first and logs a warning naming the tile id
   and both set names.
6. Explicit slicing needs `cell_size`, since sprite rectangles may be
   larger than the cell.
7. A tile names its scene by `[[tile]] scene` (an asset id or key) or by
   the Tiled tile property `acacia.scene` (a string reference, or a file
   beside the tileset); `draw` and `acacia.draw` say whether it still
   draws. Analysis resolves each scene into an import dependency. A scene
   that names no asset fails the import with its tile id, and so does a
   project `.acacia` file that does not hold exactly one root. What
   another importer makes is judged when the tilemap spawns it.

## Dependencies

- `acacia-tilemap` (`tilemap2d`, `authoring`, default features off),
  `acacia-tilemap-core`, `acacia-import-core`, `acacia-import-support` (`sprite`, `texture`),
  `acacia-asset`, `acacia-node`, `acacia-binary`, `acacia-api-desc`
  (`authoring`), `acacia-image`, `acacia-render2d` (`asset-data`),
  `acacia-core`; `quick-xml`, `serde_json`, `toml`, `base64`, `flate2`,
  `zstd` and `image` for the formats.
- Dependent: `acacia-import` (its `acacia-tilemap` feature).

## Testing

- `src/tests/` has a module per source module: Tiled parsing and
  validation and the stagger fields, embedded, external and multiple
  tilesets, object layers, projection rows and stagger on both axes and
  indices, layer tint, also on a hexagonal map, companion normal-map
  discovery and emission, reimport stability, tileset settings and slicing,
  and scene tiles through both importers.
- `tests/integration/tiled_full_pipeline.rs` imports a Tiled map and loads
  its node file with the `Tilemap2D` and `Collider2D` descriptors. It checks
  the emitted version against `acacia_node::NODE_FILE_FORMAT`.
- Steps: `breadth.acacia-tilemap2d-import`.

## Entry points

- `register`, called by
  `crates/acacia-import/src/worker/builtins/packages.rs` when the
  `acacia-tilemap` package is enabled.
- The `tiled_map`, `tiled_tileset`, `tileset_settings` and
  `tileset_slicing` modules are public for tests and tools.
