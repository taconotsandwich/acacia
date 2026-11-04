use super::*;
pub(super) use crate::clip_source::ClipSampler;

pub(super) struct ClipSample {
    pub(super) delta: RootMotionDelta,
    pub(super) range: Option<SampledClipRange>,
}

pub(super) fn copy_pose_slot(arena: &mut PoseArena, input: u8, out: u8) {
    if input == out {
        return;
    }
    let (src, dst) = arena.slot_pair_mut(input, out);
    let len = dst.transforms.len().min(src.transforms.len());
    dst.transforms[..len].copy_from_slice(&src.transforms[..len]);
}

pub(super) fn copy_rest_pose(skeleton: &Skeleton, arena: &mut PoseArena, out: u8) {
    copy_rest_pose_to_buffer(skeleton, arena.slot_mut(out));
}

pub(super) fn copy_rest_pose_to_buffer(skeleton: &Skeleton, pose: &mut PoseBuffer) {
    let rest = &skeleton.rest_pose;
    let len = pose.transforms.len().min(rest.len());
    pose.transforms[..len].copy_from_slice(&rest[..len]);
}

pub(super) fn resolve_clip_asset(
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

pub(super) fn resolve_motion_database(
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

pub(super) fn resolve_mirror_mapping(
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

pub(super) fn graph_node_output_slot(node: &GraphNode) -> Option<u8> {
    match node {
        GraphNode::SampleClip { out, .. }
        | GraphNode::RestPose { out }
        | GraphNode::Blend { out, .. }
        | GraphNode::BlendSpace1D { out, .. }
        | GraphNode::BlendSpace2D { out, .. }
        | GraphNode::AdditiveBlend { out, .. }
        | GraphNode::LayerBlend { out, .. }
        | GraphNode::PlaybackChannel { out, .. }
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

pub(super) fn state_output_slot(nodes: &[GraphNode], state: &State) -> Option<u8> {
    let pose = nodes.get(usize::from(state.pose?))?;
    graph_node_output_slot(pose)
}

pub(super) fn state_clip_ended(
    nodes: &[GraphNode],
    state_blob: &[u8],
    ctx: &EvalContext<'_>,
    state: &State,
) -> bool {
    let Some(GraphNode::SampleClip {
        clip,
        cursor_offset,
        speed_param: _,
        out: _,
    }) = state.pose.and_then(|pose| nodes.get(usize::from(pose)))
    else {
        return false;
    };
    if *cursor_offset as usize + 4 > state_blob.len() {
        return false;
    }
    let Some(clip) = resolve_clip_asset(ctx.asset_server, clip.clip_id) else {
        return false;
    };
    clip.loop_mode == crate::clip::LoopMode::Once
        && clip.duration > 0.0
        && read_f32(state_blob, *cursor_offset) >= clip.duration
}

/// Seconds until `state`'s own clip ends at its current speed, for a state that
/// plays one clip once, forwards.
pub(super) fn state_clip_remaining(
    nodes: &[GraphNode],
    state_blob: &[u8],
    params: &AnimationParameters,
    ctx: &EvalContext<'_>,
    state: &State,
) -> Option<f32> {
    let GraphNode::SampleClip {
        clip,
        cursor_offset,
        speed_param,
        out: _,
    } = nodes.get(usize::from(state.pose?))?
    else {
        return None;
    };
    if *cursor_offset as usize + 4 > state_blob.len() {
        return None;
    }
    let clip = resolve_clip_asset(ctx.asset_server, clip.clip_id)?;
    let speed = speed_param.map_or(1.0, |index| params.float(index));
    (clip.loop_mode == crate::clip::LoopMode::Once && clip.duration > 0.0 && speed > 0.0)
        .then(|| (clip.duration - read_f32(state_blob, *cursor_offset)) / speed)
}

/// The nodes `state` owns, when they follow its channel's node at `first`.
pub(super) fn state_nodes(
    nodes: &[GraphNode],
    state: &State,
    first: usize,
) -> Option<std::ops::Range<usize>> {
    let range = usize::from(state.nodes.start)..usize::from(state.nodes.end);
    (first <= range.start && range.start < range.end && range.end <= nodes.len()).then_some(range)
}

/// Where the nodes a channel's states own end; they start at `first`.
pub(super) fn states_end(nodes: &[GraphNode], states: &[State], first: usize) -> usize {
    states
        .iter()
        .filter_map(|state| state_nodes(nodes, state, first))
        .map(|range| range.end)
        .max()
        .unwrap_or(first)
}

/// Zeroes the blob bytes `node` keeps, which is its spawn state.
pub(super) fn reset_node_state(
    node: &GraphNode,
    state: &mut [u8],
    sampling: &crate::clip_source::ClipSamplingContext,
) {
    let mut zero = |offset: u32, size: usize| {
        if let Some(bytes) = state
            .get_mut(offset as usize..)
            .and_then(|rest| rest.get_mut(..size))
        {
            bytes.fill(0);
        }
    };
    match node {
        GraphNode::SampleClip { cursor_offset, .. } => {
            zero(*cursor_offset, 4);
            sampling.reset_cursor(*cursor_offset);
        }
        GraphNode::BlendSpace1D { entries, .. } => {
            for entry in entries {
                zero(entry.cursor_offset, 4);
                sampling.reset_cursor(entry.cursor_offset);
            }
        }
        GraphNode::BlendSpace2D { entries, .. } => {
            for entry in entries {
                zero(entry.cursor_offset, 4);
                sampling.reset_cursor(entry.cursor_offset);
            }
        }
        GraphNode::PlaybackChannel { state_offset, .. } => {
            zero(*state_offset, PLAYBACK_CHANNEL_STATE_BYTES as usize)
        }
        GraphNode::MotionMatch { state_offset, .. } => {
            zero(*state_offset, MOTION_MATCH_STATE_BYTES as usize);
            sampling.reset_cursor(*state_offset + MOTION_MATCH_CURSOR_OFFSET);
        }
        GraphNode::Inertialize { state_offset, .. } => {
            zero(*state_offset, INERTIALIZE_STATE_BYTES as usize)
        }
        GraphNode::LookAt {
            state_offset,
            config,
            ..
        } => zero(
            *state_offset,
            config.bone_chain.len() * LOOK_AT_BONE_STATE_BYTES as usize,
        ),
        GraphNode::FootPlacement { state_offset, .. } => {
            zero(*state_offset, FOOT_PLACEMENT_STATE_BYTES as usize)
        }
        _ => {}
    }
}

/// A pose and the root motion it moved by.
pub(super) type Side<'a> = (&'a PoseBuffer, RootMotionDelta);

/// Writes the pose a transition shows into `out`: `previous` fading out as
/// `alpha` goes from 0 to 1 and `target` fading in. Returns the blended root
/// motion and the weight `target` got; a missing side leaves the other whole.
/// With neither side, returns `None` and leaves `out` as it is.
pub(super) fn blend_sides(
    previous: Option<Side<'_>>,
    target: Option<Side<'_>>,
    alpha: f32,
    out: &mut PoseBuffer,
) -> Option<(RootMotionDelta, f32)> {
    match (previous, target) {
        (Some((previous, from)), Some((target, to))) => {
            blend::lerp_blend(previous, target, alpha, out);
            Some((blend_root_motion(from, to, alpha), alpha))
        }
        (Some((pose, delta)), None) => {
            out.transforms.clone_from(&pose.transforms);
            Some((delta, 0.0))
        }
        (None, Some((pose, delta))) => {
            out.transforms.clone_from(&pose.transforms);
            Some((delta, 1.0))
        }
        (None, None) => None,
    }
}

pub(super) fn sample_clip_at_cursor(
    source: ClipSource,
    sampler: ClipSampler,
    previous_cursor: f32,
    cursor: f32,
    ctx: &EvalContext<'_>,
    out: &mut PoseBuffer,
) -> ClipSample {
    copy_rest_pose_to_buffer(ctx.skeleton, out);

    let Some(delta) = ctx.sampling.sample(
        sampler,
        source,
        ctx.asset_server,
        ctx.skeleton,
        previous_cursor,
        cursor,
        out,
    ) else {
        return ClipSample {
            delta: RootMotionDelta::default(),
            range: None,
        };
    };

    ClipSample {
        delta,
        range: Some(SampledClipRange {
            clip_id: source.clip_id,
            previous_cursor,
            cursor,
            weight: 1.0,
        }),
    }
}

pub(super) fn sample_clip_pose(
    source: ClipSource,
    cursor_offset: u32,
    state: &mut [u8],
    ctx: &EvalContext<'_>,
    out: &mut PoseBuffer,
) -> ClipSample {
    let cursor = read_f32(state, cursor_offset);
    let new_cursor = cursor + ctx.delta_time;
    let sampler = ClipSampler::Cursor(cursor_offset);
    let sample = sample_clip_at_cursor(source, sampler, cursor, new_cursor, ctx, out);
    if sample.range.is_some() {
        write_f32(state, cursor_offset, new_cursor);
    }
    sample
}

pub(super) fn sample_clip_pose_with_speed(
    source: ClipSource,
    cursor_offset: u32,
    speed: f32,
    state: &mut [u8],
    ctx: &EvalContext<'_>,
    out: &mut PoseBuffer,
) -> ClipSample {
    let cursor = read_f32(state, cursor_offset);
    let new_cursor = cursor + ctx.delta_time * speed;
    let sampler = ClipSampler::Cursor(cursor_offset);
    let sample = sample_clip_at_cursor(source, sampler, cursor, new_cursor, ctx, out);
    if sample.range.is_some() {
        write_f32(state, cursor_offset, new_cursor);
    }
    sample
}
