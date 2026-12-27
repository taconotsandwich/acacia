# acacia-animation2d-editor

The editor side of the `acacia-animation2d` package: World View playback,
rendering, asset hydration, deformed-triangle 2D picking and bone/mesh/weight
guides, transactional 2D rig/constraint/mesh/weight authoring routes, the
`acacia.animation2d` graph schema provider, and the 2D skeletal scene timeline
track descriptors.

Package: `acacia-animation2d`. Zone: tooling.

## Responsibilities

- (`world-view`) Adds `AnimationPlugin2D` and `SkeletonRenderPlugin2D` to the
  World View's app, preloads and counts `SpriteAnimator` and `Animator2D`
  assets, picks visible `SkeletonRenderer` entities by deformed and clipped
  2D world triangles in painter draw order, renders bone/wireframe/constraint
  and bone-weight heatmap guides, and coalesces weight-brush and FFD drags
  into one gesture per stroke.
- (`routes`, `host`, `shell`) Registers `Animation2DRoute` (`ROUTES`, order
  121), `UndoableRoutes`, `PackageRouteHandler`, `ViewportGestureProvider`,
  transactional `toml_edit` bone/constraint/mesh/weight/FFD rewrites, and
  off-thread `MeshBakeWorker2D` submission waking the session thread on
  completion.
- (`graph`) Exposes `#[graph_schema("acacia.animation2d")]` delegating schema,
  validation, connection rules, and graph/montage asset-backed choices to
  `acacia-animation2d`.
- (`timeline`) Registers `Animator2DTrack`, `Animator2DSkin`,
  `Animator2DSlot`, and `AnimationOverride2D` timeline track descriptors with
  `acacia-timeline-editor` via `#[on_code_loaded]`.

## Layout

| Module | Responsibility |
|---|---|
| `world_view::stages` | `ANIMATION2D_APP`, a `WorldViewAppStage` (order 31) that adds the plugins |
| `world_view::assets` | `AnimationClipAssets`, the `WorldViewExtension` (order 30) preloading and counting sprite and skeletal 2D assets |
| `world_view::picking` | `SkeletonPicking2D` (`SKELETON_PICKING_2D`, order 51): deformed/clipped triangle `pick_2d`, guides, XY gizmo anchor, and stroke coalescing |
| `routes`, `host` | `Animation2DRoute` (`ROUTES`), `UndoableRoutes`, and `PackageRouteHandler` |
| `authoring` | `rig`, `skin_weights`, `clip_keys` (`SkeletalClipPreview2D`, Bezier key curve edits), `async_bake` (`MeshBakeWorker2D`), and `gestures` (`ViewportGestureProvider`) |
| `curve_domain` | `Bezier2DCurveDomain` (`CurveDomain` for 2D per-channel cubic Bezier tangents) |
| `graph` | `AnimationGraph2D` `#[graph_schema("acacia.animation2d")]` provider |
| `timeline` | `#[on_code_loaded]` registration and `TimelineTrackDescriptor`s for the four 2D skeletal timeline tracks |

## Key types

- `SkeletonPicking2D`: World View extension for 2D skeletal triangle picking,
  guides, XY move-gizmo anchors, and single-undo-per-stroke gestures.
- `Animation2DRoute`, `MeshBakeWorker2D`: session authoring routes and bounded
  off-thread sprite mesh baker.
- `AnimationGraph2D`: `GraphSchemaProvider` for domain `"acacia.animation2d"`.

## Invariants and decisions

1. `pick_2d` shares `acacia-animation2d`'s deformed attachment geometry,
   `SkeletonClipper2D` polygon clipping, and `separator_slots` painter sort
   key so viewport clicks match rendered pixels.
2. Weight-brush, bone-setup, and FFD drags preview in memory during `Drag`,
   discard on `Cancel`, and emit one gesture on `Release`, recording one undo
   step per stroke with `OnImportFailure::RevertAndReimport`. Bone drags solve
   in parent-bone-local setup space, weight dabs and added bind positions
   preserve setup-pose positions across node and bone transforms, FFD writes
   per-influence bone-local deltas sampled in ascending timestamp order, and
   layout changes conflicting with existing `deform` timelines are refused.
3. `MeshBakeWorker2D` runs `bake_sprite_mesh` on a bounded background worker,
   wakes callers outside locks, and commits results through
   `SessionHandle::command` so contour baking never blocks the session thread.
4. `Bezier2DCurveDomain` and `set_clip_2d_key_curve` share `evaluate_bezier_2d`
   and `validate_bezier_handles_2d` with `acacia-animation2d`, and
   `SkeletalClipPreview2D` scrubs poses and FFD offsets in isolation without
   world entities or tag side effects.
5. Track descriptor registration runs once per process through `Once`.

## Dependencies

- `acacia-animation2d` (`render`), `acacia-editor-protocol`; `host` adds
  `acacia-animation2d/authoring`, `acacia-animation2d-import`, `acacia-asset`,
  `acacia-binary`, `acacia-core`, `acacia-editor`, `acacia-import`,
  `acacia-loader`, `glam`, `image`, `serde`, `serde_json`, `thiserror`, `toml`,
  `toml_edit`; `world-view` adds `acacia-app`, `acacia-core`, `acacia-ecs`,
  `acacia-editor`, `acacia-editor-host`, `acacia-loader`, `acacia-render2d`,
  `glam`, `serde_json`; `shell` combines `host`, `world-view`,
  `acacia-editor-host`, `acacia-editor-rs`; `graph` adds
  `acacia-animation2d/graph-authoring`, `acacia-editor-rs/graph`,
  `acacia-graph`, `acacia-script-rs`, `toml`; `timeline` adds
  `acacia-timeline-editor`; `runtime` adds `acacia-editor-runtime`.
- Dependents: `acacia-editor-app` and `acacia-editor-cli`.

## Features

- `routes`, `host`, `world-view`, `shell`, `graph`, `timeline`, and `runtime`.

## Testing

- Unit tests in `src/tests/` (`picking_and_authoring.rs`, `clip_authoring.rs`,
  `graph.rs`, `timeline.rs`) cover deformed/clipped triangle picking,
  rig/constraint/Bezier validation and comment preservation,
  single-undo-per-stroke weight and FFD gestures, isolated clip scrubbing,
  off-thread mesh baking, graph choices, and timeline tracks.
- `tests/integration/main.rs` (needs `runtime`): exercises sprite inspection
  through `InspectionTransport`.
- Steps: `breadth.acacia-animation2d-editor`.

## Entry points

- `register`, called from `package_editors.rs` in `acacia-editor-app` and
  `acacia-editor-cli`.
- `#[graph_schema("acacia.animation2d")]` and `#[on_code_loaded]` hooks.
