//! Applies a channel's requests. They queue on the animator and take effect
//! here, once per update, in the node's own evaluation: a follow-on starts on
//! the update its predecessor's clip ends and nothing recurses.

use super::*;

impl Evaluation<'_, '_, '_, '_> {
    fn channel(&self, node: &ChannelNode<'_>) -> Option<&PlayChannel> {
        self.runtime.as_deref()?.playback_channels.get(&node.id)
    }

    /// The node's channel and where to report what happens to its playbacks.
    fn channel_mut(
        &mut self,
        node: &ChannelNode<'_>,
    ) -> Option<(&mut PlayChannel, &mut Vec<PlaybackOutcome>)> {
        let runtime = self.runtime.as_deref_mut()?;
        let channel = runtime.playback_channels.get_mut(&node.id)?;
        Some((channel, &mut runtime.playback_outcomes))
    }

    /// The state the channel ends up on: a running transition's target, or else
    /// its current state.
    fn shown_state(&self, node: &ChannelNode<'_>) -> usize {
        if node.in_transition(self.state) {
            node.read(self.state, PLAYBACK_CHANNEL_TARGET_OFFSET)
        } else {
            node.read(self.state, PLAYBACK_CHANNEL_CURRENT_OFFSET)
        }
    }

    /// Moves the shown state's clips, before they advance by this update's
    /// delta. A seek that names any other state does nothing.
    pub(super) fn apply_seek(&mut self, node: &ChannelNode<'_>) {
        let Some(seek) = self
            .channel_mut(node)
            .and_then(|(channel, _)| channel.seek.take())
        else {
            return;
        };
        if usize::from(seek.state) != self.shown_state(node) {
            return;
        }
        let owned = &node.states[usize::from(seek.state)];
        if let Some(range) = state_nodes(self.nodes, owned, node.first) {
            self.place_clips(range, seek.normalized.clamp(0.0, 1.0));
            if seek.events == SeekEvents::Silent
                && let Some(runtime) = self.runtime.as_deref_mut()
            {
                runtime.silence_tags = true;
            }
        }
    }

    /// Puts the clips of `range`'s nodes at `normalized` of their durations.
    /// Nested channels are not moved.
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
    pub(super) fn decide(&mut self, node: &ChannelNode<'_>) {
        if self.channel(node).is_none() {
            return;
        }
        self.reconcile_channel(node);
        while let Some(command) = self.next_command(node) {
            match command {
                ChannelCommand::PlayNow {
                    handle,
                    state,
                    options,
                } => self.apply_play(node, handle, state, options),
                ChannelCommand::Then {
                    predecessor,
                    handle,
                    state,
                    options,
                } => self.apply_then(node, predecessor, handle, state, options),
                ChannelCommand::Stop { handle } => self.apply_stop(node, handle),
            }
        }
        self.start_follow_on(node);
    }

    fn next_command(&mut self, node: &ChannelNode<'_>) -> Option<ChannelCommand> {
        let (channel, _) = self.channel_mut(node)?;
        (!channel.commands.is_empty()).then(|| channel.commands.remove(0))
    }

    fn apply_play(
        &mut self,
        node: &ChannelNode<'_>,
        handle: PlaybackHandle,
        state: u16,
        options: PlayStateOptions,
    ) {
        let known = usize::from(state) < node.states.len();
        let Some((channel, outcomes)) = self.channel_mut(node) else {
            return;
        };
        if !known {
            outcomes.push(PlaybackOutcome::Finished(handle, PlaybackResult::Rejected));
            return;
        }
        channel.cancel_follow_ons(0, outcomes);
        self.hand_over(node, handle, state, options);
    }

    /// Gives the channel to `handle`, showing `state`. What held it no longer
    /// plays, and stays in the pose for as long as the fade shows it.
    fn hand_over(
        &mut self,
        node: &ChannelNode<'_>,
        handle: PlaybackHandle,
        state: u16,
        options: PlayStateOptions,
    ) {
        let continued = options.restart == PlayRestart::Continue
            && usize::from(state) == self.shown_state(node);
        if !continued {
            let time = match options.sync {
                PlaySync::None => None,
                PlaySync::NormalizedTime => self.synced_time(node),
            };
            self.go_to(node, state, options.fade, time);
        }
        let fading = !continued && options.fade > 0.0;
        let Some((channel, outcomes)) = self.channel_mut(node) else {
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
    fn synced_time(&self, node: &ChannelNode<'_>) -> Option<f32> {
        let heaviest = self.heaviest_clip(node, self.shown_state(node))?;
        let clip = resolve_clip_asset(self.ctx.asset_server, heaviest.clip_id)
            .filter(|clip| clip.duration > 0.0)?;
        Some(clip.wrap_time(heaviest.previous_cursor) / clip.duration)
    }

    fn apply_then(
        &mut self,
        node: &ChannelNode<'_>,
        predecessor: PlaybackHandle,
        handle: PlaybackHandle,
        state: u16,
        options: FollowOnOptions,
    ) {
        let known = usize::from(state) < node.states.len();
        let Some((channel, outcomes)) = self.channel_mut(node) else {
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

    /// A channel always shows a state, so the stopped playback's stays shown and
    /// a running fade finishes; only the playback gives up the channel.
    fn apply_stop(&mut self, node: &ChannelNode<'_>, handle: PlaybackHandle) {
        let Some((channel, outcomes)) = self.channel_mut(node) else {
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
    fn start_follow_on(&mut self, node: &ChannelNode<'_>) {
        let Some(channel) = self.channel(node) else {
            return;
        };
        let Some(active) = channel.active.filter(|active| !active.ended) else {
            return;
        };
        let early_fade = channel
            .follow_ons
            .first()
            .map_or(0.0, |follow| follow.options.early_fade);
        let Some(owned) = node.states.get(usize::from(active.state)) else {
            return;
        };
        let due = state_clip_ended(self.nodes, self.state, self.ctx, owned)
            || (early_fade > 0.0
                && state_clip_remaining(self.nodes, self.state, self.params, self.ctx, owned)
                    .is_some_and(|remaining| remaining <= early_fade));
        if !due {
            return;
        }
        let Some((channel, outcomes)) = self.channel_mut(node) else {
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
        if usize::from(follow.state) >= node.states.len() {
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
        self.hand_over(node, follow.handle, follow.state, options);
    }

    /// A reload that dropped the active playback's state ended it.
    fn reconcile_channel(&mut self, node: &ChannelNode<'_>) {
        let Some(active) = self.channel(node).and_then(|channel| channel.active) else {
            return;
        };
        if usize::from(active.state) >= node.states.len()
            && let Some((channel, outcomes)) = self.channel_mut(node)
        {
            channel.end_active(PlaybackResult::TargetLost, outcomes);
        }
    }

    /// The running fade's blend at `elapsed` of `duration`.
    pub(super) fn fade_alpha(&self, node: &ChannelNode<'_>, elapsed: f32, duration: f32) -> f32 {
        let alpha = (elapsed / duration).clamp(0.0, 1.0);
        self.channel(node)
            .map_or(alpha, |channel| channel.fade_curve.evaluate(alpha))
    }

    /// Once no fade runs, lets go of what the last one showed, and of a channel
    /// with nothing left to do. A running fade still reads the channel's curve.
    pub(super) fn finish_channel(&mut self, node: &ChannelNode<'_>) {
        if node.in_transition(self.state) {
            return;
        }
        let Some((channel, outcomes)) = self.channel_mut(node) else {
            return;
        };
        channel.clear_outgoing(outcomes);
        if channel.is_idle()
            && let Some(runtime) = self.runtime.as_deref_mut()
        {
            runtime.playback_channels.remove(&node.id);
        }
    }
}
