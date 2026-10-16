use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_app::{FrameDemand, Time};
use acacia_core::AssetId;
use acacia_core::Entity;
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::system::param::{EventWriter, Query, Res, ResMut};
use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
use acacia_ecs::{Active, Deactivated, IncludeInactive};
use acacia_gpu::{BufferStore, BufferUsages, GpuDevice};
use acacia_loader::{AssetServer, HandleState};
use acacia_mesh::Mesh;
use acacia_render3d::{
    MeshFilter3D, MeshVertexOverrideStore, SkinInfluence as RenderSkinInfluence,
    SkinnedMeshRenderer3D,
};
use glam::{Mat4, Vec3};

use crate::clip::AnimationClip3D;
use crate::components::{
    Animator3D, PoseOutput, SkeletonRef, SkinRef, SocketAttachment, TransformAnimationTarget3D,
};
use crate::graph::eval::{
    evaluate_detailed_with_instance, ActiveMontageSample, EvalContext, PhysicsWorld3D,
    SampledClipRange,
};
use crate::graph::node::AnimationGraph;
use crate::montage::Montage;
use crate::morph::{
    parse_scoped_morph_target_name, MorphTargetData, MorphTargetRef, MorphWeights,
    ScriptedMorphWeights,
};
use crate::motion_matching::async_query::MotionMatchAsyncQueries;
use crate::motion_matching::lod::MotionMatchLodConfig;
use crate::pose::PoseArena;
use crate::root_motion::{RootMotionDelta, RootMotionMode};
use crate::skeleton::{BoneTransform, Skeleton};
use crate::skinning::{
    compute_model_space_bone, compute_skinning_matrices_into, Skin, SkinningData,
};
use crate::socket::{SocketAttachmentCache, SocketAttachmentSource};
use crate::tags::{AnimationTagEvent, AnimationTagSample};

mod morph_vertices;

use morph_vertices::build_morphed_vertex_bytes;

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

include!("systems/evaluation.rs");
include!("systems/evaluation_samples.rs");
include!("systems/frame_demand.rs");
include!("systems/controller_outputs.rs");
include!("systems/render_sync.rs");
include!("systems/root_motion.rs");
include!("systems/socket_attachments.rs");

#[cfg(test)]
#[path = "tests/systems/mod.rs"]
mod tests;
