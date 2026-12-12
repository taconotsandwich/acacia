# acacia-animation2d-editor

The editor side of the `acacia-animation2d` package: what the package adds
to the World View, registered with the editor through `register`.

Package: `acacia-animation2d`. Zone: tooling.

## Responsibilities

- Adds `AnimationPlugin2D` to the World View's app, so 2D animators play
  in the editor viewport as they do at runtime.
- Preloads the clips the World View's animators play and counts them
  until they load, so a viewport capture waits for them.
- Holds no authoring UI: sprite clip previews and the Animation panel
  live in `acacia-animation3d-editor` behind its `animation2d` feature.

## Layout

| Module | Responsibility |
|---|---|
| `world_view::stages` | `ANIMATION2D_APP`, a `WorldViewAppStage` (order 31) that adds the plugin |
| `world_view::assets` | `AnimationClipAssets`, the `WorldViewExtension` (order 30) that preloads clips and reports them as `anim_clips` in the asset status and startup stats |

## Key types

- `AnimationClipAssets`: collects each `Animator2D`'s clip id, preloads
  the `SpriteAnimationClip`s and reports how many are still loading.

## Invariants and decisions

1. The crate is linked only into editor builds that carry the package
   (`editor-package-acacia-animation2d` in `acacia-editor-app`); the World
   View runs stages and extensions sorted by `order`, then by package.
2. Without `world-view`, `register` adds nothing.

## Dependencies

- `acacia-animation2d` (`render`), `acacia-editor-protocol`; `world-view`
  adds `acacia-editor-host`, `acacia-app`, `acacia-ecs`, `acacia-core`,
  `acacia-loader`; `runtime` adds `acacia-editor-runtime`.
- Dependents: `acacia-editor-app` (with `world-view`) and
  `acacia-acceptance` (with `runtime`), each calling `register`.

## Features

- `world-view`: the plugin stage and the clip extension.
- `runtime`: links `acacia-editor-runtime`; the integration test needs it.

## Testing

- `tests/integration/main.rs` (needs `runtime`): the image links the
  sprite inspection provider, and an editor play session reads sprite
  playback rows and history through `InspectionTransport`. The temporary
  project carries a published editor import manifest.
- Steps: `breadth.acacia-animation2d-editor` (features `runtime`,
  `world-view`).

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`
  and `crates/acacia-acceptance/src/linked_packages.rs`.
