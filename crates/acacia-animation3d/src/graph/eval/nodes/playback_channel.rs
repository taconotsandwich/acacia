use super::*;

mod play;

/// A playback channel node and where its fields live in the state blob.
struct ChannelNode<'graph> {
    /// The node's authored id, which names it to requests.
    id: u32,
    states: &'graph [State],
    offset: u32,
    /// The index of the first node its states own.
    first: usize,
}

impl ChannelNode<'_> {
    /// The state index stored at `field`, clamped to a valid state.
    fn read(&self, blob: &[u8], field: u32) -> usize {
        usize::from(read_u16(blob, self.offset + field)).min(self.states.len() - 1)
    }

    fn in_transition(&self, blob: &[u8]) -> bool {
        let target = read_u16(blob, self.offset + PLAYBACK_CHANNEL_TARGET_OFFSET);
        target != PLAYBACK_CHANNEL_NO_TARGET
            && read_f32(blob, self.offset + PLAYBACK_CHANNEL_DURATION_OFFSET) > 0.0
            && usize::from(target) < self.states.len()
    }

    /// Shows `state` with no transition running.
    fn settle(&self, blob: &mut [u8], state: u16) {
        let offset = self.offset;
        write_u16(blob, offset + PLAYBACK_CHANNEL_CURRENT_OFFSET, state);
        write_u16(blob, offset + PLAYBACK_CHANNEL_PREVIOUS_OFFSET, state);
        write_u16(
            blob,
            offset + PLAYBACK_CHANNEL_TARGET_OFFSET,
            PLAYBACK_CHANNEL_NO_TARGET,
        );
        write_f32(blob, offset + PLAYBACK_CHANNEL_ELAPSED_OFFSET, 0.0);
        write_f32(blob, offset + PLAYBACK_CHANNEL_DURATION_OFFSET, 0.0);
    }

    /// Starts a transition to `target`, blending from state `previous`.
    fn begin(&self, blob: &mut [u8], previous: usize, target: u16, duration: f32) {
        let offset = self.offset;
        write_u16(
            blob,
            offset + PLAYBACK_CHANNEL_PREVIOUS_OFFSET,
            previous as u16,
        );
        write_u16(blob, offset + PLAYBACK_CHANNEL_TARGET_OFFSET, target);
        write_f32(blob, offset + PLAYBACK_CHANNEL_ELAPSED_OFFSET, 0.0);
        write_f32(blob, offset + PLAYBACK_CHANNEL_DURATION_OFFSET, duration);
    }
}

/// The normalized times of the states a channel shows, read before it blends.
enum ShownTimes {
    Settled(Option<f32>),
    /// The previous state's, then the target's.
    Transition(Option<f32>, Option<f32>),
}

impl Evaluation<'_, '_, '_, '_> {
    /// Runs the states the channel shows, applies what was asked of it and
    /// shows the result. `first` is the index of the first node its states own.
    pub(super) fn evaluate_playback_channel(&mut self, graph_node: &GraphNode, first: usize) {
        let GraphNode::PlaybackChannel {
            id,
            states,
            state_offset,
            out,
        } = graph_node
        else {
            return;
        };
        if states.is_empty() {
            return;
        }
        let node = ChannelNode {
            id: *id,
            states,
            offset: *state_offset,
            first,
        };

        self.apply_seek(&node);
        if node.in_transition(self.state) {
            let previous = node.read(self.state, PLAYBACK_CHANNEL_PREVIOUS_OFFSET);
            let target = node.read(self.state, PLAYBACK_CHANNEL_TARGET_OFFSET);
            if previous != target && self.frozen(&node).is_none() {
                self.run_state(&node, previous);
            }
            self.run_state(&node, target);
        } else {
            let current = node.read(self.state, PLAYBACK_CHANNEL_CURRENT_OFFSET);
            self.run_state(&node, current);
        }
        self.decide(&node);
        // Read before the channel's output slot is written, which may be a
        // state's.
        let times = self.debug.is_some().then(|| self.shown_times(&node));
        if node.in_transition(self.state) {
            self.blend_transition(&node, *out);
        } else {
            self.show_current(&node, *out);
        }
        if let Some(times) = times {
            self.record_channel(&node, times);
        }
        self.finish_channel(&node);
    }

    /// The normalized times of the states the channel shows: the current
    /// state's, or a transition's previous and target states'.
    fn shown_times(&self, node: &ChannelNode<'_>) -> ShownTimes {
        if !node.in_transition(self.state) {
            let current = node.read(self.state, PLAYBACK_CHANNEL_CURRENT_OFFSET);
            return ShownTimes::Settled(self.normalized_time(node, current));
        }
        let previous = node.read(self.state, PLAYBACK_CHANNEL_PREVIOUS_OFFSET);
        let target = node.read(self.state, PLAYBACK_CHANNEL_TARGET_OFFSET);
        let previous = match self.frozen(node) {
            Some(_) => None,
            None => self.normalized_time(node, previous),
        };
        ShownTimes::Transition(previous, self.normalized_time(node, target))
    }

    /// The highest-weight clip state `index` sampled, the first on a tie.
    fn heaviest_clip(&self, node: &ChannelNode<'_>, index: usize) -> Option<&SampledClipRange> {
        let slot = state_output_slot(self.nodes, &node.states[index])?;
        let clips = self.slot_sampled_clips.get(usize::from(slot))?;
        clips.iter().fold(
            None,
            |heaviest: Option<&SampledClipRange>, clip| match heaviest {
                Some(heaviest) if heaviest.weight >= clip.weight => Some(heaviest),
                _ => Some(clip),
            },
        )
    }

    /// The cursor of the heaviest clip state `index` sampled, over that clip's
    /// duration.
    fn normalized_time(&self, node: &ChannelNode<'_>, index: usize) -> Option<f32> {
        let heaviest = self.heaviest_clip(node, index)?;
        let clip = resolve_clip_asset(self.ctx.asset_server, heaviest.clip_id)
            .filter(|clip| clip.duration > 0.0)?;
        let time = heaviest.cursor / clip.duration;
        Some(if clip.loop_mode == crate::clip::LoopMode::Once {
            time.clamp(0.0, 1.0)
        } else {
            time
        })
    }

    fn record_channel(&mut self, node: &ChannelNode<'_>, times: ShownTimes) {
        let blob = &*self.state;
        let node_index = (node.first - 1) as u16;
        let entry = match times {
            ShownTimes::Transition(previous, target) if node.in_transition(blob) => {
                let offset = node.offset;
                let duration = read_f32(blob, offset + PLAYBACK_CHANNEL_DURATION_OFFSET);
                let elapsed = read_f32(blob, offset + PLAYBACK_CHANNEL_ELAPSED_OFFSET);
                PlaybackChannelDebug {
                    node: node_index,
                    state: node.read(blob, PLAYBACK_CHANNEL_PREVIOUS_OFFSET) as u16,
                    normalized_time: previous,
                    transition: Some(TransitionDebug {
                        target: node.read(blob, PLAYBACK_CHANNEL_TARGET_OFFSET) as u16,
                        target_normalized_time: target,
                        progress: (elapsed / duration).clamp(0.0, 1.0),
                        frozen: self.frozen(node).is_some(),
                    }),
                }
            }
            // A transition that completed here settled on its target.
            ShownTimes::Settled(time) | ShownTimes::Transition(_, time) => PlaybackChannelDebug {
                node: node_index,
                state: node.read(blob, PLAYBACK_CHANNEL_CURRENT_OFFSET) as u16,
                normalized_time: time,
                transition: None,
            },
        };
        if let Some(debug) = self.debug.as_deref_mut() {
            debug.record_playback_channel(entry);
        }
    }

    /// Shows `target`, entered at normalized `time` if given: blending over
    /// `duration` from the pose shown, or cutting.
    fn go_to(&mut self, node: &ChannelNode<'_>, target: u16, duration: f32, time: Option<f32>) {
        if duration > 0.0 {
            let (previous, left) = if node.in_transition(self.state) {
                self.interrupt(node)
            } else {
                let current = node.read(self.state, PLAYBACK_CHANNEL_CURRENT_OFFSET);
                // A state restarting itself blends from a copy of the pose it
                // leaves, since entering it overwrites that pose.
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

    /// A new fade cuts the running one short: the state it was entering is the
    /// one left, and a copy of the pose it showed is where the new fade starts.
    fn interrupt(&self, node: &ChannelNode<'_>) -> (usize, Option<(PoseBuffer, RootMotionDelta)>) {
        let shown = self.shown_pose(node);
        (node.read(self.state, PLAYBACK_CHANNEL_TARGET_OFFSET), shown)
    }

    /// Advances the running transition and shows its blend. A transition that
    /// has run its course leaves its target as the current state.
    fn blend_transition(&mut self, node: &ChannelNode<'_>, out: u8) {
        let elapsed_offset = node.offset + PLAYBACK_CHANNEL_ELAPSED_OFFSET;
        let duration = read_f32(self.state, node.offset + PLAYBACK_CHANNEL_DURATION_OFFSET);
        let elapsed = (read_f32(self.state, elapsed_offset) + self.ctx.delta_time).min(duration);
        write_f32(self.state, elapsed_offset, elapsed);
        let alpha = self.fade_alpha(node, elapsed, duration);

        let previous = node.read(self.state, PLAYBACK_CHANNEL_PREVIOUS_OFFSET);
        let target = node.read(self.state, PLAYBACK_CHANNEL_TARGET_OFFSET);
        // A frozen pose samples no clips: the states it came from have stopped.
        let previous_slot = match self.frozen(node) {
            Some(_) => None,
            None => state_output_slot(self.nodes, &node.states[previous]),
        };
        let target_slot = state_output_slot(self.nodes, &node.states[target]);

        // The slot is taken out while the sides are read from the arena.
        let empty = PoseBuffer {
            transforms: Vec::new(),
        };
        let mut shown = std::mem::replace(self.arena.slot_mut(out), empty);
        let (from, to) = self.sides(node);
        let blended = blend_sides(from, to, alpha, &mut shown);
        *self.arena.slot_mut(out) = shown;
        match blended {
            Some((delta, weight)) => {
                set_slot_root_motion(&mut self.slot_root_motion, out, delta);
                let clips = |slot: Option<u8>| {
                    slot.map(|slot| get_slot_sampled_clips(&self.slot_sampled_clips, slot))
                        .unwrap_or_default()
                };
                let samples = combine_weighted_sampled_clips(
                    &[
                        (clips(previous_slot), 1.0 - weight),
                        (clips(target_slot), weight),
                    ],
                    false,
                );
                set_slot_sampled_clips(&mut self.slot_sampled_clips, out, samples);
            }
            None => {
                copy_rest_pose(self.ctx.skeleton, self.arena, out);
                set_slot_root_motion(&mut self.slot_root_motion, out, RootMotionDelta::default());
                set_slot_sampled_clips(&mut self.slot_sampled_clips, out, Vec::new());
            }
        }

        if elapsed >= duration {
            node.settle(self.state, target as u16);
            self.freeze(node, None);
        }
    }

    fn show_current(&mut self, node: &ChannelNode<'_>, out: u8) {
        let current = node.read(self.state, PLAYBACK_CHANNEL_CURRENT_OFFSET);
        if let Some(slot) = state_output_slot(self.nodes, &node.states[current]) {
            copy_pose_slot(self.arena, slot, out);
            let delta = get_slot_root_motion(&self.slot_root_motion, slot);
            set_slot_root_motion(&mut self.slot_root_motion, out, delta);
            copy_slot_sampled_clips(&mut self.slot_sampled_clips, slot, out);
        } else {
            copy_rest_pose(self.ctx.skeleton, self.arena, out);
            set_slot_root_motion(&mut self.slot_root_motion, out, RootMotionDelta::default());
            set_slot_sampled_clips(&mut self.slot_sampled_clips, out, Vec::new());
        }
    }

    /// Runs the nodes state `index` owns.
    fn run_state(&mut self, node: &ChannelNode<'_>, index: usize) {
        let owned = node.states.get(index);
        if let Some(range) = owned.and_then(|state| state_nodes(self.nodes, state, node.first)) {
            self.run(range);
        }
    }

    /// Returns the nodes state `index` owns to their spawn state, puts their
    /// clips at normalized `time` if given, then runs them with this frame's
    /// delta, as a fresh spawn's first frame would.
    fn enter(&mut self, node: &ChannelNode<'_>, index: usize, time: Option<f32>) {
        let owned = node.states.get(index);
        let Some(range) = owned.and_then(|state| state_nodes(self.nodes, state, node.first)) else {
            return;
        };
        let nodes = self.nodes;
        for owned_node in &nodes[range.clone()] {
            reset_node_state(owned_node, self.state, &self.ctx.sampling);
            if let Some(runtime) = self.runtime.as_deref_mut() {
                runtime.reset_node(owned_node);
            }
        }
        if let Some(time) = time {
            self.place_clips(range.clone(), time);
        }
        self.run(range);
    }

    /// The pose a transition blends from in place of its previous state.
    fn frozen(&self, node: &ChannelNode<'_>) -> Option<Side<'_>> {
        let runtime = self.runtime.as_deref()?;
        let pose = runtime.channel_fade_poses.get(&node.offset)?;
        let delta = runtime
            .channel_fade_deltas
            .get(&node.offset)
            .copied()
            .unwrap_or_default();
        Some((pose, delta))
    }

    /// Keeps `snapshot` as the pose the running transition blends from in
    /// place of its previous state, or drops the one kept. Without a runtime
    /// nothing is kept and the previous state keeps running.
    fn freeze(&mut self, node: &ChannelNode<'_>, snapshot: Option<(PoseBuffer, RootMotionDelta)>) {
        let Some(runtime) = self.runtime.as_deref_mut() else {
            return;
        };
        let offset = node.offset;
        match snapshot {
            Some((pose, delta)) => {
                runtime.channel_fade_poses.insert(offset, pose);
                runtime.channel_fade_deltas.insert(offset, delta);
            }
            None => {
                runtime.channel_fade_poses.remove(&offset);
                runtime.channel_fade_deltas.remove(&offset);
            }
        }
    }

    fn state_side(&self, node: &ChannelNode<'_>, index: usize) -> Option<Side<'_>> {
        let slot = state_output_slot(self.nodes, &node.states[index])?;
        let delta = get_slot_root_motion(&self.slot_root_motion, slot);
        Some((self.arena.slot(slot), delta))
    }

    /// A copy of the pose state `index` shows.
    fn state_pose(
        &self,
        node: &ChannelNode<'_>,
        index: usize,
    ) -> Option<(PoseBuffer, RootMotionDelta)> {
        let (pose, delta) = self.state_side(node, index)?;
        Some((pose.clone(), delta))
    }

    /// What the running transition blends: the frozen pose or else its
    /// previous state, and its target.
    fn sides(&self, node: &ChannelNode<'_>) -> (Option<Side<'_>>, Option<Side<'_>>) {
        let previous = node.read(self.state, PLAYBACK_CHANNEL_PREVIOUS_OFFSET);
        let target = node.read(self.state, PLAYBACK_CHANNEL_TARGET_OFFSET);
        let from = self
            .frozen(node)
            .or_else(|| self.state_side(node, previous));
        (from, self.state_side(node, target))
    }

    /// A copy of the pose the running transition shows, at the progress it
    /// had before this frame.
    fn shown_pose(&self, node: &ChannelNode<'_>) -> Option<(PoseBuffer, RootMotionDelta)> {
        let duration = read_f32(self.state, node.offset + PLAYBACK_CHANNEL_DURATION_OFFSET);
        let elapsed = read_f32(self.state, node.offset + PLAYBACK_CHANNEL_ELAPSED_OFFSET);
        let (from, to) = self.sides(node);
        let mut pose = PoseBuffer::from_rest_pose(self.ctx.skeleton);
        let alpha = self.fade_alpha(node, elapsed, duration);
        let (delta, _) = blend_sides(from, to, alpha, &mut pose)?;
        Some((pose, delta))
    }
}
