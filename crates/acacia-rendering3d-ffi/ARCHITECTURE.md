# acacia-rendering3d-ffi

The C ABI that C# scripts use for 3D rendering: `extern "C"` exports over
the cameras, lights, materials, meshes, renderers and material overrides
of the 3D crates.

Package: `acacia-rendering3d`. Zone: runtime.

## Responsibilities

- Exports camera, light, probe, material, mesh, renderer, material
  override, decal, line and trail access. A replaced 3D renderer's shadows apply through the
  Camera3D settings hook `acacia-material` registers, not here.

## Layout

| Module | Responsibility |
|---|---|
| `camera`, `light`, `material`, `mesh`, `mesh_renderer`, `line_renderer`, `trail_renderer` | The exports of one component family each |
| `material_overrides` | The exports over a renderer's `MaterialOverrides`; `src/material_overrides/project.rs` reads the drawn values behind a generated project material class |
| `commands`, `overlays` | `Render3dCommand`, applied after script dispatch; pending values a script reads back |
| `component_probe`, `loaded_assets` | Component existence by kind; loaded mesh and material info |
| `ffi_types` | Includes `src/ffi_types_rendering3d.rs`, written by `acacia-bindgen` |

## Key types

- `DOMAIN_FFI_EXPORTS`: the `rendering3d` export table.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`; the material tween fixtures join it only with
   `test-fixtures`.
2. A setter called during script dispatch defers: camera, light, renderer
   and override writes as a `Render3dCommand` (`push_domain_command`),
   probe, line and trail writes through `push_world_command`, whose queue
   applies first. Camera, reflection probe and line point getters read the
   overlay first. An override write is checked against the renderer,
   material and set the overlay shows and lands after the renderer write
   before it, so a renderer added in the same dispatch takes overrides,
   starting with none.
3. Script-built meshes are validated here as well as in C#: in-range
   triangles, and each optional channel one value per position or none.
   Skin influences arrive as two arrays, a count per vertex and the
   influences, and go through `SkinInfluences::new` before any write.
4. The material tween fixtures publish one built-in PBR material and one
   project material straight into `MaterialBindingLayouts` and spawn mesh
   renderers that draw them; `src/tween_test_fixtures/material_scene.rs`
   names no material store, so `acacia-tween`'s tests include it by path.

## Dependencies

- `acacia-render3d`, `acacia-light3d`, `acacia-material`, `acacia-mesh`,
  `acacia-line`, `acacia-render`, `acacia-rendering-ffi`, `acacia-ffi-abi`,
  `acacia-scripting-core`, `acacia-scripting-ffi` and the loader and ECS
  crates.
- Dependent: `acacia-runtime`.

## Testing

- `src/tests/` mirrors the modules; `src/tests/render_pipeline/` replaces
  the renderer through the shared export against the material and post
  descriptors, and `src/tests/gpu.rs` checks that a replaced renderer's
  shadows rebuild the material pipelines on a live GPU; `tests/integration/` covers
  line and trail renderers, and
  `domain_table_registers_every_no_mangle_export`.
- Steps: `breadth.acacia-rendering3d-ffi`, `fast.bindgen-consistency`,
  `gpu.rendering3d-ffi-pipeline`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register`, called from `crates/acacia-runtime/src/package_ffi.rs`;
  that crate forwards `test-fixtures` here.
