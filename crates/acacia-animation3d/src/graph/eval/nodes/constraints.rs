use super::*;

impl Evaluation<'_, '_, '_, '_> {
    pub(super) fn evaluate_constraints(&mut self, node: &GraphNode) -> bool {
        let Evaluation {
            state,
            params,
            arena,
            ctx,
            ref mut slot_root_motion,
            ref mut slot_sampled_clips,
            ..
        } = self;
        match node {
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
                let delta = get_slot_root_motion(slot_root_motion, *input);
                set_slot_root_motion(slot_root_motion, *out, delta);
                copy_slot_sampled_clips(slot_sampled_clips, *input, *out);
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
                let base_delta = get_slot_root_motion(slot_root_motion, *base);
                let overlay_delta = get_slot_root_motion(slot_root_motion, *overlay);
                set_slot_root_motion(
                    slot_root_motion,
                    *out,
                    blend_root_motion(base_delta, overlay_delta, alpha),
                );
                let samples = blend_slot_sampled_clips(slot_sampled_clips, *base, *overlay, alpha);
                set_slot_sampled_clips(slot_sampled_clips, *out, samples);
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
                let delta = get_slot_root_motion(slot_root_motion, *input);
                set_slot_root_motion(slot_root_motion, *out, delta);
                copy_slot_sampled_clips(slot_sampled_clips, *input, *out);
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
                let delta = get_slot_root_motion(slot_root_motion, *input);
                set_slot_root_motion(slot_root_motion, *out, delta);
                copy_slot_sampled_clips(slot_sampled_clips, *input, *out);
            }

            GraphNode::LookAt {
                input,
                config,
                state_offset,
                out,
            } => {
                copy_pose_slot(arena, *input, *out);
                let target = params.vec3(config.target_param);
                apply_look_at(
                    ctx.skeleton,
                    arena.slot_mut(*out),
                    config,
                    target,
                    ctx.delta_time,
                    state,
                    *state_offset,
                );
                let delta = get_slot_root_motion(slot_root_motion, *input);
                set_slot_root_motion(slot_root_motion, *out, delta);
                copy_slot_sampled_clips(slot_sampled_clips, *input, *out);
            }

            GraphNode::FootPlacement {
                input, config, out, ..
            } => {
                copy_pose_slot(arena, *input, *out);
                apply_foot_placement(ctx.skeleton, arena.slot_mut(*out), config, ctx);
                let delta = get_slot_root_motion(slot_root_motion, *input);
                set_slot_root_motion(slot_root_motion, *out, delta);
                copy_slot_sampled_clips(slot_sampled_clips, *input, *out);
            }

            GraphNode::FullBodyIK { input, config, out } => {
                copy_pose_slot(arena, *input, *out);
                fbik::solve_full_body_ik(ctx.skeleton, arena.slot_mut(*out), config, params);
                let delta = get_slot_root_motion(slot_root_motion, *input);
                set_slot_root_motion(slot_root_motion, *out, delta);
                copy_slot_sampled_clips(slot_sampled_clips, *input, *out);
            }

            _ => return false,
        }
        true
    }
}
