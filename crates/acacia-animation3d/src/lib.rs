#![forbid(unsafe_code)]

pub mod asset_codec;
pub mod math;

pub mod script;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

#[cfg(all(test, feature = "runtime"))]
#[path = "tests/assets.rs"]
mod test_assets;

#[cfg(feature = "runtime")]
pub mod blend;
#[cfg(feature = "runtime")]
pub mod blend_shapes;
#[cfg(feature = "runtime")]
pub mod clip;
#[cfg(feature = "runtime")]
pub mod clip_source;
#[cfg(feature = "runtime")]
pub mod components;
#[cfg(feature = "runtime")]
pub mod debug;
#[cfg(feature = "runtime")]
pub mod engine;
#[cfg(feature = "runtime")]
pub mod fbik;
#[cfg(feature = "runtime")]
pub mod hydrate;
#[cfg(feature = "runtime")]
pub mod ik;
#[cfg(feature = "runtime")]
pub mod inertialization;
#[cfg(feature = "runtime")]
pub mod inspection;
#[cfg(feature = "runtime")]
pub mod montage;
#[cfg(feature = "runtime")]
pub mod morph;
#[cfg(feature = "runtime-render")]
pub mod plugin;
#[cfg(feature = "runtime")]
pub mod pose;
#[cfg(feature = "runtime")]
pub mod ragdoll;
#[cfg(feature = "runtime")]
pub mod retarget;
#[cfg(feature = "runtime")]
pub mod root_motion;
#[cfg(feature = "runtime")]
pub mod runtime_plugin;
#[cfg(feature = "runtime")]
pub mod skeleton;
#[cfg(feature = "runtime")]
pub mod skinning;
#[cfg(feature = "runtime")]
pub mod socket;
#[cfg(feature = "runtime")]
mod state_codec;
#[cfg(feature = "runtime")]
pub mod systems;

#[cfg(feature = "runtime")]
pub mod graph;
#[cfg(feature = "runtime")]
pub mod motion_matching;
#[cfg(feature = "runtime")]
pub mod node_descriptors;

#[cfg(feature = "runtime")]
pub use blend_shapes::BlendShapeError;
#[cfg(all(feature = "native-scripts", feature = "runtime-render"))]
pub use blend_shapes::BlendShapes;
#[cfg(feature = "runtime")]
pub use clip::{
    AnimationClip3D, BoneTrack, ClipCompressionError, ClipCompressionSettings, ClipTrackStorage, ClipTracks,
    RootMotionErrorBounds, TransformErrorBounds,
};
#[cfg(feature = "runtime")]
pub use clip_source::{
    AnimationClipSource, ClipSampleError, ClipSamplingScratch, ClipStreamingBudget, ClipStreamingStats,
    LoadedClipSource,
};
#[cfg(feature = "runtime")]
pub use components::{AnimationStateError, Animator3D, AnimatorState, SkinRef, TransformAnimationTarget3D};
#[cfg(feature = "runtime")]
pub use debug::{
    AnimatorDebug3D, AnimatorDebugSnapshot, MotionCandidateDebug, MotionMatchDebug, MotionQueryDebug,
    PlaybackChannelDebug, TransitionDebug,
};
#[cfg(feature = "runtime")]
pub use graph::lod::{LodAsset, LodDependency, derive_lod_bones, lod_dependencies};
#[cfg(feature = "runtime")]
pub use montage::MontagePlayOptions;
#[cfg(feature = "runtime")]
pub use morph::{
    MorphTarget, MorphTargetData, MorphTargetLoader, MorphTargetRef, MorphTrack, MorphWeights, ScriptedMorphWeights,
    morph_binding_signature, parse_scoped_morph_target_name, scoped_morph_target_name,
};
#[cfg(feature = "runtime-render")]
pub use plugin::AnimationPlugin3D;
#[cfg(feature = "runtime")]
pub use pose::{PoseArena, PoseBuffer};
#[cfg(feature = "runtime")]
pub use retarget::{
    BonePath, RetargetBoneMapping, RetargetChain, RetargetChainMapping, RetargetError, RetargetGoal, RetargetGoalSpace,
    RetargetMap, RetargetMapDescriptor, RetargetRootMotion, RetargetTranslation, UnmappedBonePolicy,
};
#[cfg(feature = "runtime")]
pub use runtime_plugin::AnimationRuntimePlugin;
#[cfg(feature = "runtime")]
pub use skeleton::{BoneLodLevel, BoneTransform, Skeleton3D};
#[cfg(feature = "runtime")]
pub use skinning::{Skin3D, Skin3DLoader, SkinningData};
#[cfg(feature = "runtime")]
pub use systems::cadence::AnimationEvaluationCadence;
