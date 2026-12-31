//! Node evaluators for `RestPose`, `Clip`, `Blend2`, `Additive`, `BlendSpace1D`,
//! `BlendSpace2D`, `MontageSlot`, and `Output`.

use glam::Vec2;

use super::*;

impl Evaluation2D<'_, '_, '_, '_> {
    pub(crate) fn evaluate_non_channel(&mut self, node: &GraphNode2D) {
        match node {
            GraphNode2D::RestPose { out } => {
                self.arena
                    .slot_mut(*out)
                    .reset_to_rest(self.ctx.skeleton, self.ctx.skin, self.ctx.runtime_skin);
                set_slot_sampled_clips(&mut self.slot_sampled_clips, *out, Vec::new());
            }
            GraphNode2D::Clip {
                clip_id,
                loop_mode,
                speed,
                speed_param,
                cursor_offset,
                out,
            } => {
                let effective_speed = speed_param.map_or(*speed, |idx| self.params.float(idx));
                let rate = if effective_speed.is_finite() {
                    effective_speed
                } else {
                    *speed
                };
                let sample = self.sample_stateful_clip(*clip_id, *loop_mode, rate, *cursor_offset, *out);
                set_slot_sampled_clips(&mut self.slot_sampled_clips, *out, sample.into_iter().collect());
            }
            GraphNode2D::Blend2 {
                a,
                b,
                alpha,
                alpha_param,
                mask,
                out,
            } => {
                let w = alpha_param.map_or(*alpha, |idx| self.params.float(idx)).clamp(0.0, 1.0);
                self.arena
                    .ensure_scratch_slots(2, self.ctx.skeleton, self.ctx.skin, self.ctx.runtime_skin);
                {
                    let (slots, scratch) = (&self.arena.slots, &mut self.arena.scratch_slots);
                    scratch[0].copy_from(&slots[usize::from(*a)]);
                    scratch[1].copy_from(&slots[usize::from(*b)]);
                }
                {
                    let (slots, scratch) = (&mut self.arena.slots, &self.arena.scratch_slots);
                    blend_pose_slots(
                        self.ctx.skeleton,
                        &scratch[0],
                        &scratch[1],
                        w,
                        mask.as_ref(),
                        &mut slots[usize::from(*out)],
                    );
                }
                let beneath = if mask.is_some() { 1.0 } else { 1.0 - w };
                let clips = combine_weighted_sampled_clips(
                    &[
                        (get_slot_sampled_clips(&self.slot_sampled_clips, *a), beneath),
                        (get_slot_sampled_clips(&self.slot_sampled_clips, *b), w),
                    ],
                    false,
                );
                set_slot_sampled_clips(&mut self.slot_sampled_clips, *out, clips);
            }
            GraphNode2D::Additive {
                base,
                additive,
                alpha,
                alpha_param,
                mask,
                out,
            } => {
                let w = alpha_param.map_or(*alpha, |idx| self.params.float(idx)).clamp(0.0, 1.0);
                self.arena
                    .ensure_scratch_slots(2, self.ctx.skeleton, self.ctx.skin, self.ctx.runtime_skin);
                {
                    let (slots, scratch) = (&self.arena.slots, &mut self.arena.scratch_slots);
                    scratch[0].copy_from(&slots[usize::from(*base)]);
                    scratch[1].copy_from(&slots[usize::from(*additive)]);
                }
                {
                    let (slots, scratch) = (&mut self.arena.slots, &self.arena.scratch_slots);
                    additive_pose_slots(
                        self.ctx.skeleton,
                        &scratch[0],
                        &scratch[1],
                        w,
                        mask.as_ref(),
                        &mut slots[usize::from(*out)],
                    );
                }
                let clips = combine_weighted_sampled_clips(
                    &[
                        (get_slot_sampled_clips(&self.slot_sampled_clips, *base), 1.0),
                        (get_slot_sampled_clips(&self.slot_sampled_clips, *additive), w),
                    ],
                    false,
                );
                set_slot_sampled_clips(&mut self.slot_sampled_clips, *out, clips);
            }
            GraphNode2D::BlendSpace1D {
                entries,
                param,
                sync,
                out,
            } => self.evaluate_blend_space_1d(entries, *param, sync.as_ref(), *out),
            GraphNode2D::BlendSpace2D {
                entries,
                param_x,
                param_y,
                sync,
                out,
            } => self.evaluate_blend_space_2d(entries, *param_x, *param_y, sync.as_ref(), *out),
            GraphNode2D::MontageSlot {
                slot_name,
                source,
                mask,
                out,
            } => self.evaluate_montage_slot(slot_name, *source, mask.as_ref(), *out),
            GraphNode2D::Output { input } => {
                self.output_slot = Some(*input);
            }
            GraphNode2D::PlaybackChannel { .. } => {}
        }
    }

    fn sample_stateful_clip(
        &mut self,
        clip_id: AssetId,
        loop_mode: LoopMode,
        speed: f32,
        cursor_offset: u32,
        out: u8,
    ) -> Option<SampledClipRange2D> {
        let Some(clip) = resolve_clip_2d(self.ctx.asset_server, clip_id) else {
            self.arena
                .slot_mut(out)
                .reset_to_rest(self.ctx.skeleton, self.ctx.skin, self.ctx.runtime_skin);
            return None;
        };
        let prev = read_f32(self.state, cursor_offset);
        let next = prev + self.ctx.delta_time * speed;
        write_f32(self.state, cursor_offset, next);
        let (out_slot, touched) = self.arena.slot_and_touched_mut(out);
        sample_clip_2d_with_scratch(
            self.ctx.skeleton,
            &clip,
            prev,
            next,
            loop_mode,
            self.ctx.skin,
            self.ctx.runtime_skin,
            touched,
            out_slot,
        );
        Some(SampledClipRange2D {
            clip_id,
            previous_cursor: prev,
            cursor: next,
            loop_mode,
            weight: 1.0,
        })
    }

    fn evaluate_blend_space_1d(
        &mut self,
        entries: &[BlendEntry1D2D],
        param: u16,
        sync: Option<&SyncGroupConfig>,
        out: u8,
    ) {
        if entries.is_empty() {
            self.arena
                .slot_mut(out)
                .reset_to_rest(self.ctx.skeleton, self.ctx.skin, self.ctx.runtime_skin);
            set_slot_sampled_clips(&mut self.slot_sampled_clips, out, Vec::new());
            return;
        }
        let value = self.params.float(param);
        let mut sorted: Vec<&BlendEntry1D2D> = entries.iter().collect();
        sorted.sort_by(|a, b| a.position.total_cmp(&b.position));
        let last = sorted[sorted.len() - 1];

        let weighted: Vec<(AssetId, LoopMode, u32, f32)> =
            if let Some(entry) = sorted.iter().find(|e| value == e.position) {
                vec![(entry.clip_id, entry.loop_mode, entry.cursor_offset, 1.0)]
            } else if sorted.len() == 1 || value <= sorted[0].position {
                vec![(sorted[0].clip_id, sorted[0].loop_mode, sorted[0].cursor_offset, 1.0)]
            } else if value >= last.position {
                vec![(last.clip_id, last.loop_mode, last.cursor_offset, 1.0)]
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
                vec![
                    (lower.clip_id, lower.loop_mode, lower.cursor_offset, 1.0 - alpha),
                    (upper.clip_id, upper.loop_mode, upper.cursor_offset, alpha),
                ]
            };

        self.sample_weighted_entries(&weighted, sync, false, out);
    }

    fn evaluate_blend_space_2d(
        &mut self,
        entries: &[BlendEntry2D2D],
        param_x: u16,
        param_y: u16,
        sync: Option<&SyncGroupConfig>,
        out: u8,
    ) {
        if entries.is_empty() {
            self.arena
                .slot_mut(out)
                .reset_to_rest(self.ctx.skeleton, self.ctx.skin, self.ctx.runtime_skin);
            set_slot_sampled_clips(&mut self.slot_sampled_clips, out, Vec::new());
            return;
        }
        let position = Vec2::new(self.params.float(param_x), self.params.float(param_y));
        let weighted: Vec<(AssetId, LoopMode, u32, f32)> = if let Some(exact) = entries
            .iter()
            .find(|e| position == Vec2::new(e.position[0], e.position[1]))
        {
            vec![(exact.clip_id, exact.loop_mode, exact.cursor_offset, 1.0)]
        } else {
            entries
                .iter()
                .map(|e| {
                    let w = blend_space_2d_weight(position, Vec2::new(e.position[0], e.position[1]));
                    (e.clip_id, e.loop_mode, e.cursor_offset, w)
                })
                .collect()
        };

        self.sample_weighted_entries(&weighted, sync, true, out);
    }

    fn sample_weighted_entries(
        &mut self,
        weighted: &[(AssetId, LoopMode, u32, f32)],
        sync: Option<&SyncGroupConfig>,
        normalize_ranges: bool,
        out: u8,
    ) {
        let leader = sync.and_then(|_| weighted.iter().max_by(|a, b| a.3.total_cmp(&b.3)).copied());
        let leader_info = leader.map(|(clip_id, loop_mode, offset, _)| {
            let prev = read_f32(self.state, offset);
            let next = prev + self.ctx.delta_time;
            let clip = resolve_clip_2d(self.ctx.asset_server, clip_id);
            let time = clip
                .as_ref()
                .map(|c| wrap_clip_time_2d(next, c.duration(), loop_mode))
                .unwrap_or(next);
            (offset, prev, next, clip, time)
        });

        let entry_count = weighted.len();
        if entry_count == 0 {
            self.arena
                .slot_mut(out)
                .reset_to_rest(self.ctx.skeleton, self.ctx.skin, self.ctx.runtime_skin);
            set_slot_sampled_clips(&mut self.slot_sampled_clips, out, Vec::new());
            return;
        }
        self.arena
            .ensure_scratch_slots(entry_count + 1, self.ctx.skeleton, self.ctx.skin, self.ctx.runtime_skin);
        self.arena.scratch_weights.clear();
        let mut ranges: Vec<(Vec<SampledClipRange2D>, f32)> = Vec::with_capacity(entry_count);

        for (slot_idx, &(clip_id, loop_mode, offset, weight)) in weighted.iter().enumerate() {
            self.arena.scratch_weights.push(weight);
            let Some(clip) = resolve_clip_2d(self.ctx.asset_server, clip_id) else {
                self.arena.scratch_slots[slot_idx].reset_to_rest(
                    self.ctx.skeleton,
                    self.ctx.skin,
                    self.ctx.runtime_skin,
                );
                continue;
            };
            let (prev, next) = match (&leader_info, sync) {
                (Some((l_off, l_prev, l_next, _, _)), Some(_)) if *l_off == offset => (*l_prev, *l_next),
                (Some((_, _, _, Some(l_clip), l_time)), Some(sync_cfg)) => {
                    let prev = read_f32(self.state, offset);
                    let next = synced_follower_cursor(
                        prev,
                        *l_time,
                        l_clip.sync_markers(),
                        clip.sync_markers(),
                        l_clip.duration(),
                        clip.duration(),
                        sync_cfg.marker_based,
                    );
                    (prev, next)
                }
                _ => {
                    let prev = read_f32(self.state, offset);
                    (prev, prev + self.ctx.delta_time)
                }
            };
            write_f32(self.state, offset, next);
            {
                let (scratch_slots, touched) = (&mut self.arena.scratch_slots, &mut self.arena.touched_scratch);
                sample_clip_2d_with_scratch(
                    self.ctx.skeleton,
                    &clip,
                    prev,
                    next,
                    loop_mode,
                    self.ctx.skin,
                    self.ctx.runtime_skin,
                    touched,
                    &mut scratch_slots[slot_idx],
                );
            }
            ranges.push((
                vec![SampledClipRange2D {
                    clip_id,
                    previous_cursor: prev,
                    cursor: next,
                    loop_mode,
                    weight: 1.0,
                }],
                weight,
            ));
        }

        {
            let (slots, scratch_slots, scratch_weights) = (
                &mut self.arena.slots,
                &mut self.arena.scratch_slots,
                &self.arena.scratch_weights,
            );
            let (entry_poses, tail) = scratch_slots.split_at_mut(entry_count);
            weighted_blend_scratch_slots(
                self.ctx.skeleton,
                entry_poses,
                scratch_weights,
                &mut tail[0],
                &mut slots[usize::from(out)],
            );
        }
        let combined = combine_weighted_sampled_clips(&ranges, normalize_ranges || sync.is_some());
        set_slot_sampled_clips(&mut self.slot_sampled_clips, out, combined);
    }

    fn evaluate_montage_slot(
        &mut self,
        slot_name: &str,
        source: u8,
        mask: Option<&acacia_animation_core::BoneMask>,
        out: u8,
    ) {
        self.arena.copy_slot(source, out);
        let mut clips = get_slot_sampled_clips(&self.slot_sampled_clips, source);
        let samples = self
            .ctx
            .active_montages
            .and_then(|montages| montages.get(slot_name))
            .map_or(&[][..], Vec::as_slice);

        for sample in samples {
            let Some(clip) = resolve_clip_2d(self.ctx.asset_server, sample.clip_id) else {
                continue;
            };
            self.arena
                .ensure_scratch_slots(2, self.ctx.skeleton, self.ctx.skin, self.ctx.runtime_skin);
            {
                let (scratch_slots, touched) = (&mut self.arena.scratch_slots, &mut self.arena.touched_scratch);
                sample_clip_2d_with_scratch(
                    self.ctx.skeleton,
                    &clip,
                    sample.previous_cursor,
                    sample.cursor,
                    LoopMode::Once,
                    self.ctx.skin,
                    self.ctx.runtime_skin,
                    touched,
                    &mut scratch_slots[0],
                );
            }
            {
                let (slots, scratch_slots) = (&self.arena.slots, &mut self.arena.scratch_slots);
                scratch_slots[1].copy_from(&slots[usize::from(out)]);
            }
            {
                let (slots, scratch_slots) = (&mut self.arena.slots, &self.arena.scratch_slots);
                blend_pose_slots(
                    self.ctx.skeleton,
                    &scratch_slots[1],
                    &scratch_slots[0],
                    sample.weight,
                    mask,
                    &mut slots[usize::from(out)],
                );
            }
            let beneath = if mask.is_some() { 1.0 } else { 1.0 - sample.weight };
            let montage_clip = vec![SampledClipRange2D {
                clip_id: sample.clip_id,
                previous_cursor: sample.previous_cursor,
                cursor: sample.cursor,
                loop_mode: LoopMode::Once,
                weight: 1.0,
            }];
            clips = combine_weighted_sampled_clips(&[(clips, beneath), (montage_clip, sample.weight)], false);
        }
        set_slot_sampled_clips(&mut self.slot_sampled_clips, out, clips);
    }
}
