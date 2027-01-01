# acacia-rendering-editor

The rendering package's editor side: the World View that draws the scene,
previews and thumbnails, the Game View, the Play presenter, and with
`graph` the Shader Graph schema.

Package: `acacia-rendering`. Zone: tooling.

## Responsibilities

- Implements `WorldView` with `ViewportRenderer`: a windowless app on the
  editor UI's device rendering the edited node file into an offscreen
  `FrameTarget` from an editor camera (`draws_3d` iff `WorldView3dProvider` is
  linked), with grid, guides, selection, picking, tool overlays and gizmos.
- Publishes frames as UI-sampled textures (`PublishedFrames`) and answers
  explicit captures through a GPU-to-CPU readback.
- Bakes project renderers (`compile_project_renderers` against
  `acacia_runtime::render_feature_registry`, mapping missing editor target
  manifests to `MissingEditorImportManifest`), assembles them
  (`assemble_renderers`), syncs project shaders onto `editor_shader_library()`
  via `ShaderVariantCache::replace_library`, runs
  `acacia_node::ScenePreparers::prepare` on library changes and hydrated
  world loads, registers `WORLD_VIEW_FACTORY` (installing `RenderCorePlugin`,
  `AcaciaRenderer`, `render_pipeline_system`, selection outline, immediate
  overlay, and with `post` the post chain when no 3D stage built one) and
  registers `PlayPresenter` (device/plugins, shader sync, Game View ring).
- With `graph`, declares `ShaderGraphSchema` for `acacia.shader`.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register`; feature gates |
| `viewport` | `ViewportRenderer`, `ViewportError`, `RuntimeSnapshotError` and its parts: camera and navigation, world loading and hydration (keeping each output a hydrator, the asset server, a node instance or a tool mesh cannot decode for `WorldView::take_failed_loads`), drawing and guides, gizmos and the one an extension places, picking, selection, readback, presentation, surfaces, profiler |
| `src/viewport/world_view.rs` | The `WorldView` implementation |
| `viewport_world` | The World View app (`build_editor_viewport_app_with_gpu`), its stages, `EditorViewportPipeline` |
| `world_view_factory`, `startup` | `WORLD_VIEW_FACTORY`; `Renderers` |
| `present`, `src/present/slots.rs`, `project_shaders` | The Play presenter, the GPU and pooled readback slot publishers, and project shader library sync and scene preparation |
| `offscreen_render`, `graphics`, `gpu`, `frame_slots` | Settled offscreen captures, the project's graphics config, offscreen devices, slot texture layout |
| `play_tick_workload`, `startup_workload` | Workloads for benchmarks and tests (`PlayTickWorkloadError`, `StartupWorkloadError`) |
| `shader` | `ShaderGraphSchema`: `graph_schema` provider for `acacia.shader` (`graph`) |

## Key types

- `ViewportRenderer`: one World View: its app, editor camera (`EditorCamera`),
  spawned entities and authoring ids, selection, gizmo state, and last capture.
- `PublishedFrames`: exchange holding the UI-sampled frame; follows a play
  session's own textures while one is shown.
- `EditorViewportPipeline`: how packages add or remove viewport features.
- `WORLD_VIEW_FACTORY`: the `WorldViewFactory` for `acacia-rendering`.
- `ShaderGraphSchema` (`graph`): `acacia.shader` schema (variable types, subgraphs, starter templates), subgraph descriptors, validation and connection policy.

## Invariants and decisions

1. Geometry comes only from node data and the project's import store;
   a missing mesh stays missing and is reported, never drawn as a stand-in. `reload_world` prepares
   and validates the replacement before despawning, so a failed reload keeps the scene. `edit_nodes`
   (`viewport/moves.rs`) draws what that reload would, once every extension's `start_over` agrees, and
   writes only components an extension names in `components_edited_in_place`.
2. At most one readback is in flight. A capture, `track_asset_convergence`
   and `pipelines_need_frame` wait for observed assets, in-flight
   `AssetServer` loads and import refreshes; capture reads back under one
   timeout without cached pixels, and device loss freezes the last frame.
3. A panicking tick freezes the viewport; custom `AcaciaRenderPipeline`
   overrides run under `FallbackToDefault`, falling back to `render_cameras`
   and surfacing `RenderPipelineDiagnostics` via `WorldView::take_render_pipeline_diagnostics`.
4. The editor renderer applies the project's renderer through the compiler of player bakes, so the
   Game View draws what the player draws. A view without one assembles the registered ones at its first frame.
5. Play draws at the Game View's size only. With every ring slot taken a
   frame is dropped, so the game keeps its own pace and the editor shows
   the newest frame it has.
6. The overlays draw from one `ViewportPalette` of `acacia-editor-theme`
   (`ViewportRenderer::palette`): `TransformGizmoPalette`, selection
   outline, icons, light handles, 2D camera and 3D guides, orientation
   widget, box selection marquee and, via `WorldViewInfo::palette`, every
   extension. The 2D grid (`draw_editor_2d_grid`), CPU 2D gizmo fallback
   (`EDITOR_GIZMO_2D_*`) and clear color (`EDITOR_CAMERA_CLEAR_COLOR`, linear in the 3D view)
   read the theme's equal constants; `src/tests/viewport/palette.rs` checks every contributor.
7. Overlay sizes are logical pixels. `GizmoCameraView` scales 3D gizmos;
   the CPU overlay scales 2D gizmos and the 2D grid (`1/PPU` minor lines when
   an art pixel spans >= 6 logical px, else 1-2-5 ladder), painted
   `round(scale factor)` px thick. `pixel_snap_2d` snaps 2D gizmo drags to `1/PPU`.
8. Extension gizmo shapes queue onto `Gizmos3D` (depth-tested in 3D, `Overlay`
   in 2D, skipped during `frame_override`) with filled solids, `GizmoMarkerShape`
   markers and `ViewportPalette` axes; tool shapes follow their `GizmoDepthMode`. `GuidePainter` screen marks are single-pass triangles.
9. The view mirrors the host's selection in order (`ViewportRenderer::set_selection`).
   Every selected node is outlined and its guides take the accent across the
   3D view and extensions. The last is the active node, which framing,
   light handles and the transform gizmo follow, unless an extension places
   it (`gizmo_anchor`) in Move with locked axes fixed.
10. Each editor frame hands `AcaciaSelectionOutlineFeature` the mesh
    triangles and sprite quads (`ViewportRenderer::selection_outline`): active
    node in accent, other selected in accent at 0.6, and hovered node
    (resting pointer, picked once a frame) in `--text-2` at 0.6; skipped on
    selected nodes, during gizmo drags and camera moves. Runtime rings nothing.
11. The orientation widget (`viewport/orientation.rs`) sits top-right in 3D
    views >= 240 logical px tall, below the toolbar. Painted back to front
    on the authoring overlay, it takes the pointer before the gizmo and hover
    ring. `align_view` eases yaw and pitch over 180 ms; navigation stops it,
    and a turning view asks for frames through `pipelines_need_frame`.
12. An active loaded node with a component a package marks
    (`GizmoIconComponent`) shows a 24 logical pixel line icon
    (`viewport/gizmo_icons.rs`): `--text-2`, `--text` hovered, the accent
    selected. `pick_node_at` tries icons first, so meshless nodes click.
13. Icons, 2D and 3D camera guides, light guides and light handles of a
    `GizmoKind` show only while the `GizmoConfig` shows its group.
14. The active light's handles (`viewport/light_handles.rs`) are 8
    logical pixel accent squares, 3D only; a drag previews in the shown
    world until `end_light_drag` keeps or reverts it.
15. `nodes_in_rect` meets an active loaded node by its framing sphere's
    screen rectangle or its icon. The marquee (`viewport/box_select.rs`) is
    drawn last on the authoring overlay: the accent at 0.12, ringed in it.
16. `GizmoCameraView` (`gizmo_camera_view`) projects 2D, 3D and no-`view_3d` views for
    `screen_point`, `tool_view`, tool shapes, declarative handles (2D via `Gizmos2D`, 3D via
    `Gizmos3D`, styled by `TransformGizmoPalette`), gizmos, icons and `camera_ray`.

## Dependencies

- `acacia-render` (`authoring`, `profiler-gpu`), `acacia-runtime`,
  `acacia-gpu` (`editor-backend`), `acacia-app`, `acacia-asset`,
  `acacia-project`, `acacia-editor-protocol`; `host`: `acacia-editor`,
  `acacia-editor-host`, `acacia-editor-theme`, `acacia-gizmos`
  (`authoring`), `acacia-spline`, `acacia-window`; `post`: `acacia-post`;
  `runtime`: `acacia-editor-runtime`, `acacia-editor-play`; either:
  `acacia-editor-shaders`, `acacia-shader`, `acacia-node`; `graph`:
  `acacia-graph`, `acacia-graph-editor`, `acacia-editor-rs`,
  `acacia-script-rs`, `acacia-script-host`, `acacia-shader` (`graph-authoring`).
- Dependents: `acacia-editor-app`, `acacia-editor-cli`, `acacia-play-child`,
  `acacia-rendering3d-editor`, `acacia-environment-editor`, `acacia-light2d-editor` (tests).

## Features

- `host`: editor World View; `post`: non-3D post chain; `runtime`: Play
  presenter; `graph`: `acacia.shader` schema.
- `test-support`, `test-control`, `*-test-support`, `import-worker-fixtures`,
  `benchmarks`.

## Testing

- `src/tests/`: viewport, runtime UI, render errors and `shader.rs` (`graph`).
  Game View resize publishes an empty editor import manifest.
  `tests/integration/` covers Play (`runtime`: `present`, GPU `runtime_present`).
- Steps: `breadth.acacia-rendering-editor` (`import-worker`),
  `gpu.project-tests-viewport-capture`, `gpu.host-play-cpu`,
  `gpu.host-play-child`, `gpu.runtime-present`, `gpu.render-frame-outcomes`.

## Entry points

- `register` (called by editor app, CLI and play child `package_editors.rs`),
  `WORLD_VIEW_FACTORY` and `build_editor_viewport_app_with_gpu`.
