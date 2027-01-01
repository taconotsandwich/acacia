//! Dimension-free animation graph identifiers, parameter descriptors and runtime
//! stores, owned parameter overrides, playback-channel state handles and fades.

pub mod animator_parameter_layout;
pub mod ids;
pub mod overrides;
pub mod parameter;
pub mod parameter_name;
pub mod state;

pub use animator_parameter_layout::AnimatorParameterLayout;
pub use ids::{
    AnimationNodeId, AnimationParameterDescriptor, AnimationParameterId, AnimationParameterKind, AnimationSlot,
    AnimationSlotDescriptor, AnimationSlotId, GraphInstanceError,
};
pub use overrides::{MAX_PARAMETER_OVERRIDES, OverriddenParameter};
pub use parameter::{
    AnimationBool, AnimationFloat, AnimationInt, AnimationParameters, AnimationTrigger, ParameterLayout,
};
pub use parameter_name::AnimationParameterName;
pub use state::{
    AnimationFade, AnimationPlayError, AnimationRestart, AnimationSeekEvents, AnimationState, AnimationSync,
    FollowOnOptions, MAX_FOLLOW_ONS, PlayStateOptions, StateTarget,
};
