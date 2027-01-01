//! Requests to play a playback channel's states. They only queue here: the node
//! applies them in its next evaluation, and what it decides comes back as
//! outcomes when that evaluation is done.

use std::collections::{HashMap, HashSet};

use acacia_core::playback::{PlaybackContribution, PlaybackHandle, PlaybackOwner, PlaybackResult, PlaybackTable};

use super::Animator3D;
use crate::engine;
use crate::graph::eval::{ChannelCommand, PlayChannel, PlaybackOutcome, StateSeek};
use crate::graph::node::GraphNode;
use acacia_animation_core::engine::{animation_state_target, check_play_state, check_seek_state};
use acacia_animation_core::{
    AnimationFade, AnimationPlayError, AnimationRestart, AnimationSeekEvents, AnimationState, AnimationSync,
    FollowOnOptions, PlayStateOptions, StateTarget,
};

impl Animator3D {
    /// Ask a state's channel to show it. The channel applies the request in its
    /// next evaluation; the handle is valid at once and reads the outcome.
    /// Nothing is queued when it fails, which a fade that is negative or not
    /// finite does.
    pub fn play_state(
        &mut self,
        state: &AnimationState,
        fade: AnimationFade,
        restart: AnimationRestart,
        sync: AnimationSync,
        owner: PlaybackOwner,
    ) -> Result<PlaybackHandle, AnimationPlayError> {
        let options = check_play_state(fade, restart, sync, owner)?;
        Ok(engine::animator_play_state(
            self,
            animation_state_target(state),
            options,
        ))
    }

    /// Move the state's clips to `normalized_time` of their duration, if it is
    /// the state shown when its channel next evaluates. Silent with
    /// [`AnimationSeekEvents::Silent`], for a scrub that must not fire gameplay
    /// events. `false`, and nothing queued, when `normalized_time` is not finite.
    pub fn seek_state(&mut self, state: &AnimationState, normalized_time: f32, events: AnimationSeekEvents) -> bool {
        check_seek_state(normalized_time)
            .map(|normalized| engine::animator_seek_state(self, animation_state_target(state), normalized, events))
            .is_ok()
    }

    /// Ask a playback channel to show `target`. A newer play on the same channel
    /// replaces this one if both are still queued. The returned handle answers
    /// queries whether or not the play is accepted.
    pub(crate) fn play_state_target(&mut self, target: StateTarget, options: PlayStateOptions) -> PlaybackHandle {
        let handle = self.playbacks.issue();
        self.play_state_as(handle, target, options);
        handle
    }

    /// [`Self::play_state_target`] for a handle from [`Self::issue_playback`].
    pub(crate) fn play_state_as(&mut self, handle: PlaybackHandle, target: StateTarget, options: PlayStateOptions) {
        if !self.playbacks.begin(handle, options.owner) {
            return;
        }
        if !options.is_valid() {
            self.playbacks.finish(handle, PlaybackResult::Rejected);
            return;
        }
        let channel = self
            .graph_instance
            .runtime
            .playback_channels
            .entry(target.channel)
            .or_default();
        let playbacks = &mut self.playbacks;
        channel.commands.retain(|command| match command {
            ChannelCommand::PlayNow { handle, .. } => {
                playbacks.finish(*handle, PlaybackResult::Interrupted);
                false
            }
            ChannelCommand::Then { handle, .. } => {
                playbacks.finish(*handle, PlaybackResult::Cancelled);
                false
            }
            ChannelCommand::Stop { .. } => true,
        });
        channel.commands.push(ChannelCommand::PlayNow {
            handle,
            state: target.state,
            options,
        });
        self.touch_playback();
    }

    /// Ask `target` to follow `predecessor` on the update its clip ends. Rejected
    /// unless `predecessor` is the last playback queued, playing or waiting on
    /// `target`'s channel, and the channel has room for one more follow-on.
    pub(crate) fn then_state(
        &mut self,
        predecessor: PlaybackHandle,
        target: StateTarget,
        options: FollowOnOptions,
    ) -> PlaybackHandle {
        let handle = self.playbacks.issue();
        self.then_state_as(handle, predecessor, target, options);
        handle
    }

    /// [`Self::then_state`] for a handle from [`Self::issue_playback`]. A
    /// follow-on belongs to whoever owns the playback it follows.
    pub(crate) fn then_state_as(
        &mut self,
        handle: PlaybackHandle,
        predecessor: PlaybackHandle,
        target: StateTarget,
        options: FollowOnOptions,
    ) {
        if !self.playbacks.begin(handle, self.playbacks.owner(predecessor)) {
            return;
        }
        let channel = self
            .graph_instance
            .runtime
            .playback_channels
            .get_mut(&target.channel)
            .filter(|channel| options.is_valid() && channel.holds(predecessor) && channel.has_follow_on_room());
        let Some(channel) = channel else {
            self.playbacks.finish(handle, PlaybackResult::Rejected);
            return;
        };
        channel.commands.push(ChannelCommand::Then {
            predecessor,
            handle,
            state: target.state,
            options,
        });
        self.touch_playback();
    }

    /// Move the shown state's clips of `target`'s channel to `normalized` of
    /// their duration, when the channel next evaluates. A later seek replaces
    /// this one; a seek naming a state not shown by then does nothing.
    pub(crate) fn seek_state_target(&mut self, target: StateTarget, normalized: f32, events: AnimationSeekEvents) {
        if !normalized.is_finite() {
            return;
        }
        self.graph_instance
            .runtime
            .playback_channels
            .entry(target.channel)
            .or_default()
            .seek = Some(StateSeek {
            state: target.state,
            normalized,
            events,
        });
        self.touch_playback();
    }

    /// Stop a playback held by a playback channel. One still queued is cancelled at
    /// once, with what was queued to follow it. Any other ends in the channel's
    /// next evaluation. Returns whether a channel holds `handle`.
    pub(super) fn stop_channel_playback(&mut self, handle: PlaybackHandle) -> bool {
        let channels = &mut self.graph_instance.runtime.playback_channels;
        let Some(channel) = channels.values_mut().find(|channel| channel.holds(handle)) else {
            return false;
        };
        if channel.commands.iter().any(|command| command.started() == Some(handle)) {
            let playbacks = &mut self.playbacks;
            let mut cut = false;
            channel.commands.retain(|command| {
                let Some(started) = command.started() else {
                    return true;
                };
                cut |= started == handle;
                if cut {
                    playbacks.finish(started, PlaybackResult::Cancelled);
                }
                !cut
            });
        } else if !channel
            .commands
            .iter()
            .any(|command| matches!(command, ChannelCommand::Stop { handle: queued } if *queued == handle))
        {
            channel.commands.push(ChannelCommand::Stop { handle });
        }
        self.touch_playback();
        true
    }

    /// Record what the evaluation decided, and turn away requests for a channel
    /// the graph it ran does not have.
    pub(crate) fn settle_play_channels(&mut self, nodes: &[GraphNode]) {
        let runtime = &mut self.graph_instance.runtime;
        if runtime.playback_channels.is_empty() && runtime.playback_outcomes.is_empty() {
            return;
        }
        for outcome in runtime.playback_outcomes.drain(..) {
            match outcome {
                PlaybackOutcome::Finished(handle, result) => {
                    self.playbacks.finish(handle, result);
                }
                PlaybackOutcome::Contribution(handle, contribution) => {
                    self.playbacks.set_contribution(handle, contribution);
                }
            }
        }
        let playbacks = &mut self.playbacks;
        runtime.playback_channels.retain(|channel_id, channel| {
            let known = nodes
                .iter()
                .any(|node| matches!(node, GraphNode::PlaybackChannel { id, .. } if id == channel_id));
            if !known {
                end_channel(channel, PlaybackResult::Rejected, playbacks);
            }
            known
        });
    }

    /// The graph these channels played on is gone.
    pub(super) fn lose_play_channels(&mut self) {
        let channels = std::mem::take(&mut self.graph_instance.runtime.playback_channels);
        for channel in channels.values() {
            end_channel(channel, PlaybackResult::TargetLost, &mut self.playbacks);
        }
    }

    /// A reload kept what `old` channels it could. Whatever else they held has no
    /// target left.
    pub(super) fn lose_dropped_playbacks(&mut self, old: &HashMap<u32, PlayChannel>) {
        let kept: HashSet<PlaybackHandle> = self
            .graph_instance
            .runtime
            .playback_channels
            .values()
            .flat_map(PlayChannel::handles)
            .collect();
        for channel in old.values() {
            for handle in channel.handles().filter(|handle| !kept.contains(handle)) {
                end_playback(handle, PlaybackResult::TargetLost, &mut self.playbacks);
            }
        }
    }
}

fn end_channel(channel: &PlayChannel, result: PlaybackResult, playbacks: &mut PlaybackTable) {
    for handle in channel.handles() {
        end_playback(handle, result, playbacks);
    }
}

fn end_playback(handle: PlaybackHandle, result: PlaybackResult, playbacks: &mut PlaybackTable) {
    playbacks.finish(handle, result);
    playbacks.set_contribution(handle, PlaybackContribution::None);
}
