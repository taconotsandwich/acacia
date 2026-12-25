use std::collections::{HashMap, HashSet};

use acacia_core::AssetId;
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use acacia_value::Value;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::clip_source::AnimationClipSource;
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
pub(super) use asset::{ANIMATION_GRAPH_BINARY_VERSION, ANIMATION_GRAPH_MAGIC};
pub use asset::{AnimationGraph3DLoader, encode_clip_graph_descriptor};
pub use compile::compile_descriptor;
pub(crate) use decode::decode_animation_graph_descriptor;
pub use encode::encode_animation_graph_descriptor;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AnimationParameterId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AnimationNodeId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AnimationSlotId(pub u32);

/// A montage slot of a graph, as scripts name it: its authored id and the name
/// montages play on.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AnimationSlot {
    pub id: AnimationSlotId,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationParameterDescriptor {
    pub id: AnimationParameterId,
    pub name: String,
    pub kind: AnimationParameterKind,
    pub default_value: Value,
}

impl AnimationParameterDescriptor {
    pub fn float(id: AnimationParameterId, name: impl Into<String>, value: f32) -> Self {
        Self {
            id,
            name: name.into(),
            kind: AnimationParameterKind::Float,
            default_value: Value::from_f32(value),
        }
    }

    pub fn bool(id: AnimationParameterId, name: impl Into<String>, value: bool) -> Self {
        Self {
            id,
            name: name.into(),
            kind: AnimationParameterKind::Bool,
            default_value: Value::Bool(value),
        }
    }

    pub fn int(id: AnimationParameterId, name: impl Into<String>, value: i32) -> Self {
        Self {
            id,
            name: name.into(),
            kind: AnimationParameterKind::Int,
            default_value: Value::Int(i64::from(value)),
        }
    }

    pub fn trigger(id: AnimationParameterId, name: impl Into<String>) -> Self {
        Self {
            id,
            name: name.into(),
            kind: AnimationParameterKind::Trigger,
            default_value: Value::Bool(false),
        }
    }

    pub fn vec3(id: AnimationParameterId, name: impl Into<String>, value: Vec3) -> Self {
        Self {
            id,
            name: name.into(),
            kind: AnimationParameterKind::Vec3,
            default_value: Value::Vec3(value),
        }
    }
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
    /// The authored node behind each descriptor node, for tools that show a
    /// running graph on its source. Empty when there is no source document.
    pub source_nodes: Vec<AnimationNodeSource>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimationNodeSource {
    pub node: AnimationNodeId,
    pub source: Uuid,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AnimationNodeDescriptor {
    Clip {
        id: AnimationNodeId,
        clip: AnimationClipSource,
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
    PlaybackChannel {
        id: AnimationNodeId,
        states: Vec<AnimationStateDescriptor>,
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
        config: AnimationIKTwoBoneNodeDescriptor,
    },
    IKChain {
        id: AnimationNodeId,
        input: AnimationNodeId,
        config: AnimationIKChainNodeDescriptor,
    },
    LookAt {
        id: AnimationNodeId,
        input: AnimationNodeId,
        config: AnimationLookAtNodeDescriptor,
    },
    FootPlacement {
        id: AnimationNodeId,
        input: AnimationNodeId,
        config: AnimationFootPlacementSettings,
    },
    FullBodyIK {
        id: AnimationNodeId,
        input: AnimationNodeId,
        effectors: Vec<AnimationFullBodyIKEffectorDescriptor>,
        bone_settings: Vec<AnimationFullBodyIKBoneSetting>,
        solver: AnimationFullBodyIKSolverSettings,
    },
    MotionMatch {
        id: AnimationNodeId,
        database_id: AssetId,
        config: AnimationMotionMatchNodeDescriptor,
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
            | Self::PlaybackChannel { id, .. }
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
            Self::PlaybackChannel { .. } => "PlaybackChannel",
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
    pub clip: AnimationClipSource,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationBlendSpace2DEntry {
    pub position: [f32; 2],
    pub clip: AnimationClipSource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimationStateDescriptor {
    pub name: String,
    pub pose: AnimationNodeId,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationIKTwoBoneNodeDescriptor {
    pub root_bone: u16,
    pub mid_bone: u16,
    pub tip_bone: u16,
    pub target_parameter: AnimationParameterId,
    pub pole_parameter: AnimationParameterId,
    pub weight_parameter: AnimationParameterId,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationIKChainNodeDescriptor {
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
pub struct AnimationLookAtNodeDescriptor {
    pub bone_chain: Vec<u16>,
    pub chain_weights: Vec<f32>,
    pub target_parameter: AnimationParameterId,
    pub clamp_horizontal: f32,
    pub clamp_vertical: f32,
    pub speed: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationMotionMatchNodeDescriptor {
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
pub struct AnimationFullBodyIKEffectorDescriptor {
    pub bone_index: u16,
    pub target_position_parameter: AnimationParameterId,
    pub target_rotation_parameter: AnimationParameterId,
    pub position_alpha: f32,
    pub rotation_alpha: f32,
    pub strength: f32,
    pub chain_depth: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnimationParameterKind {
    Float,
    Bool,
    Int,
    Trigger,
    Vec3,
}

#[derive(Debug, Clone, Copy)]
struct ParameterBinding {
    kind: AnimationParameterKind,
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
        expected: AnimationParameterKind,
        actual: AnimationParameterKind,
    },
    #[error("animation parameter {id} has invalid default value for kind {kind:?}")]
    InvalidParameterDefault { id: u32, kind: AnimationParameterKind },
    #[error("cycle detected in animation graph descriptor")]
    CycleDetected,
    #[error("animation graph has {count} nodes, more than the {max} pose slots a graph holds")]
    TooManyNodes { count: usize, max: usize },
    #[error("node {node} has invalid input: {reason}")]
    InvalidNodeInput { node: u32, reason: String },
    #[error("playback channel node {node} has invalid state '{state}'")]
    InvalidState { node: u32, state: String },
}

#[cfg(test)]
#[path = "../tests/graph/descriptor/mod.rs"]
mod tests;
