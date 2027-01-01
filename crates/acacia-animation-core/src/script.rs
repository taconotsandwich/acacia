//! Script-facing API re-exports for `acacia::animation` (`Acacia.Engine.Animation`).

pub use crate::bone::{BoneIndex, BoneMask};
pub use crate::checkpoints::{AnimationCheckpoint, AnimationCheckpointError};
pub use crate::graph::{
    AnimationBool, AnimationFade, AnimationFloat, AnimationInt, AnimationNodeId, AnimationParameterId,
    AnimationPlayError, AnimationRestart, AnimationSeekEvents, AnimationSlot, AnimationSlotId, AnimationState,
    AnimationSync, AnimationTrigger, GraphInstanceError, ParameterLayout,
};
pub use crate::lod_mode::AnimationLodMode;
pub use crate::montage::{MontageSection, MontageSectionError, SlotReplacement};
pub use crate::ragdoll::RagdollPhase;
#[cfg(feature = "physics")]
pub use crate::ragdoll::{RagdollState, RagdollTransitionError};
pub use crate::root_motion::RootMotionMode;
pub use crate::tags::{AnimationTag, AnimationTagEvent, TagEventType};
pub use crate::update_mode::AnimationUpdateMode;
