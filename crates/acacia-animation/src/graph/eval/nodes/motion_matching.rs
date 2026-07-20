use super::*;

impl Evaluation<'_, '_, '_, '_> {
    pub(super) fn evaluate_motion_matching(&mut self, node: &GraphNode) -> bool {
        let Evaluation {
            state,
            runtime,
            arena,
            ctx,
            ref mut slot_root_motion,
            ref mut slot_sampled_clips,
            ..
        } = self;
        match node {
            GraphNode::MotionMatch {
                db_id,
                config,
                state_offset,
                out,
            } => {
                copy_rest_pose(ctx.skeleton, arena, *out);
                let Some(database) = resolve_motion_database(ctx.asset_server, *db_id) else {
                    set_slot_root_motion(slot_root_motion, *out, RootMotionDelta::default());
                    set_slot_sampled_clips(slot_sampled_clips, *out, Vec::new());
                    return true;
                };
                let reference_pose = runtime
                    .as_deref()
                    .and_then(|runtime| runtime.previous_output_pose.as_ref())
                    .cloned()
                    .unwrap_or_else(|| PoseBuffer::from_rest_pose(ctx.skeleton));
                let previous_reference = runtime
                    .as_deref()
                    .and_then(|runtime| runtime.previous_previous_output_pose.as_ref());
                let pose_query = extract_runtime_pose_feature(
                    ctx.skeleton,
                    &reference_pose,
                    previous_reference,
                    ctx.delta_time,
                );
                let previous_global = runtime
                    .as_deref()
                    .and_then(|runtime| runtime.previous_entity_global);
                let trajectory_query = extract_runtime_trajectory_feature(
                    ctx.entity_global,
                    previous_global,
                    ctx.delta_time,
                );

                let clip_offset = *state_offset + MOTION_MATCH_CLIP_OFFSET;
                let cursor_offset = *state_offset + MOTION_MATCH_CURSOR_OFFSET;
                let query_counter_offset = *state_offset + MOTION_MATCH_QUERY_COUNTER_OFFSET;
                let mut selected_clip_index = read_u16(state, clip_offset);
                let mut cursor = read_f32(state, cursor_offset);
                let mut frames_until_query = read_u16(state, query_counter_offset);
                let selected_out_of_range = selected_clip_index as usize >= database.clip_ids.len();
                if selected_out_of_range && config.async_queries && !database.clip_ids.is_empty() {
                    selected_clip_index = 0;
                    cursor = 0.0;
                }
                let selected_out_of_range = selected_clip_index as usize >= database.clip_ids.len();
                let uninitialized = frames_until_query == 0
                    && selected_clip_index == 0
                    && cursor.abs() <= f32::EPSILON;
                let mut switched_pose = false;
                let effective_query_rate = ctx
                    .motion_match_lod_config
                    .and_then(|lod| effective_query_rate(lod, ctx.motion_match_lod_level));
                let query_rate = effective_query_rate.unwrap_or_else(|| config.query_rate.max(1));
                let query_enabled =
                    ctx.motion_match_lod_config.is_none() || effective_query_rate.is_some();

                if query_enabled && (frames_until_query == 0 || selected_out_of_range) {
                    let previous_clip_index = selected_clip_index;
                    let previous_cursor = cursor;
                    let result = if config.async_queries {
                        if let Some(async_queries) = ctx.motion_match_async_queries {
                            let key = MotionMatchQueryKey {
                                entity: ctx.entity,
                                database_id: *db_id,
                                state_offset: *state_offset,
                            };
                            let completed = async_queries.poll_completed(key);
                            if completed.is_none() {
                                async_queries.request(
                                    key,
                                    database.clone(),
                                    pose_query.clone(),
                                    trajectory_query.clone(),
                                    0,
                                    config.clone(),
                                );
                            }
                            completed
                        } else {
                            query_database(&database, &pose_query, &trajectory_query, 0, config)
                        }
                    } else {
                        query_database(&database, &pose_query, &trajectory_query, 0, config)
                    };

                    if let Some(result) = result {
                        let should_accept = if selected_out_of_range || uninitialized {
                            true
                        } else if let Some(current_frame) =
                            nearest_motion_frame(&database, selected_clip_index, cursor)
                        {
                            motion_frame_cost(
                                &database,
                                current_frame,
                                &pose_query,
                                &trajectory_query,
                                config,
                            )
                            .map(|current_cost| {
                                current_cost - result.cost >= config.change_threshold
                            })
                            .unwrap_or(true)
                        } else {
                            true
                        };

                        if should_accept {
                            selected_clip_index = result.clip_index;
                            cursor = result.time;
                            switched_pose = selected_out_of_range
                                || (!uninitialized
                                    && (previous_clip_index != selected_clip_index
                                        || (previous_cursor - cursor).abs() > 1e-3));
                        }
                        frames_until_query = query_rate.max(1).saturating_sub(1) as u16;
                    } else {
                        frames_until_query = 0;
                    }
                } else if frames_until_query > 0 {
                    frames_until_query = frames_until_query.saturating_sub(1);
                }

                let Some(clip_id) = database.clip_ids.get(selected_clip_index as usize).copied()
                else {
                    set_slot_root_motion(slot_root_motion, *out, RootMotionDelta::default());
                    set_slot_sampled_clips(slot_sampled_clips, *out, Vec::new());
                    return true;
                };
                let Some(clip) = resolve_clip_asset(ctx.asset_server, clip_id) else {
                    set_slot_root_motion(slot_root_motion, *out, RootMotionDelta::default());
                    set_slot_sampled_clips(slot_sampled_clips, *out, Vec::new());
                    return true;
                };
                let next_cursor = cursor + ctx.delta_time;
                let sample_time = clip.wrap_time(next_cursor);
                clip.sample(sample_time, ctx.skeleton, arena.slot_mut(*out));
                if let Some(runtime) = runtime.as_deref_mut() {
                    if switched_pose
                        || runtime
                            .motion_match_inertializers
                            .contains_key(state_offset)
                    {
                        let entry = runtime
                            .motion_match_inertializers
                            .entry(*state_offset)
                            .or_insert_with(|| {
                                InertializeRuntimeState::new(ctx.skeleton.bone_count)
                            });
                        entry.ensure_bone_count(ctx.skeleton.bone_count);
                        if switched_pose && config.inertialize_duration > 0.0 {
                            entry.inertialization.onset(
                                &reference_pose,
                                arena.slot(*out),
                                config.inertialize_duration,
                                ctx.delta_time,
                            );
                            entry.previous_target = Some(arena.slot(*out).clone());
                        }
                        entry.inertialization.apply(arena.slot_mut(*out));
                        entry.inertialization.tick(ctx.delta_time);
                        if !entry.inertialization.is_active() && !switched_pose {
                            runtime.motion_match_inertializers.remove(state_offset);
                        }
                    }
                }
                write_u16(state, clip_offset, selected_clip_index);
                write_f32(state, cursor_offset, next_cursor);
                write_u16(state, query_counter_offset, frames_until_query);
                set_slot_root_motion(
                    slot_root_motion,
                    *out,
                    clip_root_motion_delta(&clip, cursor, next_cursor),
                );
                set_slot_sampled_clips(
                    slot_sampled_clips,
                    *out,
                    vec![SampledClipRange {
                        clip_id,
                        previous_cursor: cursor,
                        cursor: next_cursor,
                        weight: 1.0,
                    }],
                );
            }
            _ => return false,
        }
        true
    }
}
