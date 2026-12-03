# acacia-obj

The Wavefront OBJ importer: a thin layer that reads an `.obj` file and
its `.mtl` material libraries, loads them through `acacia-ufbx` and hands
the resulting `ModelDocument` to the shared emitter in
`acacia-model-import`.

Package: `acacia-import-obj`. Zone: tooling.

## Responsibilities

- Owns the `obj` importer: its metadata and algorithm string, settings
  capabilities, discovery of `.mtl` libraries and texture images, and
  registration into an `ImporterRegistry`.
- Supplies what an in-memory ufbx load does not read by itself: the
  `.mtl` files named by `mtllib` lines and the images their maps name.
- Holds no scene translation and no asset shaping: the scene to
  `ModelDocument` mapping is the same `acacia-ufbx` code the FBX importer
  uses, and output decisions live in `acacia-model-import`. The crate
  forbids `unsafe`.

## Layout

| Module | Responsibility |
|---|---|
| `obj_importer` | `ObjImporter` (an `Importer` with `PassthroughEncoder`), `OBJ_IMPORTER_ALGORITHM`, `model_import_capabilities`, `model_input_files` and `model_dependencies` (re-exported as `obj_model_input_files` and `obj_model_dependencies`), `mtllib` parsing in `referenced_mtl_files` and `read_material_library` |
| `importer` | `ObjFormat`, the `ModelFormatImporter` that `register` wraps in `AtexModelImporter` |

## Key types

- `ObjImporter`: the direct importer, used by tests and tools; texture
  bytes are written as they are.
- `ObjFormat`: the registered form; through `AtexModelImporter` its
  textures bake to ATEX like standalone image files.

## Flow

An import confines the source with `canonical_source_input`, decodes and
resolves the model settings, and collects the `mtllib` names in
declaration order without duplicates. Each library is resolved against
the source directory, confined to the asset root and read; the libraries
are joined and passed to `load_scene` as its material data. External
texture paths are then resolved from the loaded scene, confined, read
with `load_external_texture_files` and embedded like a glTF external
image. `build_document` runs under the `obj-import` diagnostics name and
`emit_model` writes the assets.

## Invariants and decisions

1. Import and analysis share `model_dependencies`, so the registered
   input set (source, `.mtl` libraries, texture images) never differs
   from what an import reads; editing any of them triggers a reimport.
2. Texture discovery needs a full ufbx parse fed the `.mtl` data, so
   every analysis pass parses the geometry too. Analysis resolves
   texture paths but does not read the images.
3. Every library and texture path is confined to the asset root before
   it is read; a path outside it, a missing file or a file that is not
   regular fails the import.
4. OBJ carries no animation: the capabilities from
   `ModelImportCapabilities` refuse animation, skinning and morph
   settings, and LOD settings need `mesh`.
5. `OBJ_IMPORTER_ALGORITHM` embeds `model_import_algorithm!`, so a
   change to the shared writer changes the OBJ import action.

## Dependencies

- `acacia-ufbx` for parsing and the shared scene mapping,
  `acacia-model-import` for settings and emission, `acacia-import-core`
  (`model-textures`) for `AtexModelImporter` and source confinement,
  `acacia-asset` for the importer contract.
- Dependents: `acacia-import` (its `acacia-import-obj` feature),
  `acacia-import-cli`, `acacia-acceptance`.

## Features

- `mesh`: forwards to `acacia-model-import/mesh`, so geometry and LODs
  are emitted. The `acacia-import-obj` package turns it on.

## Testing

- `src/tests/` pins the algorithm string, `mtllib` parsing, the input
  chain from `.obj` to `.mtl` to texture, confinement before reading,
  and the ATEX bake through the registered wrapper.
- `tests/integration/` imports `tests/fixtures/cube.obj` with its
  `.mtl` and texture end to end: materials, inputs, node structure and
  a selected catalog pipeline; `mesh_feature` checks the split into one
  mesh asset per material group under `mesh`.
- Steps: `breadth.acacia-obj` (with `mesh`),
  `isolation.obj-featureless-build`.

## Entry points

- `register`, called from `crates/acacia-import/src/worker/builtins/packages.rs`
  when the `acacia-import-obj` package is enabled.
- `obj_model_dependencies`, which `acacia-import-cli` uses to find the
  files it stages beside a model.
