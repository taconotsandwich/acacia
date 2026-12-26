# acacia-animation2d

The 2D animation domain: `SpriteAnimationClip` and `SpriteAnimator` flipbook
playback, `Skeleton2D`, `Skin2D`, `AnimationClip2D`, `TrackMixer2D` and
`Animator2D` skeletal evaluation, `SkeletonRenderer` and `SkeletonRenderPlugin2D`
painter draws, `SkeletonShadowCaster` 2D shadow hull sync, `.acaciadata` loaders,
`AnimationPlugin2D`, and sprite playback inspection.

Package: `acacia-animation2d`. Zone: runtime.

## Responsibilities

- Owns `SpriteAnimationClip` and `StoredSpriteAnimationClip`, delegating
  frame-offset traversal and timing to `acacia-animation-core`.
- Owns `SpriteAnimator` playback: direct and owned plays, results in
  `acacia_core::playback`, finish events, and (`native-scripts`) Rust script
  calls reaching a node's animator through `ScriptCtx`.
- Owns `Skeleton2D`, `Skin2D`, `AnimationClip2D`, `TrackMixer2D`, `Animator2D`,
  `SkeletonRenderer` (`RenderDrawContributor2D` in `acacia-render2d`'s painter
  pass, sharing `SpriteViewBuffer`), and `SkeletonShadowCaster` (`lighting-2d`
  sync into `acacia_light2d::GeneratedShadowOccluders2D`).
- Holds no importer (`acacia-animation2d-import`), no C ABI
  (`acacia-animation2d-ffi`) and no editor UI.

## Layout

| Module | Responsibility |
|---|---|
| `clip`, `loader` | `SpriteAnimationClip`, `StoredSpriteAnimationClip` (built without `render`), `SpriteAnimationClipLoader` |
| `animator` | `SpriteAnimator`, `SpritePlayOptions`, `SpriteReplacement`, `SpritePlayError`, `SpriteAnimatorFinishedEvent`, `sprite_animator_tick_system` |
| `plugin`, `node_descriptors` | `AnimationPlugin2D`, `register_animation_2d_loaders`, effective-sprite contributor (`SPRITE_ANIMATOR_OVERRIDE_ID`), `.node` descriptor registrations |
| `skeleton`, `tracks` | `Skeleton2D`, `Skin2D`, `CustomSkinTable2D`, `SkeletonPose2D`, 6 attachment kinds, IK/transform/path/physics solvers, `SkeletonClipper2D`; `AnimationClip2D`, timelines, `DeformState2D`, `TrackMixer2D`, `.acaciadata` codecs/loaders |
| `skeletal_animator` | `Animator2D`, `ANIM_EVALUATE_2D_SET` (`Frame`/`Fixed`), `PlaybackTable` track lifecycle, `AnimationTagEvent` dispatch, `CHECKPOINT_DOMAIN_2D` capture/restore |
| `renderer`, `shaders` | `SkeletonRenderer`, `SkeletonRenderPlugin2D` (`SKELETON2D_DRAW_CONTRIBUTOR`), 4-mode `SlotBlendMode` + `LIT` MRT pipelines, `SkeletonShadowCaster`; `skeleton2d.wgsl` variant sets |
| `inspection`, `engine`, `script` | `SpriteInspectionProvider`, `SpriteAnimationInspectionRecorder`, `SpriteAnimationPreview`; engine-internal `clip_handle` and checked writes; opt-in `script` re-exports |

## Key types

- `SpriteAnimationClip` and `SpriteAnimator`: flipbook frame handles,
  `frame_offsets`, repeat/direction, playhead, speed, clock and `PlaybackTable`.
- `Skeleton2D`, `Skin2D`, `CustomSkinTable2D`, `SkeletonPose2D`,
  `SkeletonClipper2D`, `AnimationClip2D`, `DeformState2D`, `TrackMixer2D` and
  `Animator2D`: 2D skeletal rig, skin/custom-skin tables, constraints, FFD
  deformation, multi-track `TrackMixBlend` mixing, `BoneMask`, `PlaybackTable`
  and `CHECKPOINT_DOMAIN_2D` snapshots.
- `SkeletonRenderer`, `SkeletonRenderPlugin2D` and `SkeletonShadowCaster`:
  two-color `(light_rgba, dark_rgb)` tinting, `Fill`, `TextureRef` and per-slot
  tint overrides, `separator_slots` `SortOrder` splitting (`sort_order + 2 * k`
  per part), `SkeletonClipper2D` batching, and entity-local 2D shadow hull /
  `BoundingBox` synchronization.

## Flow

1. `AnimationPlugin2D` (headless-safe, no GPU device required) registers
   `SpriteAnimator`, `Animator2D`, `SkeletonRenderer`, `SkeletonShadowCaster`,
   their descriptors, `.acaciadata` loaders, `CustomSkinTable2D`,
   `AnimationTagEvent`, `CHECKPOINT_DOMAIN_2D`, `SpriteAnimatorTick`,
   `AnimEvaluate2D` (`LateUpdate`/`FixedUpdate`), and the effective-sprite
   contributor.
2. `SkeletonRenderPlugin2D` registers `SKELETON2D_DRAW_CONTRIBUTOR` in
   `RenderDrawRegistry2D`, prepares and uploads deformed/clipped vertex batches
   in `Phase::PreRender`, and (with `lighting-2d`) runs
   `sync_skeleton_shadow_caster_system` before `"PrepareShadow2DFrame"`.

## Invariants and decisions

1. Flipbook playback never mutates `SpriteRenderer`'s authored sprite;
   `SpriteAnimator` and `SpriteAnimationClipLoader` share
   `acacia-animation-core`'s frame-offset helpers, bounded cycle wrapping,
   one-tick `just_finished`, `SpriteReplacement`, and `CallAccess` script safety.
2. `AnimationPlugin2D` stays data-only so headless, manifest-harvest and server
   builds install it without a `GpuDevice`; GPU preparation lives in
   `SkeletonRenderPlugin2D` and silently no-ops when `GpuDevice` is absent.
3. `SkeletonRenderer` binds `SpriteRenderResources.view_bgl` and
   `SpriteViewBuffer` at `@group(0)`, so skeletal geometry projects onto the
   same camera pixels as `SpriteRenderer` without computing its own matrix.
4. Local `[0, 1]` attachment UVs map onto each `Sprite`'s normalized atlas rect
   (kept under `TextureRef` overrides so recoloured atlas pages map 1:1, while
   `premultiplied_alpha` alone selects premultiplied vs straight alpha for an
   override). Attachments outside `Camera2D`'s viewport are culled before
   clipping, tangent computation and GPU upload; GPU vertex/index buffers grow
   via `grow_capacity_pow2`, and skin textures are scanned once while resident
   (clearing on `AssetEvent` reload, unload or removal).
5. `sync_skeleton_shadow_caster_system` refills its source slice in
   `GeneratedShadowOccluders2D` without mutating authored `ShadowCaster`
   components and compares before borrowing mutably to avoid idle change marks.
6. Inspection only reads; `SpriteAnimationPreview` runs in an isolated world.

## Dependencies

- `acacia-animation-core`, `acacia-api-desc`, `acacia-core`, `acacia-curve`,
  `acacia-binary`, `acacia-loader`, `acacia-node`, `acacia-render2d`,
  `acacia-spline`, `earcutr`; `render` adds `acacia-ecs`, `acacia-events`,
  `acacia-app`, `acacia-gpu`, `acacia-image`, `acacia-inspection`,
  `acacia-render`, `acacia-rhi`, `acacia-shader`; `lighting-2d` adds
  `acacia-light2d`; `native-scripts` adds `acacia-script-host`; build uses
  `acacia-wgsl-minify`.
- Dependents: `acacia`, `acacia-runtime`, `acacia-animation2d-ffi`,
  `acacia-animation2d-import`, `acacia-animation2d-shader-aot`,
  `acacia-animation2d-editor`, `acacia-animation3d-editor`,
  `acacia-animation3d-ffi`, `acacia-rendering2d-editor`, `acacia-build`,
  `acacia-editor-manifest`.

## Features

- `render` (default), `asset-data`, `authoring`, `lighting-2d`,
  `native-scripts`, and `shader-authoring`.

## Testing

- `src/tests/` mirrors the modules (`animator`, `engine`, `skeleton`, `tracks`,
  `skeletal_animator`, `renderer`); `tests/integration/main.rs` drives
  `collect_sprites` through the effective-sprite override.
- Steps: `breadth.acacia-animation2d`, `animation.playback.*`,
  `animation.assets.*`, and `animation.inspection.*`.

## Entry points

- `AnimationPlugin2D`, `SkeletonRenderPlugin2D`, `SpriteInspectionProvider`,
  `SpriteAnimationPreview`, and `script`.
