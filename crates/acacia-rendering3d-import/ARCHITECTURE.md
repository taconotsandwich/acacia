# acacia-rendering3d-import

The importers of the `acacia-rendering3d` package: baked lighting
`.acaciadata` sources and pre-encoded `.mesh` files.

Package: `acacia-rendering3d`. Zone: tooling.

## Responsibilities

- Turns the TOML source form of the three baked lighting assets into
  their validated typed payloads, and copies `.mesh` files into the asset
  cache typed as a mesh.
- Owns no asset type and no format: `acacia-light3d` defines and
  validates the lighting data, `acacia-mesh` the mesh payload.

## Layout

| Module | Responsibility |
|---|---|
| `lighting` | `LightingDataImporter`, one `TypedDataImporter` per name in `LIGHTING_DATA_TYPE_NAMES` (`acacia.light3d.reflectionprobedata`, `acacia.light3d.probevolumedata`, `acacia.light3d.lightmapdata`) |
| `mesh_importer` | `MeshImporter`, the `mesh` source importer |

## Key types

- `MeshImporter`: copies the source bytes unchanged and types the result
  `acacia.mesh.mesh`, the type the glTF importer emits, so editor-made
  primitives load through the normal asset pipeline.

## Invariants and decisions

1. A lighting source passes through `from_source` and `encode` of its
   `acacia-light3d` type, so an import never publishes a payload the
   runtime loader would refuse.
2. `.mesh` files are already in the typed payload envelope
   (`encode_mesh` in `acacia-mesh`), so the importer does no decoding.

## Dependencies

- `acacia-light3d` (`authoring`) for the lighting types,
  `acacia-import-core` for the registry and typed-data seam,
  `acacia-asset` (`authoring`), `acacia-core`.
- Dependent: `acacia-import`, behind its `acacia-rendering3d` feature.

## Testing

- `src/tests/`: each lighting type publishes its typed payload, and the
  mesh importer copies bytes typed as a mesh; fixtures come from
  `acacia-import-test-support` in temporary directories.
- Steps: `breadth.acacia-rendering3d-import`.

## Entry points

- `register`, called by the import worker in `acacia-import` when the
  `acacia-rendering3d` package is on.
