use super::*;

impl Evaluation<'_, '_, '_, '_> {
    pub(super) fn evaluate_constraints(&mut self, node: &GraphNode) -> bool {
        let Evaluation {
            state,
            params,
            arena,
            ctx,
            slot_root_motion,
            slot_sampled_clips,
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
                    apply_mirror_mapping(&input_pose, &mapping, arena.slot_mut(*out), ctx);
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
                        &ctx.bone_mask(mask),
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
                if let (Some(root), Some(mid), Some(tip)) = (
                    ctx.bone_index(config.root_bone),
                    ctx.bone_index(config.mid_bone),
                    ctx.bone_index(config.tip_bone),
                ) {
                    ik::solve_two_bone_ik(
                        ctx.skeleton,
                        arena.slot_mut(*out),
                        root,
                        mid,
                        tip,
                        params.vec3(config.target_param),
                        params.vec3(config.pole_param),
                        params.float(config.blend_weight),
                    );
                }
                let delta = get_slot_root_motion(slot_root_motion, *input);
                set_slot_root_motion(slot_root_motion, *out, delta);
                copy_slot_sampled_clips(slot_sampled_clips, *input, *out);
            }

            GraphNode::IKChain { input, config, out } => {
                copy_pose_slot(arena, *input, *out);
                let target = params.vec3(config.target_param);
                let pole = config.pole_param.map(|pole| params.vec3(pole));
                let weight = params.float(config.blend_weight);
                // A chain is atomic: omitting any member bypasses the solver.
                if let Some(chain) = ctx.bone_chain(&config.bone_chain) {
                    let target = ik::soften_chain_target(
                        ctx.skeleton,
                        arena.slot(*out),
                        &chain,
                        target,
                        config.soft_reach,
                    );
                    match config.solver {
                        ChainIKSolver::CCD => ik::solve_ccd_ik(
                            ctx.skeleton,
                            arena.slot_mut(*out),
                            &chain,
                            target,
                            pole,
                            config.max_iterations,
                            config.convergence_threshold,
                            weight,
                        ),
                        ChainIKSolver::FABRIK => ik::solve_fabrik(
                            ctx.skeleton,
                            arena.slot_mut(*out),
                            &chain,
                            target,
                            pole,
                            config.max_iterations,
                            config.convergence_threshold,
                            weight,
                        ),
                    }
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
                    arena.slot_mut(*out),
                    config,
                    target,
                    state,
                    *state_offset,
                    ctx,
                );
                let delta = get_slot_root_motion(slot_root_motion, *input);
                set_slot_root_motion(slot_root_motion, *out, delta);
                copy_slot_sampled_clips(slot_sampled_clips, *input, *out);
            }

            GraphNode::FootPlacement {
                input,
                config,
                state_offset,
                out,
            } => {
                copy_pose_slot(arena, *input, *out);
                apply_foot_placement(arena.slot_mut(*out), config, state, *state_offset, ctx);
                let delta = get_slot_root_motion(slot_root_motion, *input);
                set_slot_root_motion(slot_root_motion, *out, delta);
                copy_slot_sampled_clips(slot_sampled_clips, *input, *out);
            }

            GraphNode::FullBodyIK { input, config, out } => {
                copy_pose_slot(arena, *input, *out);
                fbik::solve_full_body_ik(
                    ctx.skeleton,
                    arena.slot_mut(*out),
                    &ctx.full_body_config(config),
                    params,
                );
                let delta = get_slot_root_motion(slot_root_motion, *input);
                set_slot_root_motion(slot_root_motion, *out, delta);
                copy_slot_sampled_clips(slot_sampled_clips, *input, *out);
            }

            _ => return false,
        }
        true
    }
}
