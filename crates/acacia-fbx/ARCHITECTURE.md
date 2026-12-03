# acacia-fbx

The FBX importer: a thin layer that loads `.fbx` files of any version
and encoding through `acacia-ufbx` and hands the resulting
`ModelDocument` to the shared emitter in `acacia-model-import`.

Package: `acacia-import-fbx`. Zone: tooling.

## Responsibilities

- Owns the `fbx` importer: its metadata and algorithm strings, settings
  capabilities, source and external texture discovery, and registration
  into an `ImporterRegistry`.
- Holds no scene translation and no asset shaping: ufbx decisions live
  in `acacia-ufbx`, output decisions in `acacia-model-import`. The crate
  forbids `unsafe`.

## Layout

| Module | Responsibility |
|---|---|
| `fbx_importer` | `FbxImporter` (an `Importer` with `PassthroughEncoder`), `FBX_IMPORTER_STATIC_ALGORITHM`, `FBX_IMPORTER_ANIMATED_ALGORITHM`, `model_import_capabilities`, `model_input_files` and `model_dependencies` (re-exported as `fbx_model_input_files` and `fbx_model_dependencies`) |
| `importer` | `FbxFormat`, the `ModelFormatImporter` that `register` wraps in `AtexModelImporter` |

## Key types

- `FbxImporter`: the direct importer, used by tests and tools; embedded
  textures are written as they are.
- `FbxFormat`: the registered form; through `AtexModelImporter` its
  embedded textures bake to ATEX under the import target. It carries
  whether the animation package is enabled.

## Flow

An import confines the source with `canonical_source_input`, decodes
and resolves the model settings, loads the scene with `load_scene`,
resolves and reads external textures (each confined to the asset root),
builds the document with `build_document` under the `fbx-import`
diagnostics name and calls `emit_model`. Analysis parses only the FBX
bytes to declare external texture inputs, without reading them.

## Invariants and decisions

1. Import and analysis share `model_dependencies`, so the registered
   input set never differs from what an import reads.
2. The algorithm string embeds `model_import_algorithm!` and differs
   between static and animated output; the registered importer attaches
   it to its analysis as the action variant, so enabling or disabling
   the animation package changes the import action.
3. Without the animation package or the `animation` feature, the
   capabilities refuse animation, skinning and morph settings, and LOD
   settings need `mesh`.

## Dependencies

- `acacia-ufbx`, `acacia-model-import` (with `lights`),
  `acacia-import-core` (`model-textures`), `acacia-asset`;
  `acacia-animation3d` with `animation`.
- Dependents: `acacia-import` (its `acacia-import-fbx` feature),
  `acacia-import-cli`, `acacia-acceptance`.

## Features

- `mesh`: forwards to `acacia-model-import/mesh`, so geometry, LODs and
  skins are emitted. The `acacia-import-fbx` package turns it on.
- `animation`: forwards to `acacia-model-import/animation` and adds the
  `acacia-animation3d` runtime the tests read clips back with.

## Testing

- `src/tests/` pins the algorithm strings and checks registered imports
  and the disabled animation package.
- `tests/integration/` imports the ASCII FBX fixtures in
  `tests/fixtures/` end to end: materials, hierarchy and transforms,
  material splits, settings, clips; `mesh_feature` decodes geometry,
  skeletons and skins under `mesh`, and `no_mesh_feature` checks which
  asset takes the primary id without `mesh`.
- Steps: `breadth.acacia-fbx.base`, `breadth.acacia-fbx.full`,
  `breadth.acacia-fbx.animation`, `isolation.fbx-featureless-build`.

## Entry points

- `register`, called from `crates/acacia-import/src/worker/builtins/packages.rs`
  when the `acacia-import-fbx` package is enabled.
- `fbx_model_dependencies`, which `acacia-import-cli` uses to find the
  textures it stages beside a model.
