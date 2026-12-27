# acacia-animation2d-editor

The editor side of the `acacia-animation2d` package: World View playback and
rendering stages, the `acacia.animation2d` graph schema provider, and the 2D
skeletal scene timeline track descriptors.

Package: `acacia-animation2d`. Zone: tooling.

## Responsibilities

- (`world-view`) Adds `AnimationPlugin2D` and `SkeletonRenderPlugin2D` to the
  World View's app and preloads the clips the World View's 2D animators play.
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
| `world_view::assets` | `AnimationClipAssets`, the `WorldViewExtension` (order 30) that preloads clips and reports them as `anim_clips` |
| `graph` | `AnimationGraph2D` `#[graph_schema("acacia.animation2d")]` provider forwarding schema, validation, and montage/graph choices |
| `timeline` | `#[on_code_loaded]` registration and `TimelineTrackDescriptor` implementations for the four 2D skeletal timeline tracks |

## Key types

- `AnimationClipAssets`: collects each `SpriteAnimator`'s clip id, preloads
  `SpriteAnimationClip`s and reports loading counts.
- `AnimationGraph2D`: `GraphSchemaProvider` for domain `"acacia.animation2d"`.

## Invariants and decisions

1. The crate links only into editor builds that carry `acacia-animation2d`;
   `graph` and `timeline` activate via weak features when `acacia-graph` or
   `acacia-timeline` are enabled alongside `acacia-animation2d`.
2. Without `world-view`, `register` adds nothing.
3. Track descriptor registration runs once per process through `Once`.

## Dependencies

- `acacia-animation2d` (`render`), `acacia-editor-protocol`; `world-view`
  adds `acacia-editor-host`, `acacia-app`, `acacia-ecs`, `acacia-core`,
  `acacia-loader`; `graph` adds `acacia-animation2d/graph-authoring`,
  `acacia-editor-rs/graph`, `acacia-graph`, `acacia-script-rs`, `toml`;
  `timeline` adds `acacia-binary`, `acacia-editor`, `acacia-editor-rs`,
  `acacia-script-rs`, `acacia-timeline-editor`, `toml_edit`; `runtime` adds
  `acacia-editor-runtime`.
- Dependents: `acacia-editor-app` (with `world-view`, plus `graph`/`timeline`
  when those packages are enabled).

## Features

- `world-view`: the plugin stage and the clip extension.
- `graph`: the `acacia.animation2d` graph schema provider.
- `timeline`: the 2D skeletal timeline track descriptors.
- `runtime`: links `acacia-editor-runtime`; the integration test needs it.

## Testing

- Unit tests in `src/tests/` (`graph.rs`, `timeline.rs`) cover schema/montage
  choices and timeline descriptor clip creation/editing/validation.
- `tests/integration/main.rs` (needs `runtime`): exercises sprite inspection
  through `InspectionTransport`.
- Steps: `breadth.acacia-animation2d-editor`.

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`.
- `#[graph_schema("acacia.animation2d")]` and `#[on_code_loaded]` hooks.
