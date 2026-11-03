use super::*;

use std::cmp::Reverse;

mod play;

/// A state machine node and where its fields live in the state blob.
struct Machine<'graph> {
    /// The node's authored id, which names it to requests.
    id: u32,
    states: &'graph [State],
    transitions: &'graph [Transition],
    offset: u32,
    /// The index of the first node its states own.
    first: usize,
}

impl Machine<'_> {
    /// The state index stored at `field`, clamped to a valid state.
    fn read(&self, blob: &[u8], field: u32) -> usize {
        usize::from(read_u16(blob, self.offset + field)).min(self.states.len() - 1)
    }

    fn in_transition(&self, blob: &[u8]) -> bool {
        let target = read_u16(blob, self.offset + STATE_MACHINE_TARGET_OFFSET);
        target != STATE_MACHINE_NO_TARGET
            && read_f32(blob, self.offset + STATE_MACHINE_DURATION_OFFSET) > 0.0
            && usize::from(target) < self.states.len()
    }

    /// Shows `state` with no transition running.
    fn settle(&self, blob: &mut [u8], state: u16) {
        let offset = self.offset;
        write_u16(blob, offset + STATE_MACHINE_CURRENT_OFFSET, state);
        write_u16(blob, offset + STATE_MACHINE_PREVIOUS_OFFSET, state);
        write_u16(
            blob,
            offset + STATE_MACHINE_TARGET_OFFSET,
            STATE_MACHINE_NO_TARGET,
        );
        write_u16(
            blob,
            offset + STATE_MACHINE_ACTIVE_TRANSITION_OFFSET,
            STATE_MACHINE_NO_TARGET,
        );
        write_f32(blob, offset + STATE_MACHINE_ELAPSED_OFFSET, 0.0);
        write_f32(blob, offset + STATE_MACHINE_DURATION_OFFSET, 0.0);
    }

    /// Starts a transition to `target`, blending from state `previous`. `index`
    /// is the authored transition's, or [`STATE_MACHINE_PLAYED_TRANSITION`].
    fn begin(&self, blob: &mut [u8], previous: usize, index: u16, target: u16, duration: f32) {
        let offset = self.offset;
        write_u16(
            blob,
            offset + STATE_MACHINE_PREVIOUS_OFFSET,
            previous as u16,
        );
        write_u16(blob, offset + STATE_MACHINE_TARGET_OFFSET, target);
        write_u16(blob, offset + STATE_MACHINE_ACTIVE_TRANSITION_OFFSET, index);
        write_f32(blob, offset + STATE_MACHINE_ELAPSED_OFFSET, 0.0);
        write_f32(blob, offset + STATE_MACHINE_DURATION_OFFSET, duration);
    }
}

/// The normalized times of the states a machine shows, read before it blends.
enum ShownTimes {
    Settled(Option<f32>),
    /// The previous state's, then the target's.
    Transition(Option<f32>, Option<f32>),
}

/// The highest-priority transition whose condition holds; the first listed
/// wins a tie.
fn choose<'graph>(
    candidates: impl Iterator<Item = (usize, &'graph Transition)>,
    params: &AnimationParameters,
    clip_ended: bool,
) -> Option<(usize, &'graph Transition)> {
    candidates
        .filter(|(_, transition)| transition.condition.evaluate(params, clip_ended))
        .min_by_key(|(_, transition)| Reverse(transition.priority))
}

impl Evaluation<'_, '_, '_, '_> {
    /// Runs the states the machine needs this frame, takes the transitions
    /// that fire and shows the result. `first` is the index of the first node
    /// its states own.
    pub(super) fn evaluate_state_machine(&mut self, node: &GraphNode, first: usize) {
        let GraphNode::StateMachine {
            id,
            states,
            transitions,
            state_offset,
            out,
        } = node
        else {
            return;
        };
        if states.is_empty() {
            return;
        }
        let machine = Machine {
            id: *id,
            states,
            transitions,
            offset: *state_offset,
            first,
        };

        self.apply_seek(&machine);
        let play_pending = self.channel(&machine).is_some_and(PlayChannel::has_play);
        if machine.in_transition(self.state) {
            let previous = machine.read(self.state, STATE_MACHINE_PREVIOUS_OFFSET);
            let target = machine.read(self.state, STATE_MACHINE_TARGET_OFFSET);
            if previous != target && self.frozen(&machine).is_none() {
                self.run_state(&machine, previous);
            }
            self.run_state(&machine, target);
        } else if play_pending {
            // The request decides instead of the authored transitions.
            let current = machine.read(self.state, STATE_MACHINE_CURRENT_OFFSET);
            self.run_state(&machine, current);
        } else {
            self.decide(&machine);
        }
        self.apply_channel(&machine);
        if machine.in_transition(self.state) {
            self.interrupt(&machine);
        }
        self.reconcile_channel(&machine);
        // Read before the machine's output slot is written, which may be a
        // state's.
        let times = self.debug.is_some().then(|| self.shown_times(&machine));
        if machine.in_transition(self.state) {
            self.blend_transition(&machine, *out);
        } else {
            self.show_current(&machine, *out);
        }
        if let Some(times) = times {
            self.record_machine(&machine, times);
        }
        self.finish_channel(&machine);
    }

    /// The normalized times of the states the machine shows: the current
    /// state's, or a transition's previous and target states'.
    fn shown_times(&self, machine: &Machine<'_>) -> ShownTimes {
        if !machine.in_transition(self.state) {
            let current = machine.read(self.state, STATE_MACHINE_CURRENT_OFFSET);
            return ShownTimes::Settled(self.normalized_time(machine, current));
        }
        let previous = machine.read(self.state, STATE_MACHINE_PREVIOUS_OFFSET);
        let target = machine.read(self.state, STATE_MACHINE_TARGET_OFFSET);
        let previous = match self.frozen(machine) {
            Some(_) => None,
            None => self.normalized_time(machine, previous),
        };
        ShownTimes::Transition(previous, self.normalized_time(machine, target))
    }

    /// The highest-weight clip state `index` sampled, the first on a tie.
    fn heaviest_clip(&self, machine: &Machine<'_>, index: usize) -> Option<&SampledClipRange> {
        let slot = state_output_slot(self.nodes, &machine.states[index])?;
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
    fn normalized_time(&self, machine: &Machine<'_>, index: usize) -> Option<f32> {
        let heaviest = self.heaviest_clip(machine, index)?;
        let clip = resolve_clip_asset(self.ctx.asset_server, heaviest.clip_id)
            .filter(|clip| clip.duration > 0.0)?;
        let time = heaviest.cursor / clip.duration;
        Some(if clip.loop_mode == crate::clip::LoopMode::Once {
            time.clamp(0.0, 1.0)
        } else {
            time
        })
    }

    fn record_machine(&mut self, machine: &Machine<'_>, times: ShownTimes) {
        let blob = &*self.state;
        let node = (machine.first - 1) as u16;
        let entry = match times {
            ShownTimes::Transition(previous, target) if machine.in_transition(blob) => {
                let offset = machine.offset;
                let duration = read_f32(blob, offset + STATE_MACHINE_DURATION_OFFSET);
                let elapsed = read_f32(blob, offset + STATE_MACHINE_ELAPSED_OFFSET);
                StateMachineDebug {
                    node,
                    state: machine.read(blob, STATE_MACHINE_PREVIOUS_OFFSET) as u16,
                    normalized_time: previous,
                    transition: Some(TransitionDebug {
                        index: read_u16(blob, offset + STATE_MACHINE_ACTIVE_TRANSITION_OFFSET),
                        target: machine.read(blob, STATE_MACHINE_TARGET_OFFSET) as u16,
                        target_normalized_time: target,
                        progress: (elapsed / duration).clamp(0.0, 1.0),
                        frozen: self.frozen(machine).is_some(),
                    }),
                }
            }
            // A transition that completed here settled on its target.
            ShownTimes::Settled(time) | ShownTimes::Transition(_, time) => StateMachineDebug {
                node,
                state: machine.read(blob, STATE_MACHINE_CURRENT_OFFSET) as u16,
                normalized_time: time,
                transition: None,
            },
        };
        if let Some(debug) = self.debug.as_deref_mut() {
            debug.record_state_machine(entry);
        }
    }

    /// Runs the current state, then takes the transition out of it that
    /// fires, if any. `ClipEnded` reads the cursors the state just advanced.
    fn decide(&mut self, machine: &Machine<'_>) {
        let current = machine.read(self.state, STATE_MACHINE_CURRENT_OFFSET);
        self.run_state(machine, current);
        let clip_ended =
            state_clip_ended(self.nodes, self.state, self.ctx, &machine.states[current]);
        let candidates = machine
            .transitions
            .iter()
            .enumerate()
            .filter(|(_, transition)| match transition.source {
                TransitionSource::State(source) => usize::from(source) == current,
                TransitionSource::Any => usize::from(transition.target) != current,
            });
        let Some((index, transition)) = choose(candidates, self.params, clip_ended) else {
            return;
        };
        self.go_to(
            machine,
            transition.target,
            index as u16,
            transition.duration,
            None,
        );
    }

    /// Shows `target`, entered at normalized `time` if given: blending over
    /// `duration` from the pose shown, or cutting. `index` names what started it.
    fn go_to(
        &mut self,
        machine: &Machine<'_>,
        target: u16,
        index: u16,
        duration: f32,
        time: Option<f32>,
    ) {
        if duration > 0.0 {
            let (previous, left) = if machine.in_transition(self.state) {
                let shown = self.shown_pose(machine);
                (machine.read(self.state, STATE_MACHINE_TARGET_OFFSET), shown)
            } else {
                let current = machine.read(self.state, STATE_MACHINE_CURRENT_OFFSET);
                // A state restarting itself blends from a copy of the pose it
                // leaves, since entering it overwrites that pose.
                let left = if usize::from(target) == current {
                    self.state_pose(machine, current)
                } else {
                    None
                };
                (current, left)
            };
            self.freeze(machine, left);
            machine.begin(self.state, previous, index, target, duration);
        } else {
            machine.settle(self.state, target);
            self.freeze(machine, None);
        }
        self.enter(machine, usize::from(target), time);
    }

    /// Lets a higher-priority transition out of the target cut the running
    /// one short, when the running one allows it.
    fn interrupt(&mut self, machine: &Machine<'_>) {
        let active = read_u16(
            self.state,
            machine.offset + STATE_MACHINE_ACTIVE_TRANSITION_OFFSET,
        );
        let Some(active) = machine
            .transitions
            .get(usize::from(active))
            .filter(|transition| transition.interruptible)
        else {
            return;
        };
        let target = machine.read(self.state, STATE_MACHINE_TARGET_OFFSET);
        let clip_ended =
            state_clip_ended(self.nodes, self.state, self.ctx, &machine.states[target]);
        let candidates = machine
            .transitions
            .iter()
            .enumerate()
            .filter(|(_, transition)| {
                usize::from(transition.target) != target
                    && transition.priority > active.priority
                    && match transition.source {
                        TransitionSource::State(source) => usize::from(source) == target,
                        TransitionSource::Any => true,
                    }
            });
        let Some((index, transition)) = choose(candidates, self.params, clip_ended) else {
            return;
        };
        self.go_to(
            machine,
            transition.target,
            index as u16,
            transition.duration,
            None,
        );
    }

    /// Advances the running transition and shows its blend. A transition that
    /// has run its course leaves its target as the current state.
    fn blend_transition(&mut self, machine: &Machine<'_>, out: u8) {
        let elapsed_offset = machine.offset + STATE_MACHINE_ELAPSED_OFFSET;
        let duration = read_f32(self.state, machine.offset + STATE_MACHINE_DURATION_OFFSET);
        let elapsed = (read_f32(self.state, elapsed_offset) + self.ctx.delta_time).min(duration);
        write_f32(self.state, elapsed_offset, elapsed);
        let alpha = self.fade_alpha(machine, elapsed, duration);

        let previous = machine.read(self.state, STATE_MACHINE_PREVIOUS_OFFSET);
        let target = machine.read(self.state, STATE_MACHINE_TARGET_OFFSET);
        // A frozen pose samples no clips: the states it came from have stopped.
        let previous_slot = match self.frozen(machine) {
            Some(_) => None,
            None => state_output_slot(self.nodes, &machine.states[previous]),
        };
        let target_slot = state_output_slot(self.nodes, &machine.states[target]);

        // The slot is taken out while the sides are read from the arena.
        let empty = PoseBuffer {
            transforms: Vec::new(),
        };
        let mut shown = std::mem::replace(self.arena.slot_mut(out), empty);
        let (from, to) = self.sides(machine);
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
            machine.settle(self.state, target as u16);
            self.freeze(machine, None);
        }
    }

    fn show_current(&mut self, machine: &Machine<'_>, out: u8) {
        let current = machine.read(self.state, STATE_MACHINE_CURRENT_OFFSET);
        if let Some(slot) = state_output_slot(self.nodes, &machine.states[current]) {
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
    fn run_state(&mut self, machine: &Machine<'_>, index: usize) {
        let owned = machine.states.get(index);
        if let Some(range) = owned.and_then(|state| state_nodes(self.nodes, state, machine.first)) {
            self.run(range);
        }
    }

    /// Returns the nodes state `index` owns to their spawn state, puts their
    /// clips at normalized `time` if given, then runs them with this frame's
    /// delta, as a fresh spawn's first frame would.
    fn enter(&mut self, machine: &Machine<'_>, index: usize, time: Option<f32>) {
        let owned = machine.states.get(index);
        let Some(range) = owned.and_then(|state| state_nodes(self.nodes, state, machine.first))
        else {
            return;
        };
        let nodes = self.nodes;
        for node in &nodes[range.clone()] {
            reset_node_state(node, self.state, &self.ctx.sampling);
            if let Some(runtime) = self.runtime.as_deref_mut() {
                runtime.reset_node(node);
            }
        }
        if let Some(time) = time {
            self.place_clips(range.clone(), time);
        }
        self.run(range);
    }

    /// The pose a transition blends from in place of its previous state.
    fn frozen(&self, machine: &Machine<'_>) -> Option<Side<'_>> {
        let runtime = self.runtime.as_deref()?;
        let pose = runtime
            .state_machine_transition_poses
            .get(&machine.offset)?;
        let delta = runtime
            .state_machine_transition_deltas
            .get(&machine.offset)
            .copied()
            .unwrap_or_default();
        Some((pose, delta))
    }

    /// Keeps `snapshot` as the pose the running transition blends from in
    /// place of its previous state, or drops the one kept. Without a runtime
    /// nothing is kept and the previous state keeps running.
    fn freeze(&mut self, machine: &Machine<'_>, snapshot: Option<(PoseBuffer, RootMotionDelta)>) {
        let Some(runtime) = self.runtime.as_deref_mut() else {
            return;
        };
        let offset = machine.offset;
        match snapshot {
            Some((pose, delta)) => {
                runtime.state_machine_transition_poses.insert(offset, pose);
                runtime
                    .state_machine_transition_deltas
                    .insert(offset, delta);
            }
            None => {
                runtime.state_machine_transition_poses.remove(&offset);
                runtime.state_machine_transition_deltas.remove(&offset);
            }
        }
    }

    fn state_side(&self, machine: &Machine<'_>, index: usize) -> Option<Side<'_>> {
        let slot = state_output_slot(self.nodes, &machine.states[index])?;
        let delta = get_slot_root_motion(&self.slot_root_motion, slot);
        Some((self.arena.slot(slot), delta))
    }

    /// A copy of the pose state `index` shows.
    fn state_pose(
        &self,
        machine: &Machine<'_>,
        index: usize,
    ) -> Option<(PoseBuffer, RootMotionDelta)> {
        let (pose, delta) = self.state_side(machine, index)?;
        Some((pose.clone(), delta))
    }

    /// What the running transition blends: the frozen pose or else its
    /// previous state, and its target.
    fn sides(&self, machine: &Machine<'_>) -> (Option<Side<'_>>, Option<Side<'_>>) {
        let previous = machine.read(self.state, STATE_MACHINE_PREVIOUS_OFFSET);
        let target = machine.read(self.state, STATE_MACHINE_TARGET_OFFSET);
        let from = self
            .frozen(machine)
            .or_else(|| self.state_side(machine, previous));
        (from, self.state_side(machine, target))
    }

    /// A copy of the pose the running transition shows, at the progress it
    /// had before this frame.
    fn shown_pose(&self, machine: &Machine<'_>) -> Option<(PoseBuffer, RootMotionDelta)> {
        let duration = read_f32(self.state, machine.offset + STATE_MACHINE_DURATION_OFFSET);
        let elapsed = read_f32(self.state, machine.offset + STATE_MACHINE_ELAPSED_OFFSET);
        let (from, to) = self.sides(machine);
        let mut pose = PoseBuffer::from_rest_pose(self.ctx.skeleton);
        let alpha = self.fade_alpha(machine, elapsed, duration);
        let (delta, _) = blend_sides(from, to, alpha, &mut pose)?;
        Some((pose, delta))
    }
}
