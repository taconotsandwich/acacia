use acacia_core::AssetId;
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::clip_source::AnimationClipSource;
use crate::graph::parameter::AnimationVector3;
use acacia_animation_core::engine::{
    animation_bool_named, animation_float_named, animation_int_named, animation_trigger_named,
    parameter_layout_bool_index, parameter_layout_float_index, parameter_layout_int_index,
    parameter_layout_trigger_index, parameter_layout_vec3_index,
};
use acacia_animation_core::{
    AnimationBool, AnimationFloat, AnimationInt, AnimationTrigger, BoneMask, ParameterLayout, SyncGroupConfig,
};

pub const PLAYBACK_CHANNEL_STATE_BYTES: u32 = 14;
pub const PLAYBACK_CHANNEL_NO_TARGET: u16 = u16::MAX;
pub const MOTION_MATCH_STATE_BYTES: u32 = 16;
pub const INERTIALIZE_STATE_BYTES: u32 = 64;
pub const LOOK_AT_BONE_STATE_BYTES: u32 = 16;
/// One `f32`: the smoothed vertical hip offset, in model space.
pub const FOOT_PLACEMENT_STATE_BYTES: u32 = 4;

// ---------------------------------------------------------------------------
// GraphNode – the core compiled graph node
// ---------------------------------------------------------------------------

/// A single node in the compiled animation graph.
///
/// Each node reads from upstream nodes via `u8` slot indices and writes its
/// output pose to the slot indicated by `out`. Nodes run in array order, so
/// every node's inputs are ready before it runs, except the nodes a playback
/// channel's states own: they follow the channel and run when it runs their
/// state (see [`State::nodes`]).
#[derive(Debug, Clone, Serialize)]
pub enum GraphNode {
    SampleClip {
        clip: AnimationClipSource,
        cursor_offset: u32,
        speed_param: Option<u16>,
        out: u8,
    },
    RestPose {
        out: u8,
    },
    Blend {
        a: u8,
        b: u8,
        alpha_param: u16,
        out: u8,
    },
    BlendSpace1D {
        entries: Vec<BlendEntry1D>,
        param: u16,
        sync: Option<SyncGroupConfig>,
        out: u8,
    },
    BlendSpace2D {
        entries: Vec<BlendEntry2D>,
        param_x: u16,
        param_y: u16,
        sync: Option<SyncGroupConfig>,
        out: u8,
    },
    AdditiveBlend {
        base: u8,
        additive: u8,
        alpha_param: u16,
        out: u8,
    },
    LayerBlend {
        base: u8,
        overlay: u8,
        mask: Option<BoneMask>,
        alpha_param: u16,
        out: u8,
    },
    PlaybackChannel {
        /// The authored node id, which names this channel to play requests.
        id: u32,
        states: Vec<State>,
        state_offset: u32,
        out: u8,
    },
    MotionMatch {
        db_id: AssetId,
        config: MotionMatchConfig,
        state_offset: u32,
        out: u8,
    },
    Select {
        condition_param: u16,
        branches: Vec<u8>,
        out: u8,
    },
    Mirror {
        input: u8,
        mirror_map_id: AssetId,
        out: u8,
    },
    Inertialize {
        input: u8,
        duration: f32,
        state_offset: u32,
        out: u8,
    },
    IKTwoBone {
        input: u8,
        config: TwoBoneIKConfig,
        out: u8,
    },
    IKChain {
        input: u8,
        config: ChainIKConfig,
        out: u8,
    },
    LookAt {
        input: u8,
        config: LookAtConfig,
        state_offset: u32,
        out: u8,
    },
    FootPlacement {
        input: u8,
        config: AnimationFootPlacementSettings,
        state_offset: u32,
        out: u8,
    },
    FullBodyIK {
        input: u8,
        config: FullBodyIKConfig,
        out: u8,
    },
    MontageSlot {
        slot_name: String,
        source: u8,
        out: u8,
        mask: Option<BoneMask>,
    },
    Output {
        input: u8,
    },
}

// ---------------------------------------------------------------------------
// AnimationGraph3D
// ---------------------------------------------------------------------------

/// A fully compiled animation graph ready for evaluation.
///
/// Produced by the graph compiler from the editor-authored asset. Contains a
/// flat array of [`GraphNode`]s in evaluation order (a playback channel's
/// states' nodes follow the channel), a shared
/// [`ParameterLayout`], and bookkeeping metadata.
#[derive(Debug, Clone, Serialize)]
pub struct AnimationGraph3D {
    /// The skeleton this graph was authored against, or [`AssetId::NIL`] if none is declared.
    pub(crate) skeleton_id: AssetId,
    pub(crate) nodes: Vec<GraphNode>,
    pub(crate) parameter_layout: ParameterLayout,
    pub(crate) clip_references: Vec<AssetId>,
    pub(crate) max_concurrent_poses: u8,
    pub(crate) state_size: u32,
    pub(crate) state_metadata: Vec<StateDebugInfo>,
}

impl acacia_core::Resource for AnimationGraph3D {}
impl acacia_core::Asset for AnimationGraph3D {
    const TYPE_NAME: &'static str = "acacia.animation3d.animationgraph";
}

/// Scripts name a graph's parameters here and never build a graph: each
/// lookup finds the parameter only when the graph declares it with that kind.
impl AnimationGraph3D {
    /// The float parameter named `name`, if the graph declares one.
    pub fn float(&self, name: &str) -> Option<AnimationFloat> {
        parameter_layout_float_index(&self.parameter_layout, name).map(|_| animation_float_named(name))
    }

    /// The bool parameter named `name`, if the graph declares one.
    pub fn bool(&self, name: &str) -> Option<AnimationBool> {
        parameter_layout_bool_index(&self.parameter_layout, name).map(|_| animation_bool_named(name))
    }

    /// The int parameter named `name`, if the graph declares one.
    pub fn int(&self, name: &str) -> Option<AnimationInt> {
        parameter_layout_int_index(&self.parameter_layout, name).map(|_| animation_int_named(name))
    }

    /// The trigger parameter named `name`, if the graph declares one.
    pub fn trigger(&self, name: &str) -> Option<AnimationTrigger> {
        parameter_layout_trigger_index(&self.parameter_layout, name).map(|_| animation_trigger_named(name))
    }

    /// The three-component vector parameter named `name`, if the graph declares one.
    pub fn vector3(&self, name: &str) -> Option<AnimationVector3> {
        parameter_layout_vec3_index(&self.parameter_layout, name).map(|_| AnimationVector3::named(name))
    }
}

// ---------------------------------------------------------------------------
// StateDebugInfo
// ---------------------------------------------------------------------------

/// Debug / editor metadata for a single graph node.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateDebugInfo {
    pub node_name: String,
    pub editor_position: [f32; 2],
    pub node_type: String,
    /// The authored node this graph node was compiled from, when its
    /// descriptor kept the mapping.
    pub source_node: Option<uuid::Uuid>,
    /// The descriptor node this came from; zero for one that has none.
    pub source_id: u32,
}

// ---------------------------------------------------------------------------
// Playback Channel types
// ---------------------------------------------------------------------------

/// A state within a playback channel node.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct State {
    pub name: String,
    /// The node whose pose the state shows; `None` shows the rest pose.
    pub pose: Option<u16>,
    /// The nodes only this state feeds, nested channels' states included.
    /// They follow the channel node, run only while the channel shows the
    /// state and return to their spawn state when the channel enters it.
    /// Empty when the state shares its pose with the rest of the graph.
    pub nodes: std::ops::Range<u16>,
    pub tags: Vec<String>,
}

// ---------------------------------------------------------------------------
// Blend space entries
// ---------------------------------------------------------------------------

/// A single entry in a 1-D blend space.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlendEntry1D {
    pub position: f32,
    pub clip: AnimationClipSource,
    pub cursor_offset: u32,
}

/// A single entry in a 2-D blend space.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlendEntry2D {
    pub position: [f32; 2],
    pub clip: AnimationClipSource,
    pub cursor_offset: u32,
}

// ---------------------------------------------------------------------------
// Mirror mapping
// ---------------------------------------------------------------------------

/// Describes how bone indices map to their mirrored counterparts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MirrorMapping {
    pub(crate) bone_pairs: Vec<(u16, u16)>,
    pub(crate) center_bones: Vec<u16>,
    pub(crate) mirror_axis: MirrorAxis,
}

impl acacia_core::Resource for MirrorMapping {}
impl acacia_core::Asset for MirrorMapping {
    const TYPE_NAME: &'static str = "acacia.animation3d.mirrormapping";
}

pub struct MirrorMappingLoader;

impl AssetLoader for MirrorMappingLoader {
    type Asset = MirrorMapping;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<MirrorMapping, AssetError> {
        crate::asset_codec::decode(bytes).map_err(|err| AssetError::Deserialize(err.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

/// The axis used to mirror an animation pose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MirrorAxis {
    X,
    Y,
    Z,
}

// ---------------------------------------------------------------------------
// IK Config types
// ---------------------------------------------------------------------------

/// Configuration for a two-bone IK solver (e.g. arm or leg).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TwoBoneIKConfig {
    pub root_bone: u16,
    pub mid_bone: u16,
    pub tip_bone: u16,
    pub target_param: u16,
    pub pole_param: u16,
    pub blend_weight: u16,
}

/// Configuration for a multi-bone chain IK solver.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainIKConfig {
    pub bone_chain: Vec<u16>,
    pub target_param: u16,
    pub pole_param: Option<u16>,
    pub blend_weight: u16,
    pub max_iterations: u8,
    pub convergence_threshold: f32,
    /// Fraction of chain length used to ease toward full extension, in 0..=1.
    /// Zero disables soft reach.
    pub soft_reach: f32,
    pub solver: ChainIKSolver,
}

/// Algorithm used by [`ChainIKConfig`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum ChainIKSolver {
    #[serde(rename = "CCD")]
    Ccd,
    #[serde(rename = "FABRIK")]
    Fabrik,
}

/// Configuration for a look-at constraint distributed across a bone chain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LookAtConfig {
    pub bone_chain: Vec<u16>,
    pub chain_weights: Vec<f32>,
    pub target_param: u16,
    /// The furthest the chain turns to either side, in radians.
    pub clamp_horizontal: f32,
    /// The furthest the chain turns up or down, in radians.
    pub clamp_vertical: f32,
    pub speed: f32,
}

/// Configuration for automatic foot placement via raycasts and IK.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationFootPlacementSettings {
    pub left_foot_bone: u16,
    pub right_foot_bone: u16,
    pub left_ik_chain: [u16; 3],
    pub right_ik_chain: [u16; 3],
    pub hip_bone: u16,
    pub raycast_height: f32,
    pub raycast_distance: f32,
    pub foot_offset: f32,
    pub hip_adjustment_speed: f32,
    pub max_correction: f32,
}

// ---------------------------------------------------------------------------
// Full Body IK Config types
// ---------------------------------------------------------------------------

/// Top-level configuration for a full-body IK solver.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FullBodyIKConfig {
    pub effectors: Vec<AnimationFullBodyIKEffector>,
    pub bone_settings: Vec<AnimationFullBodyIKBoneSetting>,
    pub solver: AnimationFullBodyIKSolverSettings,
}

/// A single IK effector (target) in a full-body solve.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimationFullBodyIKEffector {
    pub bone_index: u16,
    pub target_position_param: u16,
    pub target_rotation_param: u16,
    pub position_alpha: f32,
    pub rotation_alpha: f32,
    pub strength: f32,
    pub chain_depth: u16,
}

/// Per-bone constraints and stiffness for the FBIK solver.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationFullBodyIKBoneSetting {
    pub bone_index: u16,
    pub rotation_stiffness: f32,
    pub position_stiffness: f32,
    pub preferred_angles: Vec3,
    pub use_preferred_angles: bool,
    pub x_limit: AnimationAxisLimit,
    pub y_limit: AnimationAxisLimit,
    pub z_limit: AnimationAxisLimit,
}

/// Describes angular freedom on a single axis, in radians.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum AnimationAxisLimit {
    Free,
    Limited { min: f32, max: f32 },
    Locked,
}

/// Global settings for the FBIK iterative solver.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationFullBodyIKSolverSettings {
    pub iterations: u8,
    pub mass_multiplier: f32,
    pub allow_stretch: bool,
    /// The furthest one iteration turns a bone, in radians.
    pub max_angle: f32,
    pub over_relaxation: f32,
    pub root_behavior: FullBodyIKRootBehavior,
}

/// How the solver handles the root bone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FullBodyIKRootBehavior {
    PrePull,
    Pinned,
    Free,
}

// ---------------------------------------------------------------------------
// Motion Match Config
// ---------------------------------------------------------------------------

/// Seconds for the query trajectory to close half of the gap to the requested
/// velocity and facing, when a graph does not set its own.
pub const DEFAULT_STEERING_HALF_LIFE: f32 = 0.35;

/// Runtime parameters for the motion-matching node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MotionMatchConfig {
    pub pose_weight: f32,
    pub trajectory_weight: f32,
    pub query_rate: u8,
    pub inertialize_duration: f32,
    pub change_threshold: f32,
    pub async_queries: bool,
    /// Vec3 parameter: the world-space velocity gameplay asks for (Y ignored).
    pub desired_velocity_param: Option<u16>,
    /// Vec3 parameter: the world-space direction gameplay asks the entity to face (Y ignored).
    pub desired_facing_param: Option<u16>,
    /// Seconds, finite and positive.
    pub steering_half_life: f32,
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "../tests/graph/node/mod.rs"]
mod tests;
