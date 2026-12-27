//! Engine-internal 2D skeletal animation clips, Spine 4.2 Bezier/linear/stepped
//! keyframe timelines, `.acaciadata` codecs/loaders, FFD deform state, and
//! multi-track `TrackMixer2D` pose blending.

pub(crate) mod blend;
mod blend_constraints;
pub mod clip;
pub mod codec;
pub mod curve;
pub mod deform;
pub mod entry;
#[cfg(feature = "render")]
pub mod loader;
pub mod mixer;
mod mixer_eval;

pub use clip::{
    ANIMATION_CLIP_2D_FORMAT_VERSION, AnimationClip2D, AnimationClip2DValidationError, DeformKey2D, DeformTimeline2D,
    IKConstraintKey2D, IKConstraintTimeline2D, MAX_CLIP_SYNC_MARKERS_2D, MAX_CLIP_TAGS_2D, MAX_CLIP_TIMELINES_2D,
    PhysicsChannel2D, PhysicsConstraintResetTimeline2D, PropertyId2D, SampledIK2D, SequenceKeyValue2D, SequenceMode2D,
    SequenceTimeline2D, StoredAnimationClip2D, Timeline2D, evaluate_sequence_frame,
};
#[cfg(any(feature = "authoring", feature = "render"))]
pub use codec::encode_animation_clip_2d;
pub use codec::{AnimationClip2DCodecError, decode_animation_clip_2d};
pub use curve::{
    Curve2D, CurveSegment2D, Keyframe2D, ScalarCurveSegment2D, SteppedCurve2D, SteppedKey2D, evaluate_bezier_2d,
    validate_bezier_handles_2d,
};
pub use deform::DeformState2D;
pub use entry::{
    MAX_MIX_TABLE_ENTRIES_2D, MAX_MIXING_FROM_PER_TRACK_2D, MAX_TRACK_QUEUE_2D, MAX_TRACKS_2D, QueuedTrackEntry2D,
    TrackEntry2D, TrackMixBlend, TrackMixerError2D, TrackMixerSnapshot2D, TrackPlayOptions, TrackPlayOptions2D,
    TrackSlotSnapshot2D,
};
#[cfg(feature = "render")]
pub use loader::AnimationClip2DLoader;
pub use mixer::{TrackMixer2D, TrackMixerApplyContext2D, TrackTagNotification2D};

#[cfg(test)]
#[path = "../tests/tracks/mod.rs"]
mod tests;
