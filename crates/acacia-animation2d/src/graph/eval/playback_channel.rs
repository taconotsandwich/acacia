//! Playback channel node evaluation: commands (`PlayNow`, `Then`, `Stop`),
//! `Seek` with `AnimationSeekEvents`, `Ease` crossfades, and `PlaybackTable`
//! outcome reporting.

use acacia_animation_core::{
    AnimationRestart, AnimationSeekEvents, AnimationSync, FollowOnOptions, LoopMode, MAX_FOLLOW_ONS, PlayStateOptions,
};
use acacia_core::playback::{PlaybackContribution, PlaybackHandle, PlaybackResult};

use super::super::channel::{ChannelCommand2D, ChannelPlayback2D, FollowOn2D, PlayChannel2D, PlaybackOutcome2D};
use super::*;

struct ChannelNode2D<'graph> {
    id: u32,
    states: &'graph [State2D],
    offset: u32,
    first: usize,
}

impl ChannelNode2D<'_> {
    fn read(&self, blob: &[u8], field: u32) -> usize {
        usize::from(read_u16(blob, self.offset + field)).min(self.states.len() - 1)
    }

    fn in_transition(&self, blob: &[u8]) -> bool {
        let target = read_u16(blob, self.offset + CHANNEL_TARGET_OFFSET);
        target != PLAYBACK_CHANNEL_NO_TARGET_2D
            && read_f32(blob, self.offset + CHANNEL_DURATION_OFFSET) > 0.0
            && usize::from(target) < self.states.len()
    }

    fn settle(&self, blob: &mut [u8], state: u16) {
        let off = self.offset;
        write_u16(blob, off + CHANNEL_CURRENT_OFFSET, state);
        write_u16(blob, off + CHANNEL_PREVIOUS_OFFSET, state);
        write_u16(blob, off + CHANNEL_TARGET_OFFSET, PLAYBACK_CHANNEL_NO_TARGET_2D);
        write_f32(blob, off + CHANNEL_ELAPSED_OFFSET, 0.0);
        write_f32(blob, off + CHANNEL_DURATION_OFFSET, 0.0);
    }

    fn begin(&self, blob: &mut [u8], previous: usize, target: u16, duration: f32) {
        let off = self.offset;
        write_u16(blob, off + CHANNEL_PREVIOUS_OFFSET, previous as u16);
        write_u16(blob, off + CHANNEL_TARGET_OFFSET, target);
        write_f32(blob, off + CHANNEL_ELAPSED_OFFSET, 0.0);
        write_f32(blob, off + CHANNEL_DURATION_OFFSET, duration);
    }
}

impl Evaluation2D<'_, '_, '_, '_> {
    pub(crate) fn evaluate_playback_channel(&mut self, graph_node: &GraphNode2D, first: usize) {
        let GraphNode2D::PlaybackChannel {
            id,
            states,
            state_offset,
            out,
        } = graph_node
        else {
            return;
        };
        if states.is_empty() {
            self.arena
                .slot_mut(*out)
                .reset_to_rest(self.ctx.skeleton, self.ctx.skin, self.ctx.runtime_skin);
            set_slot_sampled_clips(&mut self.slot_sampled_clips, *out, Vec::new());
            return;
        }
        let node = ChannelNode2D {
            id: *id,
            states,
            offset: *state_offset,
            first,
        };

        self.apply_seek(&node);
        if node.in_transition(self.state) {
            let previous = node.read(self.state, CHANNEL_PREVIOUS_OFFSET);
            let target = node.read(self.state, CHANNEL_TARGET_OFFSET);
            if previous != target && self.frozen(&node).is_none() {
                self.run_state(&node, previous);
            }
            self.run_state(&node, target);
        } else {
            let current = node.read(self.state, CHANNEL_CURRENT_OFFSET);
            self.run_state(&node, current);
        }

        self.decide(&node);
        if node.in_transition(self.state) {
            self.blend_transition(&node, *out);
        } else {
            self.show_current(&node, *out);
        }
        self.finish_channel(&node);
    }

    fn channel(&self, node: &ChannelNode2D<'_>) -> Option<&PlayChannel2D> {
        self.runtime.as_deref()?.playback_channels.get(&node.id)
    }

    fn channel_mut(&mut self, node: &ChannelNode2D<'_>) -> Option<(&mut PlayChannel2D, &mut Vec<PlaybackOutcome2D>)> {
        let runtime = self.runtime.as_deref_mut()?;
        let channel = runtime.playback_channels.get_mut(&node.id)?;
        Some((channel, &mut runtime.playback_outcomes))
    }

    fn shown_state(&self, node: &ChannelNode2D<'_>) -> usize {
        if node.in_transition(self.state) {
            node.read(self.state, CHANNEL_TARGET_OFFSET)
        } else {
            node.read(self.state, CHANNEL_CURRENT_OFFSET)
        }
    }

    fn apply_seek(&mut self, node: &ChannelNode2D<'_>) {
        let Some(seek) = self.channel_mut(node).and_then(|(ch, _)| ch.seek.take()) else {
            return;
        };
        if usize::from(seek.state) != self.shown_state(node) {
            return;
        }
        let owned = &node.states[usize::from(seek.state)];
        if let Some(range) = state_nodes(self.nodes, owned, node.first) {
            self.place_clips(range, seek.normalized.clamp(0.0, 1.0));
            if seek.events == AnimationSeekEvents::Silent
                && let Some(runtime) = self.runtime.as_deref_mut()
            {
                runtime.silence_tags = true;
            }
        }
    }

    fn place_clips(&mut self, range: std::ops::Range<usize>, normalized: f32) {
        for node in &self.nodes[range] {
            match node {
                GraphNode2D::Clip {
                    clip_id, cursor_offset, ..
                } => self.place_clip(*clip_id, *cursor_offset, normalized),
                GraphNode2D::BlendSpace1D { entries, .. } => {
                    for entry in entries {
                        self.place_clip(entry.clip_id, entry.cursor_offset, normalized);
                    }
                }
                GraphNode2D::BlendSpace2D { entries, .. } => {
                    for entry in entries {
                        self.place_clip(entry.clip_id, entry.cursor_offset, normalized);
                    }
                }
                _ => {}
            }
        }
    }

    fn place_clip(&mut self, clip_id: AssetId, offset: u32, normalized: f32) {
        if let Some(clip) = resolve_clip_2d(self.ctx.asset_server, clip_id) {
            write_f32(self.state, offset, normalized * clip.duration());
        }
    }

    fn decide(&mut self, node: &ChannelNode2D<'_>) {
        if self.channel(node).is_none() {
            return;
        }
        if let Some(active) = self.channel(node).and_then(|ch| ch.active)
            && usize::from(active.state) >= node.states.len()
            && let Some((ch, outcomes)) = self.channel_mut(node)
        {
            ch.end_active(PlaybackResult::TargetLost, outcomes);
        }

        while let Some(command) = self.next_command(node) {
            match command {
                ChannelCommand2D::PlayNow { handle, state, options } => self.apply_play(node, handle, state, options),
                ChannelCommand2D::Then {
                    predecessor,
                    handle,
                    state,
                    options,
                } => self.apply_then(node, predecessor, handle, state, options),
                ChannelCommand2D::Stop { handle } => self.apply_stop(node, handle),
            }
        }
        self.start_follow_on(node);
    }

    fn next_command(&mut self, node: &ChannelNode2D<'_>) -> Option<ChannelCommand2D> {
        let (ch, _) = self.channel_mut(node)?;
        (!ch.commands.is_empty()).then(|| ch.commands.remove(0))
    }

    fn apply_play(&mut self, node: &ChannelNode2D<'_>, handle: PlaybackHandle, state: u16, options: PlayStateOptions) {
        let known = usize::from(state) < node.states.len();
        let Some((ch, outcomes)) = self.channel_mut(node) else {
            return;
        };
        if !known {
            outcomes.push(PlaybackOutcome2D::Finished(handle, PlaybackResult::Rejected));
            return;
        }
        ch.cancel_follow_ons(0, outcomes);
        self.hand_over(node, handle, state, options);
    }

    fn hand_over(&mut self, node: &ChannelNode2D<'_>, handle: PlaybackHandle, state: u16, options: PlayStateOptions) {
        let continued = options.restart == AnimationRestart::Continue && usize::from(state) == self.shown_state(node);
        if !continued {
            let time = match options.sync {
                AnimationSync::None => None,
                AnimationSync::NormalizedTime => self.synced_time(node),
            };
            self.go_to(node, state, options.fade, time);
        }
        let fading = !continued && options.fade > 0.0;
        let Some((ch, outcomes)) = self.channel_mut(node) else {
            return;
        };
        if let Some(previous) = ch.active.take() {
            outcomes.push(PlaybackOutcome2D::Finished(
                previous.handle,
                PlaybackResult::Interrupted,
            ));
            if fading {
                ch.push_outgoing(previous.handle, outcomes);
            } else {
                outcomes.push(PlaybackOutcome2D::Contribution(
                    previous.handle,
                    PlaybackContribution::None,
                ));
            }
        }
        if !continued {
            ch.fade_curve = options.curve;
            if !fading {
                ch.clear_outgoing(outcomes);
            }
        }
        ch.active = Some(ChannelPlayback2D {
            handle,
            state,
            ended: false,
        });
        outcomes.push(PlaybackOutcome2D::Contribution(handle, PlaybackContribution::Active));
    }

    fn synced_time(&self, node: &ChannelNode2D<'_>) -> Option<f32> {
        let slot = state_output_slot(self.nodes, &node.states[self.shown_state(node)])?;
        let clips = self.slot_sampled_clips.get(usize::from(slot))?;
        let heaviest = clips
            .iter()
            .fold(None, |best: Option<&SampledClipRange2D>, clip| match best {
                Some(b) if b.weight >= clip.weight => Some(b),
                _ => Some(clip),
            })?;
        let clip = resolve_clip_2d(self.ctx.asset_server, heaviest.clip_id).filter(|c| c.duration() > 0.0)?;
        Some(wrap_clip_time_2d(heaviest.previous_cursor, clip.duration(), heaviest.loop_mode) / clip.duration())
    }

    fn apply_then(
        &mut self,
        node: &ChannelNode2D<'_>,
        predecessor: PlaybackHandle,
        handle: PlaybackHandle,
        state: u16,
        options: FollowOnOptions,
    ) {
        let known = usize::from(state) < node.states.len();
        let Some((ch, outcomes)) = self.channel_mut(node) else {
            return;
        };
        let last = match ch.follow_ons.last() {
            Some(follow) => Some(follow.handle),
            None => ch.active.filter(|a| !a.ended).map(|a| a.handle),
        };
        if known && last == Some(predecessor) && ch.follow_ons.len() < MAX_FOLLOW_ONS {
            ch.follow_ons.push(FollowOn2D { handle, state, options });
        } else {
            outcomes.push(PlaybackOutcome2D::Finished(handle, PlaybackResult::Rejected));
        }
    }

    fn apply_stop(&mut self, node: &ChannelNode2D<'_>, handle: PlaybackHandle) {
        let Some((ch, outcomes)) = self.channel_mut(node) else {
            return;
        };
        if ch.active.is_some_and(|a| a.handle == handle) {
            ch.end_active(PlaybackResult::Cancelled, outcomes);
        } else if let Some(idx) = ch.follow_on_index(handle) {
            ch.cancel_follow_ons(idx, outcomes);
        }
    }

    fn start_follow_on(&mut self, node: &ChannelNode2D<'_>) {
        let Some(ch) = self.channel(node) else {
            return;
        };
        let Some(active) = ch.active.filter(|a| !a.ended) else {
            return;
        };
        let early_fade = ch.follow_ons.first().map_or(0.0, |f| f.options.early_fade);
        let Some(owned) = node.states.get(usize::from(active.state)) else {
            return;
        };
        let due = self.state_clip_ended(owned)
            || (early_fade > 0.0 && self.state_clip_remaining(owned).is_some_and(|rem| rem <= early_fade));
        if !due {
            return;
        }
        let Some((ch, outcomes)) = self.channel_mut(node) else {
            return;
        };
        ch.active = Some(ChannelPlayback2D { ended: true, ..active });
        outcomes.push(PlaybackOutcome2D::Finished(active.handle, PlaybackResult::Completed));
        if ch.follow_ons.is_empty() {
            return;
        }
        let follow = ch.follow_ons.remove(0);
        if usize::from(follow.state) >= node.states.len() {
            outcomes.push(PlaybackOutcome2D::Finished(follow.handle, PlaybackResult::TargetLost));
            ch.cancel_follow_ons(0, outcomes);
            return;
        }
        let options = PlayStateOptions {
            fade: follow.options.fade,
            curve: follow.options.curve,
            sync: follow.options.sync,
            ..PlayStateOptions::default()
        };
        self.hand_over(node, follow.handle, follow.state, options);
    }

    fn state_clip_ended(&self, state: &State2D) -> bool {
        let Some(GraphNode2D::Clip {
            clip_id,
            loop_mode,
            cursor_offset,
            ..
        }) = state.pose.and_then(|idx| self.nodes.get(usize::from(idx)))
        else {
            return false;
        };
        if *loop_mode != LoopMode::Once || (*cursor_offset as usize) + 4 > self.state.len() {
            return false;
        }
        let Some(clip) = resolve_clip_2d(self.ctx.asset_server, *clip_id) else {
            return false;
        };
        clip.duration() > 0.0 && read_f32(self.state, *cursor_offset) >= clip.duration()
    }

    fn state_clip_remaining(&self, state: &State2D) -> Option<f32> {
        let GraphNode2D::Clip {
            clip_id,
            loop_mode,
            speed,
            speed_param,
            cursor_offset,
            ..
        } = self.nodes.get(usize::from(state.pose?))?
        else {
            return None;
        };
        if *loop_mode != LoopMode::Once || (*cursor_offset as usize) + 4 > self.state.len() {
            return None;
        }
        let clip = resolve_clip_2d(self.ctx.asset_server, *clip_id)?;
        let rate = speed_param.map_or(*speed, |idx| self.params.float(idx));
        (clip.duration() > 0.0 && rate > 0.0).then(|| (clip.duration() - read_f32(self.state, *cursor_offset)) / rate)
    }

    fn go_to(&mut self, node: &ChannelNode2D<'_>, target: u16, duration: f32, time: Option<f32>) {
        if duration > 0.0 {
            let (previous, left) = if node.in_transition(self.state) {
                let shown = self.shown_pose(node);
                (node.read(self.state, CHANNEL_TARGET_OFFSET), shown)
            } else {
                let current = node.read(self.state, CHANNEL_CURRENT_OFFSET);
                let left = if usize::from(target) == current {
                    self.state_pose(node, current)
                } else {
                    None
                };
                (current, left)
            };
            self.freeze(node, left);
            node.begin(self.state, previous, target, duration);
        } else {
            node.settle(self.state, target);
            self.freeze(node, None);
        }
        self.enter(node, usize::from(target), time);
    }

    fn blend_transition(&mut self, node: &ChannelNode2D<'_>, out: u8) {
        let elapsed_offset = node.offset + CHANNEL_ELAPSED_OFFSET;
        let duration = read_f32(self.state, node.offset + CHANNEL_DURATION_OFFSET);
        let elapsed = (read_f32(self.state, elapsed_offset) + self.ctx.delta_time).min(duration);
        write_f32(self.state, elapsed_offset, elapsed);
        let alpha = self.fade_alpha(node, elapsed, duration);

        let previous = node.read(self.state, CHANNEL_PREVIOUS_OFFSET);
        let target = node.read(self.state, CHANNEL_TARGET_OFFSET);
        let previous_slot = match self.frozen(node) {
            Some(_) => None,
            None => state_output_slot(self.nodes, &node.states[previous]),
        };
        let target_slot = state_output_slot(self.nodes, &node.states[target]);

        let from = self.frozen(node).cloned().or_else(|| self.state_pose(node, previous));
        let to = self.state_pose(node, target);
        let weight = match (from, to) {
            (Some(a), Some(b)) => {
                blend_pose_slots(self.ctx.skeleton, &a, &b, alpha, None, self.arena.slot_mut(out));
                alpha
            }
            (Some(a), None) => {
                *self.arena.slot_mut(out) = a;
                0.0
            }
            (None, Some(b)) => {
                *self.arena.slot_mut(out) = b;
                1.0
            }
            (None, None) => {
                self.arena
                    .slot_mut(out)
                    .reset_to_rest(self.ctx.skeleton, self.ctx.skin, self.ctx.runtime_skin);
                set_slot_sampled_clips(&mut self.slot_sampled_clips, out, Vec::new());
                if elapsed >= duration {
                    node.settle(self.state, target as u16);
                    self.freeze(node, None);
                }
                return;
            }
        };

        let clips = |slot: Option<u8>| {
            slot.map(|s| get_slot_sampled_clips(&self.slot_sampled_clips, s))
                .unwrap_or_default()
        };
        let samples = combine_weighted_sampled_clips(
            &[(clips(previous_slot), 1.0 - weight), (clips(target_slot), weight)],
            false,
        );
        set_slot_sampled_clips(&mut self.slot_sampled_clips, out, samples);

        if elapsed >= duration {
            node.settle(self.state, target as u16);
            self.freeze(node, None);
        }
    }

    fn show_current(&mut self, node: &ChannelNode2D<'_>, out: u8) {
        let current = node.read(self.state, CHANNEL_CURRENT_OFFSET);
        if let Some(slot) = state_output_slot(self.nodes, &node.states[current]) {
            self.arena.copy_slot(slot, out);
            let samples = get_slot_sampled_clips(&self.slot_sampled_clips, slot);
            set_slot_sampled_clips(&mut self.slot_sampled_clips, out, samples);
        } else {
            self.arena
                .slot_mut(out)
                .reset_to_rest(self.ctx.skeleton, self.ctx.skin, self.ctx.runtime_skin);
            set_slot_sampled_clips(&mut self.slot_sampled_clips, out, Vec::new());
        }
    }

    fn run_state(&mut self, node: &ChannelNode2D<'_>, index: usize) {
        if let Some(range) = node
            .states
            .get(index)
            .and_then(|state| state_nodes(self.nodes, state, node.first))
        {
            self.run(range);
        }
    }

    fn enter(&mut self, node: &ChannelNode2D<'_>, index: usize, time: Option<f32>) {
        let Some(range) = node
            .states
            .get(index)
            .and_then(|state| state_nodes(self.nodes, state, node.first))
        else {
            return;
        };
        for owned_node in &self.nodes[range.clone()] {
            reset_node_state(owned_node, self.state);
            if let Some(runtime) = self.runtime.as_deref_mut() {
                runtime.reset_node(owned_node);
            }
        }
        if let Some(t) = time {
            self.place_clips(range.clone(), t);
        }
        self.run(range);
    }

    fn frozen(&self, node: &ChannelNode2D<'_>) -> Option<&PoseSlot2D> {
        self.runtime.as_deref()?.channel_fade_poses.get(&node.offset)
    }

    fn freeze(&mut self, node: &ChannelNode2D<'_>, snapshot: Option<PoseSlot2D>) {
        let Some(runtime) = self.runtime.as_deref_mut() else {
            return;
        };
        match snapshot {
            Some(pose) => {
                runtime.channel_fade_poses.insert(node.offset, pose);
            }
            None => {
                runtime.channel_fade_poses.remove(&node.offset);
            }
        }
    }

    fn state_pose(&self, node: &ChannelNode2D<'_>, index: usize) -> Option<PoseSlot2D> {
        let slot = state_output_slot(self.nodes, &node.states[index])?;
        Some(self.arena.slot(slot).clone())
    }

    fn shown_pose(&self, node: &ChannelNode2D<'_>) -> Option<PoseSlot2D> {
        let duration = read_f32(self.state, node.offset + CHANNEL_DURATION_OFFSET);
        let elapsed = read_f32(self.state, node.offset + CHANNEL_ELAPSED_OFFSET);
        let alpha = self.fade_alpha(node, elapsed, duration);
        let previous = node.read(self.state, CHANNEL_PREVIOUS_OFFSET);
        let target = node.read(self.state, CHANNEL_TARGET_OFFSET);
        let from = self.frozen(node).cloned().or_else(|| self.state_pose(node, previous));
        let to = self.state_pose(node, target);
        match (from, to) {
            (Some(a), Some(b)) => {
                let mut pose = PoseSlot2D::from_rest_pose(self.ctx.skeleton, self.ctx.skin, self.ctx.runtime_skin);
                blend_pose_slots(self.ctx.skeleton, &a, &b, alpha, None, &mut pose);
                Some(pose)
            }
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }

    fn fade_alpha(&self, node: &ChannelNode2D<'_>, elapsed: f32, duration: f32) -> f32 {
        let alpha = if duration > 0.0 {
            (elapsed / duration).clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.channel(node).map_or(alpha, |ch| ch.fade_curve.evaluate(alpha))
    }

    fn finish_channel(&mut self, node: &ChannelNode2D<'_>) {
        if node.in_transition(self.state) {
            return;
        }
        let Some((ch, outcomes)) = self.channel_mut(node) else {
            return;
        };
        ch.clear_outgoing(outcomes);
        if ch.is_idle()
            && let Some(runtime) = self.runtime.as_deref_mut()
        {
            runtime.playback_channels.remove(&node.id);
        }
    }
}
