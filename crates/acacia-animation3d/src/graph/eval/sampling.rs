use super::*;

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

pub(super) fn state_output_slot(nodes: &[GraphNode], state: &State) -> Option<u8> {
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

pub(super) fn state_clip_ended(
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

pub(super) fn transition_blend_pose_and_delta(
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

pub(super) fn clip_root_motion_delta(
    clip: &AnimationClip3D,
    cursor: f32,
    new_cursor: f32,
) -> RootMotionDelta {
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

pub(super) fn sample_clip_at_cursor(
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

pub(super) fn sample_clip_pose(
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

pub(super) fn sample_clip_pose_with_speed(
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
