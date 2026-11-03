//! Applies a machine's channel. Requests queue on the animator and take effect
//! here, once per update, in the machine's own evaluation: a follow-on starts on
//! the update its predecessor's clip ends and nothing recurses.

use super::*;

impl Evaluation<'_, '_, '_, '_> {
    pub(super) fn channel(&self, machine: &Machine<'_>) -> Option<&PlayChannel> {
        self.runtime
            .as_deref()?
            .state_machine_channels
            .get(&machine.id)
    }

    /// The machine's channel and where to report what happens to its playbacks.
    fn channel_mut(
        &mut self,
        machine: &Machine<'_>,
    ) -> Option<(&mut PlayChannel, &mut Vec<PlaybackOutcome>)> {
        let runtime = self.runtime.as_deref_mut()?;
        let channel = runtime.state_machine_channels.get_mut(&machine.id)?;
        Some((channel, &mut runtime.playback_outcomes))
    }

    /// The state the machine ends up on: a running transition's target, or else
    /// its current state.
    fn shown_state(&self, machine: &Machine<'_>) -> usize {
        if machine.in_transition(self.state) {
            machine.read(self.state, STATE_MACHINE_TARGET_OFFSET)
        } else {
            machine.read(self.state, STATE_MACHINE_CURRENT_OFFSET)
        }
    }

    /// Moves the shown state's clips, before they advance by this update's
    /// delta. A seek that names any other state does nothing.
    pub(super) fn apply_seek(&mut self, machine: &Machine<'_>) {
        let Some(seek) = self
            .channel_mut(machine)
            .and_then(|(channel, _)| channel.seek.take())
        else {
            return;
        };
        if usize::from(seek.state) != self.shown_state(machine) {
            return;
        }
        let owned = &machine.states[usize::from(seek.state)];
        if let Some(range) = state_nodes(self.nodes, owned, machine.first) {
            self.place_clips(range, seek.normalized.clamp(0.0, 1.0));
            if seek.events == SeekEvents::Silent
                && let Some(runtime) = self.runtime.as_deref_mut()
            {
                runtime.silence_tags = true;
            }
        }
    }

    /// Puts the clips of `range`'s nodes at `normalized` of their durations.
    /// Nested machines are not moved.
    pub(super) fn place_clips(&mut self, range: std::ops::Range<usize>, normalized: f32) {
        let nodes = self.nodes;
        for node in &nodes[range] {
            match node {
                GraphNode::SampleClip {
                    clip,
                    cursor_offset,
                    ..
                } => self.place_clip(clip, *cursor_offset, normalized),
                GraphNode::BlendSpace1D { entries, .. } => {
                    for entry in entries {
                        self.place_clip(&entry.clip, entry.cursor_offset, normalized);
                    }
                }
                GraphNode::BlendSpace2D { entries, .. } => {
                    for entry in entries {
                        self.place_clip(&entry.clip, entry.cursor_offset, normalized);
                    }
                }
                _ => {}
            }
        }
    }

    fn place_clip(&mut self, source: &ClipSource, offset: u32, normalized: f32) {
        if let Some(clip) = resolve_clip_asset(self.ctx.asset_server, source.clip_id) {
            write_f32(self.state, offset, normalized * clip.duration);
            self.ctx.sampling.reset_cursor(offset);
        }
    }

    /// Applies what is queued, in order, then starts the next follow-on if the
    /// playback it follows ended on this update.
    pub(super) fn apply_channel(&mut self, machine: &Machine<'_>) {
        if self.channel(machine).is_none() {
            return;
        }
        self.reconcile_channel(machine);
        while let Some(command) = self.next_command(machine) {
            match command {
                ChannelCommand::PlayNow {
                    handle,
                    state,
                    options,
                } => self.apply_play(machine, handle, state, options),
                ChannelCommand::Then {
                    predecessor,
                    handle,
                    state,
                    options,
                } => self.apply_then(machine, predecessor, handle, state, options),
                ChannelCommand::Stop { handle } => self.apply_stop(machine, handle),
            }
        }
        self.start_follow_on(machine);
    }

    fn next_command(&mut self, machine: &Machine<'_>) -> Option<ChannelCommand> {
        let (channel, _) = self.channel_mut(machine)?;
        (!channel.commands.is_empty()).then(|| channel.commands.remove(0))
    }

    fn apply_play(
        &mut self,
        machine: &Machine<'_>,
        handle: PlaybackHandle,
        state: u16,
        options: PlayStateOptions,
    ) {
        let known = usize::from(state) < machine.states.len();
        let Some((channel, outcomes)) = self.channel_mut(machine) else {
            return;
        };
        if !known {
            outcomes.push(PlaybackOutcome::Finished(handle, PlaybackResult::Rejected));
            return;
        }
        channel.cancel_follow_ons(0, outcomes);
        self.hand_over(machine, handle, state, options);
    }

    /// Gives the channel to `handle`, showing `state`. What held it no longer
    /// plays, and stays in the pose for as long as the fade shows it.
    fn hand_over(
        &mut self,
        machine: &Machine<'_>,
        handle: PlaybackHandle,
        state: u16,
        options: PlayStateOptions,
    ) {
        let continued = options.restart == PlayRestart::Continue
            && usize::from(state) == self.shown_state(machine);
        if !continued {
            let time = match options.sync {
                PlaySync::None => None,
                PlaySync::NormalizedTime => self.synced_time(machine),
            };
            self.go_to(
                machine,
                state,
                STATE_MACHINE_PLAYED_TRANSITION,
                options.fade,
                time,
            );
        }
        let fading = !continued && options.fade > 0.0;
        let Some((channel, outcomes)) = self.channel_mut(machine) else {
            return;
        };
        if let Some(previous) = channel.active.take() {
            outcomes.push(PlaybackOutcome::Finished(
                previous.handle,
                PlaybackResult::Interrupted,
            ));
            if fading {
                channel.push_outgoing(previous.handle, outcomes);
            } else {
                outcomes.push(PlaybackOutcome::Contribution(
                    previous.handle,
                    PlaybackContribution::None,
                ));
            }
        }
        if !continued {
            channel.fade_curve = options.curve;
            if !fading {
                channel.clear_outgoing(outcomes);
            }
        }
        channel.active = Some(ChannelPlayback {
            handle,
            state,
            ended: false,
        });
        outcomes.push(PlaybackOutcome::Contribution(
            handle,
            PlaybackContribution::Active,
        ));
    }

    /// The normalized time the shown state's heaviest clip had before this
    /// update advanced it.
    fn synced_time(&self, machine: &Machine<'_>) -> Option<f32> {
        let heaviest = self.heaviest_clip(machine, self.shown_state(machine))?;
        let clip = resolve_clip_asset(self.ctx.asset_server, heaviest.clip_id)
            .filter(|clip| clip.duration > 0.0)?;
        Some(clip.wrap_time(heaviest.previous_cursor) / clip.duration)
    }

    fn apply_then(
        &mut self,
        machine: &Machine<'_>,
        predecessor: PlaybackHandle,
        handle: PlaybackHandle,
        state: u16,
        options: FollowOnOptions,
    ) {
        let known = usize::from(state) < machine.states.len();
        let Some((channel, outcomes)) = self.channel_mut(machine) else {
            return;
        };
        let last = match channel.follow_ons.last() {
            Some(follow) => Some(follow.handle),
            None => channel
                .active
                .filter(|active| !active.ended)
                .map(|active| active.handle),
        };
        if known && last == Some(predecessor) && channel.follow_ons.len() < MAX_FOLLOW_ONS {
            channel.follow_ons.push(FollowOn {
                handle,
                state,
                options,
            });
        } else {
            outcomes.push(PlaybackOutcome::Finished(handle, PlaybackResult::Rejected));
        }
    }

    /// A machine always shows a state, so the stopped playback's stays shown and
    /// a running fade finishes; only the playback gives up the channel.
    fn apply_stop(&mut self, machine: &Machine<'_>, handle: PlaybackHandle) {
        let Some((channel, outcomes)) = self.channel_mut(machine) else {
            return;
        };
        if channel.active.is_some_and(|active| active.handle == handle) {
            channel.end_active(PlaybackResult::Cancelled, outcomes);
        } else if let Some(index) = channel.follow_on_index(handle) {
            channel.cancel_follow_ons(index, outcomes);
        }
    }

    /// Ends the active playback when its clip is done or the next follow-on's
    /// early fade is due, and starts that follow-on. At most one per update.
    fn start_follow_on(&mut self, machine: &Machine<'_>) {
        let Some(channel) = self.channel(machine) else {
            return;
        };
        let Some(active) = channel.active.filter(|active| !active.ended) else {
            return;
        };
        let early_fade = channel
            .follow_ons
            .first()
            .map_or(0.0, |follow| follow.options.early_fade);
        let Some(owned) = machine.states.get(usize::from(active.state)) else {
            return;
        };
        let due = state_clip_ended(self.nodes, self.state, self.ctx, owned)
            || (early_fade > 0.0
                && state_clip_remaining(self.nodes, self.state, self.params, self.ctx, owned)
                    .is_some_and(|remaining| remaining <= early_fade));
        if !due {
            return;
        }
        let Some((channel, outcomes)) = self.channel_mut(machine) else {
            return;
        };
        channel.active = Some(ChannelPlayback {
            ended: true,
            ..active
        });
        outcomes.push(PlaybackOutcome::Finished(
            active.handle,
            PlaybackResult::Completed,
        ));
        if channel.follow_ons.is_empty() {
            return;
        }
        let follow = channel.follow_ons.remove(0);
        if usize::from(follow.state) >= machine.states.len() {
            outcomes.push(PlaybackOutcome::Finished(
                follow.handle,
                PlaybackResult::TargetLost,
            ));
            channel.cancel_follow_ons(0, outcomes);
            return;
        }
        let options = PlayStateOptions {
            fade: follow.options.fade,
            curve: follow.options.curve,
            sync: follow.options.sync,
            ..PlayStateOptions::default()
        };
        self.hand_over(machine, follow.handle, follow.state, options);
    }

    /// Checks the active playback against what the machine shows: a transition
    /// the graph took, or a reload that dropped the state, ended it.
    pub(super) fn reconcile_channel(&mut self, machine: &Machine<'_>) {
        let Some(active) = self.channel(machine).and_then(|channel| channel.active) else {
            return;
        };
        let lost = usize::from(active.state) >= machine.states.len();
        let replaced = usize::from(active.state) != self.shown_state(machine);
        let fading = machine.in_transition(self.state);
        let Some((channel, outcomes)) = self.channel_mut(machine) else {
            return;
        };
        if lost {
            channel.end_active(PlaybackResult::TargetLost, outcomes);
        } else if replaced {
            channel.end_active(PlaybackResult::Interrupted, outcomes);
            if fading {
                channel.push_outgoing(active.handle, outcomes);
            }
        }
    }

    /// The running fade's blend at `elapsed` of `duration`.
    pub(super) fn fade_alpha(&self, machine: &Machine<'_>, elapsed: f32, duration: f32) -> f32 {
        let alpha = (elapsed / duration).clamp(0.0, 1.0);
        let active = read_u16(
            self.state,
            machine.offset + STATE_MACHINE_ACTIVE_TRANSITION_OFFSET,
        );
        match self.channel(machine) {
            Some(channel) if active == STATE_MACHINE_PLAYED_TRANSITION => {
                channel.fade_curve.evaluate(alpha)
            }
            _ => alpha,
        }
    }

    /// Once no fade runs, lets go of what the last one showed, and of a channel
    /// with nothing left to do. A running fade still reads the channel's curve.
    pub(super) fn finish_channel(&mut self, machine: &Machine<'_>) {
        if machine.in_transition(self.state) {
            return;
        }
        let Some((channel, outcomes)) = self.channel_mut(machine) else {
            return;
        };
        channel.clear_outgoing(outcomes);
        if channel.is_idle() {
            if let Some(runtime) = self.runtime.as_deref_mut() {
                runtime.state_machine_channels.remove(&machine.id);
            }
        }
    }
}
