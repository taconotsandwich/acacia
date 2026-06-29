use acacia_core::{AssetId, Entity};
use acacia_loader::{AssetServer, Handle};
#[cfg(feature = "physics")]
pub use acacia_physics::PhysicsWorld;
#[cfg(not(feature = "physics"))]
pub struct PhysicsWorld;
#[cfg(not(feature = "physics"))]
impl acacia_core::Resource for PhysicsWorld {}
use glam::{Mat3, Mat4, Quat, Vec3};
use std::collections::HashMap;
use std::sync::Arc;

use crate::blend;
use crate::clip::AnimationClip3D;
use crate::fbik;
use crate::graph::node::*;
use crate::graph::parameter::AnimationParameters;
use crate::ik;
use crate::inertialization::InertializationState;
use crate::motion_matching::async_query::{MotionMatchAsyncQueries, MotionMatchQueryKey};
use crate::motion_matching::database::{MotionDatabase, PoseFeature, TrajectoryFeature};
use crate::motion_matching::lod::{effective_query_rate, MotionMatchLodConfig};
use crate::motion_matching::query::query_database;
use crate::pose::{PoseArena, PoseBuffer};
use crate::root_motion::RootMotionDelta;
use crate::skeleton::{BoneTransform, Skeleton};
use crate::sync::{compute_sync_time, SyncGroupConfig};

// ---------------------------------------------------------------------------
// GraphInstance
// ---------------------------------------------------------------------------

/// Per-entity runtime state for graph evaluation.
///
/// Contains the flat state blob whose layout is defined by the
/// [`CompiledAnimationGraph`] this instance was created from. Each entity with
/// an animation graph gets its own `GraphInstance` so that cursors, state
/// machine indices, and other per-entity bookkeeping are isolated.
#[derive(Debug, Clone)]
pub struct GraphInstance {
    pub graph: Handle<CompiledAnimationGraph>,
    pub state: Vec<u8>,
    pub runtime: GraphRuntimeState,
}

impl GraphInstance {
    pub fn new(graph_id: AssetId, state_size: u32) -> Self {
        Self::from_handle(Handle::new(graph_id), state_size)
    }

    pub fn from_handle(graph: Handle<CompiledAnimationGraph>, state_size: u32) -> Self {
        Self {
            graph,
            state: vec![0u8; state_size as usize],
            runtime: GraphRuntimeState::default(),
        }
    }

    pub fn graph_id(&self) -> AssetId {
        self.graph.id()
    }

    pub fn set_graph(&mut self, graph: Handle<CompiledAnimationGraph>) {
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

#[derive(Debug, Clone, Default)]
pub struct GraphRuntimeState {
    pub inertializers: HashMap<u32, InertializeRuntimeState>,
    pub motion_match_inertializers: HashMap<u32, InertializeRuntimeState>,
    pub state_machine_transition_poses: HashMap<u32, PoseBuffer>,
    pub state_machine_transition_deltas: HashMap<u32, RootMotionDelta>,
    pub previous_previous_output_pose: Option<PoseBuffer>,
    pub previous_output_pose: Option<PoseBuffer>,
    pub previous_entity_global: Option<Mat4>,
}

impl GraphRuntimeState {
    pub fn clear(&mut self) {
        self.inertializers.clear();
        self.motion_match_inertializers.clear();
        self.state_machine_transition_poses.clear();
        self.state_machine_transition_deltas.clear();
        self.previous_previous_output_pose = None;
        self.previous_output_pose = None;
        self.previous_entity_global = None;
    }
}

#[derive(Debug, Clone)]
pub struct InertializeRuntimeState {
    pub(crate) inertialization: InertializationState,
    pub(crate) previous_target: Option<PoseBuffer>,
}

impl InertializeRuntimeState {
    fn new(bone_count: u16) -> Self {
        Self {
            inertialization: InertializationState::new(bone_count),
            previous_target: None,
        }
    }

    fn ensure_bone_count(&mut self, bone_count: u16) {
        if self.inertialization.bones.len() != bone_count as usize {
            *self = Self::new(bone_count);
        }
    }
}

// ---------------------------------------------------------------------------
// State blob accessors
// ---------------------------------------------------------------------------

fn read_f32(state: &[u8], offset: u32) -> f32 {
    let o = offset as usize;
    let bytes: [u8; 4] = state[o..o + 4]
        .try_into()
        .expect("state blob read_f32 out of bounds");
    f32::from_le_bytes(bytes)
}

fn write_f32(state: &mut [u8], offset: u32, value: f32) {
    let o = offset as usize;
    let bytes = value.to_le_bytes();
    assert!(
        o + 4 <= state.len(),
        "state blob write_f32 out of bounds at offset {o}"
    );
    state[o..o + 4].copy_from_slice(&bytes);
}

fn read_u16(state: &[u8], offset: u32) -> u16 {
    let o = offset as usize;
    let bytes: [u8; 2] = state[o..o + 2]
        .try_into()
        .expect("state blob read_u16 out of bounds");
    u16::from_le_bytes(bytes)
}

fn write_u16(state: &mut [u8], offset: u32, value: u16) {
    let o = offset as usize;
    let bytes = value.to_le_bytes();
    assert!(
        o + 2 <= state.len(),
        "state blob write_u16 out of bounds at offset {o}"
    );
    state[o..o + 2].copy_from_slice(&bytes);
}

const STATE_MACHINE_CURRENT_OFFSET: u32 = 0;
const STATE_MACHINE_PREVIOUS_OFFSET: u32 = 2;
const STATE_MACHINE_TARGET_OFFSET: u32 = 4;
const STATE_MACHINE_ELAPSED_OFFSET: u32 = 6;
const STATE_MACHINE_DURATION_OFFSET: u32 = 10;
const STATE_MACHINE_ACTIVE_TRANSITION_OFFSET: u32 = 14;

const MOTION_MATCH_CLIP_OFFSET: u32 = 0;
const MOTION_MATCH_CURSOR_OFFSET: u32 = 2;
const MOTION_MATCH_QUERY_COUNTER_OFFSET: u32 = 14;

// ---------------------------------------------------------------------------
// EvalContext
// ---------------------------------------------------------------------------

/// Immutable context passed into graph evaluation for a single entity.
pub struct EvalContext<'a> {
    pub delta_time: f32,
    pub skeleton: &'a Skeleton,
    pub asset_server: Option<&'a AssetServer>,
    pub physics_world: Option<&'a PhysicsWorld>,
    pub entity_global: Option<Mat4>,
    pub active_montages: Option<&'a HashMap<String, ActiveMontageSample>>,
    pub motion_match_lod_config: Option<&'a MotionMatchLodConfig>,
    pub motion_match_lod_level: u8,
    pub motion_match_async_queries: Option<&'a MotionMatchAsyncQueries>,
    pub entity: Entity,
}

#[derive(Debug, Clone, Copy)]
pub struct ActiveMontageSample {
    pub clip_id: AssetId,
    pub previous_cursor: f32,
    pub cursor: f32,
    pub weight: f32,
    pub root_motion: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SampledClipRange {
    pub clip_id: AssetId,
    pub previous_cursor: f32,
    pub cursor: f32,
    pub weight: f32,
}

#[derive(Debug, Clone, Copy)]
struct ClipSample {
    delta: RootMotionDelta,
    range: Option<SampledClipRange>,
}

fn copy_pose_slot(arena: &mut PoseArena, input: u8, out: u8) {
    if input == out {
        return;
    }
    let (src, dst) = arena.slot_pair_mut(input, out);
    let len = dst.transforms.len().min(src.transforms.len());
    dst.transforms[..len].copy_from_slice(&src.transforms[..len]);
}

fn copy_rest_pose(skeleton: &Skeleton, arena: &mut PoseArena, out: u8) {
    copy_rest_pose_to_buffer(skeleton, arena.slot_mut(out));
}

fn copy_rest_pose_to_buffer(skeleton: &Skeleton, pose: &mut PoseBuffer) {
    let rest = &skeleton.rest_pose;
    let len = pose.transforms.len().min(rest.len());
    pose.transforms[..len].copy_from_slice(&rest[..len]);
}

fn resolve_clip_asset(
    asset_server: Option<&AssetServer>,
    clip_id: AssetId,
) -> Option<Arc<AnimationClip3D>> {
    if clip_id == AssetId::NIL {
        return None;
    }
    let server = asset_server?;

    if let Some(handle) = server.get_handle::<AnimationClip3D>(clip_id) {
        return handle.get();
    }

    if server.has_catalog_entry(clip_id) {
        return server.load::<AnimationClip3D>(clip_id).get();
    }

    None
}

fn resolve_motion_database(
    asset_server: Option<&AssetServer>,
    db_id: AssetId,
) -> Option<Arc<MotionDatabase>> {
    if db_id == AssetId::NIL {
        return None;
    }
    let server = asset_server?;

    if let Some(handle) = server.get_handle::<MotionDatabase>(db_id) {
        return handle.get();
    }

    if server.has_catalog_entry(db_id) {
        return server.load::<MotionDatabase>(db_id).get();
    }

    None
}

fn resolve_mirror_mapping(
    asset_server: Option<&AssetServer>,
    mirror_map_id: AssetId,
) -> Option<Arc<MirrorMapping>> {
    if mirror_map_id == AssetId::NIL {
        return None;
    }
    let server = asset_server?;

    if let Some(handle) = server.get_handle::<MirrorMapping>(mirror_map_id) {
        return handle.get();
    }

    if server.has_catalog_entry(mirror_map_id) {
        return server.load::<MirrorMapping>(mirror_map_id).get();
    }

    None
}

fn graph_node_output_slot(node: &GraphNode) -> Option<u8> {
    match node {
        GraphNode::SampleClip { out, .. }
        | GraphNode::Blend { out, .. }
        | GraphNode::BlendSpace1D { out, .. }
        | GraphNode::BlendSpace2D { out, .. }
        | GraphNode::AdditiveBlend { out, .. }
        | GraphNode::LayerBlend { out, .. }
        | GraphNode::StateMachine { out, .. }
        | GraphNode::MotionMatch { out, .. }
        | GraphNode::Select { out, .. }
        | GraphNode::Mirror { out, .. }
        | GraphNode::Inertialize { out, .. }
        | GraphNode::IKTwoBone { out, .. }
        | GraphNode::IKChain { out, .. }
        | GraphNode::LookAt { out, .. }
        | GraphNode::FootPlacement { out, .. }
        | GraphNode::FullBodyIK { out, .. }
        | GraphNode::MontageSlot { out, .. } => Some(*out),
        GraphNode::Output { input } => Some(*input),
    }
}

fn state_output_slot(nodes: &[GraphNode], state: &State) -> Option<u8> {
    let start = state.sub_graph_range.start as usize;
    let end = state.sub_graph_range.end as usize;
    if start >= end || end > nodes.len() {
        return None;
    }
    nodes[start..end]
        .iter()
        .rev()
        .find_map(graph_node_output_slot)
}

fn state_clip_ended(
    nodes: &[GraphNode],
    state_blob: &[u8],
    ctx: &EvalContext<'_>,
    state: &State,
) -> bool {
    let start = state.sub_graph_range.start as usize;
    let end = state.sub_graph_range.end as usize;
    if start >= end || end > nodes.len() {
        return false;
    }

    nodes[start..end].iter().any(|node| {
        let GraphNode::SampleClip {
            clip_id,
            cursor_offset,
            speed_param: _,
            out: _,
        } = node
        else {
            return false;
        };
        if *cursor_offset as usize + 4 > state_blob.len() {
            return false;
        }
        let Some(clip) = resolve_clip_asset(ctx.asset_server, *clip_id) else {
            return false;
        };
        clip.loop_mode == crate::clip::LoopMode::Once
            && clip.duration > 0.0
            && read_f32(state_blob, *cursor_offset) >= clip.duration
    })
}

fn transition_blend_pose_and_delta(
    nodes: &[GraphNode],
    previous_state: &State,
    target_state: &State,
    alpha: f32,
    skeleton: &Skeleton,
    arena: &PoseArena,
    slot_root_motion: &[RootMotionDelta],
) -> Option<(PoseBuffer, RootMotionDelta)> {
    let previous = state_output_slot(nodes, previous_state);
    let target = state_output_slot(nodes, target_state);
    match (previous, target) {
        (Some(previous_slot), Some(target_slot)) => {
            let previous_pose = arena.slot(previous_slot).clone();
            let target_pose = arena.slot(target_slot).clone();
            let mut out = PoseBuffer::from_rest_pose(skeleton);
            blend::lerp_blend(&previous_pose, &target_pose, alpha, &mut out);
            Some((
                out,
                blend_root_motion(
                    get_slot_root_motion(slot_root_motion, previous_slot),
                    get_slot_root_motion(slot_root_motion, target_slot),
                    alpha,
                ),
            ))
        }
        (Some(previous_slot), None) => Some((
            arena.slot(previous_slot).clone(),
            get_slot_root_motion(slot_root_motion, previous_slot),
        )),
        (None, Some(target_slot)) => Some((
            arena.slot(target_slot).clone(),
            get_slot_root_motion(slot_root_motion, target_slot),
        )),
        (None, None) => None,
    }
}

fn clip_root_motion_delta(clip: &AnimationClip3D, cursor: f32, new_cursor: f32) -> RootMotionDelta {
    let Some(root_motion) = &clip.root_motion else {
        return RootMotionDelta::default();
    };

    if clip.loop_mode == crate::clip::LoopMode::Loop && clip.duration > 0.0 {
        let (translation, rotation) =
            root_motion.compute_delta_raw_loop(cursor, new_cursor, clip.duration);
        return RootMotionDelta {
            translation,
            rotation,
        };
    }

    let prev_time = clip.wrap_time(cursor);
    let curr_time = clip.wrap_time(new_cursor);
    let (translation, rotation) =
        root_motion.compute_delta(prev_time, curr_time, clip.duration, clip.loop_mode);
    RootMotionDelta {
        translation,
        rotation,
    }
}

fn sample_clip_at_cursor(
    clip_id: AssetId,
    previous_cursor: f32,
    cursor: f32,
    ctx: &EvalContext<'_>,
    out: &mut PoseBuffer,
) -> ClipSample {
    copy_rest_pose_to_buffer(ctx.skeleton, out);

    let Some(clip) = resolve_clip_asset(ctx.asset_server, clip_id) else {
        return ClipSample {
            delta: RootMotionDelta::default(),
            range: None,
        };
    };

    clip.sample(clip.wrap_time(cursor), ctx.skeleton, out);
    ClipSample {
        delta: clip_root_motion_delta(&clip, previous_cursor, cursor),
        range: Some(SampledClipRange {
            clip_id,
            previous_cursor,
            cursor,
            weight: 1.0,
        }),
    }
}

fn sample_clip_pose(
    clip_id: AssetId,
    cursor_offset: u32,
    state: &mut [u8],
    ctx: &EvalContext<'_>,
    out: &mut PoseBuffer,
) -> ClipSample {
    let cursor = read_f32(state, cursor_offset);
    let new_cursor = cursor + ctx.delta_time;
    write_f32(state, cursor_offset, new_cursor);
    sample_clip_at_cursor(clip_id, cursor, new_cursor, ctx, out)
}

fn sample_clip_pose_with_speed(
    clip_id: AssetId,
    cursor_offset: u32,
    speed: f32,
    state: &mut [u8],
    ctx: &EvalContext<'_>,
    out: &mut PoseBuffer,
) -> ClipSample {
    let cursor = read_f32(state, cursor_offset);
    let new_cursor = cursor + ctx.delta_time * speed;
    write_f32(state, cursor_offset, new_cursor);
    sample_clip_at_cursor(clip_id, cursor, new_cursor, ctx, out)
}

fn blend_space_2d_weight(position: glam::Vec2, entry_position: glam::Vec2) -> f32 {
    if position == entry_position {
        return f32::INFINITY;
    }

    let distance_sq = position.distance_squared(entry_position);
    1.0 / distance_sq
}

fn weighted_blend(poses: &[(PoseBuffer, f32)], out: &mut PoseBuffer) {
    let total_weight: f32 = poses.iter().map(|(_, weight)| *weight).sum();
    if total_weight <= 0.0 || !total_weight.is_finite() {
        return;
    }

    if let Some((first, first_weight)) = poses.first() {
        out.transforms.clone_from(&first.transforms);
        let mut accumulated = *first_weight / total_weight;
        for (pose, weight) in poses.iter().skip(1) {
            let normalized = *weight / total_weight;
            let combined = (accumulated + normalized).max(f32::EPSILON);
            let alpha = (normalized / combined).clamp(0.0, 1.0);
            let current = out.clone();
            blend::lerp_blend(&current, pose, alpha, out);
            accumulated += normalized;
        }
    }
}

fn sample_synced_entries_1d(
    entries: &[(&BlendEntry1D, f32)],
    sync: &SyncGroupConfig,
    state: &mut [u8],
    ctx: &EvalContext<'_>,
) -> (
    Vec<(PoseBuffer, f32)>,
    Vec<(RootMotionDelta, f32)>,
    Vec<SampledClipRange>,
) {
    let Some((leader, _)) = entries
        .iter()
        .max_by(|(_, a_weight), (_, b_weight)| a_weight.total_cmp(b_weight))
    else {
        return (Vec::new(), Vec::new(), Vec::new());
    };
    let leader_previous = read_f32(state, leader.cursor_offset);
    let leader_cursor = leader_previous + ctx.delta_time;
    write_f32(state, leader.cursor_offset, leader_cursor);
    let leader_clip = resolve_clip_asset(ctx.asset_server, leader.clip_id);
    let leader_time = leader_clip
        .as_ref()
        .map(|clip| clip.wrap_time(leader_cursor))
        .unwrap_or(leader_cursor);

    let mut poses = Vec::with_capacity(entries.len());
    let mut deltas = Vec::with_capacity(entries.len());
    let mut ranges = Vec::with_capacity(entries.len());

    for (entry, weight) in entries {
        let previous = if entry.cursor_offset == leader.cursor_offset {
            leader_previous
        } else {
            read_f32(state, entry.cursor_offset)
        };
        let cursor = if entry.cursor_offset == leader.cursor_offset {
            leader_cursor
        } else if let (Some(leader_clip), Some(follower_clip)) = (
            leader_clip.as_ref(),
            resolve_clip_asset(ctx.asset_server, entry.clip_id),
        ) {
            synced_follower_cursor(previous, leader_time, leader_clip, &follower_clip, sync)
        } else {
            previous + ctx.delta_time
        };
        write_f32(state, entry.cursor_offset, cursor);
        let mut pose = PoseBuffer::from_rest_pose(ctx.skeleton);
        let sample = sample_clip_at_cursor(entry.clip_id, previous, cursor, ctx, &mut pose);
        if let Some(range) = sample.range {
            ranges.push((vec![range], *weight));
        }
        poses.push((pose, *weight));
        deltas.push((sample.delta, *weight));
    }

    (poses, deltas, combine_weighted_sampled_clips(&ranges, true))
}

fn sample_synced_entries_2d(
    entries: &[(&BlendEntry2D, f32)],
    sync: &SyncGroupConfig,
    state: &mut [u8],
    ctx: &EvalContext<'_>,
) -> (
    Vec<(PoseBuffer, f32)>,
    Vec<(RootMotionDelta, f32)>,
    Vec<SampledClipRange>,
) {
    let Some((leader, _)) = entries
        .iter()
        .max_by(|(_, a_weight), (_, b_weight)| a_weight.total_cmp(b_weight))
    else {
        return (Vec::new(), Vec::new(), Vec::new());
    };
    let leader_previous = read_f32(state, leader.cursor_offset);
    let leader_cursor = leader_previous + ctx.delta_time;
    write_f32(state, leader.cursor_offset, leader_cursor);
    let leader_clip = resolve_clip_asset(ctx.asset_server, leader.clip_id);
    let leader_time = leader_clip
        .as_ref()
        .map(|clip| clip.wrap_time(leader_cursor))
        .unwrap_or(leader_cursor);

    let mut poses = Vec::with_capacity(entries.len());
    let mut deltas = Vec::with_capacity(entries.len());
    let mut ranges = Vec::with_capacity(entries.len());

    for (entry, weight) in entries {
        let previous = if entry.cursor_offset == leader.cursor_offset {
            leader_previous
        } else {
            read_f32(state, entry.cursor_offset)
        };
        let cursor = if entry.cursor_offset == leader.cursor_offset {
            leader_cursor
        } else if let (Some(leader_clip), Some(follower_clip)) = (
            leader_clip.as_ref(),
            resolve_clip_asset(ctx.asset_server, entry.clip_id),
        ) {
            synced_follower_cursor(previous, leader_time, leader_clip, &follower_clip, sync)
        } else {
            previous + ctx.delta_time
        };
        write_f32(state, entry.cursor_offset, cursor);
        let mut pose = PoseBuffer::from_rest_pose(ctx.skeleton);
        let sample = sample_clip_at_cursor(entry.clip_id, previous, cursor, ctx, &mut pose);
        if let Some(range) = sample.range {
            ranges.push((vec![range], *weight));
        }
        poses.push((pose, *weight));
        deltas.push((sample.delta, *weight));
    }

    (poses, deltas, combine_weighted_sampled_clips(&ranges, true))
}

fn synced_follower_cursor(
    previous_cursor: f32,
    leader_time: f32,
    leader_clip: &AnimationClip3D,
    follower_clip: &AnimationClip3D,
    sync: &SyncGroupConfig,
) -> f32 {
    let local_time = compute_sync_time(
        leader_time,
        &leader_clip.sync_markers,
        &follower_clip.sync_markers,
        leader_clip.duration,
        follower_clip.duration,
        sync.marker_based,
    );
    if follower_clip.duration <= 0.0 {
        return local_time;
    }
    let cycle = (previous_cursor / follower_clip.duration).floor();
    let mut cursor = cycle * follower_clip.duration + local_time;
    while cursor + f32::EPSILON < previous_cursor {
        cursor += follower_clip.duration;
    }
    cursor
}

fn blend_root_motion(a: RootMotionDelta, b: RootMotionDelta, alpha: f32) -> RootMotionDelta {
    let alpha = alpha.clamp(0.0, 1.0);
    RootMotionDelta {
        translation: a.translation.lerp(b.translation, alpha),
        rotation: a.rotation.slerp(b.rotation, alpha),
    }
}

fn should_start_inertialization(previous: &PoseBuffer, current: &PoseBuffer) -> bool {
    let len = previous.transforms.len().min(current.transforms.len());
    for i in 0..len {
        let a = previous.transforms[i];
        let b = current.transforms[i];
        if a.translation.distance_squared(b.translation) > 0.25 * 0.25 {
            return true;
        }
        if a.scale.distance_squared(b.scale) > 0.25 * 0.25 {
            return true;
        }
        if a.rotation.dot(b.rotation).abs() < 0.985 {
            return true;
        }
    }
    false
}

fn weighted_root_motion(deltas: &[(RootMotionDelta, f32)]) -> RootMotionDelta {
    let total_weight: f32 = deltas.iter().map(|(_, weight)| *weight).sum();
    if total_weight <= 0.0 || !total_weight.is_finite() {
        return RootMotionDelta::default();
    }

    let Some((first, first_weight)) = deltas.first() else {
        return RootMotionDelta::default();
    };

    let mut out = *first;
    let mut accumulated = *first_weight / total_weight;
    for (delta, weight) in deltas.iter().skip(1) {
        let normalized = *weight / total_weight;
        let combined = (accumulated + normalized).max(f32::EPSILON);
        let alpha = normalized / combined;
        out = blend_root_motion(out, *delta, alpha);
        accumulated += normalized;
    }
    out
}

fn get_slot_root_motion(slot_deltas: &[RootMotionDelta], slot: u8) -> RootMotionDelta {
    slot_deltas.get(slot as usize).copied().unwrap_or_default()
}

fn set_slot_root_motion(slot_deltas: &mut Vec<RootMotionDelta>, slot: u8, delta: RootMotionDelta) {
    let index = slot as usize;
    if slot_deltas.len() <= index {
        slot_deltas.resize(index + 1, RootMotionDelta::default());
    }
    slot_deltas[index] = delta;
}

fn get_slot_sampled_clips(
    slot_samples: &[Vec<SampledClipRange>],
    slot: u8,
) -> Vec<SampledClipRange> {
    slot_samples.get(slot as usize).cloned().unwrap_or_default()
}

fn set_slot_sampled_clips(
    slot_samples: &mut Vec<Vec<SampledClipRange>>,
    slot: u8,
    samples: Vec<SampledClipRange>,
) {
    let index = slot as usize;
    if slot_samples.len() <= index {
        slot_samples.resize_with(index + 1, Vec::new);
    }
    slot_samples[index] = samples;
}

fn copy_slot_sampled_clips(slot_samples: &mut Vec<Vec<SampledClipRange>>, source: u8, out: u8) {
    let samples = get_slot_sampled_clips(slot_samples, source);
    set_slot_sampled_clips(slot_samples, out, samples);
}

fn scale_sampled_clips(ranges: &[SampledClipRange], weight: f32) -> Vec<SampledClipRange> {
    if !weight.is_finite() || weight.abs() <= f32::EPSILON {
        return Vec::new();
    }
    ranges
        .iter()
        .filter_map(|range| {
            let weighted = range.weight * weight;
            (weighted.is_finite() && weighted.abs() > f32::EPSILON).then_some(SampledClipRange {
                weight: weighted,
                ..*range
            })
        })
        .collect()
}

fn combine_weighted_sampled_clips(
    weighted_ranges: &[(Vec<SampledClipRange>, f32)],
    normalize: bool,
) -> Vec<SampledClipRange> {
    let total_weight = if normalize {
        let total: f32 = weighted_ranges
            .iter()
            .map(|(_, weight)| {
                if weight.is_finite() && *weight > 0.0 {
                    *weight
                } else {
                    0.0
                }
            })
            .sum();
        if total > 0.0 && total.is_finite() {
            total
        } else {
            1.0
        }
    } else {
        1.0
    };

    weighted_ranges
        .iter()
        .flat_map(|(ranges, weight)| scale_sampled_clips(ranges, *weight / total_weight))
        .collect()
}

fn blend_slot_sampled_clips(
    slot_samples: &[Vec<SampledClipRange>],
    a: u8,
    b: u8,
    alpha: f32,
) -> Vec<SampledClipRange> {
    let alpha = alpha.clamp(0.0, 1.0);
    combine_weighted_sampled_clips(
        &[
            (get_slot_sampled_clips(slot_samples, a), 1.0 - alpha),
            (get_slot_sampled_clips(slot_samples, b), alpha),
        ],
        false,
    )
}

fn compute_model_transforms(skeleton: &Skeleton, pose: &PoseBuffer) -> Vec<Mat4> {
    let count = skeleton.bone_count as usize;
    let mut model = Vec::with_capacity(count);
    for i in 0..count {
        let local = pose.transforms[i].to_mat4();
        let parent = skeleton.parent_indices[i];
        if parent < 0 {
            model.push(local);
        } else {
            model.push(model[parent as usize] * local);
        }
    }
    model
}

fn extract_runtime_pose_feature(
    skeleton: &Skeleton,
    pose: &PoseBuffer,
    previous_pose: Option<&PoseBuffer>,
    dt: f32,
) -> PoseFeature {
    let model = compute_model_transforms(skeleton, pose);
    let previous_model = previous_pose.map(|pose| compute_model_transforms(skeleton, pose));
    let mut feature = PoseFeature::default();
    for slot in 0..6 {
        let bone_index = slot.min(skeleton.bone_count.saturating_sub(1) as usize);
        let position = model
            .get(bone_index)
            .map(position_from_mat4)
            .unwrap_or(Vec3::ZERO);
        feature.joint_positions[slot] = position;
        feature.joint_velocities[slot] = previous_model
            .as_ref()
            .and_then(|previous| previous.get(bone_index))
            .map(|previous| {
                if dt > 0.0 {
                    (position - position_from_mat4(previous)) / dt
                } else {
                    Vec3::ZERO
                }
            })
            .unwrap_or(Vec3::ZERO);
    }
    feature
}

fn extract_runtime_trajectory_feature(
    entity_global: Option<Mat4>,
    previous_entity_global: Option<Mat4>,
    dt: f32,
) -> TrajectoryFeature {
    let mut feature = TrajectoryFeature::default();
    let (Some(current), Some(previous)) = (entity_global, previous_entity_global) else {
        return feature;
    };
    let current_position = position_from_mat4(&current);
    let previous_position = position_from_mat4(&previous);
    let velocity = if dt > 0.0 {
        (current_position - previous_position) / dt
    } else {
        Vec3::ZERO
    };
    let forward = current.z_axis.truncate().normalize_or_zero();
    let facing = if forward.length_squared() > 1e-8 {
        glam::Vec2::new(forward.x, forward.z).normalize_or_zero()
    } else {
        glam::Vec2::Y
    };
    for (slot, horizon) in [0.2_f32, 0.4, 0.6, 1.0].iter().enumerate() {
        let future = velocity * *horizon;
        feature.future_positions[slot] = glam::Vec2::new(future.x, future.z);
        feature.future_facings[slot] = facing;
    }
    feature
}

fn motion_frame_cost(
    database: &MotionDatabase,
    frame_index: usize,
    pose: &PoseFeature,
    trajectory: &TrajectoryFeature,
    config: &MotionMatchConfig,
) -> Option<f32> {
    let db_pose = database.pose_features.get(frame_index)?;
    let db_trajectory = database.trajectory_features.get(frame_index)?;

    let mut pose_cost = 0.0_f32;
    for joint in 0..6 {
        pose_cost += pose.joint_positions[joint].distance_squared(db_pose.joint_positions[joint]);
        pose_cost += pose.joint_velocities[joint].distance_squared(db_pose.joint_velocities[joint]);
    }

    let mut trajectory_cost = 0.0_f32;
    for point in 0..4 {
        trajectory_cost += trajectory.future_positions[point]
            .distance_squared(db_trajectory.future_positions[point]);
        trajectory_cost +=
            trajectory.future_facings[point].distance_squared(db_trajectory.future_facings[point]);
    }

    Some(config.pose_weight * pose_cost + config.trajectory_weight * trajectory_cost)
}

fn nearest_motion_frame(database: &MotionDatabase, clip_index: u16, time: f32) -> Option<usize> {
    database
        .clip_indices
        .iter()
        .zip(database.clip_times.iter())
        .enumerate()
        .filter(|(_, (candidate_clip, _))| **candidate_clip == clip_index)
        .min_by(|(_, (_, a_time)), (_, (_, b_time))| {
            (*a_time - time).abs().total_cmp(&(*b_time - time).abs())
        })
        .map(|(index, _)| index)
}

fn position_from_mat4(matrix: &Mat4) -> Vec3 {
    matrix.w_axis.truncate()
}

fn rotation_from_model_mat4(matrix: &Mat4) -> Quat {
    let col0 = matrix.x_axis.truncate().normalize_or_zero();
    let col1 = matrix.y_axis.truncate().normalize_or_zero();
    let col2 = matrix.z_axis.truncate().normalize_or_zero();
    Quat::from_mat3(&Mat3::from_cols(col0, col1, col2))
}

fn model_to_local(model: &Mat4, parent_model: &Mat4) -> BoneTransform {
    BoneTransform::from_mat4(&(parent_model.inverse() * *model))
}

fn set_bone_model_rotation(
    skeleton: &Skeleton,
    pose: &mut PoseBuffer,
    bone_index: usize,
    model_space: &[Mat4],
    model_rotation: Quat,
) {
    let parent_index = skeleton.parent_indices[bone_index];
    let parent_model = if parent_index < 0 {
        Mat4::IDENTITY
    } else {
        model_space[parent_index as usize]
    };
    let model_position = position_from_mat4(&model_space[bone_index]);
    let model = Mat4::from_rotation_translation(model_rotation, model_position);
    let local = model_to_local(&model, &parent_model);
    pose.transforms[bone_index].rotation = local.rotation;
}

fn mirror_reflection(axis: MirrorAxis) -> Mat3 {
    match axis {
        MirrorAxis::X => Mat3::from_diagonal(Vec3::new(-1.0, 1.0, 1.0)),
        MirrorAxis::Y => Mat3::from_diagonal(Vec3::new(1.0, -1.0, 1.0)),
        MirrorAxis::Z => Mat3::from_diagonal(Vec3::new(1.0, 1.0, -1.0)),
    }
}

fn mirror_translation(mut translation: Vec3, axis: MirrorAxis) -> Vec3 {
    match axis {
        MirrorAxis::X => translation.x = -translation.x,
        MirrorAxis::Y => translation.y = -translation.y,
        MirrorAxis::Z => translation.z = -translation.z,
    }
    translation
}

fn mirror_transform(transform: BoneTransform, axis: MirrorAxis) -> BoneTransform {
    let reflection = mirror_reflection(axis);
    let rotation_matrix = Mat3::from_quat(transform.rotation);
    let mirrored_rotation = reflection * rotation_matrix * reflection;
    BoneTransform {
        translation: mirror_translation(transform.translation, axis),
        rotation: Quat::from_mat3(&mirrored_rotation).normalize(),
        scale: transform.scale,
    }
}

fn apply_mirror_mapping(input: &PoseBuffer, mapping: &MirrorMapping, output: &mut PoseBuffer) {
    let len = output.transforms.len().min(input.transforms.len());
    output.transforms[..len].copy_from_slice(&input.transforms[..len]);

    for &(left, right) in &mapping.bone_pairs {
        let left = left as usize;
        let right = right as usize;
        if left >= len || right >= len {
            continue;
        }
        output.transforms[left] = mirror_transform(input.transforms[right], mapping.mirror_axis);
        output.transforms[right] = mirror_transform(input.transforms[left], mapping.mirror_axis);
    }

    for &center in &mapping.center_bones {
        let center = center as usize;
        if center < len {
            output.transforms[center] =
                mirror_transform(input.transforms[center], mapping.mirror_axis);
        }
    }
}

fn apply_look_at(
    skeleton: &Skeleton,
    pose: &mut PoseBuffer,
    config: &LookAtConfig,
    target: Vec3,
    delta_time: f32,
) {
    if config.bone_chain.is_empty() {
        return;
    }

    let max_angle = config
        .clamp_horizontal
        .max(config.clamp_vertical)
        .to_radians()
        .max(0.0);
    let base_alpha = (config.speed * delta_time).clamp(0.0, 1.0);

    for (chain_index, &bone) in config.bone_chain.iter().enumerate() {
        let bone_index = bone as usize;
        if bone_index >= skeleton.bone_count as usize || bone_index >= pose.transforms.len() {
            continue;
        }

        let model_space = compute_model_transforms(skeleton, pose);
        let bone_model = model_space[bone_index];
        let position = position_from_mat4(&bone_model);
        let to_target = (target - position).normalize_or_zero();
        if to_target.length_squared() < 1e-8 {
            continue;
        }

        let model_rotation = rotation_from_model_mat4(&bone_model);
        let forward = (model_rotation * Vec3::Z).normalize_or_zero();
        if forward.length_squared() < 1e-8 {
            continue;
        }

        let axis = forward.cross(to_target).normalize_or_zero();
        if axis.length_squared() < 1e-8 {
            continue;
        }

        let angle = forward.angle_between(to_target).min(max_angle);
        let weight = config
            .chain_weights
            .get(chain_index)
            .copied()
            .unwrap_or(1.0)
            .clamp(0.0, 1.0);
        let desired = Quat::from_axis_angle(axis, angle) * model_rotation;
        let blended = model_rotation.slerp(desired, base_alpha * weight);
        set_bone_model_rotation(skeleton, pose, bone_index, &model_space, blended);
    }
}

#[cfg(not(feature = "physics"))]
fn apply_foot_placement(
    _skeleton: &Skeleton,
    _pose: &mut PoseBuffer,
    _config: &FootPlacementConfig,
    _ctx: &EvalContext<'_>,
) {
}

#[cfg(feature = "physics")]
fn apply_foot_placement(
    skeleton: &Skeleton,
    pose: &mut PoseBuffer,
    config: &FootPlacementConfig,
    ctx: &EvalContext<'_>,
) {
    let (Some(physics_world), Some(entity_global)) = (ctx.physics_world, ctx.entity_global) else {
        return;
    };

    let local_from_world = entity_global.inverse();
    let solve_foot = |foot_bone: u16, chain: [u16; 3], pose: &mut PoseBuffer| {
        if foot_bone as usize >= skeleton.bone_count as usize {
            return;
        }
        if chain
            .iter()
            .any(|&bone| bone as usize >= skeleton.bone_count as usize)
        {
            return;
        }

        let model_space = compute_model_transforms(skeleton, pose);
        let foot_local = position_from_mat4(&model_space[foot_bone as usize]);
        let origin_local = foot_local + Vec3::Y * config.raycast_height;
        let origin_world = entity_global.transform_point3(origin_local);
        let max_distance = config.raycast_height + config.raycast_distance;

        let Some(hit) = physics_world.raycast(origin_world, -Vec3::Y, max_distance, u32::MAX)
        else {
            return;
        };

        let normal = hit.normal.normalize_or_zero();
        let target_world = hit.point + normal * config.foot_offset;
        let target_local = local_from_world.transform_point3(target_world);
        let current_delta = target_local - foot_local;
        if current_delta.length() > config.max_correction {
            return;
        }

        let pole = target_local + Vec3::Z;
        ik::solve_two_bone_ik(
            skeleton,
            pose,
            chain[0],
            chain[1],
            chain[2],
            target_local,
            pole,
            1.0,
        );
    };

    solve_foot(config.left_foot_bone, config.left_ik_chain, pose);
    solve_foot(config.right_foot_bone, config.right_ik_chain, pose);
}

#[derive(Debug, Clone, Default)]
pub struct EvalResult {
    pub output_slot: Option<u8>,
    pub root_motion: RootMotionDelta,
    pub sampled_clips: Vec<SampledClipRange>,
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
/// that every node's inputs are ready before it executes.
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
    evaluate_detailed_inner(nodes, state, None, params, arena, ctx)
}

pub fn evaluate_detailed_with_instance(
    nodes: &[GraphNode],
    instance: &mut GraphInstance,
    params: &AnimationParameters,
    arena: &mut PoseArena,
    ctx: &EvalContext,
) -> EvalResult {
    let result = evaluate_detailed_inner(
        nodes,
        &mut instance.state,
        Some(&mut instance.runtime),
        params,
        arena,
        ctx,
    );
    if let Some(slot) = result.output_slot {
        let previous = instance.runtime.previous_output_pose.take();
        instance.runtime.previous_previous_output_pose = previous;
        instance.runtime.previous_output_pose = Some(arena.slot(slot).clone());
    }
    instance.runtime.previous_entity_global = ctx.entity_global;
    result
}

fn evaluate_detailed_inner(
    nodes: &[GraphNode],
    state: &mut [u8],
    mut runtime: Option<&mut GraphRuntimeState>,
    params: &AnimationParameters,
    arena: &mut PoseArena,
    ctx: &EvalContext,
) -> EvalResult {
    let mut output_slot: Option<u8> = None;
    let mut slot_root_motion = Vec::new();
    let mut slot_sampled_clips = Vec::<Vec<SampledClipRange>>::new();

    for node in nodes {
        match node {
            // -----------------------------------------------------------------
            // SampleClip
            // -----------------------------------------------------------------
            GraphNode::SampleClip {
                clip_id,
                cursor_offset,
                speed_param,
                out,
            } => {
                let speed = speed_param.map(|idx| params.float(idx)).unwrap_or(1.0);
                let sample = sample_clip_pose_with_speed(
                    *clip_id,
                    *cursor_offset,
                    speed,
                    state,
                    ctx,
                    arena.slot_mut(*out),
                );
                set_slot_root_motion(&mut slot_root_motion, *out, sample.delta);
                set_slot_sampled_clips(
                    &mut slot_sampled_clips,
                    *out,
                    sample.range.into_iter().collect(),
                );
            }

            // -----------------------------------------------------------------
            // Blend
            // -----------------------------------------------------------------
            GraphNode::Blend {
                a,
                b,
                alpha_param,
                out,
            } => {
                let alpha = params.float(*alpha_param);
                // blend::lerp_blend borrows a, b immutably and out mutably.
                // We need to work around the borrow checker by copying inputs.
                let pose_a = arena.slot(*a).clone();
                let pose_b = arena.slot(*b).clone();
                blend::lerp_blend(&pose_a, &pose_b, alpha, arena.slot_mut(*out));
                let delta_a = get_slot_root_motion(&slot_root_motion, *a);
                let delta_b = get_slot_root_motion(&slot_root_motion, *b);
                set_slot_root_motion(
                    &mut slot_root_motion,
                    *out,
                    blend_root_motion(delta_a, delta_b, alpha),
                );
                let samples = blend_slot_sampled_clips(&slot_sampled_clips, *a, *b, alpha);
                set_slot_sampled_clips(&mut slot_sampled_clips, *out, samples);
            }

            // -----------------------------------------------------------------
            // AdditiveBlend
            // -----------------------------------------------------------------
            GraphNode::AdditiveBlend {
                base,
                additive,
                alpha_param,
                out,
            } => {
                let alpha = params.float(*alpha_param);
                let pose_base = arena.slot(*base).clone();
                let pose_add = arena.slot(*additive).clone();
                // Use skeleton rest pose as the additive reference.
                let rest = crate::pose::PoseBuffer::from_rest_pose(ctx.skeleton);
                blend::additive_blend(&pose_base, &pose_add, &rest, alpha, arena.slot_mut(*out));
                let base_delta = get_slot_root_motion(&slot_root_motion, *base);
                set_slot_root_motion(&mut slot_root_motion, *out, base_delta);
                let samples = combine_weighted_sampled_clips(
                    &[
                        (get_slot_sampled_clips(&slot_sampled_clips, *base), 1.0),
                        (
                            get_slot_sampled_clips(&slot_sampled_clips, *additive),
                            alpha.clamp(0.0, 1.0),
                        ),
                    ],
                    false,
                );
                set_slot_sampled_clips(&mut slot_sampled_clips, *out, samples);
            }

            // -----------------------------------------------------------------
            // Select
            // -----------------------------------------------------------------
            GraphNode::Select {
                condition_param,
                branches,
                out,
            } => {
                let index = params.int(*condition_param);
                let clamped = (index.max(0) as usize).min(branches.len().saturating_sub(1));
                let selected_slot = branches[clamped];
                copy_pose_slot(arena, selected_slot, *out);
                let delta = get_slot_root_motion(&slot_root_motion, selected_slot);
                set_slot_root_motion(&mut slot_root_motion, *out, delta);
                copy_slot_sampled_clips(&mut slot_sampled_clips, selected_slot, *out);
            }

            // -----------------------------------------------------------------
            // Inertialize
            // -----------------------------------------------------------------
            GraphNode::Inertialize {
                input,
                duration,
                state_offset,
                out,
            } => {
                let input_pose = arena.slot(*input).clone();
                arena
                    .slot_mut(*out)
                    .transforms
                    .clone_from(&input_pose.transforms);
                if let Some(runtime) = runtime.as_deref_mut() {
                    let entry = runtime
                        .inertializers
                        .entry(*state_offset)
                        .or_insert_with(|| InertializeRuntimeState::new(ctx.skeleton.bone_count));
                    entry.ensure_bone_count(ctx.skeleton.bone_count);
                    if let Some(previous_target) = &entry.previous_target {
                        if should_start_inertialization(previous_target, &input_pose) {
                            entry.inertialization.onset(
                                previous_target,
                                &input_pose,
                                duration.max(0.0),
                                ctx.delta_time,
                            );
                        }
                    }
                    entry.previous_target = Some(input_pose);
                    entry.inertialization.apply(arena.slot_mut(*out));
                    entry.inertialization.tick(ctx.delta_time);
                }
                let delta = get_slot_root_motion(&slot_root_motion, *input);
                set_slot_root_motion(&mut slot_root_motion, *out, delta);
                copy_slot_sampled_clips(&mut slot_sampled_clips, *input, *out);
            }

            // -----------------------------------------------------------------
            // StateMachine
            // -----------------------------------------------------------------
            GraphNode::StateMachine {
                states,
                transitions,
                state_offset,
                out,
            } => {
                if states.is_empty() {
                    continue;
                }

                let current_offset = *state_offset + STATE_MACHINE_CURRENT_OFFSET;
                let previous_offset = *state_offset + STATE_MACHINE_PREVIOUS_OFFSET;
                let target_offset = *state_offset + STATE_MACHINE_TARGET_OFFSET;
                let elapsed_offset = *state_offset + STATE_MACHINE_ELAPSED_OFFSET;
                let duration_offset = *state_offset + STATE_MACHINE_DURATION_OFFSET;

                let current_idx = (read_u16(state, current_offset) as usize).min(states.len() - 1);
                let target_raw = read_u16(state, target_offset);
                let transition_duration = read_f32(state, duration_offset);
                let in_transition = target_raw != STATE_MACHINE_NO_TARGET
                    && transition_duration > 0.0
                    && (target_raw as usize) < states.len();

                // Collect applicable transitions (from current state or Any).
                // Sort by priority descending and pick the first one whose
                // condition evaluates to true.
                if !in_transition {
                    let mut candidates: Vec<(usize, &Transition)> = transitions
                        .iter()
                        .enumerate()
                        .filter(|(_, transition)| match transition.source {
                            TransitionSource::State(s) => s as usize == current_idx,
                            TransitionSource::Any => true,
                        })
                        .collect();
                    candidates
                        .sort_by_key(|(_, transition)| std::cmp::Reverse(transition.priority));

                    let clip_ended = state_clip_ended(nodes, state, ctx, &states[current_idx]);

                    for (transition_index, t) in &candidates {
                        // Skip self-transitions from Any.
                        if t.target as usize == current_idx {
                            if let TransitionSource::Any = t.source {
                                continue;
                            }
                        }
                        if !t.condition.evaluate(params, clip_ended) {
                            continue;
                        }
                        if t.duration > 0.0 {
                            write_u16(state, previous_offset, current_idx as u16);
                            write_u16(state, target_offset, t.target);
                            write_u16(
                                state,
                                *state_offset + STATE_MACHINE_ACTIVE_TRANSITION_OFFSET,
                                *transition_index as u16,
                            );
                            write_f32(state, elapsed_offset, 0.0);
                            write_f32(state, duration_offset, t.duration);
                        } else {
                            write_u16(state, current_offset, t.target);
                            write_u16(state, previous_offset, t.target);
                            write_u16(state, target_offset, STATE_MACHINE_NO_TARGET);
                            write_u16(
                                state,
                                *state_offset + STATE_MACHINE_ACTIVE_TRANSITION_OFFSET,
                                STATE_MACHINE_NO_TARGET,
                            );
                            write_f32(state, elapsed_offset, 0.0);
                            write_f32(state, duration_offset, 0.0);
                        }
                        break;
                    }
                }

                let target_raw = read_u16(state, target_offset);
                let transition_duration = read_f32(state, duration_offset);
                let mut in_transition = target_raw != STATE_MACHINE_NO_TARGET
                    && transition_duration > 0.0
                    && (target_raw as usize) < states.len();

                if in_transition {
                    let previous_idx =
                        (read_u16(state, previous_offset) as usize).min(states.len() - 1);
                    let target_idx = (target_raw as usize).min(states.len() - 1);
                    let elapsed = read_f32(state, elapsed_offset);

                    let active_transition_index = read_u16(
                        state,
                        *state_offset + STATE_MACHINE_ACTIVE_TRANSITION_OFFSET,
                    );
                    if let Some(active_transition) = transitions
                        .get(active_transition_index as usize)
                        .filter(|transition| transition.interruptible)
                    {
                        let mut candidates: Vec<(usize, &Transition)> = transitions
                            .iter()
                            .enumerate()
                            .filter(|(_, transition)| {
                                if transition.target as usize == target_idx {
                                    return false;
                                }
                                if transition.priority <= active_transition.priority {
                                    return false;
                                }
                                match transition.source {
                                    TransitionSource::State(source) => {
                                        source as usize == target_idx
                                    }
                                    TransitionSource::Any => true,
                                }
                            })
                            .collect();
                        candidates
                            .sort_by_key(|(_, transition)| std::cmp::Reverse(transition.priority));
                        let clip_ended = state_clip_ended(nodes, state, ctx, &states[target_idx]);

                        for (transition_index, candidate) in candidates {
                            if !candidate.condition.evaluate(params, clip_ended) {
                                continue;
                            }

                            let alpha = (elapsed / transition_duration).clamp(0.0, 1.0);
                            let source_pose_and_delta = transition_blend_pose_and_delta(
                                nodes,
                                &states[previous_idx],
                                &states[target_idx],
                                alpha,
                                ctx.skeleton,
                                arena,
                                &slot_root_motion,
                            );

                            if candidate.duration > 0.0 {
                                if let Some((pose, delta)) = source_pose_and_delta {
                                    if let Some(runtime) = runtime.as_deref_mut() {
                                        runtime
                                            .state_machine_transition_poses
                                            .insert(*state_offset, pose);
                                        runtime
                                            .state_machine_transition_deltas
                                            .insert(*state_offset, delta);
                                    }
                                }
                                write_u16(state, previous_offset, target_idx as u16);
                                write_u16(state, target_offset, candidate.target);
                                write_u16(
                                    state,
                                    *state_offset + STATE_MACHINE_ACTIVE_TRANSITION_OFFSET,
                                    transition_index as u16,
                                );
                                write_f32(state, elapsed_offset, 0.0);
                                write_f32(state, duration_offset, candidate.duration);
                            } else {
                                write_u16(state, current_offset, candidate.target);
                                write_u16(state, previous_offset, candidate.target);
                                write_u16(state, target_offset, STATE_MACHINE_NO_TARGET);
                                write_u16(
                                    state,
                                    *state_offset + STATE_MACHINE_ACTIVE_TRANSITION_OFFSET,
                                    STATE_MACHINE_NO_TARGET,
                                );
                                write_f32(state, elapsed_offset, 0.0);
                                write_f32(state, duration_offset, 0.0);
                                if let Some(runtime) = runtime.as_deref_mut() {
                                    runtime.state_machine_transition_poses.remove(state_offset);
                                    runtime.state_machine_transition_deltas.remove(state_offset);
                                }
                                in_transition = false;
                            }
                            break;
                        }
                    }
                }

                if in_transition {
                    let previous_idx =
                        (read_u16(state, previous_offset) as usize).min(states.len() - 1);
                    let target_idx =
                        (read_u16(state, target_offset) as usize).min(states.len() - 1);
                    let transition_duration = read_f32(state, duration_offset);
                    let elapsed = read_f32(state, elapsed_offset);
                    let next_elapsed = (elapsed + ctx.delta_time).min(transition_duration);
                    let alpha = (next_elapsed / transition_duration).clamp(0.0, 1.0);
                    write_f32(state, elapsed_offset, next_elapsed);

                    let previous_pose_and_delta = runtime
                        .as_deref()
                        .and_then(|runtime| {
                            let pose = runtime
                                .state_machine_transition_poses
                                .get(state_offset)?
                                .clone();
                            let delta = runtime
                                .state_machine_transition_deltas
                                .get(state_offset)
                                .copied()
                                .unwrap_or_default();
                            Some((pose, delta))
                        })
                        .or_else(|| {
                            state_output_slot(nodes, &states[previous_idx]).map(|slot| {
                                (
                                    arena.slot(slot).clone(),
                                    get_slot_root_motion(&slot_root_motion, slot),
                                )
                            })
                        });
                    let target_pose_and_delta =
                        state_output_slot(nodes, &states[target_idx]).map(|slot| {
                            (
                                arena.slot(slot).clone(),
                                get_slot_root_motion(&slot_root_motion, slot),
                            )
                        });
                    let previous_samples = state_output_slot(nodes, &states[previous_idx])
                        .map(|slot| get_slot_sampled_clips(&slot_sampled_clips, slot))
                        .unwrap_or_default();
                    let target_samples = state_output_slot(nodes, &states[target_idx])
                        .map(|slot| get_slot_sampled_clips(&slot_sampled_clips, slot))
                        .unwrap_or_default();

                    match (previous_pose_and_delta, target_pose_and_delta) {
                        (
                            Some((previous_pose, previous_delta)),
                            Some((target_pose, target_delta)),
                        ) => {
                            blend::lerp_blend(
                                &previous_pose,
                                &target_pose,
                                alpha,
                                arena.slot_mut(*out),
                            );
                            set_slot_root_motion(
                                &mut slot_root_motion,
                                *out,
                                blend_root_motion(previous_delta, target_delta, alpha),
                            );
                            let samples = combine_weighted_sampled_clips(
                                &[(previous_samples, 1.0 - alpha), (target_samples, alpha)],
                                false,
                            );
                            set_slot_sampled_clips(&mut slot_sampled_clips, *out, samples);
                        }
                        (None, Some((target_pose, delta))) => {
                            arena
                                .slot_mut(*out)
                                .transforms
                                .clone_from(&target_pose.transforms);
                            set_slot_root_motion(&mut slot_root_motion, *out, delta);
                            set_slot_sampled_clips(&mut slot_sampled_clips, *out, target_samples);
                        }
                        (Some((previous_pose, delta)), None) => {
                            arena
                                .slot_mut(*out)
                                .transforms
                                .clone_from(&previous_pose.transforms);
                            set_slot_root_motion(&mut slot_root_motion, *out, delta);
                            set_slot_sampled_clips(&mut slot_sampled_clips, *out, previous_samples);
                        }
                        (None, None) => {
                            copy_rest_pose(ctx.skeleton, arena, *out);
                            set_slot_root_motion(
                                &mut slot_root_motion,
                                *out,
                                RootMotionDelta::default(),
                            );
                            set_slot_sampled_clips(&mut slot_sampled_clips, *out, Vec::new());
                        }
                    }

                    if next_elapsed >= transition_duration {
                        write_u16(state, current_offset, target_idx as u16);
                        write_u16(state, previous_offset, target_idx as u16);
                        write_u16(state, target_offset, STATE_MACHINE_NO_TARGET);
                        write_u16(
                            state,
                            *state_offset + STATE_MACHINE_ACTIVE_TRANSITION_OFFSET,
                            STATE_MACHINE_NO_TARGET,
                        );
                        write_f32(state, elapsed_offset, 0.0);
                        write_f32(state, duration_offset, 0.0);
                        if let Some(runtime) = runtime.as_deref_mut() {
                            runtime.state_machine_transition_poses.remove(state_offset);
                            runtime.state_machine_transition_deltas.remove(state_offset);
                        }
                        in_transition = false;
                    }
                }

                if !in_transition {
                    let active_idx =
                        (read_u16(state, current_offset) as usize).min(states.len() - 1);
                    if let Some(active_slot) = state_output_slot(nodes, &states[active_idx]) {
                        copy_pose_slot(arena, active_slot, *out);
                        let delta = get_slot_root_motion(&slot_root_motion, active_slot);
                        set_slot_root_motion(&mut slot_root_motion, *out, delta);
                        copy_slot_sampled_clips(&mut slot_sampled_clips, active_slot, *out);
                    } else {
                        copy_rest_pose(ctx.skeleton, arena, *out);
                        set_slot_root_motion(
                            &mut slot_root_motion,
                            *out,
                            RootMotionDelta::default(),
                        );
                        set_slot_sampled_clips(&mut slot_sampled_clips, *out, Vec::new());
                    }
                }
            }

            // -----------------------------------------------------------------
            // MontageSlot
            // -----------------------------------------------------------------
            GraphNode::MontageSlot {
                slot_name,
                source,
                out,
                mask,
            } => {
                copy_pose_slot(arena, *source, *out);
                let source_delta = get_slot_root_motion(&slot_root_motion, *source);
                copy_slot_sampled_clips(&mut slot_sampled_clips, *source, *out);
                let Some(sample) = ctx
                    .active_montages
                    .and_then(|montages| montages.get(slot_name))
                else {
                    set_slot_root_motion(&mut slot_root_motion, *out, source_delta);
                    continue;
                };
                let Some(clip) = resolve_clip_asset(ctx.asset_server, sample.clip_id) else {
                    set_slot_root_motion(&mut slot_root_motion, *out, source_delta);
                    continue;
                };

                let mut montage_pose = PoseBuffer::from_rest_pose(ctx.skeleton);
                clip.sample(
                    clip.wrap_time(sample.cursor),
                    ctx.skeleton,
                    &mut montage_pose,
                );
                let source_pose = arena.slot(*out).clone();
                if let Some(mask) = mask {
                    blend::layer_blend(
                        &source_pose,
                        &montage_pose,
                        mask,
                        sample.weight,
                        arena.slot_mut(*out),
                    );
                } else {
                    blend::lerp_blend(
                        &source_pose,
                        &montage_pose,
                        sample.weight,
                        arena.slot_mut(*out),
                    );
                }
                let montage_delta = if sample.root_motion {
                    clip_root_motion_delta(&clip, sample.previous_cursor, sample.cursor)
                } else {
                    RootMotionDelta::default()
                };
                set_slot_root_motion(
                    &mut slot_root_motion,
                    *out,
                    blend_root_motion(source_delta, montage_delta, sample.weight),
                );
                let source_samples = get_slot_sampled_clips(&slot_sampled_clips, *source);
                let montage_samples = vec![SampledClipRange {
                    clip_id: sample.clip_id,
                    previous_cursor: sample.previous_cursor,
                    cursor: sample.cursor,
                    weight: 1.0,
                }];
                let samples = combine_weighted_sampled_clips(
                    &[(source_samples, 1.0), (montage_samples, sample.weight)],
                    false,
                );
                set_slot_sampled_clips(&mut slot_sampled_clips, *out, samples);
            }

            // -----------------------------------------------------------------
            // Output
            // -----------------------------------------------------------------
            GraphNode::Output { input } => {
                output_slot = Some(*input);
            }

            GraphNode::BlendSpace1D {
                entries,
                param,
                sync,
                out,
            } => {
                if entries.is_empty() {
                    copy_rest_pose(ctx.skeleton, arena, *out);
                    set_slot_root_motion(&mut slot_root_motion, *out, RootMotionDelta::default());
                    set_slot_sampled_clips(&mut slot_sampled_clips, *out, Vec::new());
                    continue;
                }

                let value = params.float(*param);
                let mut sorted: Vec<&BlendEntry1D> = entries.iter().collect();
                sorted.sort_by(|a, b| a.position.total_cmp(&b.position));

                if let Some(sync) = sync {
                    let last = sorted[sorted.len() - 1];
                    let weighted_entries: Vec<(&BlendEntry1D, f32)> =
                        if let Some(entry) = sorted.iter().find(|entry| value == entry.position) {
                            vec![(*entry, 1.0)]
                        } else if sorted.len() == 1 || value <= sorted[0].position {
                            vec![(sorted[0], 1.0)]
                        } else if value >= last.position {
                            vec![(last, 1.0)]
                        } else {
                            let mut lower = sorted[0];
                            let mut upper = last;
                            for pair in sorted.windows(2) {
                                if value >= pair[0].position && value <= pair[1].position {
                                    lower = pair[0];
                                    upper = pair[1];
                                    break;
                                }
                            }
                            let span = upper.position - lower.position;
                            let alpha = if span.abs() <= f32::EPSILON {
                                0.0
                            } else {
                                (value - lower.position) / span
                            };
                            vec![(lower, 1.0 - alpha), (upper, alpha)]
                        };
                    let (weighted_poses, weighted_deltas, ranges) =
                        sample_synced_entries_1d(&weighted_entries, sync, state, ctx);
                    set_slot_sampled_clips(&mut slot_sampled_clips, *out, ranges);
                    if weighted_poses.is_empty() {
                        copy_rest_pose(ctx.skeleton, arena, *out);
                        set_slot_root_motion(
                            &mut slot_root_motion,
                            *out,
                            RootMotionDelta::default(),
                        );
                        set_slot_sampled_clips(&mut slot_sampled_clips, *out, Vec::new());
                    } else {
                        copy_rest_pose(ctx.skeleton, arena, *out);
                        weighted_blend(&weighted_poses, arena.slot_mut(*out));
                        set_slot_root_motion(
                            &mut slot_root_motion,
                            *out,
                            weighted_root_motion(&weighted_deltas),
                        );
                    }
                    continue;
                }

                let sample_entry = |entry: &BlendEntry1D,
                                    state: &mut [u8],
                                    ctx: &EvalContext<'_>|
                 -> (PoseBuffer, ClipSample) {
                    let mut pose = PoseBuffer::from_rest_pose(ctx.skeleton);
                    let sample =
                        sample_clip_pose(entry.clip_id, entry.cursor_offset, state, ctx, &mut pose);
                    (pose, sample)
                };

                if let Some(entry) = sorted.iter().find(|entry| value == entry.position) {
                    let (pose, sample) = sample_entry(entry, state, ctx);
                    set_slot_root_motion(&mut slot_root_motion, *out, sample.delta);
                    set_slot_sampled_clips(
                        &mut slot_sampled_clips,
                        *out,
                        sample.range.into_iter().collect(),
                    );
                    arena.slot_mut(*out).transforms.clone_from(&pose.transforms);
                    continue;
                }

                if sorted.len() == 1 || value <= sorted[0].position {
                    let (pose, sample) = sample_entry(sorted[0], state, ctx);
                    set_slot_root_motion(&mut slot_root_motion, *out, sample.delta);
                    set_slot_sampled_clips(
                        &mut slot_sampled_clips,
                        *out,
                        sample.range.into_iter().collect(),
                    );
                    arena.slot_mut(*out).transforms.clone_from(&pose.transforms);
                    continue;
                }

                let last = sorted[sorted.len() - 1];
                if value >= last.position {
                    let (pose, sample) = sample_entry(last, state, ctx);
                    set_slot_root_motion(&mut slot_root_motion, *out, sample.delta);
                    set_slot_sampled_clips(
                        &mut slot_sampled_clips,
                        *out,
                        sample.range.into_iter().collect(),
                    );
                    arena.slot_mut(*out).transforms.clone_from(&pose.transforms);
                    continue;
                }

                let mut lower = sorted[0];
                let mut upper = last;
                for pair in sorted.windows(2) {
                    if value >= pair[0].position && value <= pair[1].position {
                        lower = pair[0];
                        upper = pair[1];
                        break;
                    }
                }

                let (lower_pose, lower_sample) = sample_entry(lower, state, ctx);
                let (upper_pose, upper_sample) = sample_entry(upper, state, ctx);
                let span = upper.position - lower.position;
                let alpha = if span.abs() <= f32::EPSILON {
                    0.0
                } else {
                    (value - lower.position) / span
                };
                set_slot_root_motion(
                    &mut slot_root_motion,
                    *out,
                    blend_root_motion(lower_sample.delta, upper_sample.delta, alpha),
                );
                let samples = combine_weighted_sampled_clips(
                    &[
                        (lower_sample.range.into_iter().collect(), 1.0 - alpha),
                        (upper_sample.range.into_iter().collect(), alpha),
                    ],
                    false,
                );
                set_slot_sampled_clips(&mut slot_sampled_clips, *out, samples);
                blend::lerp_blend(&lower_pose, &upper_pose, alpha, arena.slot_mut(*out));
            }

            GraphNode::BlendSpace2D {
                entries,
                param_x,
                param_y,
                sync,
                out,
            } => {
                if entries.is_empty() {
                    copy_rest_pose(ctx.skeleton, arena, *out);
                    set_slot_root_motion(&mut slot_root_motion, *out, RootMotionDelta::default());
                    set_slot_sampled_clips(&mut slot_sampled_clips, *out, Vec::new());
                    continue;
                }

                let position = glam::Vec2::new(params.float(*param_x), params.float(*param_y));

                if let Some(sync) = sync {
                    let weighted_entries: Vec<(&BlendEntry2D, f32)> = if let Some(entry) =
                        entries.iter().find(|entry| {
                            position == glam::Vec2::new(entry.position[0], entry.position[1])
                        }) {
                        vec![(entry, 1.0)]
                    } else {
                        entries
                            .iter()
                            .map(|entry| {
                                let entry_position =
                                    glam::Vec2::new(entry.position[0], entry.position[1]);
                                (entry, blend_space_2d_weight(position, entry_position))
                            })
                            .collect()
                    };
                    let (weighted_poses, weighted_deltas, ranges) =
                        sample_synced_entries_2d(&weighted_entries, sync, state, ctx);
                    set_slot_sampled_clips(&mut slot_sampled_clips, *out, ranges);
                    if weighted_poses.is_empty() {
                        copy_rest_pose(ctx.skeleton, arena, *out);
                        set_slot_root_motion(
                            &mut slot_root_motion,
                            *out,
                            RootMotionDelta::default(),
                        );
                        set_slot_sampled_clips(&mut slot_sampled_clips, *out, Vec::new());
                    } else {
                        copy_rest_pose(ctx.skeleton, arena, *out);
                        weighted_blend(&weighted_poses, arena.slot_mut(*out));
                        set_slot_root_motion(
                            &mut slot_root_motion,
                            *out,
                            weighted_root_motion(&weighted_deltas),
                        );
                    }
                    continue;
                }

                let mut weighted_poses = Vec::with_capacity(entries.len());

                if let Some(entry) = entries
                    .iter()
                    .find(|entry| position == glam::Vec2::new(entry.position[0], entry.position[1]))
                {
                    let mut pose = PoseBuffer::from_rest_pose(ctx.skeleton);
                    let sample =
                        sample_clip_pose(entry.clip_id, entry.cursor_offset, state, ctx, &mut pose);
                    set_slot_root_motion(&mut slot_root_motion, *out, sample.delta);
                    set_slot_sampled_clips(
                        &mut slot_sampled_clips,
                        *out,
                        sample.range.into_iter().collect(),
                    );
                    arena.slot_mut(*out).transforms.clone_from(&pose.transforms);
                    continue;
                }

                let mut weighted_deltas = Vec::with_capacity(entries.len());
                let mut weighted_ranges = Vec::with_capacity(entries.len());
                for entry in entries {
                    let entry_position = glam::Vec2::new(entry.position[0], entry.position[1]);
                    let weight = blend_space_2d_weight(position, entry_position);
                    let mut pose = PoseBuffer::from_rest_pose(ctx.skeleton);
                    let sample =
                        sample_clip_pose(entry.clip_id, entry.cursor_offset, state, ctx, &mut pose);
                    weighted_ranges.push((sample.range.into_iter().collect(), weight));
                    weighted_poses.push((pose, weight));
                    weighted_deltas.push((sample.delta, weight));
                }

                if weighted_poses.is_empty() {
                    copy_rest_pose(ctx.skeleton, arena, *out);
                    set_slot_root_motion(&mut slot_root_motion, *out, RootMotionDelta::default());
                    set_slot_sampled_clips(&mut slot_sampled_clips, *out, Vec::new());
                } else {
                    copy_rest_pose(ctx.skeleton, arena, *out);
                    weighted_blend(&weighted_poses, arena.slot_mut(*out));
                    set_slot_root_motion(
                        &mut slot_root_motion,
                        *out,
                        weighted_root_motion(&weighted_deltas),
                    );
                    let samples = combine_weighted_sampled_clips(&weighted_ranges, true);
                    set_slot_sampled_clips(&mut slot_sampled_clips, *out, samples);
                }
            }

            GraphNode::Mirror {
                input,
                mirror_map_id,
                out,
            } => {
                let input_pose = arena.slot(*input).clone();
                if let Some(mapping) = resolve_mirror_mapping(ctx.asset_server, *mirror_map_id) {
                    apply_mirror_mapping(&input_pose, &mapping, arena.slot_mut(*out));
                } else {
                    copy_pose_slot(arena, *input, *out);
                }
                let delta = get_slot_root_motion(&slot_root_motion, *input);
                set_slot_root_motion(&mut slot_root_motion, *out, delta);
                copy_slot_sampled_clips(&mut slot_sampled_clips, *input, *out);
            }

            GraphNode::LayerBlend {
                base,
                overlay,
                mask,
                alpha_param,
                out,
            } => {
                let alpha = params.float(*alpha_param);
                let pose_base = arena.slot(*base).clone();
                let pose_overlay = arena.slot(*overlay).clone();
                if let Some(mask) = mask {
                    blend::layer_blend(
                        &pose_base,
                        &pose_overlay,
                        mask,
                        alpha,
                        arena.slot_mut(*out),
                    );
                } else {
                    blend::lerp_blend(&pose_base, &pose_overlay, alpha, arena.slot_mut(*out));
                }
                let base_delta = get_slot_root_motion(&slot_root_motion, *base);
                let overlay_delta = get_slot_root_motion(&slot_root_motion, *overlay);
                set_slot_root_motion(
                    &mut slot_root_motion,
                    *out,
                    blend_root_motion(base_delta, overlay_delta, alpha),
                );
                let samples = blend_slot_sampled_clips(&slot_sampled_clips, *base, *overlay, alpha);
                set_slot_sampled_clips(&mut slot_sampled_clips, *out, samples);
            }

            GraphNode::IKTwoBone { input, config, out } => {
                copy_pose_slot(arena, *input, *out);
                ik::solve_two_bone_ik(
                    ctx.skeleton,
                    arena.slot_mut(*out),
                    config.root_bone,
                    config.mid_bone,
                    config.tip_bone,
                    params.vec3(config.target_param),
                    params.vec3(config.pole_param),
                    params.float(config.blend_weight),
                );
                let delta = get_slot_root_motion(&slot_root_motion, *input);
                set_slot_root_motion(&mut slot_root_motion, *out, delta);
                copy_slot_sampled_clips(&mut slot_sampled_clips, *input, *out);
            }

            GraphNode::IKChain { input, config, out } => {
                copy_pose_slot(arena, *input, *out);
                let target = params.vec3(config.target_param);
                let weight = params.float(config.blend_weight);
                match config.solver {
                    ChainIKSolver::CCD => ik::solve_ccd_ik(
                        ctx.skeleton,
                        arena.slot_mut(*out),
                        &config.bone_chain,
                        target,
                        config.max_iterations,
                        config.convergence_threshold,
                        weight,
                    ),
                    ChainIKSolver::FABRIK => ik::solve_fabrik(
                        ctx.skeleton,
                        arena.slot_mut(*out),
                        &config.bone_chain,
                        target,
                        config.max_iterations,
                        config.convergence_threshold,
                        weight,
                    ),
                }
                let delta = get_slot_root_motion(&slot_root_motion, *input);
                set_slot_root_motion(&mut slot_root_motion, *out, delta);
                copy_slot_sampled_clips(&mut slot_sampled_clips, *input, *out);
            }

            GraphNode::LookAt { input, config, out } => {
                copy_pose_slot(arena, *input, *out);
                let target = params.vec3(config.target_param);
                apply_look_at(
                    ctx.skeleton,
                    arena.slot_mut(*out),
                    config,
                    target,
                    ctx.delta_time,
                );
                let delta = get_slot_root_motion(&slot_root_motion, *input);
                set_slot_root_motion(&mut slot_root_motion, *out, delta);
                copy_slot_sampled_clips(&mut slot_sampled_clips, *input, *out);
            }

            GraphNode::FootPlacement {
                input, config, out, ..
            } => {
                copy_pose_slot(arena, *input, *out);
                apply_foot_placement(ctx.skeleton, arena.slot_mut(*out), config, ctx);
                let delta = get_slot_root_motion(&slot_root_motion, *input);
                set_slot_root_motion(&mut slot_root_motion, *out, delta);
                copy_slot_sampled_clips(&mut slot_sampled_clips, *input, *out);
            }

            GraphNode::FullBodyIK { input, config, out } => {
                copy_pose_slot(arena, *input, *out);
                fbik::solve_full_body_ik(ctx.skeleton, arena.slot_mut(*out), config, params);
                let delta = get_slot_root_motion(&slot_root_motion, *input);
                set_slot_root_motion(&mut slot_root_motion, *out, delta);
                copy_slot_sampled_clips(&mut slot_sampled_clips, *input, *out);
            }

            GraphNode::MotionMatch {
                db_id,
                config,
                state_offset,
                out,
            } => {
                copy_rest_pose(ctx.skeleton, arena, *out);
                let Some(database) = resolve_motion_database(ctx.asset_server, *db_id) else {
                    set_slot_root_motion(&mut slot_root_motion, *out, RootMotionDelta::default());
                    set_slot_sampled_clips(&mut slot_sampled_clips, *out, Vec::new());
                    continue;
                };
                let reference_pose = runtime
                    .as_deref()
                    .and_then(|runtime| runtime.previous_output_pose.as_ref())
                    .cloned()
                    .unwrap_or_else(|| PoseBuffer::from_rest_pose(ctx.skeleton));
                let previous_reference = runtime
                    .as_deref()
                    .and_then(|runtime| runtime.previous_previous_output_pose.as_ref());
                let pose_query = extract_runtime_pose_feature(
                    ctx.skeleton,
                    &reference_pose,
                    previous_reference,
                    ctx.delta_time,
                );
                let previous_global = runtime
                    .as_deref()
                    .and_then(|runtime| runtime.previous_entity_global);
                let trajectory_query = extract_runtime_trajectory_feature(
                    ctx.entity_global,
                    previous_global,
                    ctx.delta_time,
                );

                let clip_offset = *state_offset + MOTION_MATCH_CLIP_OFFSET;
                let cursor_offset = *state_offset + MOTION_MATCH_CURSOR_OFFSET;
                let query_counter_offset = *state_offset + MOTION_MATCH_QUERY_COUNTER_OFFSET;
                let mut selected_clip_index = read_u16(state, clip_offset);
                let mut cursor = read_f32(state, cursor_offset);
                let mut frames_until_query = read_u16(state, query_counter_offset);
                let selected_out_of_range = selected_clip_index as usize >= database.clip_ids.len();
                if selected_out_of_range && config.async_queries && !database.clip_ids.is_empty() {
                    selected_clip_index = 0;
                    cursor = 0.0;
                }
                let selected_out_of_range = selected_clip_index as usize >= database.clip_ids.len();
                let uninitialized = frames_until_query == 0
                    && selected_clip_index == 0
                    && cursor.abs() <= f32::EPSILON;
                let mut switched_pose = false;
                let effective_query_rate = ctx
                    .motion_match_lod_config
                    .and_then(|lod| effective_query_rate(lod, ctx.motion_match_lod_level));
                let query_rate = effective_query_rate.unwrap_or_else(|| config.query_rate.max(1));
                let query_enabled =
                    ctx.motion_match_lod_config.is_none() || effective_query_rate.is_some();

                if query_enabled && (frames_until_query == 0 || selected_out_of_range) {
                    let previous_clip_index = selected_clip_index;
                    let previous_cursor = cursor;
                    let result = if config.async_queries {
                        if let Some(async_queries) = ctx.motion_match_async_queries {
                            let key = MotionMatchQueryKey {
                                entity: ctx.entity,
                                database_id: *db_id,
                                state_offset: *state_offset,
                            };
                            let completed = async_queries.poll_completed(key);
                            if completed.is_none() {
                                async_queries.request(
                                    key,
                                    database.clone(),
                                    pose_query.clone(),
                                    trajectory_query.clone(),
                                    0,
                                    config.clone(),
                                );
                            }
                            completed
                        } else {
                            query_database(&database, &pose_query, &trajectory_query, 0, config)
                        }
                    } else {
                        query_database(&database, &pose_query, &trajectory_query, 0, config)
                    };

                    if let Some(result) = result {
                        let should_accept = if selected_out_of_range || uninitialized {
                            true
                        } else if let Some(current_frame) =
                            nearest_motion_frame(&database, selected_clip_index, cursor)
                        {
                            motion_frame_cost(
                                &database,
                                current_frame,
                                &pose_query,
                                &trajectory_query,
                                config,
                            )
                            .map(|current_cost| {
                                current_cost - result.cost >= config.change_threshold
                            })
                            .unwrap_or(true)
                        } else {
                            true
                        };

                        if should_accept {
                            selected_clip_index = result.clip_index;
                            cursor = result.time;
                            switched_pose = selected_out_of_range
                                || (!uninitialized
                                    && (previous_clip_index != selected_clip_index
                                        || (previous_cursor - cursor).abs() > 1e-3));
                        }
                        frames_until_query = query_rate.max(1).saturating_sub(1) as u16;
                    } else {
                        frames_until_query = 0;
                    }
                } else if frames_until_query > 0 {
                    frames_until_query -= 1;
                }

                let Some(clip_id) = database.clip_ids.get(selected_clip_index as usize).copied()
                else {
                    set_slot_root_motion(&mut slot_root_motion, *out, RootMotionDelta::default());
                    set_slot_sampled_clips(&mut slot_sampled_clips, *out, Vec::new());
                    continue;
                };
                let Some(clip) = resolve_clip_asset(ctx.asset_server, clip_id) else {
                    set_slot_root_motion(&mut slot_root_motion, *out, RootMotionDelta::default());
                    set_slot_sampled_clips(&mut slot_sampled_clips, *out, Vec::new());
                    continue;
                };
                let next_cursor = cursor + ctx.delta_time;
                let sample_time = clip.wrap_time(next_cursor);
                clip.sample(sample_time, ctx.skeleton, arena.slot_mut(*out));
                if let Some(runtime) = runtime.as_deref_mut() {
                    if switched_pose
                        || runtime
                            .motion_match_inertializers
                            .contains_key(state_offset)
                    {
                        let entry = runtime
                            .motion_match_inertializers
                            .entry(*state_offset)
                            .or_insert_with(|| {
                                InertializeRuntimeState::new(ctx.skeleton.bone_count)
                            });
                        entry.ensure_bone_count(ctx.skeleton.bone_count);
                        if switched_pose && config.inertialize_duration > 0.0 {
                            entry.inertialization.onset(
                                &reference_pose,
                                arena.slot(*out),
                                config.inertialize_duration,
                                ctx.delta_time,
                            );
                            entry.previous_target = Some(arena.slot(*out).clone());
                        }
                        entry.inertialization.apply(arena.slot_mut(*out));
                        entry.inertialization.tick(ctx.delta_time);
                        if !entry.inertialization.is_active() && !switched_pose {
                            runtime.motion_match_inertializers.remove(state_offset);
                        }
                    }
                }
                write_u16(state, clip_offset, selected_clip_index);
                write_f32(state, cursor_offset, next_cursor);
                write_u16(state, query_counter_offset, frames_until_query);
                set_slot_root_motion(
                    &mut slot_root_motion,
                    *out,
                    clip_root_motion_delta(&clip, cursor, next_cursor),
                );
                set_slot_sampled_clips(
                    &mut slot_sampled_clips,
                    *out,
                    vec![SampledClipRange {
                        clip_id,
                        previous_cursor: cursor,
                        cursor: next_cursor,
                        weight: 1.0,
                    }],
                );
            }
        }
    }

    EvalResult {
        output_slot,
        root_motion: output_slot
            .map(|slot| get_slot_root_motion(&slot_root_motion, slot))
            .unwrap_or_default(),
        sampled_clips: output_slot
            .map(|slot| get_slot_sampled_clips(&slot_sampled_clips, slot))
            .unwrap_or_default(),
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::parameter::ParameterLayout;
    use crate::pose::PoseArena;
    use crate::skeleton::{BoneTransform, Skeleton};
    use glam::{Mat4, Quat, Vec3};

    fn make_skeleton(bone_count: u16) -> Skeleton {
        Skeleton::new(
            (0..bone_count).map(|i| format!("bone_{i}")).collect(),
            (0..bone_count as i16)
                .map(|i| if i == 0 { -1 } else { 0 })
                .collect(),
            vec![BoneTransform::IDENTITY; bone_count as usize],
            vec![Mat4::IDENTITY; bone_count as usize],
        )
    }

    fn make_ctx(skeleton: &Skeleton) -> EvalContext<'_> {
        EvalContext {
            delta_time: 1.0 / 60.0,
            skeleton,
            asset_server: None,
            physics_world: None,
            entity_global: None,
            active_montages: None,
            motion_match_lod_config: None,
            motion_match_lod_level: 0,
            motion_match_async_queries: None,
            entity: Entity::new(0, 1),
        }
    }

    // -----------------------------------------------------------------------
    // GraphInstance
    // -----------------------------------------------------------------------

    #[test]
    fn test_graph_instance_creation() {
        let inst = GraphInstance::new(AssetId::default(), 64);
        assert_eq!(inst.state.len(), 64);
        assert!(inst.state.iter().all(|&b| b == 0));

        let inst_zero = GraphInstance::new(AssetId::default(), 0);
        assert!(inst_zero.state.is_empty());
    }

    // -----------------------------------------------------------------------
    // State blob accessors
    // -----------------------------------------------------------------------

    #[test]
    fn test_state_blob_f32_roundtrip() {
        let mut blob = vec![0u8; 8];
        write_f32(&mut blob, 0, 3.125);
        write_f32(&mut blob, 4, -1.5);
        assert!((read_f32(&blob, 0) - 3.125).abs() < 1e-6);
        assert!((read_f32(&blob, 4) - (-1.5)).abs() < 1e-6);
    }

    #[test]
    fn test_state_blob_u16_roundtrip() {
        let mut blob = vec![0u8; 4];
        write_u16(&mut blob, 0, 42);
        write_u16(&mut blob, 2, 65535);
        assert_eq!(read_u16(&blob, 0), 42);
        assert_eq!(read_u16(&blob, 2), 65535);
    }

    // -----------------------------------------------------------------------
    // TransitionCondition
    // -----------------------------------------------------------------------

    fn make_params_with_layout() -> (ParameterLayout, AnimationParameters) {
        let mut layout = ParameterLayout::default();
        layout.float_names.insert("speed".into(), 0);
        layout.float_names.insert("blend".into(), 1);
        layout.bool_names.insert("grounded".into(), 0);
        layout.bool_names.insert("crouching".into(), 1);
        layout.int_names.insert("combo".into(), 0);
        layout.trigger_names.insert("jump".into(), 0);
        let params = AnimationParameters::new(&layout);
        (layout, params)
    }

    #[test]
    fn test_condition_bool_param() {
        let (layout, mut params) = make_params_with_layout();

        let cond_true = TransitionCondition::BoolParam {
            index: 0,
            expected: true,
        };
        let cond_false = TransitionCondition::BoolParam {
            index: 0,
            expected: false,
        };

        // grounded defaults to false
        assert!(!cond_true.evaluate(&params, false));
        assert!(cond_false.evaluate(&params, false));

        params.set_bool(&layout, "grounded", true);
        assert!(cond_true.evaluate(&params, false));
        assert!(!cond_false.evaluate(&params, false));
    }

    #[test]
    fn test_condition_float_compare() {
        let (layout, mut params) = make_params_with_layout();
        params.set_float(&layout, "speed", 5.0);

        let gt = TransitionCondition::FloatCompare {
            index: 0,
            op: CompareOp::Greater,
            threshold: 3.0,
        };
        assert!(gt.evaluate(&params, false));

        let lt = TransitionCondition::FloatCompare {
            index: 0,
            op: CompareOp::Less,
            threshold: 3.0,
        };
        assert!(!lt.evaluate(&params, false));

        let ge = TransitionCondition::FloatCompare {
            index: 0,
            op: CompareOp::GreaterEqual,
            threshold: 5.0,
        };
        assert!(ge.evaluate(&params, false));

        let le = TransitionCondition::FloatCompare {
            index: 0,
            op: CompareOp::LessEqual,
            threshold: 5.0,
        };
        assert!(le.evaluate(&params, false));

        let eq = TransitionCondition::FloatCompare {
            index: 0,
            op: CompareOp::Equal,
            threshold: 5.0,
        };
        assert!(eq.evaluate(&params, false));

        let ne = TransitionCondition::FloatCompare {
            index: 0,
            op: CompareOp::NotEqual,
            threshold: 3.0,
        };
        assert!(ne.evaluate(&params, false));
    }

    #[test]
    fn test_condition_trigger() {
        let (layout, mut params) = make_params_with_layout();

        let cond = TransitionCondition::Trigger { index: 0 };
        assert!(!cond.evaluate(&params, false));

        params.set_trigger(&layout, "jump");
        assert!(cond.evaluate(&params, false));

        params.reset_triggers();
        assert!(!cond.evaluate(&params, false));
    }

    #[test]
    fn test_condition_and_or_not() {
        let (layout, mut params) = make_params_with_layout();
        params.set_bool(&layout, "grounded", true);
        params.set_float(&layout, "speed", 5.0);

        // And: grounded == true AND speed > 3.0 -> true
        let cond_and = TransitionCondition::And(vec![
            TransitionCondition::BoolParam {
                index: 0,
                expected: true,
            },
            TransitionCondition::FloatCompare {
                index: 0,
                op: CompareOp::Greater,
                threshold: 3.0,
            },
        ]);
        assert!(cond_and.evaluate(&params, false));

        // And fails when one subcondition is false.
        let cond_and_fail = TransitionCondition::And(vec![
            TransitionCondition::BoolParam {
                index: 0,
                expected: false,
            },
            TransitionCondition::FloatCompare {
                index: 0,
                op: CompareOp::Greater,
                threshold: 3.0,
            },
        ]);
        assert!(!cond_and_fail.evaluate(&params, false));

        // Or: grounded == false OR speed > 3.0 -> true (second is true)
        let cond_or = TransitionCondition::Or(vec![
            TransitionCondition::BoolParam {
                index: 0,
                expected: false,
            },
            TransitionCondition::FloatCompare {
                index: 0,
                op: CompareOp::Greater,
                threshold: 3.0,
            },
        ]);
        assert!(cond_or.evaluate(&params, false));

        // Or: both false
        let cond_or_fail = TransitionCondition::Or(vec![
            TransitionCondition::BoolParam {
                index: 0,
                expected: false,
            },
            TransitionCondition::FloatCompare {
                index: 0,
                op: CompareOp::Less,
                threshold: 3.0,
            },
        ]);
        assert!(!cond_or_fail.evaluate(&params, false));

        // Not: negate a true condition -> false
        let cond_not = TransitionCondition::Not(Box::new(TransitionCondition::BoolParam {
            index: 0,
            expected: true,
        }));
        assert!(!cond_not.evaluate(&params, false));

        // Not: negate a false condition -> true
        let cond_not2 = TransitionCondition::Not(Box::new(TransitionCondition::BoolParam {
            index: 0,
            expected: false,
        }));
        assert!(cond_not2.evaluate(&params, false));
    }

    #[test]
    fn test_condition_clip_ended() {
        let (_layout, params) = make_params_with_layout();

        let cond = TransitionCondition::ClipEnded;
        assert!(!cond.evaluate(&params, false));
        assert!(cond.evaluate(&params, true));
    }

    // -----------------------------------------------------------------------
    // evaluate()
    // -----------------------------------------------------------------------

    #[test]
    fn test_evaluate_simple_blend() {
        let skel = make_skeleton(2);
        let ctx = make_ctx(&skel);

        let mut layout = ParameterLayout::default();
        layout.float_names.insert("alpha".into(), 0);
        let mut params = AnimationParameters::new(&layout);
        params.set_float(&layout, "alpha", 0.5);

        // Set up arena with 3 slots (a=0, b=1, out=2).
        let mut arena = PoseArena::new(3, 2);

        // Fill slot 0 with known pose A.
        arena.slot_mut(0).transforms[0] = BoneTransform {
            translation: Vec3::new(0.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        };
        arena.slot_mut(0).transforms[1] = BoneTransform {
            translation: Vec3::new(2.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        };

        // Fill slot 1 with known pose B.
        arena.slot_mut(1).transforms[0] = BoneTransform {
            translation: Vec3::new(10.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        };
        arena.slot_mut(1).transforms[1] = BoneTransform {
            translation: Vec3::new(8.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        };

        let nodes = vec![
            GraphNode::Blend {
                a: 0,
                b: 1,
                alpha_param: 0,
                out: 2,
            },
            GraphNode::Output { input: 2 },
        ];

        let mut state = Vec::new();
        let result = evaluate(&nodes, &mut state, &params, &mut arena, &ctx);

        assert_eq!(result, Some(2));

        // Bone 0: lerp(0, 10, 0.5) = 5
        let out = arena.slot(2);
        assert!((out.transforms[0].translation.x - 5.0).abs() < 1e-5);
        // Bone 1: lerp(2, 8, 0.5) = 5
        assert!((out.transforms[1].translation.x - 5.0).abs() < 1e-5);
    }

    #[test]
    fn test_evaluate_select() {
        let skel = make_skeleton(1);
        let ctx = make_ctx(&skel);

        let mut layout = ParameterLayout::default();
        layout.int_names.insert("branch".into(), 0);
        let mut params = AnimationParameters::new(&layout);

        // Arena: slots 0, 1, 2 are branches; slot 3 is output.
        let mut arena = PoseArena::new(4, 1);
        arena.slot_mut(0).transforms[0].translation = Vec3::new(10.0, 0.0, 0.0);
        arena.slot_mut(1).transforms[0].translation = Vec3::new(20.0, 0.0, 0.0);
        arena.slot_mut(2).transforms[0].translation = Vec3::new(30.0, 0.0, 0.0);

        let nodes = vec![
            GraphNode::Select {
                condition_param: 0,
                branches: vec![0, 1, 2],
                out: 3,
            },
            GraphNode::Output { input: 3 },
        ];

        let mut state = Vec::new();

        // Select branch 0 (int param defaults to 0).
        let result = evaluate(&nodes, &mut state, &params, &mut arena, &ctx);
        assert_eq!(result, Some(3));
        assert!((arena.slot(3).transforms[0].translation.x - 10.0).abs() < 1e-5);

        // Select branch 1.
        params.set_int(&layout, "branch", 1);
        evaluate(&nodes, &mut state, &params, &mut arena, &ctx);
        assert!((arena.slot(3).transforms[0].translation.x - 20.0).abs() < 1e-5);

        // Select branch 2.
        params.set_int(&layout, "branch", 2);
        evaluate(&nodes, &mut state, &params, &mut arena, &ctx);
        assert!((arena.slot(3).transforms[0].translation.x - 30.0).abs() < 1e-5);

        // Out-of-range clamps to last branch.
        params.set_int(&layout, "branch", 99);
        evaluate(&nodes, &mut state, &params, &mut arena, &ctx);
        assert!((arena.slot(3).transforms[0].translation.x - 30.0).abs() < 1e-5);

        // Negative clamps to first branch.
        params.set_int(&layout, "branch", -5);
        evaluate(&nodes, &mut state, &params, &mut arena, &ctx);
        assert!((arena.slot(3).transforms[0].translation.x - 10.0).abs() < 1e-5);
    }

    #[test]
    fn test_evaluate_no_output_returns_none() {
        let skel = make_skeleton(1);
        let ctx = make_ctx(&skel);
        let layout = ParameterLayout::default();
        let params = AnimationParameters::new(&layout);
        let mut arena = PoseArena::new(1, 1);
        let mut state = Vec::new();

        // Empty graph.
        let result = evaluate(&[], &mut state, &params, &mut arena, &ctx);
        assert_eq!(result, None);
    }

    #[test]
    fn test_evaluate_state_machine_transition() {
        let skel = make_skeleton(1);
        let ctx = make_ctx(&skel);

        let mut layout = ParameterLayout::default();
        layout.bool_names.insert("run".into(), 0);
        let mut params = AnimationParameters::new(&layout);

        let mut arena = PoseArena::new(2, 1);

        // State machine: states Idle(0) and Run(1).
        // Transition from Idle to Run when "run" is true.
        let nodes = vec![
            GraphNode::StateMachine {
                states: vec![
                    State {
                        name: "Idle".into(),
                        sub_graph_range: 0..0,
                        tags: Vec::new(),
                    },
                    State {
                        name: "Run".into(),
                        sub_graph_range: 0..0,
                        tags: Vec::new(),
                    },
                ],
                transitions: vec![Transition {
                    source: TransitionSource::State(0),
                    target: 1,
                    condition: TransitionCondition::BoolParam {
                        index: 0,
                        expected: true,
                    },
                    duration: 0.2,
                    priority: 0,
                    interruptible: false,
                }],
                state_offset: 0,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ];

        let mut state = vec![0u8; STATE_MACHINE_STATE_BYTES as usize];

        // Initially in state 0 (Idle).
        evaluate(&nodes, &mut state, &params, &mut arena, &ctx);
        assert_eq!(read_u16(&state, 0), 0);

        // Set "run" to true -> should begin transitioning to state 1.
        params.set_bool(&layout, "run", true);
        evaluate(&nodes, &mut state, &params, &mut arena, &ctx);
        assert_eq!(read_u16(&state, STATE_MACHINE_TARGET_OFFSET), 1);

        // Completes after enough update time.
        for _ in 0..16 {
            evaluate(&nodes, &mut state, &params, &mut arena, &ctx);
        }
        assert_eq!(read_u16(&state, 0), 1);
    }

    #[test]
    fn test_evaluate_state_machine_interruptible_transition_accepts_higher_priority() {
        let skel = make_skeleton(1);
        let ctx = make_ctx(&skel);

        let mut layout = ParameterLayout::default();
        layout.bool_names.insert("run".into(), 0);
        layout.bool_names.insert("jump".into(), 1);
        let mut params = AnimationParameters::new(&layout);
        let mut arena = PoseArena::new(3, 1);

        let nodes = vec![
            GraphNode::StateMachine {
                states: vec![
                    State {
                        name: "Idle".into(),
                        sub_graph_range: 0..0,
                        tags: Vec::new(),
                    },
                    State {
                        name: "Run".into(),
                        sub_graph_range: 0..0,
                        tags: Vec::new(),
                    },
                    State {
                        name: "Jump".into(),
                        sub_graph_range: 0..0,
                        tags: Vec::new(),
                    },
                ],
                transitions: vec![
                    Transition {
                        source: TransitionSource::State(0),
                        target: 1,
                        condition: TransitionCondition::BoolParam {
                            index: 0,
                            expected: true,
                        },
                        duration: 1.0,
                        priority: 0,
                        interruptible: true,
                    },
                    Transition {
                        source: TransitionSource::Any,
                        target: 2,
                        condition: TransitionCondition::BoolParam {
                            index: 1,
                            expected: true,
                        },
                        duration: 0.25,
                        priority: 10,
                        interruptible: true,
                    },
                ],
                state_offset: 0,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ];

        let mut state = vec![0u8; STATE_MACHINE_STATE_BYTES as usize];
        params.set_bool(&layout, "run", true);
        evaluate(&nodes, &mut state, &params, &mut arena, &ctx);
        assert_eq!(read_u16(&state, STATE_MACHINE_TARGET_OFFSET), 1);

        params.set_bool(&layout, "jump", true);
        evaluate(&nodes, &mut state, &params, &mut arena, &ctx);
        assert_eq!(read_u16(&state, STATE_MACHINE_TARGET_OFFSET), 2);
        assert_eq!(read_u16(&state, STATE_MACHINE_ACTIVE_TRANSITION_OFFSET), 1);
    }

    #[test]
    fn test_evaluate_sample_clip_advances_cursor() {
        let skel = make_skeleton(1);
        let ctx = make_ctx(&skel);
        let layout = ParameterLayout::default();
        let params = AnimationParameters::new(&layout);
        let mut arena = PoseArena::new(1, 1);

        let nodes = vec![
            GraphNode::SampleClip {
                clip_id: AssetId::default(),
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ];

        let mut state = vec![0u8; 4];
        evaluate(&nodes, &mut state, &params, &mut arena, &ctx);

        // Cursor should have advanced by delta_time * speed (1.0).
        let cursor = read_f32(&state, 0);
        assert!((cursor - ctx.delta_time).abs() < 1e-6);

        // Evaluate again — cursor accumulates.
        evaluate(&nodes, &mut state, &params, &mut arena, &ctx);
        let cursor = read_f32(&state, 0);
        assert!((cursor - 2.0 * ctx.delta_time).abs() < 1e-6);
    }

    #[test]
    fn test_evaluate_sample_clip_rest_pose_fallback_is_explicit() {
        let mut skel = make_skeleton(2);
        skel.rest_pose[0].translation = Vec3::new(1.0, 2.0, 3.0);
        skel.rest_pose[1].translation = Vec3::new(4.0, 5.0, 6.0);
        let ctx = make_ctx(&skel);
        let layout = ParameterLayout::default();
        let params = AnimationParameters::new(&layout);
        let mut arena = PoseArena::new(1, 2);

        let nodes = vec![
            GraphNode::SampleClip {
                clip_id: AssetId::default(),
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ];

        let mut state = vec![0u8; 4];
        let output = evaluate(&nodes, &mut state, &params, &mut arena, &ctx);

        assert_eq!(output, Some(0));
        assert_eq!(arena.slot(0).transforms, skel.rest_pose);
    }
}
