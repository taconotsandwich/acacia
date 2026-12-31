# acacia-animation2d-editor

The editor side of the `acacia-animation2d` package: World View playback,
rendering, asset hydration, deformed-triangle 2D picking and bone/mesh/weight
guides, the dockable `2D Skeleton Authoring` window, transactional 2D
rig/constraint/mesh/weight/curve authoring routes, the `acacia.animation2d`
graph schema provider, and the 2D skeletal scene timeline track descriptors.

Package: `acacia-animation2d`. Zone: tooling.

## Responsibilities

- (`world-view`) Adds `AnimationPlugin2D` and `SkeletonRenderPlugin2D` to the
  World View's app, preloads and counts `SpriteAnimator` and `Animator2D`
  assets, syncs `SkeletonViewportOverlayState2D` from `snapshot.extensions`,
  picks visible `SkeletonRenderer` entities by deformed and clipped 2D world
  triangles in painter draw order, renders bone/wireframe/constraint and
  bone-weight heatmap guides, and coalesces weight-brush and FFD drags into
  one gesture per stroke.
- (`routes`, `host`) Registers `Animation2DRoute` (`ROUTES`, order 121),
  `UndoableRoutes`, `PackageRouteHandler`, `ViewportGestureProvider`,
  `SkeletonAuthoringSession2D` (`PreviewHooks`), transactional `toml_edit`
  bone/constraint/mesh/weight/FFD/channel-curve rewrites, and off-thread
  `MeshBakeWorker2D` submission and polling. `AddBone`, `ReparentBone`, and
  `UpsertConstraint` operate as session/CLI/agent routes without buttons in
  `SkeletonAuthoringWindow2D`.
- (`shell`) Exposes `SkeletonAuthoringWindow2D` (`#[editor_window]`,
  `Window/2D Skeleton Authoring`) backed by `editor-assets/authoring-2d.html`
  for interactive viewport tool selection (additive and subtractive weight
  painting in `[-1, 1]`), sprite mesh baking with error readouts, paged
  `CurveEditor<Bezier2DCurveDomain>` keyframe/tangent editing, and
  `SkeletalClipPreview2D` scrubbing.
- (`graph`) Exposes `#[graph_schema("acacia.animation2d")]` delegating schema,
  validation, connection rules, and graph/montage asset-backed choices to
  `acacia-animation2d`.
- (`timeline`) Registers `Animator2DTrack`, `Animator2DSkin`,
  `Animator2DSlot`, and `AnimationOverride2D` timeline track descriptors with
  `acacia-timeline-editor` via `#[on_code_loaded]`.

## Layout

| Module | Responsibility |
|---|---|
| `overlay_state` | `SkeletonViewportOverlayState2D`, `SkeletonAuthoringTarget2D`, and `SkeletonStrokeMode2D` projected into `EditorPanelSnapshot::extensions` |
| `world_view::stages` | `ANIMATION2D_APP`, a `WorldViewAppStage` (order 31) that adds the plugins |
| `world_view::assets` | `AnimationClipAssets`, the `WorldViewExtension` (order 30) preloading and counting sprite and skeletal 2D assets; a world with playback or a skeleton is loaded again rather than moved |
| `world_view::picking` | `SkeletonPicking2D` (`SKELETON_PICKING_2D`, order 51): deformed/clipped triangle `pick_2d`, guides, XY gizmo anchor, and stroke coalescing |
| `routes`, `host` | `Animation2DRoute` (`ROUTES`), `UndoableRoutes`, and `PackageRouteHandler` |
| `authoring` | `rig`, `skin_weights`, `clip_keys` (`SkeletalClipPreview2D`, channel and Bezier key edits), `async_bake` (`MeshBakeWorker2D`, `submit_skin_mesh_bake`, `poll_skin_mesh_bake`), `session_tool` (`SkeletonAuthoringSession2D`), and `gestures` (`ViewportGestureProvider`) |
| `curve_domain` | `Bezier2DCurveDomain` (`CurveDomain` for 2D per-channel cubic Bezier tangents) |
| `window` | `SkeletonAuthoringWindow2D` (`#[editor_window]` and `Window/2D Skeleton Authoring` menu item) |
| `graph` | `AnimationGraph2D` `#[graph_schema("acacia.animation2d")]` provider |
| `timeline` | `#[on_code_loaded]` registration and `TimelineTrackDescriptor`s for the four 2D skeletal timeline tracks |

## Key types

- `SkeletonPicking2D` and `SkeletonAuthoringSession2D`: World View extension
  and `PreviewHooks` session state linking window tool controls to viewport
  guides, gizmo anchors, and single-undo-per-stroke gestures.
- `SkeletonAuthoringWindow2D`, `Animation2DRoute`, `MeshBakeWorker2D`:
  dockable 2D authoring UI, session routes, and bounded off-thread mesh baker.
- `AnimationGraph2D`: `GraphSchemaProvider` for domain `"acacia.animation2d"`.

## Invariants and decisions

1. `pick_2d` shares `acacia-animation2d`'s deformed attachment geometry,
   `SkeletonClipper2D` polygon clipping, and `separator_slots` painter sort
   key so viewport clicks match rendered pixels.
2. `SkeletonAuthoringSession2D::project` publishes
   `SkeletonViewportOverlayState2D` (including explicit `node_id` targeting)
   into `snapshot.extensions`, the single production source for
   `SkeletonPicking2D`; closing or disabling `SkeletonAuthoringWindow2D`
   tears down `SkeletonAuthoringSession2D`.
3. Weight-brush, bone-setup, and FFD drags preview in memory during `Drag`,
   discard on `Cancel`, and emit one gesture on `Release`, recording one undo
   step per stroke with `OnImportFailure::RevertAndReimport`. Bone drags solve
   in parent-bone-local setup space, weight dabs (`[-1, 1]`) preserve
   setup-pose positions across node and bone transforms, FFD writes
   per-influence bone-local deltas sampled in ascending timestamp order, and
   layout changes conflicting with existing `deform` timelines are refused.
4. `submit_skin_mesh_bake` resolves project files through `acacia-editor` path
   helpers and enqueues onto `MeshBakeWorker2D` off-thread; `SkeletonAuthoringWindow2D`
   polls `PollSpriteMeshBake` only while `bakeInFlight` is active and passes
   `sinceRevision` to `InspectAuthoringState` so unchanged update ticks skip
   full inspection and preserve unapplied draft fields.
5. `Bezier2DCurveDomain`, `set_clip_2d_channel_keys`, and
   `set_clip_2d_key_curve` share `evaluate_bezier_2d` and
   `validate_bezier_handles_2d` with `acacia-animation2d` and `CubicSegment`
   with `acacia-curve`, page curves beyond `CURVE_CAPACITY` without dropping
   off-window keys, preserve sibling channel curves and TOML comments via
   `CubicSegment::split`, and scrub poses and FFD offsets in
   `SkeletalClipPreview2D` without world side effects. Because `stepped`
   belongs to the whole key on coupled multi-channel timelines, `Stepped` and
   leaving a stepped key via `Linear` or `Bezier` update the whole key
   (giving sibling channels straight lines for `Bezier`), while `Linear` and
   `Bezier` on non-stepped keys update only the selected channel.
6. Track descriptor registration runs once per process through `Once`.

## Dependencies

- `acacia-animation2d` (`render`), `acacia-editor-protocol`; `host` adds
  `acacia-animation2d/authoring`, `acacia-animation-core`,
  `acacia-animation2d-import`, `acacia-asset`, `acacia-binary`, `acacia-core`,
  `acacia-curve`, `acacia-editor`, `acacia-import`, `acacia-loader`, `glam`, `image`, `serde`,
  `serde_json`, `toml`, `toml_edit`; `world-view` adds
  `acacia-app`, `acacia-core`, `acacia-ecs`, `acacia-editor`,
  `acacia-editor-host`, `acacia-loader`, `acacia-render2d`, `glam`,
  `serde_json`; `shell` combines `host`, `world-view`, `acacia-editor-build`
  (build), `acacia-editor-host`, `acacia-editor-rs`, `acacia-script-rs`, and
  `acacia-ui-api`; `graph` adds `acacia-animation2d/graph-authoring`,
  `acacia-editor-rs/graph`, `acacia-graph`, `acacia-script-rs`, `toml`;
  `timeline` adds `acacia-timeline-editor`; `runtime` adds
  `acacia-editor-runtime`.
- Dependents: `acacia-editor-app` and `acacia-editor-cli`.

## Features

- `routes`, `host`, `world-view`, `shell`, `graph` (forwards
  `acacia-import?/acacia-animation2d`), `timeline`, and `runtime`.

## Testing

- Unit tests in `src/tests/` (`picking_and_authoring.rs`, `clip_authoring.rs`,
  `space_and_revert.rs`, `user_tools.rs`, `curve_regressions.rs`,
  `window_regressions.rs`, `graph.rs`, `timeline.rs`) cover deformed/clipped
  triangle picking, parent/setup/bone space transforms, `RevertAndReimport`
  rollback, single-undo-per-stroke gestures, user-driven
  `SkeletonAuthoringWindow2D` viewport/bake/curve/scrub workflows, graph
  choices, and timeline tracks.
- `tests/integration/main.rs` (needs `runtime`): exercises sprite inspection
  through `InspectionTransport`.
- Steps: `breadth.acacia-animation2d-editor`.

## Entry points

- `register`, called from `package_editors.rs` in `acacia-editor-app` and
  `acacia-editor-cli`.
- `SkeletonAuthoringWindow2D` (`#[editor_window]`,
  `#[menu_item("Window/2D Skeleton Authoring")]`),
  `#[graph_schema("acacia.animation2d")]`, and `#[on_code_loaded]` hooks.
