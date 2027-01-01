# acacia-rendering2d-editor

The 2D rendering package's editor side: what `acacia-rendering2d` adds to
the editor, its World View and a Play session, registered as providers so
the editor crates never name 2D rendering.

Package: `acacia-rendering2d`. Zone: tooling.

## Responsibilities

- Composes a 2D node's world transform, and the local transform that
  keeps it under a new parent, with the runtime's own transform math, so
  the editor reports what the game computes (`host`).
- Describes the active `Camera2D` on the Game View's status line during
  Play (`runtime`).
- Adds to the World View (`world-view`): the sprite plugins and feature
  constructors, the world-sprite and `Camera2D` layer features in a 3D
  World View or the direct `AcaciaSpritesFeature` and `Camera2DJobsPlugin`
  in a 2D-only World View, the editor's 2D camera (reporting
  `pixels_per_unit` and `Camera2D` virtual reference rects), safe-frame
  brackets and selected `SpriteRenderer` pivot/9-slice/size-handle guides
  and gestures (`sprite_gesture`), the camera icon of `Camera2D` nodes,
  sprite and world-space canvas picking, sprite loading and counters, and
  the composition the project's player draws with.
- Binds a 2D camera's projection for the tween preview (`tweening`).

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `register`, which adds each enabled provider |
| `world_transform`, `camera_status`, `sprite_gesture`, `tween_preview` | The transform, status line, undoable `SpriteRenderer` pivot/size gesture and tween providers |
| `src/world_view/stages.rs` | App stages and pipeline features |
| `src/world_view/composition.rs` | Where the 2D layer draws, as the project's player draws it |
| `src/world_view/view.rs` | The editor's 2D camera (`pixels_per_unit`, `camera_guides`); the `GizmoIconComponent` marking `Camera2D` |
| `src/world_view/guides2d.rs` | `Guides2dExtension`: non-`Free` `Camera2D` safe-frame corner brackets, 9-slice border lines, and Select-tool `SpriteRenderer` pivot/size handles |
| `src/world_view/picking.rs`, `src/world_view/geometry.rs` | Sprite and canvas picking; quad hit tests |
| `src/world_view/assets.rs`, `src/world_view/stats.rs` | Sprite loading status, and whether a self-scrolling `ParallaxLayer` keeps the world from being edited in place, as a `SpriteRenderer` is; sprite counters |

## Key types

- None public: every item is a provider constant added through
  `register`, such as `WorldTransform2DProvider`, `CameraDescriber`,
  `WorldView2dProvider`, `GizmoIconComponent`, `WorldViewAppStage` and
  `WorldViewExtensionProvider` values.

## Invariants and decisions

1. The World View composes the 2D layer as the project's player does,
   read from its manifest: a 2D-only project without `acacia-post` draws
   its 2D cameras directly; with it and without 2D lighting the layer
   draws into `hdr` before the tone map; any other project, or one with
   an unreadable manifest, draws it over the tone-mapped image.
2. Picking and `sprite_corners` size quads with
   `acacia_render2d::engine::effective_sprite_size_world`, order sprites
   by `sprite_sort_key`, and skip sprites that are hidden or not loaded,
   so what is invisible never picks. With `animation2d` a `SpriteAnimator`
   frame overrides the authored sprite, as in rendering.
3. The editor's 2D camera starts from the `Camera2D` a player would
   draw through, ignoring its own, and falls back to zoom 1 without
   one.
4. Assembly applies an authored 2D renderer's sort settings through the
   Camera2D settings hook sprite prep registers; when a 2D-only project's
   cameras draw directly, assembly merges that renderer into their kind's.
   `set_project_root` records the `Camera2D` layer placement via
   `CameraRenderers::record_kind_post_assembly` so re-assembly keeps it.

## Dependencies

- `acacia-editor-protocol` and `acacia-ecs`; with `host`
  `acacia-editor`, `acacia-node` and `serde_json`; with `world-view` also
  `acacia-editor-host`, `acacia-editor-theme`, `acacia-render2d`, `acacia-render`
  (`immediate`), `acacia-app`, `acacia-gpu`, `acacia-loader`,
  `acacia-project`, `acacia-core`; with `runtime`
  `acacia-editor-runtime`; with `tweening` `acacia-tween` and
  `acacia-tweening-editor`; with `animation2d` `acacia-animation2d`.
- Dependents: `acacia-editor-app`, `acacia-editor-cli`,
  `acacia-play-child`.

## Features

- `host`, `world-view`, `runtime`, `tweening`, `animation2d`, as above.

## Testing

- `src/tests/`: world transforms, inspector sections, quad geometry,
  sprite picking, `Camera2D` virtual reference rects and `Guides2dExtension`
  brackets and undoable `SpriteRenderer` handle gestures.
  `tests/integration/` (`runtime`): `camera_status`.
- Steps: `breadth.acacia-rendering2d-editor`, with `runtime`, `host`,
  `world-view` and `tweening`.

## Entry points

- `register`, called by the editor app, the editor CLI and the play
  child through their `package_editors.rs`.
