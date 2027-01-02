use acacia_core::engine::ToScript;
use acacia_value::Value;
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AnimationParameterId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AnimationNodeId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AnimationSlotId(pub u32);

/// A montage slot of a graph, as scripts name it: its authored id and the name
/// montages play on.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct AnimationSlot {
    pub id: AnimationSlotId,
    pub name: String,
}

impl AnimationSlot {
    pub fn new(id: AnimationSlotId, name: impl Into<String>) -> Self {
        Self { id, name: name.into() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnimationParameterKind {
    Float,
    Bool,
    Int,
    Trigger,
    Vec3,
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
            default_value: Value::Vec3(value.to_script()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimationSlotDescriptor {
    pub id: AnimationSlotId,
    pub name: String,
}

/// Why a script could not bind an animation graph to a node's animator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum GraphInstanceError {
    /// The node is dead or carries no animator.
    #[error("the node has no Animator3D")]
    MissingAnimator,
    /// The graph reference is empty.
    #[error("the animation graph reference is empty")]
    EmptyGraph,
    /// The asset table could not resolve the graph: there is no asset server,
    /// the catalog has no such id, or it files the id under another type.
    #[error("the animation graph could not be resolved")]
    UnresolvedGraph,
}
