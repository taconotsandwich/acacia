//! State playback channel queues and active/outgoing playback tracking for
//! [`crate::graph::GraphNode2D::PlaybackChannel`].

use acacia_animation_core::{AnimationSeekEvents, FollowOnOptions, MAX_FOLLOW_ONS, PlayStateOptions};
use acacia_core::playback::{PlaybackContribution, PlaybackHandle, PlaybackResult};
use acacia_curve::Ease;
use serde::{Deserialize, Serialize};

/// Maximum fading playbacks a channel tracks.
pub const MAX_CHANNEL_OUTGOING_2D: usize = 4;
const MAX_CHANNEL_COMMANDS_2D: usize = 2 * (MAX_FOLLOW_ONS + 1);

/// Queued request waiting for a playback channel's next evaluation.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(crate) enum ChannelCommand2D {
    PlayNow {
        handle: PlaybackHandle,
        state: u16,
        options: PlayStateOptions,
    },
    Then {
        predecessor: PlaybackHandle,
        handle: PlaybackHandle,
        state: u16,
        options: FollowOnOptions,
    },
    Stop {
        handle: PlaybackHandle,
    },
}

impl ChannelCommand2D {
    pub(crate) fn started(&self) -> Option<PlaybackHandle> {
        match self {
            Self::PlayNow { handle, .. } | Self::Then { handle, .. } => Some(*handle),
            Self::Stop { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(crate) struct StateSeek2D {
    pub(crate) state: u16,
    pub(crate) normalized: f32,
    pub(crate) events: AnimationSeekEvents,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(crate) struct ChannelPlayback2D {
    pub(crate) handle: PlaybackHandle,
    pub(crate) state: u16,
    pub(crate) ended: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(crate) struct FollowOn2D {
    pub(crate) handle: PlaybackHandle,
    pub(crate) state: u16,
    pub(crate) options: FollowOnOptions,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum PlaybackOutcome2D {
    Finished(PlaybackHandle, PlaybackResult),
    Contribution(PlaybackHandle, PlaybackContribution),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct PlayChannel2D {
    pub(crate) commands: Vec<ChannelCommand2D>,
    pub(crate) seek: Option<StateSeek2D>,
    pub(crate) active: Option<ChannelPlayback2D>,
    pub(crate) follow_ons: Vec<FollowOn2D>,
    pub(crate) outgoing: Vec<PlaybackHandle>,
    pub(crate) fade_curve: Ease,
}

impl PlayChannel2D {
    pub(crate) fn has_play(&self) -> bool {
        self.commands
            .iter()
            .any(|command| matches!(command, ChannelCommand2D::PlayNow { .. }))
    }

    pub(crate) fn holds(&self, handle: PlaybackHandle) -> bool {
        self.active.is_some_and(|active| active.handle == handle)
            || self.follow_on_index(handle).is_some()
            || self.commands.iter().any(|command| command.started() == Some(handle))
    }

    pub(crate) fn follow_on_index(&self, handle: PlaybackHandle) -> Option<usize> {
        self.follow_ons.iter().position(|follow| follow.handle == handle)
    }

    pub(crate) fn has_follow_on_room(&self) -> bool {
        let queued = self
            .commands
            .iter()
            .filter(|command| matches!(command, ChannelCommand2D::Then { .. }))
            .count();
        let kept = if self.has_play() { 0 } else { self.follow_ons.len() };
        kept + queued < MAX_FOLLOW_ONS
    }

    pub(crate) fn handles(&self) -> impl Iterator<Item = PlaybackHandle> + '_ {
        self.commands
            .iter()
            .filter_map(ChannelCommand2D::started)
            .chain(self.active.iter().map(|active| active.handle))
            .chain(self.follow_ons.iter().map(|follow| follow.handle))
            .chain(self.outgoing.iter().copied())
    }

    pub(crate) fn is_idle(&self) -> bool {
        self.commands.is_empty()
            && self.seek.is_none()
            && self.active.is_none()
            && self.follow_ons.is_empty()
            && self.outgoing.is_empty()
    }

    pub(crate) fn push_outgoing(&mut self, handle: PlaybackHandle, outcomes: &mut Vec<PlaybackOutcome2D>) {
        if self.outgoing.len() == MAX_CHANNEL_OUTGOING_2D {
            let oldest = self.outgoing.remove(0);
            outcomes.push(PlaybackOutcome2D::Contribution(oldest, PlaybackContribution::None));
        }
        self.outgoing.push(handle);
        outcomes.push(PlaybackOutcome2D::Contribution(handle, PlaybackContribution::Outgoing));
    }

    pub(crate) fn clear_outgoing(&mut self, outcomes: &mut Vec<PlaybackOutcome2D>) {
        for handle in self.outgoing.drain(..) {
            outcomes.push(PlaybackOutcome2D::Contribution(handle, PlaybackContribution::None));
        }
    }

    pub(crate) fn cancel_follow_ons(&mut self, from: usize, outcomes: &mut Vec<PlaybackOutcome2D>) {
        for follow in self.follow_ons.drain(from..) {
            outcomes.push(PlaybackOutcome2D::Finished(follow.handle, PlaybackResult::Cancelled));
        }
    }

    pub(crate) fn end_active(&mut self, result: PlaybackResult, outcomes: &mut Vec<PlaybackOutcome2D>) {
        if let Some(active) = self.active.take() {
            outcomes.push(PlaybackOutcome2D::Finished(active.handle, result));
            outcomes.push(PlaybackOutcome2D::Contribution(
                active.handle,
                PlaybackContribution::None,
            ));
        }
        self.cancel_follow_ons(0, outcomes);
    }

    pub(crate) fn interrupt(&mut self, outcomes: &mut Vec<PlaybackOutcome2D>) {
        self.end_active(PlaybackResult::Interrupted, outcomes);
        self.clear_outgoing(outcomes);
    }

    pub(crate) fn is_valid(&self) -> bool {
        self.commands.len() <= MAX_CHANNEL_COMMANDS_2D
            && self.commands.iter().all(|command| match command {
                ChannelCommand2D::PlayNow { options, .. } => options.is_valid(),
                ChannelCommand2D::Then { options, .. } => options.is_valid(),
                ChannelCommand2D::Stop { .. } => true,
            })
            && self.seek.is_none_or(|seek| seek.normalized.is_finite())
            && self.follow_ons.len() <= MAX_FOLLOW_ONS
            && self.follow_ons.iter().all(|follow| follow.options.is_valid())
            && self.outgoing.len() <= MAX_CHANNEL_OUTGOING_2D
    }
}
