pub mod blend;
pub mod clip;
pub mod components;
pub mod compression;
pub mod curve;
pub mod fbik;
pub mod ik;
pub mod inertialization;
pub mod math;
pub mod montage;
pub mod morph;
pub mod plugin;
pub mod pose;
pub mod retarget;
pub mod root_motion;
pub mod skeleton;
pub mod skinning;
pub mod sync;
pub mod systems;
pub mod tags;

pub mod graph;
pub mod motion_matching;
pub mod node_descriptors;

// Re-exports (only types that exist so far; expanded as batches complete)
pub use clip::{AnimationClip3D, BoneTrack, LoopMode};
pub use components::{Animator3D, SkinRef};
pub use curve::{AnimationCurve, InterpolationMode, Keyframe};
pub use graph::parameter::{AnimationParameters, ParameterLayout};
pub use montage::MontageHandle;
pub use morph::{
    MorphTarget, MorphTargetData, MorphTargetLoader, MorphTargetRef, MorphTrack, MorphWeights,
};
pub use plugin::AnimationPlugin;
pub use pose::{BoneMask, PoseArena, PoseBuffer};
pub use skeleton::{BoneLodLevel, BoneTransform, Skeleton};
pub use skinning::{Skin, SkinInfluence, SkinLoader, SkinningData};
pub use tags::{AnimationTag, AnimationTagEvent, TagEventType, TagPayload};
