use acacia_core::engine::{ToGlam, ToScript};
use std::collections::HashMap;
use std::sync::Arc;

use acacia_app::{FrameDemand, Time};
use acacia_core::{AssetId, AssetState, Entity};
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::transform3d::{Transform3D, WorldTransform3D};
use acacia_loader::AssetServer;
use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;
#[cfg(feature = "runtime-render")]
use acacia_render3d::{MeshFilter, MorphTargetSet, MorphWeight, SkinnedMeshRenderer};
use glam::{Mat4, Vec3};

use crate::clip::AnimationClip3D;
use crate::components::{Animator3D, PoseOutput, SkeletonRef, SkinRef, SocketAttachment3D, TransformAnimationTarget3D};
use crate::graph::eval::SampledClipRange;
use crate::graph::node::AnimationGraph3D;
use crate::montage::Montage3D;
#[cfg(feature = "runtime-render")]
use crate::morph::ScriptedMorphWeights;
use crate::morph::{MorphTargetData, MorphTargetRef, MorphWeights};
use crate::motion_matching::lod::MotionMatchLodConfig;
use crate::root_motion::RootMotionDelta;
use crate::skeleton::{BoneTransform, Skeleton3D};
#[cfg(feature = "runtime-render")]
use crate::skinning::Skin3D;
use crate::skinning::SkinningData;
use crate::socket::SocketAttachmentCache;
use acacia_animation_core::LoopMode;
use acacia_animation_core::RootMotionMode;

use super::controller_outputs::{
    apply_transform_animation_targets, collect_animation_controller_outputs, morph_weights_for_target,
    resolve_morph_weights,
};
use super::evaluation::{
    AnimationControllerOutputCache, AnimationEvalOptions, AnimationEvalTargets, AnimationRuntimeInputs,
    SkinnedMorphSyncCache, clear_root_motion, evaluate_single_entity, evaluate_single_entity_with_outputs,
    evaluate_single_entity_with_runtime,
};
use super::evaluation_cache::{AnimationEntityEvaluationScratch, AnimationEvaluationCache};
use super::evaluation_samples::apply_sampled_clip_morph_tracks;
use super::frame_demand::{AnimationFrameDemandCache, request_animation_frames};
use super::render_sync::{
    active_target_weights, resolve_target_weights, sync_morph_targets_to_render, sync_skinned_mesh_renderers,
};
use super::root_motion::{
    animation_transform_propagate, apply_root_motion_to_global, apply_root_motion_to_transform, root_motion_apply,
};
use super::socket_attachments::{
    collect_socket_attachment_sources, local_transform_to_mat4, update_socket_attachments,
};

include!("fixtures.rs");
include!("frame_demand.rs");
include!("entity_evaluation.rs");
include!("entity_evaluation_scratch.rs");
include!("root_motion.rs");
include!("render_targets.rs");
include!("transform_animation_targets.rs");
include!("bind_correction.rs");
include!("skinning_and_sockets.rs");
include!("blend_spaces.rs");
include!("runtime_assets.rs");
include!("graph_loading.rs");
include!("graph_rebinding.rs");
include!("montage_playback.rs");

mod state_playback;
