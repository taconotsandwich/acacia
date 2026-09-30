use std::collections::{HashMap, HashSet};

use acacia_core::AssetId;
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use glam::Vec3;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::clip_source::ClipSource;
use crate::graph::node::*;
use crate::graph::parameter::ParameterLayout;
use crate::pose::BoneMask;

mod asset;
mod compile;
mod decode;
mod emit;
mod encode;

#[cfg(feature = "graph-authoring")]
pub(crate) use asset::referenced_assets;
pub(super) use asset::{ANIMATION_GRAPH_BINARY_V1, ANIMATION_GRAPH_MAGIC};
pub use asset::{AnimationGraphLoader, encode_clip_graph_descriptor};
pub use compile::compile_descriptor;
pub(crate) use decode::decode_animation_graph_descriptor;
pub use encode::encode_animation_graph_descriptor;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AnimationParameterId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AnimationNodeId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AnimationSlotId(pub u32);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AnimationParameterDefault {
    Float(f32),
    Bool(bool),
    Int(i32),
    Trigger,
    Vec3(Vec3),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationParameterDescriptor {
    pub id: AnimationParameterId,
    pub name: String,
    pub default_value: AnimationParameterDefault,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimationSlotDescriptor {
    pub id: AnimationSlotId,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationGraphDescriptor {
    pub skeleton_id: AssetId,
    pub parameters: Vec<AnimationParameterDescriptor>,
    pub slots: Vec<AnimationSlotDescriptor>,
    pub nodes: Vec<AnimationNodeDescriptor>,
    pub output: AnimationNodeId,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AnimationNodeDescriptor {
    Clip {
        id: AnimationNodeId,
        clip: ClipSource,
        speed_parameter: Option<AnimationParameterId>,
    },
    RestPose {
        id: AnimationNodeId,
    },
    Blend {
        id: AnimationNodeId,
        a: AnimationNodeId,
        b: AnimationNodeId,
        alpha_parameter: AnimationParameterId,
    },
    BlendSpace1D {
        id: AnimationNodeId,
        parameter: AnimationParameterId,
        entries: Vec<AnimationBlendSpace1DEntry>,
    },
    BlendSpace2D {
        id: AnimationNodeId,
        x_parameter: AnimationParameterId,
        y_parameter: AnimationParameterId,
        entries: Vec<AnimationBlendSpace2DEntry>,
    },
    AdditiveBlend {
        id: AnimationNodeId,
        base: AnimationNodeId,
        additive: AnimationNodeId,
        alpha_parameter: AnimationParameterId,
    },
    LayerBlend {
        id: AnimationNodeId,
        base: AnimationNodeId,
        overlay: AnimationNodeId,
        mask: Option<BoneMask>,
        alpha_parameter: AnimationParameterId,
    },
    StateMachine {
        id: AnimationNodeId,
        states: Vec<AnimationStateDescriptor>,
        transitions: Vec<AnimationTransitionDescriptor>,
    },
    Select {
        id: AnimationNodeId,
        condition_parameter: AnimationParameterId,
        branches: Vec<AnimationNodeId>,
    },
    Mirror {
        id: AnimationNodeId,
        input: AnimationNodeId,
        mirror_map_id: AssetId,
    },
    Inertialize {
        id: AnimationNodeId,
        input: AnimationNodeId,
        duration: f32,
    },
    IKTwoBone {
        id: AnimationNodeId,
        input: AnimationNodeId,
        config: AnimationTwoBoneIKDescriptor,
    },
    IKChain {
        id: AnimationNodeId,
        input: AnimationNodeId,
        config: AnimationChainIKDescriptor,
    },
    LookAt {
        id: AnimationNodeId,
        input: AnimationNodeId,
        config: AnimationLookAtDescriptor,
    },
    FootPlacement {
        id: AnimationNodeId,
        input: AnimationNodeId,
        config: FootPlacementConfig,
    },
    FullBodyIK {
        id: AnimationNodeId,
        input: AnimationNodeId,
        effectors: Vec<AnimationFBIKEffectorDescriptor>,
        bone_settings: Vec<FBIKBoneSetting>,
        solver: FBIKSolverSettings,
    },
    MotionMatch {
        id: AnimationNodeId,
        database_id: AssetId,
        config: AnimationMotionMatchDescriptor,
    },
    MontageSlot {
        id: AnimationNodeId,
        slot: AnimationSlotId,
        source: AnimationNodeId,
        mask: Option<BoneMask>,
    },
}

impl AnimationNodeDescriptor {
    pub fn id(&self) -> AnimationNodeId {
        match self {
            Self::Clip { id, .. }
            | Self::RestPose { id }
            | Self::Blend { id, .. }
            | Self::BlendSpace1D { id, .. }
            | Self::BlendSpace2D { id, .. }
            | Self::AdditiveBlend { id, .. }
            | Self::LayerBlend { id, .. }
            | Self::StateMachine { id, .. }
            | Self::Select { id, .. }
            | Self::Mirror { id, .. }
            | Self::Inertialize { id, .. }
            | Self::IKTwoBone { id, .. }
            | Self::IKChain { id, .. }
            | Self::LookAt { id, .. }
            | Self::FootPlacement { id, .. }
            | Self::FullBodyIK { id, .. }
            | Self::MotionMatch { id, .. }
            | Self::MontageSlot { id, .. } => *id,
        }
    }

    fn kind_name(&self) -> &'static str {
        match self {
            Self::Clip { .. } => "Clip",
            Self::RestPose { .. } => "RestPose",
            Self::Blend { .. } => "Blend",
            Self::BlendSpace1D { .. } => "BlendSpace1D",
            Self::BlendSpace2D { .. } => "BlendSpace2D",
            Self::AdditiveBlend { .. } => "AdditiveBlend",
            Self::LayerBlend { .. } => "LayerBlend",
            Self::StateMachine { .. } => "StateMachine",
            Self::Select { .. } => "Select",
            Self::Mirror { .. } => "Mirror",
            Self::Inertialize { .. } => "Inertialize",
            Self::IKTwoBone { .. } => "IKTwoBone",
            Self::IKChain { .. } => "IKChain",
            Self::LookAt { .. } => "LookAt",
            Self::FootPlacement { .. } => "FootPlacement",
            Self::FullBodyIK { .. } => "FullBodyIK",
            Self::MotionMatch { .. } => "MotionMatch",
            Self::MontageSlot { .. } => "MontageSlot",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationBlendSpace1DEntry {
    pub position: f32,
    pub clip: ClipSource,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationBlendSpace2DEntry {
    pub position: [f32; 2],
    pub clip: ClipSource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimationStateDescriptor {
    pub name: String,
    pub pose: AnimationNodeId,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationTransitionDescriptor {
    pub source: AnimationTransitionSourceDescriptor,
    pub target: String,
    pub condition: AnimationConditionDescriptor,
    pub duration: f32,
    pub priority: i16,
    pub interruptible: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnimationTransitionSourceDescriptor {
    State(String),
    Any,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AnimationConditionDescriptor {
    Bool {
        parameter: AnimationParameterId,
        expected: bool,
    },
    Float {
        parameter: AnimationParameterId,
        op: AnimationCompareOp,
        threshold: f32,
    },
    Int {
        parameter: AnimationParameterId,
        op: AnimationCompareOp,
        threshold: i32,
    },
    Trigger {
        parameter: AnimationParameterId,
    },
    ClipEnded,
    And(Vec<AnimationConditionDescriptor>),
    Or(Vec<AnimationConditionDescriptor>),
    Not(Box<AnimationConditionDescriptor>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnimationCompareOp {
    Greater,
    Less,
    GreaterOrEqual,
    LessOrEqual,
    Equal,
    NotEqual,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationTwoBoneIKDescriptor {
    pub root_bone: u16,
    pub mid_bone: u16,
    pub tip_bone: u16,
    pub target_parameter: AnimationParameterId,
    pub pole_parameter: AnimationParameterId,
    pub weight_parameter: AnimationParameterId,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationChainIKDescriptor {
    pub bone_chain: Vec<u16>,
    pub target_parameter: AnimationParameterId,
    pub pole_parameter: Option<AnimationParameterId>,
    pub weight_parameter: AnimationParameterId,
    pub max_iterations: u8,
    pub convergence_threshold: f32,
    pub soft_reach: f32,
    pub solver: ChainIKSolver,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationLookAtDescriptor {
    pub bone_chain: Vec<u16>,
    pub chain_weights: Vec<f32>,
    pub target_parameter: AnimationParameterId,
    pub clamp_horizontal: f32,
    pub clamp_vertical: f32,
    pub speed: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationMotionMatchDescriptor {
    pub pose_weight: f32,
    pub trajectory_weight: f32,
    pub query_rate: u8,
    pub inertialize_duration: f32,
    pub change_threshold: f32,
    pub async_queries: bool,
    pub desired_velocity_parameter: Option<AnimationParameterId>,
    pub desired_facing_parameter: Option<AnimationParameterId>,
    pub steering_half_life: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationFBIKEffectorDescriptor {
    pub bone_index: u16,
    pub target_position_parameter: AnimationParameterId,
    pub target_rotation_parameter: AnimationParameterId,
    pub position_alpha: f32,
    pub rotation_alpha: f32,
    pub strength: f32,
    pub chain_depth: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParameterKind {
    Float,
    Bool,
    Int,
    Trigger,
    Vec3,
}

#[derive(Debug, Clone, Copy)]
struct ParameterBinding {
    kind: ParameterKind,
    index: u16,
}

#[derive(Debug, Error)]
pub enum DescriptorCompileError {
    #[error("empty graph descriptor")]
    EmptyGraph,
    #[error("empty graph output")]
    EmptyOutput,
    #[error("duplicate animation node id {0}")]
    DuplicateNodeId(u32),
    #[error("duplicate animation parameter id {0}")]
    DuplicateParameterId(u32),
    #[error("duplicate animation parameter name '{0}'")]
    DuplicateParameterName(String),
    #[error("duplicate animation slot id {0}")]
    DuplicateSlotId(u32),
    #[error("duplicate animation slot name '{0}'")]
    DuplicateSlotName(String),
    #[error("unknown animation node id {0}")]
    UnknownNodeId(u32),
    #[error("unknown animation parameter id {0}")]
    UnknownParameterId(u32),
    #[error("unknown animation slot id {0}")]
    UnknownSlotId(u32),
    #[error("animation parameter {id} has kind {actual:?}, expected {expected:?}")]
    ParameterKindMismatch {
        id: u32,
        expected: ParameterKind,
        actual: ParameterKind,
    },
    #[error("cycle detected in animation graph descriptor")]
    CycleDetected,
    #[error("node {node} has invalid input: {reason}")]
    InvalidNodeInput { node: u32, reason: String },
    #[error("state machine node {node} has invalid state '{state}'")]
    InvalidState { node: u32, state: String },
}

#[cfg(test)]
#[path = "../tests/graph/descriptor/mod.rs"]
mod tests;
