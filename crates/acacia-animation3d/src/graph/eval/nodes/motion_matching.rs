use super::*;

impl Evaluation<'_, '_, '_, '_> {
    /// `index` is the node's index in the graph.
    pub(super) fn evaluate_motion_matching(&mut self, node: &GraphNode, index: usize) -> bool {
        let Evaluation {
            state,
            runtime,
            params,
            arena,
            ctx,
            slot_root_motion,
            slot_sampled_clips,
            debug,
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
                // A database baked for another hierarchy is unbound: same as a missing one.
                let database =
                    resolve_motion_database(ctx.asset_server, *db_id).filter(|database| {
                        let bound = ctx
                            .sampling
                            .motion_database_matches(database, ctx.full_skeleton());
                        if !bound {
                            ctx.sampling
                                .report(ClipSampleError::MotionDatabaseSkeleton {
                                    database: *db_id,
                                    skeleton: database.schema.skeleton_id,
                                });
                        }
                        bound
                    });
                let Some(database) = database else {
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
                let previous_global = runtime
                    .as_deref()
                    .and_then(|runtime| runtime.previous_entity_global);
                let query = motion_query(
                    ctx,
                    &database.schema,
                    config,
                    params,
                    &reference_pose,
                    previous_reference,
                    previous_global,
                );
                let dimension = database.schema.dimension();

                let clip_offset = *state_offset + MOTION_MATCH_CLIP_OFFSET;
                let cursor_offset = *state_offset + MOTION_MATCH_CURSOR_OFFSET;
                let query_counter_offset = *state_offset + MOTION_MATCH_QUERY_COUNTER_OFFSET;
                let effective_query_rate = ctx
                    .motion_match_lod_config
                    .and_then(|lod| effective_query_rate(lod, ctx.motion_match_lod_level));
                let query_rate = effective_query_rate.unwrap_or_else(|| config.query_rate.max(1));
                let query_enabled =
                    ctx.motion_match_lod_config.is_none() || effective_query_rate.is_some();
                let query_period = u16::from(query_rate.max(1) - 1);
                let mut selected_clip_index = read_u16(state, clip_offset);
                let mut cursor = read_f32(state, cursor_offset);
                let stored_counter = read_u16(state, query_counter_offset);
                let selected_out_of_range = selected_clip_index as usize >= database.clips.len();
                let uninitialized =
                    stored_counter == 0 && selected_clip_index == 0 && cursor.abs() <= f32::EPSILON;
                // A countdown left by a coarser rate or a restored state never
                // outlasts the current rate. It counts frames, including those
                // the evaluation cadence skipped before this evaluation.
                let mut frames_until_query = stored_counter
                    .min(query_period)
                    .saturating_sub(ctx.frames_elapsed.saturating_sub(1));
                let mut switched_pose = false;
                // The request an asynchronous result completes, whose query the
                // result was computed on, and whether a consumed result was
                // accepted.
                let mut pending = None;
                let mut accepted = None;

                if query_enabled && (frames_until_query == 0 || selected_out_of_range) {
                    let previous_clip_index = selected_clip_index;
                    let previous_cursor = cursor;
                    let asynchronous = config.async_queries
                        && ctx.motion_match_async_queries.is_some()
                        && runtime.is_some();
                    let result = if asynchronous {
                        if let (Some(async_queries), Some(runtime)) =
                            (ctx.motion_match_async_queries, runtime.as_deref_mut())
                        {
                            let key = MotionMatchQueryKey {
                                entity: ctx.entity,
                                database_id: *db_id,
                                state_offset: *state_offset,
                            };
                            pending = runtime.pending_motion_queries.remove(state_offset);
                            let completed = pending.as_ref().and_then(|request| {
                                if request.query.len() != dimension {
                                    ctx.sampling.report(ClipSampleError::MotionQueryLength {
                                        database: *db_id,
                                        expected: dimension,
                                        found: request.query.len(),
                                    });
                                    return None;
                                }
                                async_queries.complete(key, &database, request)
                            });
                            let request = crate::motion_matching::async_query::MotionMatchRequest {
                                database_id: *db_id,
                                query: query.clone(),
                                tag_mask: 0,
                                config: config.clone(),
                            };
                            async_queries.request(key, database.clone(), &request);
                            runtime
                                .pending_motion_queries
                                .insert(*state_offset, request);
                            completed
                        } else {
                            query_database(&database, &query, 0, config)
                        }
                    } else {
                        query_database(&database, &query, 0, config)
                    };

                    if let Some(result) = result {
                        // An async result's own cost is against the previous boundary's
                        // query, so both frames are costed on the current one.
                        let should_accept = if selected_out_of_range || uninitialized {
                            true
                        } else if let Some(current_frame) =
                            nearest_frame(&database, selected_clip_index, cursor)
                        {
                            frame_cost(&database, current_frame, &query, config)
                                .zip(frame_cost(&database, result.frame, &query, config))
                                .map(|(current_cost, result_cost)| {
                                    current_cost - result_cost >= config.change_threshold
                                })
                                .unwrap_or(true)
                        } else {
                            true
                        };
                        accepted = Some(should_accept);

                        if should_accept {
                            selected_clip_index = result.clip_index;
                            cursor = result.time;
                            switched_pose = selected_out_of_range
                                || (!uninitialized
                                    && (previous_clip_index != selected_clip_index
                                        || (previous_cursor - cursor).abs() > 1e-3));
                        }
                        frames_until_query = query_period;
                    } else if asynchronous {
                        frames_until_query = query_period;
                    } else {
                        frames_until_query = 0;
                    }
                } else if frames_until_query > 0 {
                    frames_until_query = frames_until_query.saturating_sub(1);
                }
                // A selection no query replaced plays the first clip.
                if selected_clip_index as usize >= database.clips.len()
                    && !database.clips.is_empty()
                {
                    selected_clip_index = 0;
                    cursor = 0.0;
                }

                let Some(clip) = database.clips.get(selected_clip_index as usize).copied() else {
                    set_slot_root_motion(slot_root_motion, *out, RootMotionDelta::default());
                    set_slot_sampled_clips(slot_sampled_clips, *out, Vec::new());
                    return true;
                };
                let next_cursor = cursor + ctx.delta_time;
                let sample = sample_clip_at_cursor(
                    clip,
                    ClipSampler::Cursor(cursor_offset),
                    cursor,
                    next_cursor,
                    ctx,
                    arena.slot_mut(*out),
                );
                // A clip that fails to sample keeps its selection and, as
                // `SampleClip` does, its cursor.
                let sampled = sample.range.is_some();
                let stored_cursor = if sampled { next_cursor } else { cursor };
                write_u16(state, clip_offset, selected_clip_index);
                write_f32(state, cursor_offset, stored_cursor);
                write_u16(state, query_counter_offset, frames_until_query);
                if let Some(debug) = debug.as_deref_mut() {
                    let consumed = accepted.map(|accepted| {
                        let (features, tag_mask, config) = match &pending {
                            Some(request) => {
                                (request.query.as_slice(), request.tag_mask, &request.config)
                            }
                            None => (query.as_slice(), 0, config),
                        };
                        ConsumedQuery {
                            database: &database,
                            features,
                            tag_mask,
                            config,
                            accepted,
                        }
                    });
                    let entry = MotionMatchDebug {
                        node: index as u16,
                        database: *db_id,
                        clip_index: selected_clip_index,
                        cursor: stored_cursor,
                        query: None,
                    };
                    debug.record_motion_match(entry, consumed, ctx.delta_time);
                }
                if !sampled {
                    set_slot_root_motion(slot_root_motion, *out, RootMotionDelta::default());
                    set_slot_sampled_clips(slot_sampled_clips, *out, Vec::new());
                    return true;
                }
                if let Some(runtime) = runtime.as_deref_mut()
                    && (switched_pose
                        || runtime
                            .motion_match_inertializers
                            .contains_key(state_offset))
                {
                    let entry = runtime
                        .motion_match_inertializers
                        .entry(*state_offset)
                        .or_insert_with(|| InertializeRuntimeState::new(ctx.skeleton.bone_count));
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
                set_slot_root_motion(slot_root_motion, *out, sample.delta);
                set_slot_sampled_clips(
                    slot_sampled_clips,
                    *out,
                    sample.range.into_iter().collect(),
                );
            }
            _ => return false,
        }
        true
    }
}
