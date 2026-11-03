use acacia_core::playback::{PlaybackContribution, PlaybackHandle, PlaybackResult};
use acacia_core::{AssetId, Entity};
use acacia_loader::AssetServer;
#[cfg(feature = "physics")]
pub use acacia_physics3d::PhysicsWorld3D;
#[cfg(not(feature = "physics"))]
pub struct PhysicsWorld3D;
#[cfg(not(feature = "physics"))]
impl acacia_core::Resource for PhysicsWorld3D {}
use glam::Mat4;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

use crate::blend;
use crate::clip::AnimationClip3D;
use crate::clip_source::{ClipSampleDiagnostic, ClipSampleError, ClipSamplingContext, ClipSource};
use crate::debug::{
    AnimatorDebug3D, ConsumedQuery, MotionMatchDebug, StateMachineDebug, TransitionDebug,
};
use crate::fbik;
use crate::graph::node::*;
use crate::graph::parameter::AnimationParameters;
use crate::ik;
use crate::motion_matching::async_query::{MotionMatchAsyncQueries, MotionMatchQueryKey};
use crate::motion_matching::database::MotionDatabase;
use crate::motion_matching::lod::{MotionMatchLodConfig, effective_query_rate};
use crate::motion_matching::query::{frame_cost, nearest_frame, query_database};
use crate::pose::{PoseArena, PoseBuffer};
use crate::root_motion::RootMotionDelta;
use crate::skeleton::Skeleton;
use crate::sync::{SyncGroupConfig, compute_sync_time};

mod blending;
mod channel;
mod lod;
mod nodes;
mod pose_ops;
mod runtime;
mod sampling;
mod state_blob;

pub(crate) use channel::{
    ChannelCommand, ChannelPlayback, FollowOn, PlayChannel, PlaybackOutcome, StateSeek,
};
pub use channel::{
    FollowOnOptions, MAX_FOLLOW_ONS, PlayRestart, PlayStateOptions, PlaySync, SeekEvents,
    StateTarget,
};
pub use runtime::{GraphInstance, GraphRuntimeState, InertializeRuntimeState};

use blending::*;
use pose_ops::{apply_foot_placement, apply_look_at, apply_mirror_mapping, motion_query};
use sampling::*;
use state_blob::*;

// ---------------------------------------------------------------------------
// EvalContext
// ---------------------------------------------------------------------------

/// Immutable context passed into graph evaluation for a single entity.
pub struct EvalContext<'a> {
    pub sampling: ClipSamplingContext,
    pub delta_time: f32,
    pub skeleton: &'a Skeleton,
    pub asset_server: Option<&'a AssetServer>,
    pub physics_world: Option<&'a PhysicsWorld3D>,
    pub entity_global: Option<Mat4>,
    pub active_montages: Option<&'a HashMap<String, Vec<ActiveMontageSample>>>,
    pub motion_match_lod_config: Option<&'a MotionMatchLodConfig>,
    pub motion_match_lod_level: u8,
    pub motion_match_async_queries: Option<&'a MotionMatchAsyncQueries>,
    pub entity: Entity,
    /// Update frames this evaluation covers; above 1 when the evaluation
    /// cadence skipped the frames before it.
    pub frames_elapsed: u16,
}

/// One montage's contribution to its slot this update. A slot blends its
/// samples in order: outgoing playbacks oldest first, then the active one.
#[derive(Debug, Clone, Copy)]
pub struct ActiveMontageSample {
    pub handle: PlaybackHandle,
    pub clip: ClipSource,
    pub previous_cursor: f32,
    pub cursor: f32,
    pub weight: f32,
    pub root_motion: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SampledClipRange {
    pub clip_id: AssetId,
    pub previous_cursor: f32,
    pub cursor: f32,
    pub weight: f32,
}

#[derive(Debug, Clone, Default)]
pub struct EvalResult {
    pub output_slot: Option<u8>,
    pub root_motion: RootMotionDelta,
    pub sampled_clips: Vec<SampledClipRange>,
    pub diagnostics: Vec<ClipSampleDiagnostic>,
}

// ---------------------------------------------------------------------------
// TransitionCondition evaluation
// ---------------------------------------------------------------------------

impl TransitionCondition {
    /// Evaluate this condition tree against the current parameter values.
    ///
    /// `clip_ended` is `true` when the currently playing clip in the source
    /// state has reached its end (used by the `ClipEnded` leaf).
    pub fn evaluate(&self, params: &AnimationParameters, clip_ended: bool) -> bool {
        match self {
            TransitionCondition::BoolParam { index, expected } => {
                params.bool_val(*index) == *expected
            }
            TransitionCondition::FloatCompare {
                index,
                op,
                threshold,
            } => {
                let val = params.float(*index);
                match op {
                    CompareOp::Greater => val > *threshold,
                    CompareOp::Less => val < *threshold,
                    CompareOp::GreaterEqual => val >= *threshold,
                    CompareOp::LessEqual => val <= *threshold,
                    CompareOp::Equal => (val - *threshold).abs() < f32::EPSILON,
                    CompareOp::NotEqual => (val - *threshold).abs() >= f32::EPSILON,
                }
            }
            TransitionCondition::IntCompare {
                index,
                op,
                threshold,
            } => {
                let val = params.int(*index);
                match op {
                    CompareOp::Greater => val > *threshold,
                    CompareOp::Less => val < *threshold,
                    CompareOp::GreaterEqual => val >= *threshold,
                    CompareOp::LessEqual => val <= *threshold,
                    CompareOp::Equal => val == *threshold,
                    CompareOp::NotEqual => val != *threshold,
                }
            }
            TransitionCondition::Trigger { index } => params.trigger(*index),
            TransitionCondition::And(children) => {
                children.iter().all(|c| c.evaluate(params, clip_ended))
            }
            TransitionCondition::Or(children) => {
                children.iter().any(|c| c.evaluate(params, clip_ended))
            }
            TransitionCondition::Not(inner) => !inner.evaluate(params, clip_ended),
            TransitionCondition::ClipEnded => clip_ended,
        }
    }
}

// ---------------------------------------------------------------------------
// Main evaluate function
// ---------------------------------------------------------------------------

/// Evaluate a compiled animation graph for one entity.
///
/// Walks the `nodes` array in order, match-dispatching each node. Each node
/// reads from upstream pose slots and writes its result to the slot indicated
/// by its `out` field. The array is assumed to be in topological order so
/// that every node's inputs are ready before it executes, except the nodes a
/// state machine's states own: they follow the machine, which runs only the
/// states it shows and restarts a state when it enters it.
///
/// Returns the output pose slot index from the `Output` node, or `None` if the
/// graph contains no `Output` node.
pub fn evaluate(
    nodes: &[GraphNode],
    state: &mut [u8],
    params: &AnimationParameters,
    arena: &mut PoseArena,
    ctx: &EvalContext,
) -> Option<u8> {
    evaluate_detailed(nodes, state, params, arena, ctx).output_slot
}

pub fn evaluate_detailed(
    nodes: &[GraphNode],
    state: &mut [u8],
    params: &AnimationParameters,
    arena: &mut PoseArena,
    ctx: &EvalContext,
) -> EvalResult {
    evaluate_detailed_inner(nodes, state, None, params, arena, ctx, None)
}

pub fn evaluate_detailed_with_instance(
    nodes: &[GraphNode],
    instance: &mut GraphInstance,
    params: &AnimationParameters,
    arena: &mut PoseArena,
    ctx: &EvalContext,
) -> EvalResult {
    evaluate_recorded_with_instance(nodes, instance, params, arena, ctx, None)
}

/// [`evaluate_detailed_with_instance`], recording the state machines and
/// motion match nodes that run into `debug`.
pub(crate) fn evaluate_recorded_with_instance(
    nodes: &[GraphNode],
    instance: &mut GraphInstance,
    params: &AnimationParameters,
    arena: &mut PoseArena,
    ctx: &EvalContext,
    mut debug: Option<&mut AnimatorDebug3D>,
) -> EvalResult {
    if let Some(debug) = debug.as_deref_mut() {
        debug.begin_graph(instance.graph_id(), params);
    }
    let result = evaluate_detailed_inner(
        nodes,
        &mut instance.state,
        Some(&mut instance.runtime),
        params,
        arena,
        ctx,
        debug,
    );
    if let Some(slot) = result.output_slot {
        let previous = instance.runtime.previous_output_pose.take();
        instance.runtime.previous_previous_output_pose = previous;
        instance.runtime.previous_output_pose = Some(arena.slot(slot).clone());
    }
    instance.runtime.previous_entity_global = ctx.entity_global;
    result
}

struct Evaluation<'graph, 'run, 'context, 'assets> {
    nodes: &'graph [GraphNode],
    state: &'run mut [u8],
    runtime: Option<&'run mut GraphRuntimeState>,
    params: &'graph AnimationParameters,
    arena: &'run mut PoseArena,
    ctx: &'context EvalContext<'assets>,
    output_slot: Option<u8>,
    slot_root_motion: Vec<RootMotionDelta>,
    slot_sampled_clips: Vec<Vec<SampledClipRange>>,
    debug: Option<&'run mut AnimatorDebug3D>,
}

impl Evaluation<'_, '_, '_, '_> {
    fn finish(self) -> EvalResult {
        if let Some(debug) = self.debug {
            debug.finish_graph();
        }
        EvalResult {
            diagnostics: self.ctx.sampling.take_diagnostics(),
            output_slot: self.output_slot,
            root_motion: self
                .output_slot
                .map(|slot| get_slot_root_motion(&self.slot_root_motion, slot))
                .unwrap_or_default(),
            sampled_clips: self
                .output_slot
                .map(|slot| get_slot_sampled_clips(&self.slot_sampled_clips, slot))
                .unwrap_or_default(),
        }
    }
}

fn evaluate_detailed_inner<'graph, 'run, 'context, 'assets>(
    nodes: &'graph [GraphNode],
    state: &'run mut [u8],
    runtime: Option<&'run mut GraphRuntimeState>,
    params: &'graph AnimationParameters,
    arena: &'run mut PoseArena,
    ctx: &'context EvalContext<'assets>,
    debug: Option<&'run mut AnimatorDebug3D>,
) -> EvalResult {
    let mut evaluation = Evaluation {
        nodes,
        state,
        runtime,
        params,
        arena,
        ctx,
        output_slot: None,
        slot_root_motion: Vec::new(),
        slot_sampled_clips: Vec::new(),
        debug,
    };
    evaluation.run(0..nodes.len());
    evaluation.finish()
}

#[cfg(test)]
#[path = "../tests/graph/eval/mod.rs"]
mod tests;
