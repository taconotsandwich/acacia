use super::*;

impl Evaluation<'_, '_, '_, '_> {
    pub(super) fn evaluate_montage(&mut self, node: &GraphNode) -> bool {
        let Evaluation {
            arena,
            ctx,
            slot_root_motion,
            slot_sampled_clips,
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
                let source_delta = get_slot_root_motion(slot_root_motion, *source);
                copy_slot_sampled_clips(slot_sampled_clips, *source, *out);
                let Some(sample) = ctx
                    .active_montages
                    .and_then(|montages| montages.get(slot_name))
                else {
                    set_slot_root_motion(slot_root_motion, *out, source_delta);
                    return true;
                };
                let mut montage_pose = PoseBuffer::from_rest_pose(ctx.skeleton);
                let sampled = sample_clip_at_cursor(
                    sample.clip,
                    ClipSampler::Montage(slot_name),
                    sample.previous_cursor,
                    sample.cursor,
                    ctx,
                    &mut montage_pose,
                );
                if sampled.range.is_none() {
                    set_slot_root_motion(slot_root_motion, *out, source_delta);
                    return true;
                }
                let source_pose = arena.slot(*out).clone();
                if let Some(mask) = mask {
                    blend::layer_blend(
                        &source_pose,
                        &montage_pose,
                        &ctx.bone_mask(mask),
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
                    sampled.delta
                } else {
                    RootMotionDelta::default()
                };
                set_slot_root_motion(
                    slot_root_motion,
                    *out,
                    blend_root_motion(source_delta, montage_delta, sample.weight),
                );
                let source_samples = get_slot_sampled_clips(slot_sampled_clips, *source);
                let montage_samples = sampled.range.into_iter().collect();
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
