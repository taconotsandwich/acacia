use acacia_core::AssetId;
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::graph::parameter::ParameterLayout;
use crate::pose::BoneMask;
use crate::sync::SyncGroupConfig;

pub const STATE_MACHINE_STATE_BYTES: u32 = 16;
pub const STATE_MACHINE_NO_TARGET: u16 = u16::MAX;

// ---------------------------------------------------------------------------
// GraphNode – the core compiled graph node
// ---------------------------------------------------------------------------

/// A single node in the compiled animation graph.
///
/// Each node reads from upstream nodes via `u8` slot indices and writes its
/// output pose to the slot indicated by `out`. The graph is evaluated
/// bottom-up so that every node's inputs are ready before it runs.
#[derive(Debug, Clone)]
pub enum GraphNode {
    SampleClip {
        clip_id: AssetId,
        cursor_offset: u32,
        speed_param: Option<u16>,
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
    StateMachine {
        states: Vec<State>,
        transitions: Vec<Transition>,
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
        out: u8,
    },
    FootPlacement {
        input: u8,
        config: FootPlacementConfig,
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
// AnimationGraph
// ---------------------------------------------------------------------------

/// A fully compiled animation graph ready for evaluation.
///
/// Produced by the graph compiler from the editor-authored asset. Contains a
/// flat array of [`GraphNode`]s in evaluation order, a shared
/// [`ParameterLayout`], and bookkeeping metadata.
#[derive(Debug, Clone)]
pub struct AnimationGraph {
    /// The skeleton this graph was authored against, or [`AssetId::NIL`] if none is declared.
    pub skeleton_id: AssetId,
    pub nodes: Vec<GraphNode>,
    pub parameter_layout: ParameterLayout,
    pub clip_references: Vec<AssetId>,
    pub max_concurrent_poses: u8,
    pub state_size: u32,
    pub state_metadata: Vec<StateDebugInfo>,
}

impl acacia_core::Resource for AnimationGraph {}
impl acacia_core::Asset for AnimationGraph {
    const TYPE_NAME: &'static str = "acacia.animation3d.animationgraph";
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
}

// ---------------------------------------------------------------------------
// State Machine types
// ---------------------------------------------------------------------------

/// A state within a state machine node.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct State {
    pub name: String,
    pub sub_graph_range: std::ops::Range<u16>,
    pub tags: Vec<String>,
}

/// A transition between states (or from `Any` state).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Transition {
    pub source: TransitionSource,
    pub target: u16,
    pub condition: TransitionCondition,
    pub duration: f32,
    pub priority: i16,
    pub interruptible: bool,
}

/// Identifies where a transition originates.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TransitionSource {
    State(u16),
    Any,
}

/// A boolean expression tree evaluated to decide whether a transition fires.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TransitionCondition {
    BoolParam {
        index: u16,
        expected: bool,
    },
    FloatCompare {
        index: u16,
        op: CompareOp,
        threshold: f32,
    },
    IntCompare {
        index: u16,
        op: CompareOp,
        threshold: i32,
    },
    Trigger {
        index: u16,
    },
    And(Vec<TransitionCondition>),
    Or(Vec<TransitionCondition>),
    Not(Box<TransitionCondition>),
    ClipEnded,
}

/// Comparison operator used by [`TransitionCondition`] numeric comparisons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompareOp {
    Greater,
    Less,
    GreaterEqual,
    LessEqual,
    Equal,
    NotEqual,
}

// ---------------------------------------------------------------------------
// Blend space entries
// ---------------------------------------------------------------------------

/// A single entry in a 1-D blend space.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlendEntry1D {
    pub position: f32,
    pub clip_id: AssetId,
    pub cursor_offset: u32,
}

/// A single entry in a 2-D blend space.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlendEntry2D {
    pub position: [f32; 2],
    pub clip_id: AssetId,
    pub cursor_offset: u32,
}

// ---------------------------------------------------------------------------
// Mirror mapping
// ---------------------------------------------------------------------------

/// Describes how bone indices map to their mirrored counterparts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MirrorMapping {
    pub bone_pairs: Vec<(u16, u16)>,
    pub center_bones: Vec<u16>,
    pub mirror_axis: MirrorAxis,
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
    pub solver: ChainIKSolver,
}

/// Algorithm used by [`ChainIKConfig`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChainIKSolver {
    CCD,
    FABRIK,
}

/// Configuration for a look-at constraint distributed across a bone chain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LookAtConfig {
    pub bone_chain: Vec<u16>,
    pub chain_weights: Vec<f32>,
    pub target_param: u16,
    pub clamp_horizontal: f32,
    pub clamp_vertical: f32,
    pub speed: f32,
}

/// Configuration for automatic foot placement via raycasts and IK.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FootPlacementConfig {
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
    pub effectors: Vec<FBIKEffector>,
    pub bone_settings: Vec<FBIKBoneSetting>,
    pub solver: FBIKSolverSettings,
}

/// A single IK effector (target) in a full-body solve.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FBIKEffector {
    pub bone_index: u16,
    pub target_position_param: u16,
    pub target_rotation_param: u16,
    pub position_alpha: f32,
    pub rotation_alpha: f32,
    pub strength: f32,
    pub chain_depth: u16,
}

/// Per-bone constraints and stiffness for the FBIK solver.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FBIKBoneSetting {
    pub bone_index: u16,
    pub rotation_stiffness: f32,
    pub position_stiffness: f32,
    pub preferred_angles: Vec3,
    pub use_preferred_angles: bool,
    pub x_limit: AxisLimit,
    pub y_limit: AxisLimit,
    pub z_limit: AxisLimit,
}

/// Describes angular freedom on a single axis.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum AxisLimit {
    Free,
    Limited { min: f32, max: f32 },
    Locked,
}

/// Global settings for the FBIK iterative solver.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FBIKSolverSettings {
    pub iterations: u8,
    pub mass_multiplier: f32,
    pub allow_stretch: bool,
    pub max_angle: f32,
    pub over_relaxation: f32,
    pub root_behavior: FBIKRootBehavior,
}

/// How the solver handles the root bone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FBIKRootBehavior {
    PrePull,
    Pinned,
    Free,
}

// ---------------------------------------------------------------------------
// Motion Match Config
// ---------------------------------------------------------------------------

/// Runtime parameters for the motion-matching node.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MotionMatchConfig {
    pub pose_weight: f32,
    pub trajectory_weight: f32,
    pub query_rate: u8,
    pub inertialize_duration: f32,
    pub change_threshold: f32,
    pub async_queries: bool,
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_graph_node_sample_clip() {
        let node = GraphNode::SampleClip {
            clip_id: AssetId::default(),
            cursor_offset: 0,
            speed_param: Some(3),
            out: 0,
        };
        match &node {
            GraphNode::SampleClip {
                speed_param, out, ..
            } => {
                assert_eq!(*speed_param, Some(3));
                assert_eq!(*out, 0);
            }
            _ => panic!("expected SampleClip"),
        }
    }

    #[test]
    fn test_compiled_graph_default() {
        let graph = AnimationGraph {
            skeleton_id: AssetId::NIL,
            nodes: Vec::new(),
            parameter_layout: ParameterLayout::default(),
            clip_references: Vec::new(),
            max_concurrent_poses: 4,
            state_size: 0,
            state_metadata: Vec::new(),
        };
        assert!(graph.nodes.is_empty());
        assert_eq!(graph.max_concurrent_poses, 4);
        assert_eq!(graph.state_size, 0);
    }

    #[test]
    fn test_transition_condition_and() {
        let cond = TransitionCondition::And(vec![
            TransitionCondition::BoolParam {
                index: 0,
                expected: true,
            },
            TransitionCondition::FloatCompare {
                index: 1,
                op: CompareOp::Greater,
                threshold: 0.5,
            },
        ]);
        match &cond {
            TransitionCondition::And(children) => {
                assert_eq!(children.len(), 2);
            }
            _ => panic!("expected And condition"),
        }
    }
}
