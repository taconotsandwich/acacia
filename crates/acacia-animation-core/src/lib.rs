//! Dimension-free animation primitives shared across 2D and 3D animation and
//! animated tilemaps.

#![forbid(unsafe_code)]

pub mod bone;
pub mod checkpoints;
pub mod clip_cursor;
pub mod engine;
pub mod graph;
pub mod lod_mode;
pub mod loop_mode;
pub mod montage;
pub mod ragdoll;
pub mod root_motion;
pub mod script;
pub mod state_codec;
pub mod sync;
pub mod tags;
pub mod update_mode;

pub use bone::{BoneIndex, BoneMask, BoneMaskLoader};
pub use checkpoints::{
    AnimationCheckpoint, AnimationCheckpointError, AnimationCheckpoints, CapturedCheckpoint, CheckpointCaptureFn,
    CheckpointDomains,
};
pub use clip_cursor::{
    ClipPlaybackCursor, ClipTiming, FrameOffsetsError, PlaybackDirection, PlaybackStep, build_frame_offsets,
    playback_cycle_duration, playback_frame_at, playback_repeat_duration,
};
pub use graph::{
    AnimationBool, AnimationFade, AnimationFloat, AnimationInt, AnimationNodeId, AnimationParameterDescriptor,
    AnimationParameterId, AnimationParameterKind, AnimationParameterName, AnimationParameters, AnimationPlayError,
    AnimationRestart, AnimationSeekEvents, AnimationSlot, AnimationSlotDescriptor, AnimationSlotId, AnimationState,
    AnimationSync, AnimationTrigger, AnimatorParameterLayout, FollowOnOptions, GraphInstanceError, MAX_FOLLOW_ONS,
    MAX_PARAMETER_OVERRIDES, OverriddenParameter, ParameterLayout, PlayStateOptions, StateTarget,
};
pub use lod_mode::AnimationLodMode;
pub use loop_mode::LoopMode;
pub use montage::{MontageSection, MontageSectionError, SlotReplacement};
pub use ragdoll::{RagdollPhase, RagdollState, RagdollTransitionError};
pub use root_motion::RootMotionMode;
pub use sync::{SyncGroupConfig, SyncMarker, compute_sync_time, synced_follower_cursor};
pub use tags::{ActiveTagTracker, AnimationTag, AnimationTagEvent, AnimationTagSample, TagEventType, TagPayload};
pub use update_mode::AnimationUpdateMode;

#[cfg(test)]
mod tests;
