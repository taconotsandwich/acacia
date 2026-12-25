# acacia-gltf

The glTF 2.0 importer: parses `.gltf` and `.glb` files with the `gltf`
crate, translates them into the shared `ModelDocument` and hands that to
the emitter in `acacia-model-import`, so glTF and FBX imports produce the
same asset structure.

Package: `acacia-import-gltf`. Zone: tooling.

## Responsibilities

- Owns the `gltf` importer: metadata and algorithm strings, settings
  capabilities, loading of buffers and images (GLB chunk, data URIs,
  external files), and registration into an `ImporterRegistry`.
- Owns every glTF-specific decision: scene order, skeleton building,
  material extensions, texture transforms, primitive topology,
  animation sampling and the diagnostics for what it skips.
- Holds no asset shaping: output files, ids and encodings belong to
  `acacia-model-import`. The crate forbids `unsafe`.

## Layout

| Module | Responsibility |
|---|---|
| `gltf_importer` | `GltfImporter` (an `Importer` with `PassthroughEncoder`), `GLTF_IMPORTER_STATIC_ALGORITHM`, `GLTF_IMPORTER_ANIMATED_ALGORITHM`, `model_import_capabilities`, `model_input_files` and `model_dependencies` (re-exported with a `gltf_` prefix), the mesh-compression hard error |
| `local_inputs` | `load_gltf_inputs` and `resolve_gltf_dependencies`: source parse, buffer and image loading, URI schemes, percent and base64 decoding, asset root confinement |
| `frontend` | `build_document` and its `Builder`; child modules hold the translation steps and helpers: `materials` and `helpers` (PBR and `KHR_materials_*` extensions), `textures` (texture interning, `KHR_texture_transform` and UV set checks), `skeleton`, `nodes` (nodes, primitives, skins, morphs), `animation_build` and `animation_sampling` (clips and diagnostics) |
| `importer` | `GltfFormat`, the `ModelFormatImporter` that `register` wraps in `AtexModelImporter` |

## Key types

- `GltfImporter`: the direct importer, used by tests and tools; image
  bytes are written as they are.
- `GltfFormat`: the registered form; through `AtexModelImporter` its
  textures bake to ATEX. It carries whether the animation package is
  enabled and asks for an action variant.
- `ResolvedImage`: an image's raw encoded bytes as authored, never
  decoded, with the URI reference that texture overrides match against.

## Flow

An import decodes and resolves the model settings, then
`load_gltf_inputs` confines the source with `canonical_source_input`,
parses it, loads every buffer (GLB binary chunk, data URI or file) and
every image (buffer view, data URI or file). `build_document` builds, in
order, materials, the skeleton, nodes and meshes, the node to bone
binding, animations and the sorted diagnostics under the `gltf-import`
name. `emit_model` writes the assets.

## Invariants and decisions

1. Import and analysis resolve external URIs through the same code, so
   the registered inputs (external buffers and images) match what an
   import reads. Data URIs name no file; analysis neither decodes them
   nor reads external files.
2. Only data, `file:` and scheme-less URIs are loaded; any other scheme
   is an error. Every external path is confined to the asset root
   before it is read.
3. glTF is right-handed, Y-up and +Z forward like Acacia, so geometry is
   copied without axis conversion; a non-unit import scale is folded
   into the transforms of scene root nodes.
4. Nodes are visited in scene depth-first pre-order with the default
   scene first, so parents precede children. The single skeleton holds
   every joint, every animated node and their ancestors, with bone
   indices in that node order; each skin keeps its own bind pose as a
   correction against it.
5. Strips and fans become triangle lists; other topologies, and
   primitives behind Draco or meshopt compression, are skipped with a
   diagnostic. The import fails only when the compressed primitives are
   the only geometry.
6. Linear and step tracks pass through as keys; cubic spline tracks are
   resampled to dense linear keys at the sample rate, or keep their
   value keys when `CubicSplineMode::Keyframes` is chosen.
7. The algorithm strings embed `model_import_algorithm!` and differ
   between static and animated output; the registered importer attaches
   it to its analysis as the action variant.
8. A base color factor is linear light: it is encoded to the sRGB color
   of the material, a factor above 1 to a color above 1. The colors a
   user sets for a material in the import settings are sRGB already.

## Dependencies

- `acacia-model-import` (with `lights`) for the document, settings and
  emission; `acacia-import-core` (`model-textures`) for
  `AtexModelImporter` and source confinement; `acacia-asset`,
  `acacia-core`, `acacia-curve`; `acacia-animation3d` with `animation`.
- Dependents: `acacia-import` (its `acacia-import-gltf` feature),
  `acacia-import-cli`.

## Features

- `mesh`: forwards to `acacia-model-import/mesh`, so geometry, LODs and
  skins are emitted. The `acacia-import-gltf` package turns it on.
- `animation`: forwards to `acacia-model-import/animation` and adds the
  `acacia-animation3d` runtime the tests read clips back with. The
  `acacia-animation3d` package turns it on through `acacia-import`.

## Testing

- `src/tests/` covers the frontend (cameras, multiple scenes, Draco
  diagnostics, texture transforms, material extensions, color space
  diagnostics, triangle strip conversion, mesh labels, native and cubic
  spline sampling), URI decoding, input analysis and confinement, the
  registered importer wrapper, the disabled animation package and the ATEX
  bake through the wrapper.
- `tests/integration/` imports the files in `tests/fixtures/` and GLB
  documents built in `tests/integration/main.rs` end to end: node and
  morph animation, bone ordering, external inputs; `mesh_feature`
  decodes geometry, vertex colors, lightmap UVs and skins that share a
  joint under `mesh`.
- Steps: `breadth.acacia-gltf.base`, `breadth.acacia-gltf.full`,
  `isolation.gltf-featureless-build`.

## Entry points

- `register`, called from `crates/acacia-import/src/worker/builtins/packages.rs`
  when the `acacia-import-gltf` package is enabled, with whether the
  animation package is enabled.
- `gltf_model_dependencies`, which `acacia-import-cli` uses to find the
  files it stages beside a model.
