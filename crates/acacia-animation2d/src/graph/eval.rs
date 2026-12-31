//! Runtime evaluation engine for [`AnimationGraph2D`].

use std::collections::HashMap;
use std::sync::Arc;

use acacia_animation_core::{AnimationParameters, LoopMode, SyncGroupConfig, compute_sync_time};
use acacia_core::AssetId;
use acacia_core::playback::PlaybackHandle;
use acacia_loader::{AssetServer, Handle};

use crate::montage::SectionExit2D;
use crate::skeleton::{RuntimeSkinData2D, Skeleton2D, Skin2D};
use crate::tracks::AnimationClip2D;

use super::channel::{PlayChannel2D, PlaybackOutcome2D};
use super::node::{
    AnimationGraph2D, BlendEntry1D2D, BlendEntry2D2D, GraphNode2D, PLAYBACK_CHANNEL_NO_TARGET_2D,
    PLAYBACK_CHANNEL_STATE_BYTES_2D, State2D,
};
use super::pose_ops::{
    PoseArena2D, PoseSlot2D, additive_pose_slots, blend_pose_slots, sample_clip_2d_with_scratch,
    weighted_blend_scratch_slots, wrap_clip_time_2d,
};

mod nodes;
mod playback_channel;

pub(crate) const CHANNEL_CURRENT_OFFSET: u32 = 0;
pub(crate) const CHANNEL_PREVIOUS_OFFSET: u32 = 2;
pub(crate) const CHANNEL_TARGET_OFFSET: u32 = 4;
pub(crate) const CHANNEL_ELAPSED_OFFSET: u32 = 6;
pub(crate) const CHANNEL_DURATION_OFFSET: u32 = 10;

/// Per-entity runtime state for an [`AnimationGraph2D`].
#[derive(Debug, Clone)]
pub struct GraphInstance2D {
    pub graph: Handle<AnimationGraph2D>,
    pub state: Vec<u8>,
    pub runtime: GraphRuntimeState2D,
}

impl GraphInstance2D {
    pub fn new(graph_id: AssetId, state_size: u32) -> Self {
        Self::from_handle(Handle::new(graph_id), state_size)
    }

    pub fn from_handle(graph: Handle<AnimationGraph2D>, state_size: u32) -> Self {
        Self {
            graph,
            state: vec![0u8; state_size as usize],
            runtime: GraphRuntimeState2D::default(),
        }
    }

    pub fn graph_id(&self) -> AssetId {
        self.graph.id()
    }

    pub fn set_graph(&mut self, graph: Handle<AnimationGraph2D>) {
        if self.graph.id() != graph.id() {
            self.state.clear();
            self.runtime.clear();
        }
        self.graph = graph;
    }

    pub fn ensure_state_size(&mut self, state_size: u32) {
        let size = state_size as usize;
        if self.state.len() != size {
            self.state.resize(size, 0);
            self.runtime.clear();
        }
    }
}

/// Non-packed runtime state alongside [`GraphInstance2D::state`].
#[derive(Debug, Clone, Default)]
pub struct GraphRuntimeState2D {
    pub(crate) channel_fade_poses: HashMap<u32, PoseSlot2D>,
    pub(crate) playback_channels: HashMap<u32, PlayChannel2D>,
    pub(crate) playback_outcomes: Vec<PlaybackOutcome2D>,
    pub(crate) silence_tags: bool,
    pub(crate) pose_arena_scratch: PoseArena2D,
    pub(crate) active_montages_scratch: HashMap<String, Vec<ActiveMontageSample2D>>,
}

impl GraphRuntimeState2D {
    pub fn clear(&mut self) {
        self.channel_fade_poses.clear();
        self.silence_tags = false;
        self.pose_arena_scratch.clear();
        self.active_montages_scratch.clear();
    }

    pub(crate) fn reset_node(&mut self, node: &GraphNode2D) {
        if let GraphNode2D::PlaybackChannel { id, state_offset, .. } = node {
            self.channel_fade_poses.remove(state_offset);
            if let Some(channel) = self.playback_channels.get_mut(id) {
                channel.interrupt(&mut self.playback_outcomes);
            }
        }
    }
}

/// One montage's pose contribution to a `MontageSlot` during an update.
#[derive(Debug, Clone, Copy)]
pub struct ActiveMontageSample2D {
    pub handle: PlaybackHandle,
    pub montage_id: AssetId,
    pub section: u16,
    pub left_section: Option<SectionExit2D>,
    pub clip_id: AssetId,
    pub previous_cursor: f32,
    pub cursor: f32,
    pub weight: f32,
}

/// One clip cursor span sampled during graph evaluation (feeds `ActiveTagTracker`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SampledClipRange2D {
    pub clip_id: AssetId,
    pub previous_cursor: f32,
    pub cursor: f32,
    pub loop_mode: LoopMode,
    pub weight: f32,
}

/// Immutable evaluation inputs for one entity's [`AnimationGraph2D`].
pub struct EvalContext2D<'a> {
    pub delta_time: f32,
    pub skeleton: &'a Skeleton2D,
    pub skin: Option<&'a Skin2D>,
    pub runtime_skin: Option<&'a RuntimeSkinData2D>,
    pub asset_server: Option<&'a AssetServer>,
    pub active_montages: Option<&'a HashMap<String, Vec<ActiveMontageSample2D>>>,
}

#[derive(Debug, Clone, Default)]
pub struct EvalResult2D {
    pub output_slot: Option<u8>,
    pub sampled_clips: Vec<SampledClipRange2D>,
}

/// Evaluates `nodes` against `instance`, writing the final output pose into `arena`.
pub fn evaluate_graph_2d(
    nodes: &[GraphNode2D],
    instance: &mut GraphInstance2D,
    params: &AnimationParameters,
    arena: &mut PoseArena2D,
    ctx: &EvalContext2D<'_>,
) -> EvalResult2D {
    instance.runtime.silence_tags = false;
    let mut evaluation = Evaluation2D {
        nodes,
        state: &mut instance.state,
        runtime: Some(&mut instance.runtime),
        params,
        arena,
        ctx,
        output_slot: None,
        slot_sampled_clips: Vec::new(),
    };
    evaluation.run(0..nodes.len());
    EvalResult2D {
        output_slot: evaluation.output_slot,
        sampled_clips: evaluation
            .output_slot
            .map(|slot| get_slot_sampled_clips(&evaluation.slot_sampled_clips, slot))
            .unwrap_or_default(),
    }
}

pub(crate) struct Evaluation2D<'graph, 'run, 'ctx, 'assets> {
    pub(crate) nodes: &'graph [GraphNode2D],
    pub(crate) state: &'run mut [u8],
    pub(crate) runtime: Option<&'run mut GraphRuntimeState2D>,
    pub(crate) params: &'graph AnimationParameters,
    pub(crate) arena: &'run mut PoseArena2D,
    pub(crate) ctx: &'ctx EvalContext2D<'assets>,
    pub(crate) output_slot: Option<u8>,
    pub(crate) slot_sampled_clips: Vec<Vec<SampledClipRange2D>>,
}

impl Evaluation2D<'_, '_, '_, '_> {
    pub(crate) fn run(&mut self, range: std::ops::Range<usize>) {
        let mut index = range.start;
        while index < range.end {
            let node = &self.nodes[index];
            if let GraphNode2D::PlaybackChannel { states, .. } = node {
                let first = index + 1;
                self.evaluate_playback_channel(node, first);
                index = states_end(self.nodes, states, first);
            } else {
                self.evaluate_non_channel(node);
                index += 1;
            }
        }
    }
}

pub(crate) fn read_u16(blob: &[u8], offset: u32) -> u16 {
    let start = offset as usize;
    blob.get(start..start + 2)
        .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
        .unwrap_or(0)
}

pub(crate) fn write_u16(blob: &mut [u8], offset: u32, value: u16) {
    let start = offset as usize;
    if let Some(dst) = blob.get_mut(start..start + 2) {
        dst.copy_from_slice(&value.to_le_bytes());
    }
}

pub(crate) fn read_f32(blob: &[u8], offset: u32) -> f32 {
    let start = offset as usize;
    blob.get(start..start + 4)
        .map(|bytes| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        .unwrap_or(0.0)
}

pub(crate) fn write_f32(blob: &mut [u8], offset: u32, value: f32) {
    let start = offset as usize;
    if let Some(dst) = blob.get_mut(start..start + 4) {
        dst.copy_from_slice(&value.to_le_bytes());
    }
}

pub(crate) fn resolve_clip_2d(server: Option<&AssetServer>, clip_id: AssetId) -> Option<Arc<AnimationClip2D>> {
    if clip_id == AssetId::NIL {
        return None;
    }
    let server = server?;
    if let Some(handle) = server.get_handle::<AnimationClip2D>(clip_id) {
        return handle.get();
    }
    if server.has_catalog_entry(clip_id) {
        return server.load::<AnimationClip2D>(clip_id).get();
    }
    None
}

pub(crate) fn node_output_slot(node: &GraphNode2D) -> Option<u8> {
    match node {
        GraphNode2D::RestPose { out }
        | GraphNode2D::Clip { out, .. }
        | GraphNode2D::Blend2 { out, .. }
        | GraphNode2D::Additive { out, .. }
        | GraphNode2D::BlendSpace1D { out, .. }
        | GraphNode2D::BlendSpace2D { out, .. }
        | GraphNode2D::PlaybackChannel { out, .. }
        | GraphNode2D::MontageSlot { out, .. } => Some(*out),
        GraphNode2D::Output { input } => Some(*input),
    }
}

pub(crate) fn state_output_slot(nodes: &[GraphNode2D], state: &State2D) -> Option<u8> {
    let pose = nodes.get(usize::from(state.pose?))?;
    node_output_slot(pose)
}

pub(crate) fn state_nodes(nodes: &[GraphNode2D], state: &State2D, first: usize) -> Option<std::ops::Range<usize>> {
    let range = usize::from(state.nodes.start)..usize::from(state.nodes.end);
    (first <= range.start && range.start < range.end && range.end <= nodes.len()).then_some(range)
}

pub(crate) fn states_end(nodes: &[GraphNode2D], states: &[State2D], first: usize) -> usize {
    states
        .iter()
        .filter_map(|state| state_nodes(nodes, state, first))
        .map(|range| range.end)
        .max()
        .unwrap_or(first)
}

pub(crate) fn reset_node_state(node: &GraphNode2D, state: &mut [u8]) {
    let mut zero = |offset: u32, size: usize| {
        if let Some(bytes) = state.get_mut(offset as usize..).and_then(|rest| rest.get_mut(..size)) {
            bytes.fill(0);
        }
    };
    match node {
        GraphNode2D::Clip { cursor_offset, .. } => zero(*cursor_offset, 4),
        GraphNode2D::BlendSpace1D { entries, .. } => {
            for entry in entries {
                zero(entry.cursor_offset, 4);
            }
        }
        GraphNode2D::BlendSpace2D { entries, .. } => {
            for entry in entries {
                zero(entry.cursor_offset, 4);
            }
        }
        GraphNode2D::PlaybackChannel { state_offset, .. } => {
            zero(*state_offset, PLAYBACK_CHANNEL_STATE_BYTES_2D as usize);
            write_u16(
                state,
                *state_offset + CHANNEL_TARGET_OFFSET,
                PLAYBACK_CHANNEL_NO_TARGET_2D,
            );
        }
        _ => {}
    }
}

pub(crate) fn get_slot_sampled_clips(slot_samples: &[Vec<SampledClipRange2D>], slot: u8) -> Vec<SampledClipRange2D> {
    slot_samples.get(usize::from(slot)).cloned().unwrap_or_default()
}

pub(crate) fn set_slot_sampled_clips(
    slot_samples: &mut Vec<Vec<SampledClipRange2D>>,
    slot: u8,
    samples: Vec<SampledClipRange2D>,
) {
    let idx = usize::from(slot);
    if slot_samples.len() <= idx {
        slot_samples.resize_with(idx + 1, Vec::new);
    }
    slot_samples[idx] = samples;
}

pub(crate) fn combine_weighted_sampled_clips(
    weighted_ranges: &[(Vec<SampledClipRange2D>, f32)],
    normalize: bool,
) -> Vec<SampledClipRange2D> {
    let total = if normalize {
        let sum: f32 = weighted_ranges
            .iter()
            .map(|(_, w)| if w.is_finite() && *w > 0.0 { *w } else { 0.0 })
            .sum();
        if sum > 0.0 && sum.is_finite() { sum } else { 1.0 }
    } else {
        1.0
    };
    weighted_ranges
        .iter()
        .flat_map(|(ranges, weight)| {
            let scale = *weight / total;
            ranges.iter().filter_map(move |range| {
                let w = range.weight * scale;
                (w.is_finite() && w.abs() > f32::EPSILON).then_some(SampledClipRange2D { weight: w, ..*range })
            })
        })
        .collect()
}

pub(crate) fn synced_follower_cursor(
    previous_cursor: f32,
    leader_time: f32,
    leader_clip: &AnimationClip2D,
    follower_clip: &AnimationClip2D,
    sync: &SyncGroupConfig,
) -> f32 {
    let duration = follower_clip.duration();
    let local_time = compute_sync_time(
        leader_time,
        leader_clip.sync_markers(),
        follower_clip.sync_markers(),
        leader_clip.duration(),
        duration,
        sync.marker_based,
    );
    if !duration.is_finite() || duration <= 0.0 || !previous_cursor.is_finite() || !local_time.is_finite() {
        return local_time;
    }
    let prev = f64::from(previous_cursor);
    let dur = f64::from(duration);
    let local = f64::from(local_time);
    let base_cycle = (prev / dur).floor();
    let mut cursor = base_cycle * dur + local;
    let min_target = prev - f64::from(f32::EPSILON);
    if cursor < min_target {
        let extra_cycles = ((min_target - cursor) / dur).ceil();
        cursor += extra_cycles.max(1.0) * dur;
    }
    let cursor_f32 = cursor as f32;
    if cursor_f32 + f32::EPSILON < previous_cursor {
        previous_cursor
    } else {
        cursor_f32
    }
}

pub(crate) fn blend_space_2d_weight(position: glam::Vec2, entry_position: glam::Vec2) -> f32 {
    if position == entry_position {
        return f32::INFINITY;
    }
    1.0 / position.distance_squared(entry_position)
}
