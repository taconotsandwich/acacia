use super::*;

impl Evaluation<'_, '_, '_, '_> {
    pub(super) fn evaluate_basic(&mut self, node: &GraphNode) -> bool {
        let Evaluation {
            state,
            runtime,
            params,
            arena,
            ctx,
            slot_root_motion,
            slot_sampled_clips,
            ..
        } = self;
        match node {
            GraphNode::RestPose { out } => {
                copy_rest_pose(ctx.skeleton, arena, *out);
                set_slot_root_motion(slot_root_motion, *out, RootMotionDelta::default());
                set_slot_sampled_clips(slot_sampled_clips, *out, Vec::new());
            }
            GraphNode::SampleClip {
                clip,
                cursor_offset,
                speed_param,
                out,
            } => {
                let speed = speed_param.map(|idx| params.float(idx)).unwrap_or(1.0);
                let sample =
                    sample_clip_pose_with_speed(*clip, *cursor_offset, speed, state, ctx, arena.slot_mut(*out));
                set_slot_root_motion(slot_root_motion, *out, sample.delta);
                set_slot_sampled_clips(slot_sampled_clips, *out, sample.range.into_iter().collect());
            }

            // -----------------------------------------------------------------
            // Blend
            // -----------------------------------------------------------------
            GraphNode::Blend { a, b, alpha_param, out } => {
                let alpha = params.float(*alpha_param);
                write_from_pair(arena, [*a, *b], *out, |pose_a, pose_b, output| {
                    blend::lerp_blend(pose_a, pose_b, alpha, output);
                });
                let delta_a = get_slot_root_motion(slot_root_motion, *a);
                let delta_b = get_slot_root_motion(slot_root_motion, *b);
                set_slot_root_motion(slot_root_motion, *out, blend_root_motion(delta_a, delta_b, alpha));
                let samples = blend_slot_sampled_clips(slot_sampled_clips, *a, *b, alpha);
                set_slot_sampled_clips(slot_sampled_clips, *out, samples);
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
                // Use skeleton rest pose as the additive reference.
                let rest = crate::pose::PoseBuffer::from_rest_pose(ctx.skeleton);
                write_from_pair(arena, [*base, *additive], *out, |pose_base, pose_add, output| {
                    blend::additive_blend(pose_base, pose_add, &rest, alpha, output);
                });
                let base_delta = get_slot_root_motion(slot_root_motion, *base);
                set_slot_root_motion(slot_root_motion, *out, base_delta);
                let samples = combine_weighted_sampled_clips(
                    &[
                        (get_slot_sampled_clips(slot_sampled_clips, *base), 1.0),
                        (
                            get_slot_sampled_clips(slot_sampled_clips, *additive),
                            alpha.clamp(0.0, 1.0),
                        ),
                    ],
                    false,
                );
                set_slot_sampled_clips(slot_sampled_clips, *out, samples);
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
                let delta = get_slot_root_motion(slot_root_motion, selected_slot);
                set_slot_root_motion(slot_root_motion, *out, delta);
                copy_slot_sampled_clips(slot_sampled_clips, selected_slot, *out);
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
                arena.slot_mut(*out).transforms.clone_from(&input_pose.transforms);
                if let Some(runtime) = runtime.as_deref_mut() {
                    let entry = runtime
                        .inertializers
                        .entry(*state_offset)
                        .or_insert_with(|| InertializeRuntimeState::new(ctx.skeleton.bone_count));
                    entry.ensure_bone_count(ctx.skeleton.bone_count);
                    if let Some(previous_target) = &entry.previous_target
                        && should_start_inertialization(previous_target, &input_pose)
                    {
                        entry
                            .inertialization
                            .onset(previous_target, &input_pose, duration.max(0.0), ctx.delta_time);
                    }
                    entry.previous_target = Some(input_pose);
                    entry.inertialization.apply(arena.slot_mut(*out));
                    entry.inertialization.tick(ctx.delta_time);
                }
                let delta = get_slot_root_motion(slot_root_motion, *input);
                set_slot_root_motion(slot_root_motion, *out, delta);
                copy_slot_sampled_clips(slot_sampled_clips, *input, *out);
            }

            // -----------------------------------------------------------------
            _ => return false,
        }
        true
    }
}

/// Calls `write` with the poses of the two `inputs` slots and the pose of slot `out` to
/// fill. The inputs are read where they are; only an `out` that is one of them makes
/// `write` read copies.
fn write_from_pair(
    arena: &mut PoseArena,
    inputs: [u8; 2],
    out: u8,
    write: impl FnOnce(&PoseBuffer, &PoseBuffer, &mut PoseBuffer),
) {
    let [a, b] = inputs;
    if inputs.contains(&out) {
        let (pose_a, pose_b) = (arena.slot(a).clone(), arena.slot(b).clone());
        write(&pose_a, &pose_b, arena.slot_mut(out));
        return;
    }
    let mut output = PoseBuffer {
        transforms: std::mem::take(&mut arena.slot_mut(out).transforms),
    };
    write(arena.slot(a), arena.slot(b), &mut output);
    arena.slot_mut(out).transforms = output.transforms;
}
