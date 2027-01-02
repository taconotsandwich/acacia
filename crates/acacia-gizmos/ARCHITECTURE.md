# acacia-gizmos

Immediate, timed and retained 2D and 3D gizmos tessellated on the CPU
into GPU-ready primitive records, the binary command stream scripts
submit, and the editor's transform manipulator and handles.

Package: `acacia-rendering`. Zone: runtime.

## Responsibilities

- Owns the drawing API (`Gizmos2D`, `Gizmos3D`), global and per-group
  configuration (`GizmoConfig` over its `GizmoConfigStore`), retained
  geometry and its components
  (`RetainedGizmo2D`, `RetainedGizmo3D`, `GizmoRenderer2D`, `GizmoRenderer3D`),
  and the per-frame collection (`GizmoRenderFrame`).
- Owns the `AGZM` command stream codec that the C# API encodes and
  `acacia-gizmos-ffi` submits.
- Owns the editor manipulation math: the transform gizmo, immediate-mode
  handles, hit tests and mouse projection.
- Draws nothing on the GPU: `acacia-render` draws `GizmoRenderFrame`.

## Layout

| Module | Responsibility |
|---|---|
| `gizmos2d`, `gizmos3d` | The `Gizmos2D` and `Gizmos3D` resources, their drawing methods and the generic RAII `GizmoScope2D` and `GizmoScope3D` guards |
| `recorder` | `GizmoRecorder`, shared by both: style and matrix stacks, immediate batches by group, timed buckets |
| `tessellate` | Lines, arcs, shapes, volumes and meshes turned into segments, triangles and markers |
| `stream` | The GPU records `GizmoSegment`, `GizmoTriangle`, `GizmoMarker`, deferred `GizmoIconDraw` and `GizmoTextLabel`, `GizmoPrimitiveBatch`, `GizmoRenderFrame`, and the packed style flag word (`pack_style_flags` and the `unpack_*` functions) |
| `style`, `config` | `GizmoStyle`, `GizmoDepthMode`, line style, cap, join, marker shape, `GizmoGroup`; `GizmoConfig`, its `GizmoConfigStore`, `GizmoGroupConfig` and `GizmoGroupStyleError` |
| `retained`, `descriptor` | Retained pre-tessellated `RetainedGizmo2D` and `RetainedGizmo3D`, the components that place them on an entity and the node descriptors of those |
| `codec` | `GizmoCommandEncoder`, `GizmoOpcode`, `GizmoCodecError`; `src/codec/decoder.rs` holds `GizmoCommandDecoder` |
| `transform_gizmo`, `handles`, `math` | `TransformGizmoState`, its draw and hit-test functions (`rect` for 2D/3D Rect corners, edges and center) and `GizmoCameraView` (screen rays, axis and plane projection); `handles` (`transform_drag`, `drag`, `draw`) holds `Handles2D`, `Handles3D`, `HandleState`, start-anchored drag sessions (`TransformDrag`, `AxisSliderDrag`, `FreeMove2DDrag`, `FreeMove3DDrag`, `Radius2DDrag`, `Radius3DDrag`, `RotationDiscDrag`, `Bounds2DDrag`, `Bounds3DDrag`), hit tests and theme-palette draw helpers; screen scale and axis hit tests |
| `plugin` | `GizmosPlugin` and the `COLLECT_GIZMOS_SET` and `ADVANCE_GIZMOS_SET` system sets |
| `src/script.rs`, `src/engine.rs` | Opt-in script re-exports; engine-only collection/ticking, depth-mode wire tags, and the `check_*`/`apply_*` config and renderer writes `GizmoConfig` and the C ABI share |

## Key types

- `Gizmos3D` and `Gizmos2D`: world resources a system draws into. A call
  takes the current style and matrix of the recorder; a style with a
  duration goes into a timed bucket, otherwise into the immediate batch
  of its `GizmoGroup`.
- `GizmoPrimitiveBatch`: tessellated records. `extend_filtered` applies a
  `GizmoBatchTransform` (matrix, tint, width scale, group opacity and
  depth override, layer mask) while copying, so retained gizmos and
  configuration are applied at collection, not at draw time.
- `GizmoRenderer2D`, `GizmoRenderer3D`: enableable node components. The
  tint, group and layers are saved; the gizmo is recorded at run time.
- `GizmoRenderFrame`: one 2D and one 3D batch, rebuilt every frame.
- `GizmoConfig`: the world resource scripts switch gizmos and groups
  with; the engine reads the `GizmoConfigStore` it holds through
  `GizmoConfigStore::of`.
- `GizmoCommandDecoder`: replays a stream onto `Gizmos2D` or `Gizmos3D`
  through the same drawing methods Rust callers use.

## Flow

1. Systems, scripts and editor tools draw into `Gizmos2D` and `Gizmos3D`.
2. `PreRender`, after `PropagateTransforms`: `collect_gizmos_system`
   (`COLLECT_GIZMOS_SET`) clears `GizmoRenderFrame`, then, if the build
   draws and gizmos are enabled, collects both resources and every
   active `GizmoRenderer2D` and `GizmoRenderer3D` at its global
   transform, filtered by the `GizmoConfig`.
3. Render: `acacia-render` draws the frame's segments, triangles, markers
   and labels per camera, by layer mask and depth mode.
4. `PostRender`: `advance_gizmos_system` (`ADVANCE_GIZMOS_SET`) clears
   immediate batches, counts timed buckets down by `Time::delta_time`
   and drops expired ones, and clears the frame.

## Invariants and decisions

1. `GizmoSegment` (64 bytes), `GizmoTriangle` (80) and `GizmoMarker`
   (48) are `Pod` records laid out like the instance inputs of
   `shaders/debug/gizmo_line.wgsl`, `gizmo_solid.wgsl` and
   `gizmo_marker.wgsl`; `pod_gpu_record_sizes_match_shader_layout` pins
   the sizes. Style travels in one `u32`: depth tag, line style, cap,
   join, the 2D bit and the occluded alpha.
2. The stream is versioned and mirrored by
   `dotnet/Acacia/Engine/Gizmos/GizmoCommandWriter.cs`. The decoder
   rejects a wrong dimension, non-finite floats, unknown tags, more than
   `MAX_COMMAND_ELEMENTS` elements and stacks deeper than
   `MAX_STACK_DEPTH`; a stream that ends with open scopes pops them and
   fails with `UnbalancedStack`. A `Stamp` command carries the whole
   recording it places; a recording holds no stamp of its own.
3. The base style and identity matrix are never popped. A stamped shape
   keeps its recorded style: the current one tints it and gives its
   group, duration and layers. `tessellate::record` leaves out a shape
   with a negative size or a number that is not finite.
4. `GizmosPlugin` is idempotent; with `server` it only adds renderers.
5. Gizmos draw in the editor (`authoring`) and in development builds
   (`debug_assertions`), and nothing in a release player
   (`BUILD_DRAWS_GIZMOS`). The API is the same in every build: a
   release player installs the same resources and systems, the recorder
   behind `Gizmos2D` and `Gizmos3D` drops every call before tessellating,
   and collection leaves the frame empty. The host sets the recorder's
   flag when it creates the resource, so plugin code built another way
   follows it.
6. The crate forbids `unsafe` code.
7. The transform gizmo and the handles take their pixel sizes (lengths,
   line widths, markers and hit radii) in logical pixels and draw them
   at `GizmoCameraView::scale_factor` viewport pixels each.
8. `TransformGizmoPalette::default()` holds the editor theme's viewport
   colors, so handles drawn outside the editor viewport match its gizmo.
   A hovered part moves `hover_white_mix` of the way toward white in
   oklab; a hovered or dragged axis or ring is one logical pixel wider.
9. `GizmoStyle`, the `with_layer_mask` scopes and the renderer components
   take `acacia_app::RenderLayerMask`; the GPU records,
   `GizmoBatchTransform` and the command stream carry its raw `u32`.
10. An icon names a `TextureRef` of any kind; a nil one records nothing.
    Its stream uses `acacia_core::engine`'s wire form; `acacia-render`
    draws labels in its overlay pass via world text and draws no icons.

## Dependencies

- `acacia-core` (colors, bounds, poses, `GizmoTool`, `TransformSpace`,
  `TextureRef`), `acacia-curve` (`CubicSegment`), `acacia-node`,
  `acacia-api-desc`, `acacia-ecs`, `acacia-app`; `bytemuck`, `glam`,
  `serde`, `thiserror`.
- Dependents: `acacia-render` (`immediate`), `acacia-gizmos-ffi`,
  `acacia-runtime`, `acacia` (re-exports it as `gizmos`),
  `acacia-rendering-editor`, `acacia-editor-host`,
  `acacia-navigation-core-editor`, `acacia-terrain`,
  `acacia-rendering3d-shader-aot`, `acacia-import`, `acacia-build`,
  `acacia-editor-manifest`; `acacia-light2d-editor` in its tests.

## Features

- `dimension-2d` and `dimension-3d`: collect `GizmoRenderer2D` and
  `GizmoRenderer3D` components.
- `server`: nothing is collected; forwarded by `acacia-render` and
  `acacia-runtime`.
- `authoring`: draws gizmos in release builds and saves renderers; enabled by
  `acacia-runtime` (`editor-host`), `acacia-editor-host`, `acacia-rendering-editor`,
  `acacia-navigation-core-editor` and `acacia-editor-manifest`.

## Testing

- `src/tests/` mirrors the modules: codec round trips and rejection,
  record sizes and flag packing, scopes, timed expiry, group filtering,
  `GizmoConfig` writes, retained gizmos and renderers, tessellation, the
  plugin, projection and hit tests, the transform gizmo and handles.
- Steps: `breadth.acacia-gizmos`.

## Entry points

- `GizmosPlugin`, added by `acacia-render` (`immediate`),
  `acacia-runtime` and the viewport world of `acacia-rendering-editor`.
- `COLLECT_GIZMOS_SET`: overlay systems order themselves before it.
- `register_gizmo_renderer_descriptors`: the authoring registry's entry.
- `script`: opt-in script surface.
