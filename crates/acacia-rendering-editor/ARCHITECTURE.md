# acacia-rendering-editor

The rendering package's editor side: the World View that draws the scene
view, asset previews, the Game View and thumbnails inside the editor, and
the Play presenter that draws a play session the way the built player
does and hands its frames to the editor.

Package: `acacia-rendering`. Zone: tooling.

## Responsibilities

- Implements `WorldView` with `ViewportRenderer`: a windowless app on the
  editor UI's device that loads the edited node file and renders it into
  an offscreen `FrameTarget` from an editor camera, with grid, guides,
  selection, picking, tool overlays and transform gizmos.
- Publishes frames as textures the editor UI samples (`PublishedFrames`)
  and answers explicit captures through a GPU-to-CPU readback.
- Bakes the project's renderers (`compile_project_renderers` against `acacia_runtime::render_feature_registry`) and assembles them (`assemble_renderers`),
  syncs project shaders onto `editor_shader_library()` via
  `ShaderVariantCache::replace_library` and runs
  `acacia_node::ScenePreparers::prepare` on library changes and hydrated
  world loads, provides `WORLD_VIEW_FACTORY` and registers `PlayPresenter`
  (device and plugins, shader sync, Game View offscreen ring).

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register`; feature gates |
| `viewport` | `ViewportRenderer`, `ViewportError`, `RuntimeSnapshotError` and its parts: camera and navigation, world loading and hydration (keeping each output a hydrator, the asset server, a node instance or a tool mesh cannot decode for `WorldView::take_failed_loads`), drawing and guides, gizmos and the one an extension places, picking, selection, readback, presentation, surfaces, profiler |
| `src/viewport/world_view.rs` | The `WorldView` implementation |
| `viewport_world` | The World View app (`build_editor_viewport_app_with_gpu`), its stages, `EditorViewportPipeline` |
| `world_view_factory`, `startup` | `WORLD_VIEW_FACTORY`; `Renderers` |
| `present`, `src/present/slots.rs`, `project_shaders` | The Play presenter, the GPU slot ring and project shader library sync and scene preparation |
| `offscreen_render`, `graphics`, `gpu`, `frame_slots` | Settled offscreen captures, the project's graphics config, offscreen devices, slot texture layout |
| `play_tick_workload`, `startup_workload` | Workloads for benchmarks and tests (`PlayTickWorkloadError`, `StartupWorkloadError`) |

## Key types

- `ViewportRenderer`: one World View: its app, editor camera
  (`EditorCamera`), spawned entities and their authoring ids, the
  selection, gizmo state, and the last completed capture.
- `PublishedFrames`: the exchange holding the frame the UI samples; it
  follows a play session's own textures while one is shown.
- `EditorViewportPipeline`: how packages add or remove viewport features.
- `WORLD_VIEW_FACTORY`: the `WorldViewFactory` for `acacia-rendering`.

## Invariants and decisions

1. Geometry comes only from node data and the project's import store;
   a missing mesh stays missing and is reported, never drawn as a
   stand-in that could pass for authored content. `reload_world` prepares
   and validates the replacement before despawning entities or clearing
   the pick map, so a failed reload keeps the loaded scene.
2. At most one readback is in flight. A capture, `track_asset_convergence`
   and `pipelines_need_frame` wait for observed assets, in-flight
   `AssetServer` loads and import refreshes; capture reads back under one
   timeout without cached pixels, and device loss freezes the last frame.
3. A panicking tick freezes the viewport instead of ticking mid-unwind.
4. The editor renderer applies the project's renderer through the same
   compiler as player bakes, so the Game View draws what the player draws.
5. Play draws at the Game View's size only. With every ring slot taken a
   frame is dropped, so the game keeps its own pace and the editor shows
   the newest frame it has.
6. The overlays draw from one `ViewportPalette` of `acacia-editor-theme`
   (`ViewportRenderer::palette`): the transform gizmo's
   `TransformGizmoPalette` (its default), the selection outline, icons,
   light handles, 2D camera and 3D guides, the orientation widget, the box
   selection marquee and, through `WorldViewInfo::palette`, every
   extension. The 2D grid (`draw_editor_2d_grid`), the CPU 2D gizmo
   fallback (`EDITOR_GIZMO_2D_*`) and the cameras' canvas clear color
   (`EDITOR_CAMERA_CLEAR_COLOR`) read the theme's constants, equal to the
   palette's; `src/tests/viewport/palette.rs` checks every contributor.
7. Overlay sizes are logical pixels. The gizmo camera carries the
   window's scale factor into `GizmoCameraView`, which scales the
   transform gizmo's lengths, line widths, markers and hit radii; the CPU
   overlay scales the 2D gizmo fallback and the 2D grid's spacing and
   paints every line `round(scale factor)` pixels thick.
8. A gizmo drawer's point, a filled square `SCRIPT_GIZMO_POINT_SIZE_PX`
   logical pixels wide, and the screen lines, discs and rings an extension
   draws through `GuidePainter`, in render-buffer pixels, are triangles, so
   a translucent mark blends each pixel once.
9. The view mirrors the host's whole selection in selection order
   (`ViewportRenderer::set_selection`). Every selected node is outlined and
   its guides take the accent: the 3D view and the extensions get the whole
   selection. The last is the active node, which framing, the light
   handles and the transform gizmo follow, unless an extension places it
   on a point of its own (`gizmo_anchor`), in Move, locked axes fixed.
10. Each editor frame hands `acacia-render`'s `AcaciaSelectionOutlineFeature`
    the mesh triangles and sprite quads to ring
    (`ViewportRenderer::selection_outline`): the active node in the
    accent, the rest of the selection in the accent at 0.6, and the node
    under the resting pointer, picked once a frame, in `--text-2` at 0.6.
    The hover ring is left out on a selected node, during a gizmo drag and
    while the camera moves; the runtime surface rings nothing.
11. The orientation widget (`viewport/orientation.rs`) sits top-right in
    the 3D view, below its toolbar, and hides in 2D and in views shorter
    than 240 logical pixels. Painted back to front on the authoring overlay,
    it takes the pointer before the gizmo and the hover ring. `align_view`
    eases only the camera's yaw and pitch over 180 ms; navigation stops it,
    and a turning view asks for frames through `pipelines_need_frame`.
12. An active loaded node with a component a package marks
    (`GizmoIconComponent`) shows a 24 logical pixel line icon
    (`viewport/gizmo_icons.rs`): `--text-2`, `--text` hovered, the accent
    selected. `pick_node_at` tries icons first, so meshless nodes click.
13. Icons, 2D and 3D camera guides, light guides and light handles of a
    `GizmoKind` show only while the `GizmoConfigStore` shows its group.
14. The active light's handles (`viewport/light_handles.rs`) are 8
    logical pixel accent squares, 3D only; a drag previews in the shown
    world until `end_light_drag` keeps or reverts it.
15. `nodes_in_rect` meets an active loaded node by its framing sphere's
    screen rectangle or its icon. The marquee (`viewport/box_select.rs`) is
    drawn last on the authoring overlay: the accent at 0.12, ringed in it.
16. `WorldViewProjection::screen_point` follows the 2D view's rectangle or
    the 3D camera. `extension_pointer` offers a press to each extension in
    turn; the first that takes it keeps the drag and release.

## Dependencies

- `acacia-render` (`authoring`, `profiler-gpu`), `acacia-runtime`,
  `acacia-gpu` (`editor-backend`), `acacia-app`, `acacia-asset`,
  `acacia-project`, `acacia-editor-protocol`; with `host` `acacia-editor`,
  `acacia-editor-host`, `acacia-editor-theme`, `acacia-gizmos`,
  `acacia-window`; with `runtime` `acacia-editor-runtime`,
  `acacia-editor-play`; with either `acacia-editor-shaders`, `acacia-shader`,
  `acacia-node`.
- Dependents: `acacia-editor-app`, `acacia-editor-cli`, `acacia-play-child`,
  `acacia-rendering3d-editor`, `acacia-environment-editor`;
  `acacia-light2d-editor` in its tests.

## Features

- `host`: editor World View; `runtime`: Play presenter for the play child.
- `test-support`, `test-control`: test devices and probe hooks; each
  `*-test-support` feature links a package the viewport tests draw.
- `import-worker-fixtures`, `benchmarks`.

## Testing

- `src/tests/`: viewport, runtime UI and render errors. Game View resize
  publishes an empty editor import manifest. `tests/integration/` covers
  Play presentation (`runtime`: `present`, GPU `runtime_present`).
- Steps: `breadth.acacia-rendering-editor` (`import-worker`, `play-child`),
  `gpu.project-tests-viewport-capture`, `gpu.host-play-cpu`,
  `gpu.runtime-present`, `gpu.render-frame-outcomes`.

## Entry points

- `register` (called by editor app, CLI and play child `package_editors.rs`),
  `WORLD_VIEW_FACTORY` and `build_editor_viewport_app_with_gpu`.
