# acacia-animation-core

Dimension-free animation primitives shared by 2D skeletal and sprite animation,
3D skeletal animation, and animated tilemaps: frame-offset clip cursors, loop
and update modes, bone indices and masks, tag ranges and event tracking, sync
markers, graph parameter stores and owned overrides, playback channel options,
montage slots and sections, root-motion and ragdoll contracts, and the
host-vtable animation checkpoint store.

Package: `acacia-animation2d`, `acacia-animation3d`, `acacia-tilemap`. Zone: runtime.

## Responsibilities

- Owns dimension-neutral animation value types, errors, parameter tables, tag
  trackers, clip-cursor helpers and checkpoint scheduling shared across 2D and
  3D animation domains.
- Exposes `pub mod script` for the `acacia::animation` (`Acacia.Engine.Animation`)
  script API items and `pub mod engine` for internal constructors, accessors
  and C ABI validation helpers.
- Selects neither `dimension-2d` nor `dimension-3d` on any dependency, holds no
  `unsafe` code (`forbid(unsafe_code)`), and names no concrete 2D or 3D
  animator, skeleton, renderer or C ABI symbol.

## Layout

| Module | Responsibility |
|---|---|
| `clip_cursor`, `loop_mode` | `PlaybackDirection`, `ClipTiming`, `ClipPlaybackCursor`, `PlaybackStep`, `FrameOffsetsError`, `build_frame_offsets`, `playback_frame_at`, `playback_cycle_duration`, `playback_repeat_duration`; `LoopMode` (with `DescriptorField`) |
| `update_mode`, `lod_mode`, `root_motion` | `AnimationUpdateMode` and `AnimationLodMode` (with `DescriptorField`); `RootMotionMode` |
| `bone`, `montage`, `ragdoll` | `BoneIndex`, `BoneMask` and `BoneMaskLoader`; `SlotReplacement`, `MontageSection` and `MontageSectionError`; `RagdollPhase`, `RagdollState` and `RagdollTransitionError` |
| `tags`, `sync`, `state_codec` | `TagPayload`, `AnimationTag`, `TagEventType`, `AnimationTagEvent`, `AnimationTagSample`, `ActiveTagTracker`; `SyncMarker`, `SyncGroupConfig`, `compute_sync_time`, `synced_follower_cursor`; canonical `ordered_map` serializer |
| `graph` | `AnimationNodeId`, `AnimationParameterId`, `AnimationSlotId`, `AnimationSlot`, `AnimationSlotDescriptor`, `AnimationParameterKind`, `AnimationParameterDescriptor`, `AnimationParameterName`, `ParameterLayout`, `AnimatorParameterLayout`, `AnimationPlayError`, `AnimationParameters`, `OverriddenParameter`, typed parameter handles (`AnimationFloat`, `AnimationBool`, `AnimationInt`, `AnimationTrigger`), `AnimationState`, `AnimationFade`, `AnimationRestart`, `AnimationSeekEvents`, `AnimationSync`, `PlayStateOptions`, `FollowOnOptions`, `StateTarget`, `GraphInstanceError` |
| `checkpoints` | `AnimationCheckpoint`, `AnimationCheckpointError`, `AnimationCheckpoints`, `CapturedCheckpoint`, `CheckpointCaptureFn` and `CheckpointDomains` |
| `engine`, `src/script.rs` | Engine-internal field accessors, constructors, parameter-override stack helpers, `SPRITE_PLAYBACK_INSPECTION_DOMAIN`, checkpoint install/capture hooks, `EngineEventQueue` tag payload encoder and state-play validators; explicit opt-in script surface |

## Key types

- `ClipPlaybackCursor` and `ClipTiming`: directional frame-offset traversal and
  playhead advancement shared by `acacia-animation2d` and `acacia-tilemap`.
- `ParameterLayout`, `AnimationParameters` and `OverriddenParameter`: flat
  `u16`-indexed parameter storage with revision tracking and bounded
  `PlaybackOwner` override stacks (`MAX_PARAMETER_OVERRIDES`).
- `AnimationParameterName`: a parameter name interned once per process.
  The typed handles carry it beside the name, so an animator finds a
  parameter without hashing the name; it is never serialized.
- `AnimatorParameterLayout`: a `ParameterLayout` with the index of each
  interned name per kind, which `Animator2D` and `Animator3D` hold. It never
  changes once built and its clones share it.
- `AnimationPlayError`: why an animator of either dimension played no state or
  montage.
- `ActiveTagTracker` and `AnimationTagEvent`: raw-cursor point and range tag
  detection across `Once`, `Loop` and `PingPong` clips.
- `AnimationCheckpoints` and `AnimationCheckpoint`: host-vtable store for
  end-of-update animation snapshots and pre-update restores; domain plugins
  register their capture hooks in `CheckpointDomains` by `u64` domain key.

## Invariants and decisions

1. No dependency enables default features that select a world dimension, so
   2D-only and 3D-only builds link this crate without pulling the opposite
   dimension into their graph (`dimension_contract`).
2. `BoneMask` and `ParameterLayout` implement `acacia_core::Asset` under
   `"acacia.animation3d.bonemask"` and `"acacia.animation3d.parameterlayout"`,
   preserving serialized catalog keys. Both `acacia-animation2d`'s
   `AnimationPlugin2D` and `acacia-animation3d`'s `AnimationRuntimePlugin`
   register `BoneMaskLoader` and list `acacia.animation3d.bonemask` in
   `asset_types`.
3. `AnimationCheckpoints` is installed only by script hosts
   (`engine::checkpoints::install`), never by animation runtime plugins, so
   requesting a checkpoint without a script host returns
   `AnimationCheckpointError::NoCheckpointStore`. Domain plugins register
   `CheckpointCaptureFn` hooks in `CheckpointDomains`, keeping plugin dylibs
   free of cross-image function pointers and loader-handle drops.
4. `HashMap` tables (`ParameterLayout`, `TagPayload::Map`, `ActiveTagTracker`)
   serialize through `state_codec::ordered_map` so wire bytes are deterministic.

## Dependencies

- `acacia-core`, `acacia-binary`, `acacia-value`, `acacia-curve`, `acacia-ecs`,
  `acacia-events`, `acacia-loader`, `acacia-app`, `acacia-node`,
  `acacia-api-desc` (all with default features off and `std` enabled), `glam`,
  `serde`, `thiserror`.
- Dependents: `acacia`, `acacia-runtime`, `acacia-animation-ffi`,
  `acacia-animation2d`, `acacia-animation2d-ffi`, `acacia-animation2d-import`,
  `acacia-animation3d`, `acacia-animation3d-ffi`, `acacia-animation3d-import`,
  `acacia-animation3d-editor`, `acacia-behavior-animation`, `acacia-tilemap`,
  `acacia-model-import`.

## Features

- `physics`: exposes `RagdollState` and `RagdollTransitionError` in
  `pub mod script`; turned on weakly by `acacia-physics2d` and
  `acacia-physics3d`.

## Testing

- Unit tests in `src/tests/` cover frame-offset clip traversal, `BoneMask`,
  point and range tag tracking, sync-marker interpolation, synced follower
  cursors, `ParameterLayout` and `AnimationParameters` revisions,
  `OverriddenParameter` owner stacks, and host-vtable checkpoint
  capture/restore lifecycle.
- Covered by `breadth.acacia-animation-core` (`--features physics`).

## Entry points

- `BoneMaskLoader`, `engine::push_animation_tag_engine_event`,
  `engine::checkpoints::{install, register_domain, request_domain, capture_pending, restore_pending}`.
- `script`: shared `acacia::animation` script items re-exported by `acacia`.
