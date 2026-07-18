use super::*;

impl Evaluation<'_, '_, '_, '_> {
    pub(super) fn evaluate_montage(&mut self, node: &GraphNode) -> bool {
        let Evaluation {
            arena,
            ctx,
            ref mut slot_root_motion,
            ref mut slot_sampled_clips,
            ..
        } = self;
        match node {
            GraphNode::MontageSlot {
                slot_name,
                source,
                out,
                mask,
            } => {
                copy_pose_slot(arena, *source, *out);
                let source_delta = get_slot_root_motion(&slot_root_motion, *source);
                copy_slot_sampled_clips(slot_sampled_clips, *source, *out);
                let Some(sample) = ctx
                    .active_montages
                    .and_then(|montages| montages.get(slot_name))
                else {
                    set_slot_root_motion(slot_root_motion, *out, source_delta);
                    return true;
                };
                let Some(clip) = resolve_clip_asset(ctx.asset_server, sample.clip_id) else {
                    set_slot_root_motion(slot_root_motion, *out, source_delta);
                    return true;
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
                    slot_root_motion,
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
                set_slot_sampled_clips(slot_sampled_clips, *out, samples);
            }

            // -----------------------------------------------------------------
            _ => return false,
        }
        true
    }
}
