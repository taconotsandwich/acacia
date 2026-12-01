use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_app::{FrameDemand, Time};
use acacia_core::AssetId;
use acacia_core::AssetState;
#[cfg(feature = "physics")]
use acacia_core::BodyType;
use acacia_core::Entity;
use acacia_core::playback::PlaybackResult;
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::system::param::{EventReader, EventWriter, Query, Res, ResMut};
use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
use acacia_ecs::{Active, Deactivated, FixedTimestep, IncludeInactive};
#[cfg(feature = "runtime-render")]
use acacia_gpu::{BufferStore, GpuDevice};
use acacia_loader::{AssetEvent, AssetServer};
#[cfg(feature = "runtime-render")]
use acacia_mesh::Mesh;
#[cfg(feature = "runtime-render")]
use acacia_render3d::{MeshFilter3D, MeshVertexOverrideStore, SkinnedMeshRenderer3D};
#[cfg(feature = "runtime-render")]
use acacia_rhi::BufferUsages;
use glam::{Mat4, Vec3};

use crate::clip::{AnimationClip3D, LoopMode};
use crate::components::{
    Animator3D, MontageAssetState, PoseOutput, SkeletonRef, SkinRef, SocketAttachment, TransformAnimationTarget3D,
};
use crate::debug::AnimatorDebug3D;
use crate::graph::eval::{
    ActiveMontageSample, EvalContext, PhysicsWorld3D, SampledClipRange, evaluate_recorded_with_instance,
};
use crate::graph::node::AnimationGraph;
use crate::lod_mode::AnimationLodMode;
use crate::montage::Montage;
#[cfg(feature = "runtime-render")]
use crate::morph::ScriptedMorphWeights;
use crate::morph::{MorphTargetData, MorphTargetRef, MorphWeights, parse_scoped_morph_target_name};
use crate::motion_matching::async_query::MotionMatchAsyncQueries;
use crate::motion_matching::lod::MotionMatchLodConfig;
use crate::pose::PoseArena;
use crate::root_motion::{RootMotionDelta, RootMotionMode};
use crate::skeleton::{BoneTransform, Skeleton};
#[cfg(feature = "runtime-render")]
use crate::skinning::Skin;
use crate::skinning::{SkinningData, compute_model_space_bone, compute_skinning_matrices_into};
use crate::socket::{SocketAttachmentCache, SocketAttachmentSource};
use crate::tags::{AnimationTagEvent, AnimationTagSample};
use crate::update_mode::AnimationUpdateMode;

#[cfg(feature = "runtime-render")]
mod morph_vertices;

#[cfg(feature = "runtime-render")]
use morph_vertices::build_morphed_vertex_bytes;

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

include!("systems/evaluation.rs");
include!("systems/evaluation_cache.rs");
include!("systems/cadence.rs");
include!("systems/lod.rs");
include!("systems/evaluation_samples.rs");
include!("systems/frame_demand.rs");
include!("systems/simulation.rs");
include!("systems/controller_outputs.rs");
include!("systems/presentation.rs");
include!("systems/clip_evictions.rs");
#[path = "systems/rollback.rs"]
mod rollback;
pub use rollback::AnimationSnapshot;
#[cfg(feature = "runtime-render")]
#[path = "systems/view_lod.rs"]
mod view_lod;
#[cfg(feature = "runtime-render")]
pub use view_lod::{AnimationViewLodVotes, select_animation_view_lod};
#[cfg(feature = "physics")]
include!("systems/physics_coupling.rs");
#[cfg(feature = "physics")]
#[path = "systems/ragdoll_control.rs"]
mod ragdoll_control;
#[cfg(feature = "physics")]
pub use ragdoll_control::animation_prepare_ragdolls;
#[cfg(feature = "runtime-render")]
include!("systems/render_sync.rs");
include!("systems/root_motion.rs");
include!("systems/socket_attachments.rs");

#[cfg(any(test, feature = "benchmarks"))]
pub mod benchmarks;

#[cfg(all(test, feature = "runtime-render"))]
#[path = "tests/systems/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/timing/mod.rs"]
mod timing_tests;

#[cfg(test)]
#[path = "tests/lod/runtime.rs"]
mod lod_tests;
