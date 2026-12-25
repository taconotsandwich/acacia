//! Direct play of a playback channel's states: the requests waiting for the
//! node's next evaluation and the playback that holds it.

use acacia_animation_core::{AnimationSeekEvents, FollowOnOptions, MAX_FOLLOW_ONS, PlayStateOptions};
use acacia_core::playback::{PlaybackContribution, PlaybackHandle, PlaybackResult};
use acacia_curve::Ease;
use serde::{Deserialize, Serialize};

/// How many fading playbacks a channel tracks. The oldest beyond this reads as
/// contributing nothing, whatever is left of it in the blend.
const MAX_CHANNEL_OUTGOING: usize = 4;
/// One play, its follow-ons and a stop for each playback a channel holds.
const MAX_CHANNEL_COMMANDS: usize = 2 * (MAX_FOLLOW_ONS + 1);

/// A request waiting for the channel's next evaluation.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(crate) enum ChannelCommand {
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

impl ChannelCommand {
    /// The playback this request starts.
    pub(crate) fn started(&self) -> Option<PlaybackHandle> {
        match self {
            Self::PlayNow { handle, .. } | Self::Then { handle, .. } => Some(*handle),
            Self::Stop { .. } => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(crate) struct StateSeek {
    pub(crate) state: u16,
    pub(crate) normalized: f32,
    pub(crate) events: AnimationSeekEvents,
}

/// The playback that holds a channel. Its state stays shown after its clip ends,
/// until something replaces it.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(crate) struct ChannelPlayback {
    pub(crate) handle: PlaybackHandle,
    pub(crate) state: u16,
    pub(crate) ended: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(crate) struct FollowOn {
    pub(crate) handle: PlaybackHandle,
    pub(crate) state: u16,
    pub(crate) options: FollowOnOptions,
}

/// What an evaluation decided about a playback, for the animator to record when
/// the evaluation is done.
#[derive(Debug, Clone, Copy)]
pub(crate) enum PlaybackOutcome {
    Finished(PlaybackHandle, PlaybackResult),
    Contribution(PlaybackHandle, PlaybackContribution),
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct PlayChannel {
    pub(crate) commands: Vec<ChannelCommand>,
    pub(crate) seek: Option<StateSeek>,
    pub(crate) active: Option<ChannelPlayback>,
    pub(crate) follow_ons: Vec<FollowOn>,
    /// Playbacks replaced during the running fade, oldest first.
    pub(crate) outgoing: Vec<PlaybackHandle>,
    /// The curve of the running fade, when a play started it.
    pub(crate) fade_curve: Ease,
}

impl PlayChannel {
    pub(crate) fn has_play(&self) -> bool {
        self.commands
            .iter()
            .any(|command| matches!(command, ChannelCommand::PlayNow { .. }))
    }

    /// Whether `handle` is queued, plays or waits to follow here.
    pub(crate) fn holds(&self, handle: PlaybackHandle) -> bool {
        self.active.is_some_and(|active| active.handle == handle)
            || self.follow_on_index(handle).is_some()
            || self.commands.iter().any(|command| command.started() == Some(handle))
    }

    pub(crate) fn follow_on_index(&self, handle: PlaybackHandle) -> Option<usize> {
        self.follow_ons.iter().position(|follow| follow.handle == handle)
    }

    /// Whether another follow-on fits. A queued play cancels those already kept.
    pub(crate) fn has_follow_on_room(&self) -> bool {
        let queued = self
            .commands
            .iter()
            .filter(|command| matches!(command, ChannelCommand::Then { .. }))
            .count();
        let kept = if self.has_play() { 0 } else { self.follow_ons.len() };
        kept + queued < MAX_FOLLOW_ONS
    }

    /// Every playback that still reads from this channel.
    pub(crate) fn handles(&self) -> impl Iterator<Item = PlaybackHandle> + '_ {
        self.commands
            .iter()
            .filter_map(ChannelCommand::started)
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

    /// Track a replaced playback for as long as the running fade shows it.
    pub(crate) fn push_outgoing(&mut self, handle: PlaybackHandle, outcomes: &mut Vec<PlaybackOutcome>) {
        if self.outgoing.len() == MAX_CHANNEL_OUTGOING {
            let oldest = self.outgoing.remove(0);
            outcomes.push(PlaybackOutcome::Contribution(oldest, PlaybackContribution::None));
        }
        self.outgoing.push(handle);
        outcomes.push(PlaybackOutcome::Contribution(handle, PlaybackContribution::Outgoing));
    }

    pub(crate) fn clear_outgoing(&mut self, outcomes: &mut Vec<PlaybackOutcome>) {
        for handle in self.outgoing.drain(..) {
            outcomes.push(PlaybackOutcome::Contribution(handle, PlaybackContribution::None));
        }
    }

    /// Cancel the follow-ons from index `from` on.
    pub(crate) fn cancel_follow_ons(&mut self, from: usize, outcomes: &mut Vec<PlaybackOutcome>) {
        for follow in self.follow_ons.drain(from..) {
            outcomes.push(PlaybackOutcome::Finished(follow.handle, PlaybackResult::Cancelled));
        }
    }

    /// End the active playback with `result`. It stops contributing, and what
    /// was to follow it never starts.
    pub(crate) fn end_active(&mut self, result: PlaybackResult, outcomes: &mut Vec<PlaybackOutcome>) {
        if let Some(active) = self.active.take() {
            outcomes.push(PlaybackOutcome::Finished(active.handle, result));
            outcomes.push(PlaybackOutcome::Contribution(active.handle, PlaybackContribution::None));
        }
        self.cancel_follow_ons(0, outcomes);
    }

    /// The node went back to its spawn state. Queued requests still apply.
    pub(super) fn interrupt(&mut self, outcomes: &mut Vec<PlaybackOutcome>) {
        self.end_active(PlaybackResult::Interrupted, outcomes);
        self.clear_outgoing(outcomes);
    }

    /// Checks a restored channel. A state or node the graph does not have is
    /// not malformed: a reload can leave that, and the next evaluation ends it.
    pub(crate) fn is_valid(&self) -> bool {
        self.commands.len() <= MAX_CHANNEL_COMMANDS
            && self.commands.iter().all(|command| match command {
                ChannelCommand::PlayNow { options, .. } => options.is_valid(),
                ChannelCommand::Then { options, .. } => options.is_valid(),
                ChannelCommand::Stop { .. } => true,
            })
            && self.seek.is_none_or(|seek| seek.normalized.is_finite())
            && self.follow_ons.len() <= MAX_FOLLOW_ONS
            && self.follow_ons.iter().all(|follow| follow.options.is_valid())
            && self.outgoing.len() <= MAX_CHANNEL_OUTGOING
    }
}
