use super::*;

type SyncedEntrySamples = (
    Vec<(PoseBuffer, f32)>,
    Vec<(RootMotionDelta, f32)>,
    Vec<SampledClipRange>,
);

pub(super) fn blend_space_2d_weight(position: glam::Vec2, entry_position: glam::Vec2) -> f32 {
    if position == entry_position {
        return f32::INFINITY;
    }

    let distance_sq = position.distance_squared(entry_position);
    1.0 / distance_sq
}

pub(super) fn weighted_blend(poses: &[(PoseBuffer, f32)], out: &mut PoseBuffer) {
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

pub(super) fn sample_synced_entries_1d(
    entries: &[(&BlendEntry1D, f32)],
    sync: &SyncGroupConfig,
    state: &mut [u8],
    ctx: &EvalContext<'_>,
) -> SyncedEntrySamples {
    let Some((leader, _)) = entries
        .iter()
        .max_by(|(_, a_weight), (_, b_weight)| a_weight.total_cmp(b_weight))
    else {
        return (Vec::new(), Vec::new(), Vec::new());
    };
    let leader_previous = read_f32(state, leader.cursor_offset);
    let leader_cursor = leader_previous + ctx.delta_time;
    let leader_clip = resolve_clip_asset(ctx.asset_server, leader.clip.clip_id);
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
            resolve_clip_asset(ctx.asset_server, entry.clip.clip_id),
        ) {
            synced_follower_cursor(previous, leader_time, leader_clip, &follower_clip, sync)
        } else {
            previous + ctx.delta_time
        };
        let mut pose = PoseBuffer::from_rest_pose(ctx.skeleton);
        let sampler = ClipSampler::Cursor(entry.cursor_offset);
        let sample = sample_clip_at_cursor(entry.clip, sampler, previous, cursor, ctx, &mut pose);
        if let Some(range) = sample.range {
            write_f32(state, entry.cursor_offset, cursor);
            ranges.push((vec![range], *weight));
        }
        poses.push((pose, *weight));
        deltas.push((sample.delta, *weight));
    }

    (poses, deltas, combine_weighted_sampled_clips(&ranges, true))
}

pub(super) fn sample_synced_entries_2d(
    entries: &[(&BlendEntry2D, f32)],
    sync: &SyncGroupConfig,
    state: &mut [u8],
    ctx: &EvalContext<'_>,
) -> SyncedEntrySamples {
    let Some((leader, _)) = entries
        .iter()
        .max_by(|(_, a_weight), (_, b_weight)| a_weight.total_cmp(b_weight))
    else {
        return (Vec::new(), Vec::new(), Vec::new());
    };
    let leader_previous = read_f32(state, leader.cursor_offset);
    let leader_cursor = leader_previous + ctx.delta_time;
    let leader_clip = resolve_clip_asset(ctx.asset_server, leader.clip.clip_id);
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
            resolve_clip_asset(ctx.asset_server, entry.clip.clip_id),
        ) {
            synced_follower_cursor(previous, leader_time, leader_clip, &follower_clip, sync)
        } else {
            previous + ctx.delta_time
        };
        let mut pose = PoseBuffer::from_rest_pose(ctx.skeleton);
        let sampler = ClipSampler::Cursor(entry.cursor_offset);
        let sample = sample_clip_at_cursor(entry.clip, sampler, previous, cursor, ctx, &mut pose);
        if let Some(range) = sample.range {
            write_f32(state, entry.cursor_offset, cursor);
            ranges.push((vec![range], *weight));
        }
        poses.push((pose, *weight));
        deltas.push((sample.delta, *weight));
    }

    (poses, deltas, combine_weighted_sampled_clips(&ranges, true))
}

pub(super) fn synced_follower_cursor(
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

pub(super) fn blend_root_motion(
    a: RootMotionDelta,
    b: RootMotionDelta,
    alpha: f32,
) -> RootMotionDelta {
    let alpha = alpha.clamp(0.0, 1.0);
    RootMotionDelta {
        translation: a.translation.lerp(b.translation, alpha),
        rotation: a.rotation.slerp(b.rotation, alpha),
    }
}

pub(super) fn should_start_inertialization(previous: &PoseBuffer, current: &PoseBuffer) -> bool {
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

pub(super) fn weighted_root_motion(deltas: &[(RootMotionDelta, f32)]) -> RootMotionDelta {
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

pub(super) fn get_slot_root_motion(slot_deltas: &[RootMotionDelta], slot: u8) -> RootMotionDelta {
    slot_deltas.get(slot as usize).copied().unwrap_or_default()
}

pub(super) fn set_slot_root_motion(
    slot_deltas: &mut Vec<RootMotionDelta>,
    slot: u8,
    delta: RootMotionDelta,
) {
    let index = slot as usize;
    if slot_deltas.len() <= index {
        slot_deltas.resize(index + 1, RootMotionDelta::default());
    }
    slot_deltas[index] = delta;
}

pub(super) fn get_slot_sampled_clips(
    slot_samples: &[Vec<SampledClipRange>],
    slot: u8,
) -> Vec<SampledClipRange> {
    slot_samples.get(slot as usize).cloned().unwrap_or_default()
}

pub(super) fn set_slot_sampled_clips(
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

pub(super) fn copy_slot_sampled_clips(
    slot_samples: &mut Vec<Vec<SampledClipRange>>,
    source: u8,
    out: u8,
) {
    let samples = get_slot_sampled_clips(slot_samples, source);
    set_slot_sampled_clips(slot_samples, out, samples);
}

pub(super) fn scale_sampled_clips(
    ranges: &[SampledClipRange],
    weight: f32,
) -> Vec<SampledClipRange> {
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

pub(super) fn combine_weighted_sampled_clips(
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

pub(super) fn blend_slot_sampled_clips(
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
