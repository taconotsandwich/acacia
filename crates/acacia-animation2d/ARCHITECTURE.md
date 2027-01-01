# acacia-animation2d

The 2D animation domain: `SpriteAnimationClip` and `SpriteAnimator` flipbook
playback, `Skeleton2D`, `Skin2D`, `AnimationClip2D`, `TrackMixer2D`,
`AnimationGraph2D`, `Montage2D`, and `Animator2D` skeletal evaluation,
`SkeletonRenderer` and `SkeletonRenderPlugin2D` painter draws,
`SkeletonShadowCaster` 2D shadow hull sync, `SocketAttachment2D`,
`TransformAnimationTarget2D`, `SkeletonCollider` and `RagdollMapping2D` physics
coupling, `.acaciadata` loaders, `AnimationPlugin2D`, and sprite inspection.

Package: `acacia-animation2d`. Zone: runtime.

## Responsibilities

- Owns `SpriteAnimationClip` and `StoredSpriteAnimationClip`, delegating
  frame-offset traversal and timing to `acacia-animation-core`.
- Owns `SpriteAnimator` playback: direct and owned plays, results in
  `acacia_core::playback`, finish events, and (`native-scripts`) Rust script
  calls reaching a node's animator through `ScriptCtx`.
- Owns `Skeleton2D`, `Skin2D`, `AnimationClip2D`, `TrackMixer2D`,
  `AnimationGraph2D` (`AG2D` codec, evaluator, hot-reload transfer, and
  `graph-authoring` schema/compiler), `Montage2D`, `Animator2D`,
  `SkeletonRenderer` (`RenderDrawContributor2D` in `acacia-render2d`),
  `SkeletonShadowCaster` (`lighting-2d`), `SocketAttachment2D`,
  `TransformAnimationTarget2D`, and (`physics-2d`) `SkeletonCollider` and
  `RagdollMapping2D`.
- Holds no importer (`acacia-animation2d-import`), no C ABI
  (`acacia-animation2d-ffi`) and no editor UI.

## Layout

| Module | Responsibility |
|---|---|
| `clip`, `loader` | `SpriteAnimationClip`, `StoredSpriteAnimationClip` (built without `render`), `SpriteAnimationClipLoader` |
| `animator` | `SpriteAnimator`, `SpritePlayOptions`, `SpriteReplacement`, `SpritePlayError`, `SpriteAnimatorFinishedEvent`, `sprite_animator_tick_system` |
| `plugin`, `node_descriptors` | `AnimationPlugin2D`, `register_animation_2d_loaders`, effective-sprite contributor (`SPRITE_ANIMATOR_OVERRIDE_ID`), `.node` descriptor registrations |
| `skeleton`, `tracks` | `Skeleton2D`, `Skin2D`, `RuntimeSkin2D`, `RuntimeSkinTable2D`, `BonePose2D`, typed slot/constraint indices, `SkeletonPose2D`, 6 attachment kinds, IK/transform/path/physics solvers, `SkeletonClipper2D`; `AnimationClip2D` (with `SyncMarker`s), timelines, `DeformState2D`, `TrackPlayOptions`, `TrackMixer2D`, `.acaciadata` codecs/loaders |
| `graph`, `montage` | `AnimationGraph2D` (`AG2D` binary codec v0, Kahn sort, state ownership layout, 9 node kinds including 1D/2D blend spaces with sync groups, `PlaybackChannel`, `MontageSlot`, hot-reload `transfer_state_2d`, and `graph-authoring` `AnimationGraph2DSchema` / `AnimationGraph2DCompiler`); `Montage2D`, `Montage2DLoader`, `Montage2DSource`, `MontageInstance2D` |
| `skeletal_animator` | `Animator2D`, `Animator2DError`, `ANIM_EVALUATE_2D_SET` (`Frame`/`Fixed`), graph + montage + track layering, parameter overrides, `PlaybackTable` lifecycle, persistent slot/bone/constraint overrides, `AnimationTagEvent` dispatch, `CHECKPOINT_DOMAIN_2D` capture/restore, and (`native-scripts`) `CallAccess`/`ScriptCtx` world calls |
| `renderer`, `shaders` | `SkeletonRenderer`, `SkeletonRenderPlugin2D` (`SKELETON2D_DRAW_CONTRIBUTOR`), deformed-triangle picking/guide helpers, 4-mode `SlotBlendMode` + `LIT` MRT pipelines, `SkeletonShadowCaster`; `skeleton2d.wgsl` variant sets |
| `sockets`, `transform_target`, `physics_sync` | `SocketAttachment2D` (`WorldPlacedComponents` + child propagation), `TransformAnimationTarget2D`, `SkeletonCollider`, `RagdollMapping2D` |
| `inspection`, `engine`, `script` | `SpriteInspectionProvider` (`acacia.animation2d`), `Animator2DInspectionProvider` (`acacia.animation2d.skeletal`), `SpriteAnimationPreview`; engine-internal asset/handle wrappers and `check_*`/`apply_*` writes (`engine`, `engine_skeletal`, `engine_graph`); opt-in `script` re-exports |

## Key types

- `SpriteAnimationClip` and `SpriteAnimator`: flipbook frame handles,
  `frame_offsets`, repeat/direction, playhead, speed, clock and `PlaybackTable`.
- `Skeleton2D`, `Skin2D`, `RuntimeSkin2D`, `RuntimeSkinTable2D`, `BonePose2D`,
  `SkeletonPose2D`, `SkeletonClipper2D`, `AnimationClip2D`, `DeformState2D`,
  `TrackPlayOptions`, `TrackMixer2D`, `AnimationGraph2D`, `Montage2D`, and
  `Animator2D`: 2D skeletal rig, composite skins, constraints, FFD deformation,
  pose-slot graph evaluation, masked montages, multi-track `TrackMixBlend`
  mixing, persistent overrides, `BoneMask`, `PlaybackTable` and
  `CHECKPOINT_DOMAIN_2D` snapshots.
- `SkeletonRenderer`, `SkeletonRenderPlugin2D` and `SkeletonShadowCaster`:
  two-color tinting, `Fill`/`TextureRef`/tint overrides, `separator_slots`
  `SortOrder` splitting, `SkeletonClipper2D` batching, and 2D shadow hulls.
- `SocketAttachment2D`, `TransformAnimationTarget2D`, `SkeletonCollider` and
  `RagdollMapping2D`: bone/point-slot world sockets, hierarchy-relative child
  transform targets, deformed polygon collider sync, and 2D ragdoll coupling.

## Flow

1. `AnimationPlugin2D` (headless-safe, no GPU device required) registers
   all eight 2D animation components and their `.node` descriptors,
   `.acaciadata` loaders (`Skeleton2D`, `Skin2D`, `AnimationClip2D`,
   `AnimationGraph2D`, `Montage2D`, `BoneMask`, `SpriteAnimationClip`),
   `RuntimeSkinTable2D`, `AnimationTagEvent`, `CHECKPOINT_DOMAIN_2D`,
   `SpriteAnimatorTick`, `AnimEvaluate2D`, transform target and socket
   propagation sets (`PreRender` pinned after `PropagateTransforms` and before
   2D consumers), optional `physics-2d` sets, and the effective-sprite
   contributor.
2. When `Animator2D` holds a loaded `AnimationGraph2D`, `AnimEvaluate2D`
   advances active/outgoing montages, evaluates the pose-slot graph, layers
   any active imperative `TrackMixer2D` tracks on top, applies persistent
   overrides, and runs the `Skeleton2D` constraint update plan (evaluating any
   unscheduled named-skin weighted path control bones on demand).
3. `SkeletonRenderPlugin2D` registers `SKELETON2D_DRAW_CONTRIBUTOR` in
   `RenderDrawRegistry2D`, prepares deformed/clipped batches in
   `Phase::PreRender`, and (with `lighting-2d`) syncs `SkeletonShadowCaster`.

## Invariants and decisions

1. Flipbook playback never mutates `SpriteRenderer`'s authored sprite;
   `SpriteAnimator` and `SpriteAnimationClipLoader` share
   `acacia-animation-core`'s frame-offset helpers, bounded cycle wrapping,
   one-tick `just_finished`, `SpriteReplacement`, and `CallAccess` script safety.
2. `AnimationPlugin2D` stays data-only so headless, manifest-harvest and server
   builds install it without a `GpuDevice`; GPU preparation lives in
   `SkeletonRenderPlugin2D` and no-ops when `GpuDevice` is absent.
3. `SkeletonRenderer` shares `SpriteViewBuffer` at `@group(0)`, maps `[0, 1]`
   attachment UVs onto each `Sprite`'s atlas rect, culls against `Camera2D`,
   invalidates resident skin texture scans on `AssetEvent` reload, unload
   or removal, and in lit passes discards zero-alpha fragments while writing
   `SkeletonVertex2D::sort_layer` into `@location(1).a` (replace, unblended).
   Its draws carry their entity, so a `SortingGroup` sorts and lights them.
4. `graph-authoring` stays opt-in so runtime and script crates never pull
   `acacia-graph`; `ANIMATION_GRAPH_2D_DOMAIN_KEY` remains available without it.
5. `sync_skeleton_shadow_caster_system`, `SocketAttachment2D`,
   `TransformAnimationTarget2D`, `SkeletonCollider` and `RagdollMapping2D`
   guard every write with equality checks (`write_if_changed`). An active
   `SkeletonCollider` statelessly owns `Collider2D` enablement (on with a
   polygon, off without); `CHECKPOINT_DOMAIN_2D` snapshots and restores both
   `TrackMixer2D` tracks and `AnimationGraph2D`/`Montage2D` state.

6. `TrackPlayOptions::fade` of `None` takes the mix table's fade for the two
   clips; a fade of 0 seconds is a cut and beats the table.

## Dependencies

- `acacia-animation-core`, `acacia-api-desc`, `acacia-core`, `acacia-curve`,
  `acacia-binary`, `acacia-loader`, `acacia-node`, `acacia-render2d`,
  `acacia-spline`, `acacia-value`, `earcutr`, `thiserror`; `render` adds
  `acacia-ecs`, `acacia-events`, `acacia-app`, `acacia-gpu`, `acacia-image`,
  `acacia-inspection`, `acacia-render`, `acacia-rhi`, `acacia-shader`;
  `graph-authoring` adds `acacia-graph`; `lighting-2d` adds `acacia-light2d`;
  `physics-2d` adds `acacia-physics-core`, `acacia-physics2d` and
  `acacia-animation-core/physics`; `native-scripts` adds `acacia-script-host`;
  build uses `acacia-wgsl-minify`.
- Dependents: `acacia`, `acacia-runtime`, `acacia-animation2d-ffi`,
  `acacia-animation2d-import`, `acacia-import-spine`,
  `acacia-animation2d-shader-aot`, `acacia-animation2d-editor`,
  `acacia-animation3d-editor`, `acacia-animation3d-ffi`,
  `acacia-behavior-animation`, `acacia-graph-import`,
  `acacia-rendering2d-editor`, `acacia-build`, `acacia-import`,
  `acacia-editor-manifest`.

## Features

- `render` (default), `asset-data`, `authoring`, `graph-authoring`,
  `lighting-2d`, `native-scripts`, `physics-2d`, and `shader-authoring`.

## Testing

- `src/tests/` mirrors the modules (`animator`, `engine`, `skeleton`, `tracks`,
  `graph`, `skeletal_animator`, `renderer`, `sockets_physics`, `inspection`);
  `tests/integration/main.rs` drives `collect_sprites`; `benches/skeletal_eval.rs`
  (`animation2d-skeletal` in `benchmarks.toml`) counts skeletal evaluation
  instructions, and `benches/sprite_animation.rs` (`sprite-animation`) counts
  playing, paused and finished sprites plus sprite resolution.
- Steps: `breadth.acacia-animation2d`, `animation.playback.*`,
  `animation.assets.*`, and `animation.inspection.*`.

## Entry points

- `AnimationPlugin2D`, `SkeletonRenderPlugin2D`, `SpriteInspectionProvider`,
  `Animator2DInspectionProvider`, `SpriteAnimationPreview`, and `script`.
