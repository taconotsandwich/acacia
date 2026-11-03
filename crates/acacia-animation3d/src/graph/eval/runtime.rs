use acacia_core::AssetId;
use acacia_loader::Handle;
use glam::Mat4;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use super::channel::{PlayChannel, PlaybackOutcome};
use crate::graph::node::{AnimationGraph, GraphNode};
use crate::inertialization::InertializationState;
use crate::pose::PoseBuffer;
use crate::root_motion::RootMotionDelta;

mod lod;

// ---------------------------------------------------------------------------
// GraphInstance
// ---------------------------------------------------------------------------

/// Per-entity runtime state for graph evaluation.
///
/// Contains the flat state blob whose layout is defined by the
/// [`AnimationGraph`] this instance was created from. Each entity with
/// an animation graph gets its own `GraphInstance` so that cursors, state
/// machine indices, and other per-entity bookkeeping are isolated.
#[derive(Debug, Clone)]
pub struct GraphInstance {
    pub graph: Handle<AnimationGraph>,
    pub state: Vec<u8>,
    pub runtime: GraphRuntimeState,
}

impl GraphInstance {
    pub fn new(graph_id: AssetId, state_size: u32) -> Self {
        Self::from_handle(Handle::new(graph_id), state_size)
    }

    pub fn from_handle(graph: Handle<AnimationGraph>, state_size: u32) -> Self {
        Self {
            graph,
            state: vec![0u8; state_size as usize],
            runtime: GraphRuntimeState::default(),
        }
    }

    pub fn graph_id(&self) -> AssetId {
        self.graph.id()
    }

    pub fn set_graph(&mut self, graph: Handle<AnimationGraph>) {
        if self.graph.id() != graph.id() {
            self.state.clear();
            self.runtime.clear();
        }
        self.graph = graph;
    }

    pub fn ensure_state_size(&mut self, state_size: u32) {
        let state_size = state_size as usize;
        if self.state.len() != state_size {
            self.state.resize(state_size, 0);
            self.runtime.clear();
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GraphRuntimeState {
    pub(crate) pose_bones: Option<Vec<u16>>,
    #[serde(serialize_with = "crate::state_codec::ordered_map")]
    pub inertializers: HashMap<u32, InertializeRuntimeState>,
    #[serde(serialize_with = "crate::state_codec::ordered_map")]
    pub motion_match_inertializers: HashMap<u32, InertializeRuntimeState>,
    #[serde(serialize_with = "crate::state_codec::ordered_map")]
    pub pending_motion_queries:
        HashMap<u32, crate::motion_matching::async_query::MotionMatchRequest>,
    #[serde(serialize_with = "crate::state_codec::ordered_map")]
    pub state_machine_transition_poses: HashMap<u32, PoseBuffer>,
    #[serde(serialize_with = "crate::state_codec::ordered_map")]
    pub state_machine_transition_deltas: HashMap<u32, RootMotionDelta>,
    pub previous_previous_output_pose: Option<PoseBuffer>,
    pub previous_output_pose: Option<PoseBuffer>,
    pub previous_entity_global: Option<Mat4>,
    /// Requests and playbacks of each state machine, by node id.
    #[serde(serialize_with = "crate::state_codec::ordered_map")]
    pub(crate) state_machine_channels: HashMap<u32, PlayChannel>,
    /// What the running evaluation decided about playbacks, until the animator
    /// records it.
    #[serde(skip)]
    pub(crate) playback_outcomes: Vec<PlaybackOutcome>,
    /// A seek asked that this evaluation's tag events not fire.
    #[serde(skip)]
    pub(crate) silence_tags: bool,
}

impl GraphRuntimeState {
    /// Drops what the graph's nodes keep. Channels stay: requests wait through a
    /// size change or the first load, and whoever loses the graph ends them first.
    pub fn clear(&mut self) {
        self.pose_bones = None;
        self.inertializers.clear();
        self.motion_match_inertializers.clear();
        self.pending_motion_queries.clear();
        self.state_machine_transition_poses.clear();
        self.state_machine_transition_deltas.clear();
        self.previous_previous_output_pose = None;
        self.previous_output_pose = None;
        self.previous_entity_global = None;
    }

    /// Drops what `node` keeps here, which returns it to its spawn state.
    pub(super) fn reset_node(&mut self, node: &GraphNode) {
        match node {
            GraphNode::Inertialize { state_offset, .. } => {
                self.inertializers.remove(state_offset);
            }
            GraphNode::MotionMatch { state_offset, .. } => {
                self.motion_match_inertializers.remove(state_offset);
                // The query in flight, if any, is never applied.
                self.pending_motion_queries.remove(state_offset);
            }
            GraphNode::StateMachine {
                id, state_offset, ..
            } => {
                self.state_machine_transition_poses.remove(state_offset);
                self.state_machine_transition_deltas.remove(state_offset);
                if let Some(channel) = self.state_machine_channels.get_mut(id) {
                    channel.interrupt(&mut self.playback_outcomes);
                }
            }
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InertializeRuntimeState {
    pub(crate) inertialization: InertializationState,
    pub(crate) previous_target: Option<PoseBuffer>,
}

impl InertializeRuntimeState {
    pub(super) fn new(bone_count: u16) -> Self {
        Self {
            inertialization: InertializationState::new(bone_count),
            previous_target: None,
        }
    }

    pub(super) fn ensure_bone_count(&mut self, bone_count: u16) {
        if self.inertialization.bones.len() != bone_count as usize {
            *self = Self::new(bone_count);
        }
    }
}
