# acacia-world-hydrate

Loads imported mesh and material artifacts straight into a live `World`,
for editor-time worlds that have no built runtime catalog.

Package: `acacia-rendering3d`. Zone: tooling.

## Responsibilities

- Fills the meshes of a world's `MeshFilter`s and `InstancedMeshRenderer`s
  and the materials its `MeshRenderer`s, `InstancedMeshRenderer`s,
  `BillboardRenderer`s and `Decal`s name from import-store artifacts the
  caller resolves, so a fresh project's imported assets draw before
  anything is packaged.
- Reloads and unloads meshes and their LOD subassets when imports change
  or disappear, and removes the materials it inserted.
- Reads no files and knows no import store: every byte comes through a
  caller's `acacia_loader::ArtifactReader`, which hears of each artifact
  that does not decode.

## Layout

| Module | Responsibility |
|---|---|
| `mesh` | `hydrate_mesh_assets`, `rehydrate_mesh_assets`, `remove_mesh_assets`: mesh handles and their LOD subassets |
| `material` | `hydrate_material_assets` and `clear_direct_hydrated_material_assets`: materials routed by their `type` header into the `MaterialStore`, then their textures |

## Key types

None.

## Flow

1. `hydrate_mesh_assets` decodes each unloaded `MeshFilter` and
   `InstancedMeshRenderer` mesh with `MeshLoader`, sets the handle loaded
   and rebuilds `lod_meshes` on `MeshFilter` from the LOD subassets,
   falling back to LOD geometry embedded in the base.
2. `hydrate_material_assets` reads each `MeshRenderer`,
   `InstancedMeshRenderer`, `BillboardRenderer` and `Decal` material
   missing from the `MaterialStore`, matches `PbrMaterial`,
   `StylizedMaterial`, `UnlitMaterial` and untyped scaffolds explicitly
   into `MaterialStore`, leaves `MaterialInstance` for the authored
   `AssetServer` path, reports any unknown or non-string `type` through
   `ArtifactReader::undecodable`, and loads texture dependencies through
   the texture reader.

## Invariants and decisions

1. Inactive entities hydrate too (`IncludeInactive`), so enabling one
   later needs no second pass.
2. Textures load onto the exact handles the material holds, since each
   loader makes its own handle per slot; bytes decode once per id. A
   missing or undecodable texture leaves the handle unloaded, and the
   renderer keeps its white fallback.
5. A mesh, material or texture whose bytes do not decode stays unloaded
   and goes back to the reader (`ArtifactReader::undecodable`), which may
   ask for its import again from source.
3. Materials already in the store are left untouched, and a
   `DirectHydratedMaterialIds` resource records which ids this crate
   inserted, so clearing them never removes materials a program inserted
   itself.
4. The interactive viewport and the offscreen screenshot renderer both
   hydrate here, so a screenshot shows what the viewport draws.

## Dependencies

- `acacia-render3d` (`MeshFilter`, `MeshRenderer`, `InstancedMeshRenderer`,
  `BillboardRenderer`, `Decal`), `acacia-render` (`MaterialInstance`),
  `acacia-mesh`, `acacia-material`, `acacia-image`, `acacia-loader` (with
  `lz4` and `zstd`), `acacia-binary`, `acacia-ecs`, `acacia-core`.
- Dependents: `acacia-rendering3d-editor` and `acacia-lightbake`
  (`scene`).

## Testing

- `src/tests/material`: albedo, extension and effect-mask textures,
  explicit unlit and untyped scaffold routing, `MaterialInstance` skip,
  unknown and non-string `type` rejection, idempotence, missing textures,
  rejected raw PNG artifacts, billboard and decal materials, and cleanup
  that keeps programmatic materials. `src/tests/mesh.rs`: external LOD
  subassets hydrate and reload.
- Steps: `breadth.acacia-world-hydrate`.

## Entry points

- The five public functions, called by the World View and imported-asset
  handling of `acacia-rendering3d-editor` and by the scene load of
  `acacia-lightbake`.
