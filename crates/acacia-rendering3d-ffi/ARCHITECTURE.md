# acacia-rendering3d-ffi

The C ABI that C# scripts use for 3D rendering: `extern "C"` exports over
the cameras, lights, materials, meshes and renderers of the 3D crates.

Package: `acacia-rendering3d`. Zone: runtime.

## Responsibilities

- Exports camera, light, probe, material, mesh, renderer, decal, line and
  trail access, and the 3D prepare hook of the render pipeline.

## Layout

| Module | Responsibility |
|---|---|
| `camera`, `light`, `material`, `mesh`, `mesh_renderer`, `line_renderer`, `trail_renderer` | The exports of one component family each |
| `commands`, `overlays` | `Render3dCommand`, applied after script dispatch; pending values a script reads back |
| `component_probe`, `loaded_assets`, `render_pipeline` | Component existence by kind; loaded mesh and material info; the prepare hook for `acacia::shadow_csm` and `acacia::indirect_draw` |
| `ffi_types` | Includes `src/ffi_types_rendering3d.rs`, written by `acacia-bindgen` |

## Key types

- `DOMAIN_FFI_EXPORTS`: the `rendering3d` export table.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`; the material tween fixtures join it only with
   `test-fixtures`.
2. A setter called during script dispatch defers: camera, light and
   renderer writes as a `Render3dCommand` (`push_domain_command`), probe,
   line and trail writes through `push_world_command`. Camera, reflection
   probe and line point getters read the overlay first.
3. The prepare hook parses every setting before it returns, so a bad one
   rejects the pipeline whole; the rebuild calls
   `init_gpu_pipeline_resources` and skips a world without GPU resources.
4. Script-built meshes are validated here as well as in C#: in-range
   triangles, and each optional channel one value per position or none.

## Dependencies

- `acacia-render3d`, `acacia-light3d`, `acacia-material`, `acacia-mesh`,
  `acacia-line`, `acacia-render`, `acacia-rendering-ffi`, `acacia-ffi-abi`,
  `acacia-scripting-core`, `acacia-scripting-ffi` and the GPU, loader and
  ECS crates.
- Dependent: `acacia-runtime`.

## Testing

- `src/tests/` mirrors the modules, with `src/tests/gpu.rs` exercising
  material pipeline rebuilds on a live GPU; `tests/integration/` covers
  line and trail renderers, and
  `domain_table_registers_every_no_mangle_export`.
- Steps: `breadth.acacia-rendering3d-ffi`, `fast.bindgen-consistency`,
  `gpu.rendering3d-ffi-pipeline`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register`, called from `crates/acacia-runtime/src/package_ffi.rs`;
  that crate forwards `test-fixtures` here.
