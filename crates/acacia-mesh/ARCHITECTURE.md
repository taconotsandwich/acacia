# acacia-mesh

The CPU mesh asset: the `Mesh` type and its binary payload, the canonical
GPU vertex layout, primitive builders and LOD generation.

Package: `acacia-rendering3d`. Zone: runtime.

## Responsibilities

- Owns `Mesh` (positions, normals, UV sets, colours, tangents, indices,
  bounds, LOD levels), its typed payload (`encode_mesh`,
  `encode_mesh_with_lod_refs`) and `MeshLoader`.
- Owns `SurfaceVertex`, the one interleaved vertex every mesh uploads as,
  and the normal and tangent generation that fills what a mesh lacks.
- Builds the cube, sphere, plane and capsule primitives, and decimates
  LOD levels with `meshoptimizer-rs`.
- Uploads nothing to the GPU and registers no components; GPU meshes and
  `MeshFilter` belong to `acacia-render3d`.

## Layout

| Module | Responsibility |
|---|---|
| crate root | `Mesh`, the private `MeshPayload` forms, `encode_mesh`, `encode_mesh_with_lod_refs`, `bounds_from_positions`, `MeshPlugin` |
| `loader` | `MeshLoader`: decodes the typed payload of `acacia.mesh.mesh` |
| `vertex` | `SurfaceVertex`, `SURFACE_VERTEX_STRIDE`, `MeshVertexAttributes`, `generate_normals`, `generate_tangents`, `orthonormalize_tangent` |
| `primitives` | `cube_mesh`, `sphere_mesh`, `plane_mesh`, `capsule_mesh` |
| `lod` | `LodLevel`, `LodGroup` (`select` by screen coverage), `LodGenConfig`, `generate_lods` |
| `src/script.rs`, `src/engine.rs` | Opt-in script re-exports; engine-only `MeshData` construction, LOD/vertex-format accessors and GPU vertex packing |

## Key types

- `Mesh`: CPU geometry. `vertex_format` says which authored attributes
  exist; `surface_vertices` fills the rest, so every mesh draws through
  one pipeline layout.
- `SurfaceVertex`: position, normal, UV, colour, tangent and lightmap UV.
- `LodGroup`: LOD levels ordered highest detail first, each with the
  screen coverage below which it replaces the next finer level (the base
  mesh for the first).

## Invariants and decisions

1. `SurfaceVertex` matches `VertexInput` in `shaders/common/vertex.wgsl`,
   location by location; `vertex_buffer_layout` is the same for every
   `MeshVertexAttributes`, with defaults for missing attributes (white
   colour, zero UVs, generated tangents, and generated normals for a
   position-only mesh).
2. The lightmap UVs are the second UV set, and only when it covers every
   vertex (`lightmap_uvs`): material UVs rarely give each triangle its own
   texels.
3. LODs never nest: a level's own `lods` is empty. A payload either embeds
   the levels or lists only their thresholds (`encode_mesh_with_lod_refs`),
   whose geometry lives in separate subassets the loader leaves empty.
4. `generate_lods` returns levels with strictly decreasing, non-zero
   triangle counts, each self-contained. A mesh with non-finite positions
   or indices past its vertices gets no levels, so its import still
   succeeds at full detail. The simplifier runs without its default
   memory and work limits, which refuse very large meshes. On `wasm32` it
   is not linked, and an enabled configuration is an error.

## Dependencies

- `acacia-core`, `acacia-loader`, `acacia-app`, `acacia-binary` (with
  `typed-payload-encoding`), `acacia-rhi` for the vertex layout;
  `meshoptimizer-rs` off `wasm32`.
- Dependents: `acacia-render3d`, `acacia-material`,
  `acacia-model-import` (and the format importers in their tests),
  `acacia-animation3d`, `acacia-cloth`, `acacia-particles3d`,
  `acacia-tilemap`, `acacia-world-hydrate`, `acacia-lightbake`,
  `acacia-rendering3d-ffi`, the editors, `acacia-runtime`, `acacia`.

## Testing

- `src/tests/`: payload round trips (embedded, generated and reference
  LODs, position-only, truncated data), the canonical layout and vertex
  defaults, primitive validity and outward winding, LOD generation and
  selection.
- Steps: `breadth.acacia-mesh`.

## Entry points

- `MeshPlugin` registers `MeshLoader`; `acacia-runtime` adds it.
- `encode_mesh`, which `acacia-model-import` emits meshes with.
- `script`: opt-in script surface re-exporting `Mesh`.
