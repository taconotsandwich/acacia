# acacia-animation2d

The 2D animation domain: `SpriteAnimationClip` and `SpriteAnimator` flipbook
playback, `Skeleton2D`, `Skin2D`, `AnimationClip2D`, `TrackMixer2D` and
`Animator2D` skeletal evaluation, `.acaciadata` loaders, `AnimationPlugin2D`,
and sprite playback inspection.

Package: `acacia-animation2d`. Zone: runtime.

## Responsibilities

- Owns `SpriteAnimationClip` and its stored form `StoredSpriteAnimationClip`,
  delegating frame-offset traversal and timing to `acacia-animation-core`.
- Owns `SpriteAnimator` playback: direct and owned plays, results in the
  shared `acacia_core::playback` table, finish events. With
  `native-scripts`, the Rust script calls `of`, `play`, `play_owned`,
  `current_frame` and `progress` reach a node's animator through `ScriptCtx`.
- Draws nothing: the frame reaches `acacia-render2d`'s collect step
  through its effective-sprite registry, so this crate sits above
  `acacia-render2d` and the dependency stays one-way.
- Holds no importer (`acacia-animation2d-import`), no C ABI
  (`acacia-animation2d-ffi`) and no editor UI.

## Layout

| Module | Responsibility |
|---|---|
| `clip` | `SpriteAnimationClip` and `StoredSpriteAnimationClip`; built without `render` |
| `animator` | `SpriteAnimator` (and its script calls with `native-scripts`), `SpritePlayOptions`, `SpriteReplacement`, `SpritePlayError`, `SpriteAnimatorFinishedEvent`, `sprite_animator_tick_system` |
| `loader` | `SpriteAnimationClipLoader`: decodes baked `.acaciadata` records and turns frame ids into sprite handles and dependencies |
| `plugin`, `node_descriptors` | `AnimationPlugin2D`, `register_animation_2d_loaders`, `register_sprite_animator_effective_sprite` under `SPRITE_ANIMATOR_OVERRIDE_ID`; `register_sprite_animator_descriptor`, `register_animator_2d_descriptor` |
| `skeleton`, `tracks` | `Skeleton2D`, `Skin2D`, `CustomSkinTable2D`, `SkeletonPose2D`, 6 attachment kinds, IK/transform/path/physics solvers, `SkeletonClipper2D`; `AnimationClip2D`, Bezier/linear/stepped timelines, `DeformState2D`, multi-track `TrackMixer2D`, `.acaciadata` codecs/loaders |
| `skeletal_animator` | `Animator2D`, `ANIM_EVALUATE_2D_SET` (`Frame`/`Fixed`), `PlaybackTable` track lifecycle, `AnimationTagEvent` dispatch, `CHECKPOINT_DOMAIN_2D` capture/restore |
| `shaders` | `SKELETON2D_SHADER_NAME`, `SKELETON2D_LIT_SHADER_NAME`, and `shader-authoring` WGSL variant registries (`skeleton2d.wgsl` minified in `build.rs`) |
| `inspection` | `SpriteInspectionProvider`, `SpriteAnimationInspectionRecorder`, `SpriteAnimationPreview` |
| `engine` | Engine-internal clip/animator accessors, constructors and `checked_write` validation/apply helpers; `clip_handle`, the one lookup of the handle an animator plays a clip id through |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `SpriteAnimationClip`: sprite handles, cumulative `frame_offsets` (one
  per frame plus the traversal end), repeat count and direction.
- `SpriteAnimator`: the clip handle, playhead, speed, clock domain and the
  `PlaybackTable` of owned plays. `current_sprite` is what gets drawn.
- `Skeleton2D`, `Skin2D`, `CustomSkinTable2D`, `SkeletonPose2D` and
  `SkeletonClipper2D`: static 2D bone/slot/constraint rig, skin tables,
  `SlotTable` custom skins, rest/world bone evaluation, IK/transform/`Spline2D`
  path/caller-stepped physics solvers, weighted deformation and polygon clipping.
- `AnimationClip2D`, `DeformState2D`, `TrackMixer2D` and `Animator2D`: 2D
  skeletal timelines, FFD vertex offsets, multi-track `TrackMixBlend` pose
  mixing, `BoneMask` layering, `PlaybackTable` outcomes, `AnimationTagEvent`s
  and `CHECKPOINT_DOMAIN_2D` rollback snapshots.

## Flow

1. `AnimationPlugin2D` registers `SpriteAnimator`, `Animator2D`, their node
   descriptors, `.acaciadata` loaders (`SpriteAnimationClipLoader`,
   `Skeleton2DLoader`, `Skin2DLoader`, `AnimationClip2DLoader`, `BoneMaskLoader`),
   `CustomSkinTable2D`, `AnimationTagEvent`, `CHECKPOINT_DOMAIN_2D`,
   `SpriteAnimatorTick` in `Phase::Update`, `AnimEvaluate2D` in
   `Phase::LateUpdate` and `Phase::FixedUpdate`, and the effective-sprite
   contributor.
2. `sprite_animator_tick_system` advances active sprite animators by their
   clock's delta; `animator_2d_evaluate_system` advances `Frame` and `Fixed`
   skeletal animators on their matching schedule and emits `AnimationTagEvent`s.
3. The 2D collect step asks the effective-sprite registry, which calls
   `sprite_animator_effective_sprite` for flipbook entities.

## Invariants and decisions

1. The renderer's authored sprite is never written, so editors and
   scripts always read the authored frame.
2. `SpriteAnimator` and `SpriteAnimationClipLoader` use
   `acacia-animation-core`'s frame-offset traversal helpers, so a clip
   samples identically wherever it is read. Ping-pong repeats alternate
   direction and do not replay the turning frame.
3. Indefinite playback wraps to its shortest cycle so float precision
   stays bounded; finite playback stops after exactly `repeat_count`
   traversals and pulses `just_finished` for one tick.
4. A sprite has nothing to fade: a playback keeps contributing its frame,
   whatever its result, until another request replaces it or its clip is
   lost. A loading clip holds; a failed or missing one loses an owned
   playback.
5. An owned play names a `SpriteReplacement`: `Interrupt` ends what runs
   as `Interrupted`, `Reject` refuses the request. Handles are issued at
   once (`issue_playback`) for deferred script commands, and
   `play_owned_as` ignores a handle it did not issue.
6. A Rust script call never reads or makes a loader handle's payload in the
   calling image: `play` resolves the clip with `load_asset_by_id` and binds
   it with `acacia_script_host::engine::store_loader_handle`, and
   `current_frame` and `progress` borrow the clip through `AssetHandle::asset`.
   Host-side readers use `engine::animator_current_frame` and `animator_progress`.
   `SpriteAnimator` implements `CallAccess`: its reads read the animator and its
   writes write it, which `call_read` or `call_write` grants a script.
7. The loader refuses mismatched frame and duration counts and any
   duration that is not finite and positive.
8. The plugin is data-only, with no GPU dependency, so headless and
   server builds install it.
9. Inspection only reads. The provider installs the recorder only in an
   inspected session; `SpriteAnimationPreview` runs one animator in a
   world of its own that moves only when stepped and needs no asset
   server.

## Dependencies

- `acacia-animation-core`, `acacia-api-desc`, `acacia-core`, `acacia-curve`,
  `acacia-binary`, `acacia-loader`, `acacia-node`, `acacia-render2d`,
  `acacia-spline`, `earcutr`; `render` adds `acacia-ecs`, `acacia-events`,
  `acacia-app`, `acacia-inspection`; `native-scripts` adds `acacia-script-host`;
  `shader-authoring` adds `acacia-shader`; build uses `acacia-wgsl-minify`.
- Dependents: `acacia`, `acacia-runtime`, `acacia-animation2d-ffi`,
  `acacia-animation2d-import`, `acacia-animation2d-shader-aot`,
  `acacia-animation2d-editor`, `acacia-animation3d-editor`,
  `acacia-animation3d-ffi`, `acacia-rendering2d-editor`, `acacia-build`,
  `acacia-editor-manifest`.

## Features

- `render` (default): everything beyond `clip` and static skeleton/shader names.
- `asset-data`: clip data only, with `acacia-render2d/asset-data`; used by
  `acacia-animation2d-import`.
- `authoring`: authoring support in `acacia-api-desc`, `acacia-binary`,
  `acacia-node` and `acacia-render2d`; turned on by `acacia-build`.
- `native-scripts`: `render` and the `SpriteAnimator` script calls; the `script`
  feature of `acacia` turns it on.
- `shader-authoring`: exposes `SKELETON2D_SHADER_VARIANTS` for AOT baking.

## Testing

- `src/tests/` mirrors the modules; `src/tests/animator/playback.rs`
  holds the playback contract, `src/tests/engine.rs` the clip handle lookup, and
  `src/tests/animator/lookup.rs` runs the script calls in a `ScriptHarness` over a served clip, from
  declared scripts too (`#[script]` of the `acacia-script-rs` dev-dependency), with
  `native-scripts` on in every test build through the self dev-dependency. `tests/integration/main.rs`
  drives `collect_sprites` through the effective-sprite override.
- Steps: `breadth.acacia-animation2d`; the sprite `animation.playback.*`
  and the `animation.assets.*` steps in `.config/just/verify/animation.just`
  and the sprite `animation.inspection.*` steps in
  `.config/just/verify/animation-inspection.just` run its tests by exact
  name.

## Entry points

- `AnimationPlugin2D` (`register_animation_2d_loaders`, `CHECKPOINT_DOMAIN_2D`),
  added by `acacia-runtime`, `acacia-editor-manifest` and the World View stage
  of `acacia-animation2d-editor`.
- `SpriteInspectionProvider`, registered by `AnimationPlugin2D`;
  `install_sprite_animation_inspection`; `SpriteAnimationPreview`, used by
  `acacia-animation3d-editor`.
- `script`: opt-in script surface re-exporting 2D sprite animation clip, animator and event types.
