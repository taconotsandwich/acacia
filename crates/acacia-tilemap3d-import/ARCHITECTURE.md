# acacia-tilemap3d-import

The asset-pipeline importer for 3D tilemap cells: it bakes authored
`acacia.tilemap.tiledata3d` sources into the `TileData3D` payload the
runtime loads.

Package: `acacia-tilemap3d`. Zone: tooling.

## Responsibilities

- Registers one typed-data importer, for the `acacia.tilemap.tiledata3d`
  type of `.acaciadata` sources.
- Holds no cell format or validation: parsing and encoding are
  `acacia-tilemap3d`'s `TileData3D::from_source` and `engine::tile_data_3d_to_bytes`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register` |
| `src/tiledata3d.rs` | `TileData3DImporter` and `TILE_DATA_3D_TYPE_NAME` |

## Key types

- `TileData3DImporter`: the crate-private `TypedDataImporter` for
  `acacia.tilemap.tiledata3d`. It parses the source, encodes the canonical
  payload and writes it as the one output with `write_single_output`.

## Invariants and decisions

1. The source passes the runtime's cell validation, so a bad orientation
   fails the import and writes no output.
2. The baked payload decodes to the same cells as the source, and the
   source file is left as it was.
3. With the package off, `acacia-import-core` keeps the type reserved:
   `UnavailableTypedData` fails the import with an error naming
   `acacia-tilemap3d`, rather than baking the source as generic typed data.

## Dependencies

- `acacia-tilemap3d` (`authoring`, default features off),
  `acacia-import-core`, `acacia-asset` (`authoring`).
- Dependent: `acacia-import` (its `acacia-tilemap3d` feature).

## Testing

- `src/tests/tiledata3d/mod.rs`: a source bakes to a payload with the
  same cells; bad cells, a binary file given as the source and the package
  being off each fail without output.
- Steps: `breadth.acacia-tilemap3d-import`.

## Entry points

- `register`, called by
  `crates/acacia-import/src/worker/builtins/packages.rs` when the
  `acacia-tilemap3d` package is enabled.
