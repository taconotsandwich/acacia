//! Serializable descriptor, binary codec (`AG2D`), validator/compiler, and
//! [`acacia_loader::AssetLoader`] for [`AnimationGraph2D`].

use acacia_animation_core::{
    AnimationNodeId, AnimationParameterDescriptor, AnimationParameterId, AnimationParameterKind,
    AnimationSlotDescriptor, AnimationSlotId, BoneMask, LoopMode, SyncGroupConfig,
};
use acacia_core::AssetId;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

mod codec;
mod compile;
mod ownership;

pub use codec::{
    ANIMATION_GRAPH_2D_BINARY_VERSION, ANIMATION_GRAPH_2D_MAGIC, AnimationGraph2DLoader,
    decode_animation_graph_2d_descriptor, encode_animation_graph_2d_descriptor, referenced_assets_2d,
};
pub use compile::compile_descriptor_2d;

/// Serializable descriptor compiled into an [`crate::graph::AnimationGraph2D`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimationGraph2DDescriptor {
    pub skeleton_id: AssetId,
    pub parameters: Vec<AnimationParameterDescriptor>,
    pub slots: Vec<AnimationSlotDescriptor>,
    pub nodes: Vec<AnimationNode2DDescriptor>,
    pub output: AnimationNodeId,
    #[serde(default)]
    pub source_nodes: Vec<AnimationNodeSource2D>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimationNodeSource2D {
    pub node: AnimationNodeId,
    pub source: Uuid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AnimationNode2DDescriptor {
    RestPose {
        id: AnimationNodeId,
    },
    Clip {
        id: AnimationNodeId,
        clip_id: AssetId,
        #[serde(default = "default_loop_mode")]
        loop_mode: LoopMode,
        #[serde(default = "default_speed")]
        speed: f32,
        #[serde(default)]
        speed_parameter: Option<AnimationParameterId>,
    },
    Blend2 {
        id: AnimationNodeId,
        a: AnimationNodeId,
        b: AnimationNodeId,
        #[serde(default)]
        alpha: f32,
        #[serde(default)]
        alpha_parameter: Option<AnimationParameterId>,
        #[serde(default)]
        mask: Option<BoneMask>,
    },
    Additive {
        id: AnimationNodeId,
        base: AnimationNodeId,
        additive: AnimationNodeId,
        #[serde(default = "default_one")]
        alpha: f32,
        #[serde(default)]
        alpha_parameter: Option<AnimationParameterId>,
        #[serde(default)]
        mask: Option<BoneMask>,
    },
    BlendSpace1D {
        id: AnimationNodeId,
        parameter: AnimationParameterId,
        entries: Vec<AnimationBlendSpace1DEntry2D>,
        #[serde(default)]
        sync: Option<SyncGroupConfig>,
    },
    BlendSpace2D {
        id: AnimationNodeId,
        x_parameter: AnimationParameterId,
        y_parameter: AnimationParameterId,
        entries: Vec<AnimationBlendSpace2DEntry2D>,
        #[serde(default)]
        sync: Option<SyncGroupConfig>,
    },
    PlaybackChannel {
        id: AnimationNodeId,
        states: Vec<AnimationState2DDescriptor>,
    },
    MontageSlot {
        id: AnimationNodeId,
        slot: AnimationSlotId,
        source: AnimationNodeId,
        #[serde(default)]
        mask: Option<BoneMask>,
    },
}

fn default_loop_mode() -> LoopMode {
    LoopMode::Loop
}

fn default_speed() -> f32 {
    1.0
}

fn default_one() -> f32 {
    1.0
}

impl AnimationNode2DDescriptor {
    pub fn id(&self) -> AnimationNodeId {
        match self {
            Self::RestPose { id }
            | Self::Clip { id, .. }
            | Self::Blend2 { id, .. }
            | Self::Additive { id, .. }
            | Self::BlendSpace1D { id, .. }
            | Self::BlendSpace2D { id, .. }
            | Self::PlaybackChannel { id, .. }
            | Self::MontageSlot { id, .. } => *id,
        }
    }

    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::RestPose { .. } => "RestPose",
            Self::Clip { .. } => "Clip",
            Self::Blend2 { .. } => "Blend2",
            Self::Additive { .. } => "Additive",
            Self::BlendSpace1D { .. } => "BlendSpace1D",
            Self::BlendSpace2D { .. } => "BlendSpace2D",
            Self::PlaybackChannel { .. } => "PlaybackChannel",
            Self::MontageSlot { .. } => "MontageSlot",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationBlendSpace1DEntry2D {
    pub position: f32,
    pub clip_id: AssetId,
    #[serde(default = "default_loop_mode")]
    pub loop_mode: LoopMode,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationBlendSpace2DEntry2D {
    pub position: [f32; 2],
    pub clip_id: AssetId,
    #[serde(default = "default_loop_mode")]
    pub loop_mode: LoopMode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimationState2DDescriptor {
    pub name: String,
    pub pose: AnimationNodeId,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Error)]
pub enum DescriptorCompileError2D {
    #[error("empty 2D animation graph descriptor")]
    EmptyGraph,
    #[error("empty 2D animation graph output")]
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
    #[error("cycle detected in 2D animation graph descriptor")]
    CycleDetected,
    #[error("2D animation graph has {count} nodes, exceeding maximum {max} pose slots")]
    TooManyNodes { count: usize, max: usize },
    #[error("2D animation graph has {count} parameters, exceeding maximum {max}")]
    TooManyParameters { count: usize, max: usize },
    #[error("2D animation graph has {count} slots, exceeding maximum {max}")]
    TooManySlots { count: usize, max: usize },
    #[error("2D animation graph runtime state exceeds u32 byte budget")]
    StateBudgetExceeded,
    #[error("node {node} has invalid input: {reason}")]
    InvalidNodeInput { node: u32, reason: String },
    #[error("playback channel node {node} has invalid state '{state}'")]
    InvalidState { node: u32, state: String },
}
