# acacia-rendering-shader-aot

The rendering package's build-time shader library: its shader group for
player bakes, and the compilers that turn authored material shader and
material instance descriptors into the records the runtime loads.

Package: `acacia-rendering`. Zone: tooling.

## Responsibilities

- Registers the `acacia-render/shared` group (`SHADER_GROUPS`, the
  gizmo, depth and packed-colour resolve, keyed sort and filter shaders
  of `acacia-render`'s `SHARED_VARIANT_SETS`) and the crate registry of
  `VARIANT_SETS`.
- Validates a material shader against its composed WGSL with naga and
  packs material instance values, for `acacia-build`.
- Holds no runtime code; `acacia-render` holds the material types.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `SHADER_GROUPS`, `register`, `compile_material_shader_descriptor`, `compile_material_instance_descriptor` |
| `material_shader` | Header and schema checks, passes and entry points (`src/material_shader/passes.rs`), reserved bindings per `MaterialShaderDomain`, properties, samplers, binding visibility and coverage, digests |
| `material_instance` | Property overrides written into uniform words and texture bindings, and the value digest |

## Key types

- `SHADER_GROUPS`: the one `ShaderGroup`, `acacia-render/shared`,
  required by the `acacia-rendering` package.
- `MaterialShaderDomain`: whether a material shader's passes draw a 3D
  scene or UI (never both), which fixes its material group and reserved
  bindings.
- The compilers return `acacia-render`'s `MaterialShader` and
  `MaterialInstance` records, or the error as text.

## Invariants and decisions

1. A binding outside the material group must be the public ABI resource
   at that slot (`acacia_camera`, `acacia_light_buffer`,
   `acacia_atmosphere_transmittance`, `acacia_model`, `acacia_instances`
   for 3D scenes; the `acacia_ui` bindings for UI); any other is an
   error. The list is the public shader ABI, written by hand, not
   derived from the runtime bind group layouts, which hold private
   bindings. A test composes every file under `shaders/public/` and
   requires it to pass. Material shaders have no compute entry points.
2. A compiled `MaterialShader` carries the ABI, interface and descriptor
   digests, and a `MaterialInstance` the descriptor digest of its shader
   and a SHA-256 value digest. The loaders in `acacia-render` refuse zero
   digests, and `acacia-material` refuses an instance whose shader digest
   differs from its shader's.
3. An instance may override only properties its shader declares, and
   both descriptors must match `MATERIAL_SHADER_SCHEMA` and
   `MATERIAL_INSTANCE_SCHEMA`.
4. The crate stays out of every shipped runtime graph; the test
   `absent_from_shipped_runtime_graph` in
   `crates/acacia-shader-aot/tests/integration/runtime_graph.rs` checks it.

## Dependencies

- `acacia-render` (`shader-authoring`), `acacia-shader-aot`,
  `acacia-shader-groups`, `acacia-rhi`, `acacia-value`, `acacia-core`;
  `naga`, `sha2`.
- Dependents: `acacia-build` and `acacia-editor-shaders` (through their
  `package_shaders.rs`), the other `-shader-aot` crates, which register
  this group in their tests, and `acacia-acceptance`.

## Testing

- `src/tests/`: the registry validates, bakes and emits for every
  backend, group selection by package, and the material compilers.
- `tests/integration/` runs render graphs on a GPU: `frame_passes` (with
  the shared filters and the keyed sort against a CPU sort),
  `kept_passes`, `graph_volumes`, `msaa_depth`.
- Steps: `breadth.acacia-rendering-shader-aot`, `gpu.frame-passes`,
  `gpu.kept-passes`, `gpu.graph-volumes`, `gpu.msaa-depth`.

## Entry points

- `register`, called by `acacia-build` and `acacia-editor-shaders`.
- `compile_material_shader_descriptor` and
  `compile_material_instance_descriptor`, called from
  `crates/acacia-build/src/build/shader_validation.rs`.
