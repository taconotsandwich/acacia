use super::*;

impl Evaluation<'_, '_, '_, '_> {
    pub(super) fn evaluate_state_machine(&mut self, node: &GraphNode) -> bool {
        let Evaluation {
            nodes,
            state,
            runtime,
            params,
            arena,
            ctx,
            ref mut slot_root_motion,
            ref mut slot_sampled_clips,
            ..
        } = self;
        match node {
            GraphNode::StateMachine {
                states,
                transitions,
                state_offset,
                out,
            } => {
                if states.is_empty() {
                    return true;
                }

                let current_offset = *state_offset + STATE_MACHINE_CURRENT_OFFSET;
                let previous_offset = *state_offset + STATE_MACHINE_PREVIOUS_OFFSET;
                let target_offset = *state_offset + STATE_MACHINE_TARGET_OFFSET;
                let elapsed_offset = *state_offset + STATE_MACHINE_ELAPSED_OFFSET;
                let duration_offset = *state_offset + STATE_MACHINE_DURATION_OFFSET;

                let current_idx = (read_u16(state, current_offset) as usize).min(states.len() - 1);
                let target_raw = read_u16(state, target_offset);
                let transition_duration = read_f32(state, duration_offset);
                let in_transition = target_raw != STATE_MACHINE_NO_TARGET
                    && transition_duration > 0.0
                    && (target_raw as usize) < states.len();

                // Collect applicable transitions (from current state or Any).
                // Sort by priority descending and pick the first one whose
                // condition evaluates to true.
                if !in_transition {
                    let mut candidates: Vec<(usize, &Transition)> = transitions
                        .iter()
                        .enumerate()
                        .filter(|(_, transition)| match transition.source {
                            TransitionSource::State(s) => s as usize == current_idx,
                            TransitionSource::Any => true,
                        })
                        .collect();
                    candidates
                        .sort_by_key(|(_, transition)| std::cmp::Reverse(transition.priority));

                    let clip_ended = state_clip_ended(nodes, state, ctx, &states[current_idx]);

                    for (transition_index, t) in &candidates {
                        // Skip self-transitions from Any.
                        if t.target as usize == current_idx {
                            if let TransitionSource::Any = t.source {
                                continue;
                            }
                        }
                        if !t.condition.evaluate(params, clip_ended) {
                            continue;
                        }
                        if t.duration > 0.0 {
                            write_u16(state, previous_offset, current_idx as u16);
                            write_u16(state, target_offset, t.target);
                            write_u16(
                                state,
                                *state_offset + STATE_MACHINE_ACTIVE_TRANSITION_OFFSET,
                                *transition_index as u16,
                            );
                            write_f32(state, elapsed_offset, 0.0);
                            write_f32(state, duration_offset, t.duration);
                        } else {
                            write_u16(state, current_offset, t.target);
                            write_u16(state, previous_offset, t.target);
                            write_u16(state, target_offset, STATE_MACHINE_NO_TARGET);
                            write_u16(
                                state,
                                *state_offset + STATE_MACHINE_ACTIVE_TRANSITION_OFFSET,
                                STATE_MACHINE_NO_TARGET,
                            );
                            write_f32(state, elapsed_offset, 0.0);
                            write_f32(state, duration_offset, 0.0);
                        }
                        break;
                    }
                }

                let target_raw = read_u16(state, target_offset);
                let transition_duration = read_f32(state, duration_offset);
                let mut in_transition = target_raw != STATE_MACHINE_NO_TARGET
                    && transition_duration > 0.0
                    && (target_raw as usize) < states.len();

                if in_transition {
                    let previous_idx =
                        (read_u16(state, previous_offset) as usize).min(states.len() - 1);
                    let target_idx = (target_raw as usize).min(states.len() - 1);
                    let elapsed = read_f32(state, elapsed_offset);

                    let active_transition_index = read_u16(
                        state,
                        *state_offset + STATE_MACHINE_ACTIVE_TRANSITION_OFFSET,
                    );
                    if let Some(active_transition) = transitions
                        .get(active_transition_index as usize)
                        .filter(|transition| transition.interruptible)
                    {
                        let mut candidates: Vec<(usize, &Transition)> = transitions
                            .iter()
                            .enumerate()
                            .filter(|(_, transition)| {
                                if transition.target as usize == target_idx {
                                    return false;
                                }
                                if transition.priority <= active_transition.priority {
                                    return false;
                                }
                                match transition.source {
                                    TransitionSource::State(source) => {
                                        source as usize == target_idx
                                    }
                                    TransitionSource::Any => true,
                                }
                            })
                            .collect();
                        candidates
                            .sort_by_key(|(_, transition)| std::cmp::Reverse(transition.priority));
                        let clip_ended = state_clip_ended(nodes, state, ctx, &states[target_idx]);

                        for (transition_index, candidate) in candidates {
                            if !candidate.condition.evaluate(params, clip_ended) {
                                continue;
                            }

                            let alpha = (elapsed / transition_duration).clamp(0.0, 1.0);
                            let source_pose_and_delta = transition_blend_pose_and_delta(
                                nodes,
                                &states[previous_idx],
                                &states[target_idx],
                                alpha,
                                ctx.skeleton,
                                arena,
                                &slot_root_motion,
                            );

                            if candidate.duration > 0.0 {
                                if let Some((pose, delta)) = source_pose_and_delta {
                                    if let Some(runtime) = runtime.as_deref_mut() {
                                        runtime
                                            .state_machine_transition_poses
                                            .insert(*state_offset, pose);
                                        runtime
                                            .state_machine_transition_deltas
                                            .insert(*state_offset, delta);
                                    }
                                }
                                write_u16(state, previous_offset, target_idx as u16);
                                write_u16(state, target_offset, candidate.target);
                                write_u16(
                                    state,
                                    *state_offset + STATE_MACHINE_ACTIVE_TRANSITION_OFFSET,
                                    transition_index as u16,
                                );
                                write_f32(state, elapsed_offset, 0.0);
                                write_f32(state, duration_offset, candidate.duration);
                            } else {
                                write_u16(state, current_offset, candidate.target);
                                write_u16(state, previous_offset, candidate.target);
                                write_u16(state, target_offset, STATE_MACHINE_NO_TARGET);
                                write_u16(
                                    state,
                                    *state_offset + STATE_MACHINE_ACTIVE_TRANSITION_OFFSET,
                                    STATE_MACHINE_NO_TARGET,
                                );
                                write_f32(state, elapsed_offset, 0.0);
                                write_f32(state, duration_offset, 0.0);
                                if let Some(runtime) = runtime.as_deref_mut() {
                                    runtime.state_machine_transition_poses.remove(state_offset);
                                    runtime.state_machine_transition_deltas.remove(state_offset);
                                }
                                in_transition = false;
                            }
                            break;
                        }
                    }
                }

                if in_transition {
                    let previous_idx =
                        (read_u16(state, previous_offset) as usize).min(states.len() - 1);
                    let target_idx =
                        (read_u16(state, target_offset) as usize).min(states.len() - 1);
                    let transition_duration = read_f32(state, duration_offset);
                    let elapsed = read_f32(state, elapsed_offset);
                    let next_elapsed = (elapsed + ctx.delta_time).min(transition_duration);
                    let alpha = (next_elapsed / transition_duration).clamp(0.0, 1.0);
                    write_f32(state, elapsed_offset, next_elapsed);

                    let previous_pose_and_delta = runtime
                        .as_deref()
                        .and_then(|runtime| {
                            let pose = runtime
                                .state_machine_transition_poses
                                .get(state_offset)?
                                .clone();
                            let delta = runtime
                                .state_machine_transition_deltas
                                .get(state_offset)
                                .copied()
                                .unwrap_or_default();
                            Some((pose, delta))
                        })
                        .or_else(|| {
                            state_output_slot(nodes, &states[previous_idx]).map(|slot| {
                                (
                                    arena.slot(slot).clone(),
                                    get_slot_root_motion(&slot_root_motion, slot),
                                )
                            })
                        });
                    let target_pose_and_delta =
                        state_output_slot(nodes, &states[target_idx]).map(|slot| {
                            (
                                arena.slot(slot).clone(),
                                get_slot_root_motion(&slot_root_motion, slot),
                            )
                        });
                    let previous_samples = state_output_slot(nodes, &states[previous_idx])
                        .map(|slot| get_slot_sampled_clips(&slot_sampled_clips, slot))
                        .unwrap_or_default();
                    let target_samples = state_output_slot(nodes, &states[target_idx])
                        .map(|slot| get_slot_sampled_clips(&slot_sampled_clips, slot))
                        .unwrap_or_default();

                    match (previous_pose_and_delta, target_pose_and_delta) {
                        (
                            Some((previous_pose, previous_delta)),
                            Some((target_pose, target_delta)),
                        ) => {
                            blend::lerp_blend(
                                &previous_pose,
                                &target_pose,
                                alpha,
                                arena.slot_mut(*out),
                            );
                            set_slot_root_motion(
                                slot_root_motion,
                                *out,
                                blend_root_motion(previous_delta, target_delta, alpha),
                            );
                            let samples = combine_weighted_sampled_clips(
                                &[(previous_samples, 1.0 - alpha), (target_samples, alpha)],
                                false,
                            );
                            set_slot_sampled_clips(slot_sampled_clips, *out, samples);
                        }
                        (None, Some((target_pose, delta))) => {
                            arena
                                .slot_mut(*out)
                                .transforms
                                .clone_from(&target_pose.transforms);
                            set_slot_root_motion(slot_root_motion, *out, delta);
                            set_slot_sampled_clips(slot_sampled_clips, *out, target_samples);
                        }
                        (Some((previous_pose, delta)), None) => {
                            arena
                                .slot_mut(*out)
                                .transforms
                                .clone_from(&previous_pose.transforms);
                            set_slot_root_motion(slot_root_motion, *out, delta);
                            set_slot_sampled_clips(slot_sampled_clips, *out, previous_samples);
                        }
                        (None, None) => {
                            copy_rest_pose(ctx.skeleton, arena, *out);
                            set_slot_root_motion(
                                slot_root_motion,
                                *out,
                                RootMotionDelta::default(),
                            );
                            set_slot_sampled_clips(slot_sampled_clips, *out, Vec::new());
                        }
                    }

                    if next_elapsed >= transition_duration {
                        write_u16(state, current_offset, target_idx as u16);
                        write_u16(state, previous_offset, target_idx as u16);
                        write_u16(state, target_offset, STATE_MACHINE_NO_TARGET);
                        write_u16(
                            state,
                            *state_offset + STATE_MACHINE_ACTIVE_TRANSITION_OFFSET,
                            STATE_MACHINE_NO_TARGET,
                        );
                        write_f32(state, elapsed_offset, 0.0);
                        write_f32(state, duration_offset, 0.0);
                        if let Some(runtime) = runtime.as_deref_mut() {
                            runtime.state_machine_transition_poses.remove(state_offset);
                            runtime.state_machine_transition_deltas.remove(state_offset);
                        }
                        in_transition = false;
                    }
                }

                if !in_transition {
                    let active_idx =
                        (read_u16(state, current_offset) as usize).min(states.len() - 1);
                    if let Some(active_slot) = state_output_slot(nodes, &states[active_idx]) {
                        copy_pose_slot(arena, active_slot, *out);
                        let delta = get_slot_root_motion(&slot_root_motion, active_slot);
                        set_slot_root_motion(slot_root_motion, *out, delta);
                        copy_slot_sampled_clips(slot_sampled_clips, active_slot, *out);
                    } else {
                        copy_rest_pose(ctx.skeleton, arena, *out);
                        set_slot_root_motion(slot_root_motion, *out, RootMotionDelta::default());
                        set_slot_sampled_clips(slot_sampled_clips, *out, Vec::new());
                    }
                }
            }

            // -----------------------------------------------------------------
            _ => return false,
        }
        true
    }
}
