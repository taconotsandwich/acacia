# acacia-ufbx

The shared ufbx frontend: loads an FBX or OBJ buffer through the `ufbx`
crate with the engine's axis and unit normalization and translates the
scene into a `ModelDocument` for the shared emitter.

Package: none. Zone: tooling.

## Responsibilities

- Owns every ufbx-specific decision: load options, materials and their
  texture slots, mesh splits and vertex deduplication, skeleton, skins,
  bind poses, morphs, cameras, lights, animation baking and diagnostics.
- Resolves external texture files for `acacia-fbx` and `acacia-obj`
  through a caller-supplied confinement callback, so the importer decides
  which paths may be read.
- Writes no assets and holds no importer; `acacia-model-import` emits,
  `acacia-fbx` and `acacia-obj` implement the importers. The crate
  forbids `unsafe`.

## Layout

| Module | Responsibility |
|---|---|
| `external` | `load_scene` (ufbx `LoadOpts`), `resolve_external_texture_sources`, `load_external_texture_files`, `ExternalTextureSource` |
| `frontend` | `build_document`, `resolve_relative`, `ExternalTexture`, `ExternalTextures`, the private `Builder`; child modules `materials`, `textures`, `texture_helpers`, `skeleton`, `nodes`, `animation` and `mesh_helpers` hold the translation steps and helpers |

## Key types

- `Builder`: walks one ufbx `Scene` and fills a `ModelDocument`, keeping
  maps from ufbx `element_id` to document indices so shared materials,
  textures, meshes and bones are emitted once.
- `ExternalTextures`: image bytes keyed by ufbx texture `element_id` for
  references ufbx does not read during an in-memory load (OBJ `map_Kd`
  and friends, FBX external files).

## Flow

`load_scene` parses with right-handed Y-up target axes, the unit scale
from the settings, `SpaceConversion::AdjustTransforms`,
`GeometryTransformHandling::HelperNodes` and generated missing normals.
`build_document` then builds materials, the skeleton, nodes and meshes,
binds skeleton nodes, bakes animations and writes diagnostics; the first
error recorded fails the whole build.

## Invariants and decisions

1. Geometry stays in object space: the axis and unit conversion lives in
   node transforms, so positions, normals and morph deltas copy through
   unchanged.
2. The rest pose is rebuilt from the bind pose (clusters first, then the
   file's bind pose), never the scene pose, because the runtime palette
   is model space times inverse bind and is neutral only when both come
   from one pose. A bone's node rests where the skeleton says it rests.
3. The skeleton keeps the first inverse bind matrix per bone; every other
   mesh's own bind pose is kept as a `bind_correction` relative to it.
4. A multi-material mesh becomes a parent node with one child per
   material split. Output vertices are deduplicated by exact bit pattern
   and control point, so skin and morph expansion stays correct.
5. UV V is flipped from ufbx's V-up to Acacia's V-down rows.
6. `ExternalTexture` is not wgpu's type. The `external_texture` check in
   `acacia-dev-check` exempts this crate by name, which holds only while
   it depends on no GPU crate, and fails if the crate stops using the
   name.
7. A file's base color is linear light: it is encoded to the sRGB color
   of the material, a channel above 1 to one above 1. The colors a user
   sets for a material in the import settings are sRGB already.

## Dependencies

- `acacia-model-import` (document, settings, helpers), `acacia-asset`,
  `acacia-core`, `acacia-curve`; `ufbx` and `glam`.
- Dependents: `acacia-fbx`, `acacia-obj`.

## Testing

- `src/tests/external/mod.rs` checks `load_scene` handling of inline OBJ
  `.mtl` buffers.
- `src/tests/frontend/` (`mod.rs`, `diagnostics.rs`, `materials.rs`,
  `skeleton_and_animation.rs`, `uv_coordinates.rs`) builds documents
  from `tests/fixtures/`, `crates/acacia-fbx/tests/fixtures/` (`cube.fbx`,
  `default_morph.fbx`, `skinned.fbx`, `unskinned_animated.fbx`), and
  in-memory ASCII FBX scenes: samplers, cameras, point lights, multi-material
  mesh splits, anisotropy, transmission, UV transforms and divergence
  diagnostics, alpha threshold, `double_sided` pipeline defaults, specular
  source/sampler matching, embedded `Video` vs external textures, morph
  targets and blend channel naming, skinning toggle, skin vertex
  influences, bone ancestor promotion, animation targets, per-mesh bind
  poses, rest pose, diagnostics, and the UV V flip.
- Steps: `breadth.acacia-ufbx`.

## Entry points

- `load_scene`, `build_document`, `resolve_external_texture_sources`,
  `load_external_texture_files`, `resolve_relative`.
