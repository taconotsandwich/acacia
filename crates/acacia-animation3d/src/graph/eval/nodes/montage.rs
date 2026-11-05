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
                let samples = ctx
                    .active_montages
                    .and_then(|montages| montages.get(slot_name))
                    .map_or(&[][..], Vec::as_slice);
                let mut delta = source_delta;
                let mut clips = get_slot_sampled_clips(slot_sampled_clips, *source);
                for sample in samples {
                    let mut montage_pose = PoseBuffer::from_rest_pose(ctx.skeleton);
                    let sampled = sample_clip_at_cursor(
                        sample.clip,
                        ClipSampler::Montage(sample.handle),
                        sample.previous_cursor,
                        sample.cursor,
                        ctx,
                        &mut montage_pose,
                    );
                    if sampled.range.is_none() {
                        continue;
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
                    delta = blend_root_motion(delta, montage_delta, sample.weight);
                    let montage_clips = sampled.range.into_iter().collect();
                    // Bones outside a mask keep the source, so only a slot over the whole pose
                    // covers it.
                    let beneath = if mask.is_some() {
                        1.0
                    } else {
                        1.0 - sample.weight
                    };
                    clips = combine_weighted_sampled_clips(
                        &[(clips, beneath), (montage_clips, sample.weight)],
                        false,
                    );
                }
                set_slot_root_motion(slot_root_motion, *out, delta);
                set_slot_sampled_clips(slot_sampled_clips, *out, clips);
            }

            // -----------------------------------------------------------------
            _ => return false,
        }
        true
    }
}
