use super::*;

impl Evaluation<'_, '_, '_, '_> {
    pub(super) fn evaluate_blend_spaces(&mut self, node: &GraphNode) -> bool {
        let Evaluation {
            state,
            params,
            arena,
            ctx,
            output_slot,
            ref mut slot_root_motion,
            ref mut slot_sampled_clips,
            ..
        } = self;
        match node {
            GraphNode::Output { input } => {
                *output_slot = Some(*input);
            }

            GraphNode::BlendSpace1D {
                entries,
                param,
                sync,
                out,
            } => {
                if entries.is_empty() {
                    copy_rest_pose(ctx.skeleton, arena, *out);
                    set_slot_root_motion(slot_root_motion, *out, RootMotionDelta::default());
                    set_slot_sampled_clips(slot_sampled_clips, *out, Vec::new());
                    return true;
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
                    set_slot_sampled_clips(slot_sampled_clips, *out, ranges);
                    if weighted_poses.is_empty() {
                        copy_rest_pose(ctx.skeleton, arena, *out);
                        set_slot_root_motion(slot_root_motion, *out, RootMotionDelta::default());
                        set_slot_sampled_clips(slot_sampled_clips, *out, Vec::new());
                    } else {
                        copy_rest_pose(ctx.skeleton, arena, *out);
                        weighted_blend(&weighted_poses, arena.slot_mut(*out));
                        set_slot_root_motion(
                            slot_root_motion,
                            *out,
                            weighted_root_motion(&weighted_deltas),
                        );
                    }
                    return true;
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
                    set_slot_root_motion(slot_root_motion, *out, sample.delta);
                    set_slot_sampled_clips(
                        slot_sampled_clips,
                        *out,
                        sample.range.into_iter().collect(),
                    );
                    arena.slot_mut(*out).transforms.clone_from(&pose.transforms);
                    return true;
                }

                if sorted.len() == 1 || value <= sorted[0].position {
                    let (pose, sample) = sample_entry(sorted[0], state, ctx);
                    set_slot_root_motion(slot_root_motion, *out, sample.delta);
                    set_slot_sampled_clips(
                        slot_sampled_clips,
                        *out,
                        sample.range.into_iter().collect(),
                    );
                    arena.slot_mut(*out).transforms.clone_from(&pose.transforms);
                    return true;
                }

                let last = sorted[sorted.len() - 1];
                if value >= last.position {
                    let (pose, sample) = sample_entry(last, state, ctx);
                    set_slot_root_motion(slot_root_motion, *out, sample.delta);
                    set_slot_sampled_clips(
                        slot_sampled_clips,
                        *out,
                        sample.range.into_iter().collect(),
                    );
                    arena.slot_mut(*out).transforms.clone_from(&pose.transforms);
                    return true;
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
                    slot_root_motion,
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
                set_slot_sampled_clips(slot_sampled_clips, *out, samples);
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
                    set_slot_root_motion(slot_root_motion, *out, RootMotionDelta::default());
                    set_slot_sampled_clips(slot_sampled_clips, *out, Vec::new());
                    return true;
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
                    set_slot_sampled_clips(slot_sampled_clips, *out, ranges);
                    if weighted_poses.is_empty() {
                        copy_rest_pose(ctx.skeleton, arena, *out);
                        set_slot_root_motion(slot_root_motion, *out, RootMotionDelta::default());
                        set_slot_sampled_clips(slot_sampled_clips, *out, Vec::new());
                    } else {
                        copy_rest_pose(ctx.skeleton, arena, *out);
                        weighted_blend(&weighted_poses, arena.slot_mut(*out));
                        set_slot_root_motion(
                            slot_root_motion,
                            *out,
                            weighted_root_motion(&weighted_deltas),
                        );
                    }
                    return true;
                }

                let mut weighted_poses = Vec::with_capacity(entries.len());

                if let Some(entry) = entries
                    .iter()
                    .find(|entry| position == glam::Vec2::new(entry.position[0], entry.position[1]))
                {
                    let mut pose = PoseBuffer::from_rest_pose(ctx.skeleton);
                    let sample =
                        sample_clip_pose(entry.clip_id, entry.cursor_offset, state, ctx, &mut pose);
                    set_slot_root_motion(slot_root_motion, *out, sample.delta);
                    set_slot_sampled_clips(
                        slot_sampled_clips,
                        *out,
                        sample.range.into_iter().collect(),
                    );
                    arena.slot_mut(*out).transforms.clone_from(&pose.transforms);
                    return true;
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
                    set_slot_root_motion(slot_root_motion, *out, RootMotionDelta::default());
                    set_slot_sampled_clips(slot_sampled_clips, *out, Vec::new());
                } else {
                    copy_rest_pose(ctx.skeleton, arena, *out);
                    weighted_blend(&weighted_poses, arena.slot_mut(*out));
                    set_slot_root_motion(
                        slot_root_motion,
                        *out,
                        weighted_root_motion(&weighted_deltas),
                    );
                    let samples = combine_weighted_sampled_clips(&weighted_ranges, true);
                    set_slot_sampled_clips(slot_sampled_clips, *out, samples);
                }
            }

            _ => return false,
        }
        true
    }
}
