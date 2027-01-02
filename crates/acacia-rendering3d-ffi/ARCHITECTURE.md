# acacia-rendering3d-ffi

The C ABI that C# scripts use for 3D rendering: `extern "C"` exports over
the cameras, lights, meshes, renderers and material overrides of the 3D
crates.

Package: `acacia-rendering3d`. Zone: runtime.

## Responsibilities

- Exports camera, light, probe, mesh, renderer, material override, decal,
  line and trail access. A replaced 3D renderer's shadows apply through the
  Camera3D settings hook `acacia-material` registers, not here.
- Exports the `acacia_shadows_get_*`/`_set_*` shadow quality, atlas size,
  cascade count and filter over `acacia-light3d`'s `Shadows`.

## Layout

| Module | Responsibility |
|---|---|
| `camera`, `light`, `mesh`, `mesh_renderer`, `instanced_mesh`, `line_renderer`, `trail_renderer` | The exports of one component family each |
| `material_overrides` | The exports over a renderer's `MaterialOverrides`; `src/material_overrides/project.rs` reads the drawn values behind a generated project material class |
| `commands`, `overlays` | `Render3dCommand`, applied after script dispatch; pending values a script reads back |
| `rendering_error` | The status of a refused camera, line, trail, billboard, runtime mesh or material override call, whose number it keeps for `acacia_rendering_last_error` of `acacia-rendering-ffi` |
| `component_probe`, `loaded_assets` | Component existence by kind; loaded mesh and material info |
| `shadows` | The `Shadows` options; -1 or 0 crosses as an option the renderer's settings fill |
| `ffi_types` | Includes `src/ffi_types_rendering3d.rs`, written by `acacia-bindgen` |

## Key types

- `DOMAIN_FFI_EXPORTS`: the `rendering3d` export table.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the `domain_ffi_exports!`
   table in `src/lib.rs`; the material tween fixtures join it only with
   `test-fixtures`.
2. A setter called during script dispatch defers: camera (validating
   `FfiTextureRef` target kind and rejecting `R32Float` with
   `Unsupported` before deferring), renderer and override writes as a
   `Render3dCommand` (`push_domain_command`), light, probe, line, trail
   and shadow option writes through `push_world_command`, whose queue
   applies first. Camera, light, probe, line and trail getters read the
   overlay first. An override write is checked against the renderer,
   material and set the overlay shows and lands after the renderer write
   before it, so a renderer added in the same dispatch takes overrides,
   starting with none.
3. Runtime meshes go through `RuntimeMeshRegistry` and `MeshData::generate_normals`
   without touching `AssetServer`: in-range triangles, finite components, and
   each optional channel (normals, UVs, colors, tangents) one value per
   position or none. `acacia_runtime_mesh_destroy` destroys immediately when
   a world is bound and routes off-thread finalizer calls through
   `queue_finalized_runtime_mesh` onto the owning registry's
   `DroppedHandles`. `acacia_mesh_filter_set` and
   `acacia_instanced_mesh_renderer_set` decode and validate `FfiMeshRef`
   through `acacia_core::engine::mesh_ref_from_wire` before touching the
   overlay or command queue. `acacia_mesh_renderer_set` preserves an existing
   `MeshRenderer`'s `global_illumination` and `lightmap_scale` bake layout on
   both immediate and deferred paths; both `acacia_mesh_renderer_set` and
   `acacia_instanced_mesh_renderer_set` validate `shadow_casting_mode`
   (`0..=3`) and `receive_shadows` (`0..=1`) before writing or deferring.
   `instanced_mesh` validates every transform
   write against `MAX_INSTANCED_MESH_INSTANCES` and finite components, records
   `InstancedMeshError` for `acacia_instanced_mesh_renderer_last_error`, and
   stages deferred slot edits in `PendingInstancedMesh` without cloning full
   transform buffers. Skin influences arrive as two arrays, a count per vertex
   and the influences, and go through `SkinInfluences::new` before any write.
4. Each light kind and the reflection probe has its own get and set pair
   and record, with no kind tag; `ProbeVolume` has a read-only get record
   (including `count_x/y/z`) plus `acacia_probe_volume_set_blend_distance`
   and `acacia_probe_volume_set_priority`. Light and probe sets go through
   `set_record` (`light::record`), which builds the next component with the
   kind's checked `with_*` builders and assigns it through
   `checked_write::write_component_with_status` under the kind's own overlay
   key: on an entity without the component it fails with
   `ComponentNotFound` and adds nothing. Every light record carries
   `bake_mode` as a read-only field: light sets preserve the existing
   component's `bake_mode` on both immediate and deferred paths. Directional,
   point, spot and rect records carry `cookie` (plus `cookie_size_x/y` on
   directional and `ies_profile` on point/spot), validating `FfiTextureRef`
   via `texture_ref_from_wire` before writing. Rect and
   disc luminance and range are derived, so they have read-only getters
   and no record field.
5. A set or capture request refuses with `InvalidArgument` (or
   `ComponentNotFound` for a missing probe). When a rule refused it,
   `acacia_light3d_last_error` returns its `Light3DError` by position; an
   undefined enum or flag byte is this crate's own refusal and leaves 255.
6. The material tween fixtures publish one built-in PBR material and one
   project material straight into `MaterialBindingLayouts` and spawn mesh
   renderers that draw them; `src/tween_test_fixtures/material_scene.rs`
   names no material store, so `acacia-tween`'s tests include it by path.

## Dependencies

- `acacia-render3d`, `acacia-light3d`, `acacia-material`, `acacia-mesh`,
  `acacia-line`, `acacia-render`, `acacia-rendering-ffi`, `acacia-ffi-abi`,
  `acacia-scripting-core`, `acacia-scripting-ffi`, `acacia-app`,
  `acacia-zone` and `acacia-ecs`.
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
