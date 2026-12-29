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
| `src/script.rs`, `src/engine.rs` | Opt-in script re-exports (`Mesh` exposes `vertex_count`, `index_count`, `bounds`); engine-only `MeshData` construction, raw vertex/index/LOD/lightmap-UV/vertex-format accessors and GPU vertex packing |

## Key types

- `Mesh`: CPU geometry. `vertex_format` says which authored attributes
  exist; `surface_vertices` fills the rest, so every mesh draws through
  one pipeline layout.
- `SurfaceVertex`: position, normal, UV, colour (a linear factor, not
  sRGB), tangent and lightmap UV.
- `LodGroup`: LOD levels ordered highest detail first, each with the
  screen coverage below which it replaces the next finer level (the base
  mesh for the first).
- `LodLevel`: a level's mesh, threshold and `source_vertices`, the base
  vertex each level vertex was copied from.

## Invariants and decisions

1. `SurfaceVertex` matches `VertexInput` in `shaders/common/vertex.wgsl`,
   location by location; `vertex_buffer_layout` is the same for every
   `MeshVertexAttributes`, with defaults for missing attributes (white
   colour, zero UVs, generated tangents, and generated normals for a
   position-only mesh).
2. The lightmap UVs are the second UV set, and only when it covers every
   vertex (`engine::lightmap_uvs`): material UVs rarely give each triangle
   its own texels.
3. LODs never nest: a level's own `lods` is empty. A payload either embeds
   the levels or lists only their thresholds and source vertices
   (`encode_mesh_with_lod_refs`), whose geometry lives in separate
   subassets the loader leaves empty.
4. A level's `source_vertices` makes per-vertex data kept in the base
   mesh's vertex order (skin influences, morph deltas) apply to the
   level: their users gather it through the map, so no asset stores a
   copy per level. An empty map means the level has no base vertex
   order. The loader does not check the map against either mesh; its
   users do.
5. `generate_lods` returns levels with strictly decreasing, non-zero
   triangle counts, each self-contained, and maps every level vertex to
   the base vertex it copies. A mesh with non-finite positions
   or indices past its vertices gets no levels, so its import still
   succeeds at full detail. The simplifier runs without its default
   memory and work limits, which refuse very large meshes. On `wasm32` it
   is not linked, and an enabled configuration is an error.

## Dependencies

- `acacia-core`, `acacia-loader`, `acacia-app`, `acacia-binary` (with
  `typed-payload-encoding`); `acacia-rhi` (`render`) for the vertex layout;
  `meshoptimizer-rs` off `wasm32`.
- Dependents: `acacia-render3d`, `acacia-material`,
  `acacia-model-import` (and the format importers in their tests),
  `acacia-animation3d`, `acacia-cloth`, `acacia-particles3d`,
  `acacia-tilemap3d`, `acacia-world-hydrate`, `acacia-lightbake`,
  `acacia-rendering3d-ffi`, the editors, `acacia-runtime`, `acacia`.

## Features

- `render` (default): enables `asset-data` and `acacia-rhi` vertex-buffer
  layout descriptors (`SurfaceVertex::layout`, `position_only_layout`).
- `asset-data`: CPU mesh asset data, `MeshLoader`, primitive builders and LOD
  decimation without `acacia-rhi`, linked by dedicated servers.

## Testing

- `src/tests/`: payload round trips (embedded, generated and reference
  LODs with their source vertices, position-only, truncated data), the
  canonical layout and vertex defaults, primitive validity and outward
  winding, LOD generation, its source vertex maps and selection.
- Steps: `breadth.acacia-mesh`.

## Entry points

- `MeshPlugin` registers `MeshLoader`; `acacia-runtime` adds it. `TilemapPlugin3D` registers the
  loader too, for a dedicated server.
- `encode_mesh`, which `acacia-model-import` emits meshes with.
- `script`: opt-in script surface re-exporting `Mesh`.
