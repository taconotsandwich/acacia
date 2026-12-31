# acacia-rendering3d-import

The importers of the `acacia-rendering3d` package: baked lighting
`.acaciadata` sources, ANSI/IES LM-63 `.ies` photometric profiles, and
pre-encoded `.mesh` files.

Package: `acacia-rendering3d`. Zone: tooling.

## Responsibilities

- Turns the TOML source form of the three baked lighting assets into
  their validated typed payloads, bakes Type C `.ies` files into linear
  `ImageFormat::Rgba8` ATEX textures (`acacia.image.texture`), and copies
  `.mesh` files into the asset cache typed as a mesh.
- Owns no asset type and no format: `acacia-light3d` defines and
  validates the lighting data and IES RGBA8 layout, `acacia-image` the
  ATEX container, and `acacia-mesh` the mesh payload.

## Layout

| Module | Responsibility |
|---|---|
| `ies_importer` | `IesImporter`, parses LM-63 Type C `.ies` files (lossy Latin-1 headers, strict ASCII numeric data, bounded counts) and bakes linear RGBA8 ATEX textures via `acacia_light3d::engine::encode_ies_rgba8` and `acacia_import_support::compression::bake_atex_texture` |
| `lighting` | `LightingDataImporter`, one `TypedDataImporter` per name in `LIGHTING_DATA_TYPE_NAMES` (`acacia.light3d.reflectionprobedata`, `acacia.light3d.probevolumedata`, `acacia.light3d.lightmapdata`) |
| `mesh_importer` | `MeshImporter`, the `mesh` source importer |

## Key types

- `IesImporter`: parses LM-63 vertical/horizontal angle tables with
  axial, quadrant, half and full symmetry expansion, normalizes candela
  values, and emits a single-mip linear `Rgba8` ATEX texture with no sRGB
  decode.
- `MeshImporter`: copies the source bytes unchanged and types the result
  `acacia.mesh.mesh`, the type the glTF importer emits, so editor-made
  primitives load through the normal asset pipeline.

## Invariants and decisions

1. A lighting source passes through `from_source` and `encode` of its
   `acacia-light3d` type, so an import never publishes a payload the
   runtime loader would refuse.
2. `.mesh` files are already in the typed payload envelope
   (`encode_mesh` in `acacia-mesh`), so the importer does no decoding.
3. `.ies` imports encode data through `acacia_light3d::engine::encode_ies_rgba8`
   as uncompressed single-mip `ImageFormat::Rgba8` so the GPU upload
   reads exact 16-bit normalized candela values via `decode_ies_rgba8`.

## Dependencies

- `acacia-light3d` (`authoring`) for the lighting types and IES layout,
  `acacia-import-support` (`texture`) for `bake_atex_texture`,
  `acacia-image` for `Texture::TYPE_NAME`,
  `acacia-import-core` for the registry and typed-data seam,
  `acacia-asset` (`authoring`), `acacia-core`.
- Dependent: `acacia-import`, behind its `acacia-rendering3d` feature.

## Testing

- `src/tests/`: each lighting type publishes its typed payload, IES
  profiles round-trip through `ImageLoader` and `decode_ies_rgba8`, and
  the mesh importer copies bytes typed as a mesh; fixtures come from
  `acacia-import-test-support` in temporary directories.
- Steps: `breadth.acacia-rendering3d-import`.

## Entry points

- `register`, called by the import worker in `acacia-import` when the
  `acacia-rendering3d` package is on.
