# acacia-model-import

The format-neutral model intermediate representation and the one emitter
that turns it into Acacia assets. The FBX, glTF and OBJ frontends parse
into a `ModelDocument` and call `emit_model`; the crate docs in
`src/lib.rs` list the fragment layout and material keys.

Package: none. Zone: tooling.

## Responsibilities

- Owns `ModelDocument` and its parts, the model import settings (schema,
  decoding, validation, resolution per import) and every decision that
  shapes the output: primary asset, fragment strings, LODs, lightmap UVs,
  skins, morphs, material envelopes, texture packing, the node file.
- Holds no parser. Source interpretation, axis and unit handling stay in
  `acacia-gltf`, `acacia-ufbx` and the format crates.
- Encodes embedded textures only through the `TextureEncoder` a frontend
  passes in, so it carries no GPU texture codec.

## Layout

| Module | Responsibility |
|---|---|
| `document` | `ModelDocument` and its nodes, meshes, materials, textures, skeleton, skins, morphs, animations, cameras and lights |
| `emit` | `emit_model`; `src/emit/mesh.rs` builds meshes and tangents, `src/emit/animation.rs` clips and clip compression, `src/emit/paths.rs` the file stem and source reference |
| `node_build` | The generated `NodeFile`: synthesized root, render, skin, animation, camera and light components, deterministic node UUIDs; `node_dependencies` reads the assets its components name with `acacia_node::collect_value_asset_ids` |
| `material`, `packing` | The compiled `.acaciadata` material envelope through `toml_edit`; packing PBR texture pairs into one channel-packed texture |
| `morph_schema` | `MorphBindingSchema` and the descriptors the C# source generator turns into typed morph classes |
| `lightmap_uv` | Generates a second UV set through `brigalow` and remaps the mesh (`mesh`) |
| `settings`, `settings_schema`, `settings_decode`, `settings_resolve`, `compression_settings` | `ModelImportSettings`, its `ImporterSettingsSchema`, `decode_model_import_settings`, `ResolvedModelImportSettings`; clip compression and streaming settings (`animation`) |
| `texture` | `TextureEncoder`, `TextureEncodeRequest`, `PassthroughEncoder` |
| `importer_support`, `source_dependency`, `frontend_helpers` | Shared analyze and validate steps for frontends, `ModelSourceDependency`, camera, light and bind-pose helpers |

## Key types

- `ModelDocument`: one parsed model. Cross references are indices into
  sibling vectors; the frontend orders them by first encounter, which
  fixes the numbering of the mesh, material and texture fragments.
- `ModelImportSettings`: the decoded settings; `ResolvedModelImportSettings`
  adds the texture and material overrides resolved against one
  `ImportExecuteRequest`.
- `ModelImportCapabilities`: what a frontend can import (`gltf`, `fbx`,
  `obj`, `full`); it sets schema defaults and refuses settings the format
  cannot honour.
- `TextureEncoder`: the hook for embedded texture bytes.

## Flow

`emit_model` resolves clip compression, packs PBR textures, generates
lightmap UVs when asked, then writes in a fixed order: embedded textures
(appended after materials), meshes with their LODs, skeleton, clips and
the clip graph, skins, morphs and morph bindings, materials, diagnostics
and the node file. The first written of mesh 0, skeleton, material 0 or
node file takes the primary asset id; the rest are sub-assets.

## Invariants and decisions

1. One emitter for every format, so two frontends describing the same
   model produce the same asset structure; cross-format differences can
   only come from a frontend's extraction.
2. Fragment strings and output bytes are a contract: downstream ids
   derive from fragments, and every frontend's importer algorithm string
   embeds `model_import_algorithm!`, the import cache's invalidation key.
   Like the format versions, `MODEL_IMPORT_ALGORITHM` stays at `emit1`
   until the model format is released, so a change to the written bytes
   leaves cached imports to be re-imported by hand; the frontends' tests
   pin their algorithm strings to it.
3. Node UUIDs come from `stable_node_uuid` and component payloads are
   built deterministically, so a re-import is byte-identical.
4. Morph binding targets are taken from the vector written into
   `MorphTargetData`, never re-derived, so index `i` of a generated class
   is index `i` of the runtime morph set. Class names must be valid,
   distinct C# identifiers.
5. `decode_model_import_settings` is the only path from catalog settings
   to `ModelImportSettings`; it applies the schema defaults, then
   validates ranges and capabilities.
6. A mesh's skin and morph targets are written once, in the base mesh's
   vertex order. Its LOD levels are separate subassets, and the base
   mesh's reference table (`encode_mesh_with_lod_refs`) carries each
   level's source vertices, which map that data onto the level. A skin
   keeps each vertex's strongest four weighted joints, scaled to sum to 1.
7. A `ModelLight` color is linear light. The emitter stores it encoded in
   sRGB, and what a channel has above 1 goes into the intensity. A
   `ModelMaterial` color is sRGB: a frontend encodes the linear factor
   of its file, which stays above 1 if it was.

## Dependencies

- `acacia-core`, `acacia-asset` and `acacia-binary` (authoring),
  `acacia-node`, `acacia-curve`; `acacia-mesh` and `brigalow` with
  `mesh`, `acacia-animation-core` and `acacia-animation3d` with
  `animation`, `acacia-light3d` with `lights`.
- Dependents: `acacia-gltf`, `acacia-fbx`, `acacia-obj`, `acacia-ufbx`,
  `acacia-import-core` (`model-textures`), `acacia-import-cli`,
  `acacia-rendering-import`; `acacia-material` in its tests.

## Features

- `mesh`: mesh, LOD, skin and morph output and lightmap UVs. Without it
  the primary falls to the skeleton, a material or the node file.
- `animation`: skeletons, clips, the clip graph, skins, morphs and the
  clip compression and streaming settings.
- `lights`: point and spot light power through `acacia-light3d`.
- The format crates turn these on in step with their own `mesh` and
  `animation` features; `acacia-gltf` and `acacia-fbx` always turn on
  `lights`.

## Testing

- `src/tests/` mirrors the modules (settings schema, morph schema,
  material, packing, node build, lightmap UVs).
- `tests/integration/` is one binary: `emit` (with `mesh` and
  `animation`) covers rigged output, LOD ids and source vertex tables,
  compression, morph bindings, node fragments and lightmap UVs;
  `static_emit` (`mesh` only) checks that mesh-only output has no
  animation assets.
- Steps: `breadth.acacia-model-import`, `breadth.acacia-model-import.full`
  (`emit::`), `breadth.acacia-model-import.mesh` (`static_emit::`).

## Entry points

- `emit_model`, `decode_model_import_settings`,
  `model_import_settings_schema`, `analyze_model_dependencies` and
  `validate_model_settings`, called by each format importer.
