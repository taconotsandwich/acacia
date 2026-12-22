//! Direct play of a playback channel's states: the requests waiting for the
//! node's next evaluation and the playback that holds it.

use acacia_core::playback::{PlaybackContribution, PlaybackHandle, PlaybackOwner, PlaybackResult};
use acacia_curve::Ease;
use serde::{Deserialize, Serialize};

use crate::graph::descriptor::AnimationNodeId;

/// How many follow-ons a channel keeps; one more is rejected.
pub const MAX_FOLLOW_ONS: usize = 4;
/// How many fading playbacks a channel tracks. The oldest beyond this reads as
/// contributing nothing, whatever is left of it in the blend.
const MAX_CHANNEL_OUTGOING: usize = 4;
/// One play, its follow-ons and a stop for each playback a channel holds.
const MAX_CHANNEL_COMMANDS: usize = 2 * (MAX_FOLLOW_ONS + 1);

/// A state of a playback channel node: the node's authored id and the state's
/// index in authoring order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StateTarget {
    pub channel: u32,
    pub state: u16,
}

/// A state of a playback channel node, as scripts name it: the channel's
/// authored id, the state's index in authoring order and its name. The name
/// only reads back for people; the channel and index pick the state.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AnimationState {
    pub channel: AnimationNodeId,
    pub index: u16,
    pub name: String,
}

impl AnimationState {
    pub(crate) fn target(&self) -> StateTarget {
        StateTarget {
            channel: self.channel.0,
            state: self.index,
        }
    }
}

/// A blend into a played state. The default cuts.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AnimationFade {
    /// Seconds of blend from the pose shown. Zero cuts.
    pub seconds: f32,
    pub curve: Ease,
}

/// What a play does when its state already shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum AnimationRestart {
    /// Enter it again from its start, fading from the pose it shows.
    #[default]
    Restart = 0,
    /// Keep its clock and take over the channel, with no fade.
    Continue = 1,
}

impl AnimationRestart {
    pub(crate) fn from_raw(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Restart),
            1 => Some(Self::Continue),
            _ => None,
        }
    }
}

/// Where a played state's clips start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum AnimationSync {
    #[default]
    None = 0,
    /// At the normalized time the state it leaves had at the start of this
    /// update, so both advance by the same delta.
    NormalizedTime = 1,
}

impl AnimationSync {
    pub(crate) fn from_raw(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::None),
            1 => Some(Self::NormalizedTime),
            _ => None,
        }
    }
}

/// Which tag events a seek lets through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum AnimationSeekEvents {
    /// None on this animator for the update the seek lands in. Tags are still
    /// tracked: a range the seek lands in reads active with no `Enter`, and
    /// fires `Exit` if playback later leaves it.
    #[default]
    Silent = 0,
    /// Ranges fire `Enter` and `Exit` for where the seek lands. Points it jumps
    /// over do not fire; those playback crosses after landing do.
    ResolveRanges = 1,
}

impl AnimationSeekEvents {
    pub(crate) fn from_raw(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Silent),
            1 => Some(Self::ResolveRanges),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct PlayStateOptions {
    /// Seconds of blend from the pose shown. Zero cuts.
    pub fade: f32,
    pub curve: Ease,
    pub restart: AnimationRestart,
    pub sync: AnimationSync,
    pub owner: PlaybackOwner,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct FollowOnOptions {
    /// Seconds of blend from the state it follows. Zero cuts.
    pub fade: f32,
    pub curve: Ease,
    /// Starts this many seconds before the clip it follows ends, at the speed
    /// that clip plays.
    pub early_fade: f32,
    pub sync: AnimationSync,
}

fn valid_seconds(seconds: f32) -> bool {
    seconds.is_finite() && seconds >= 0.0
}

impl PlayStateOptions {
    pub(crate) fn is_valid(&self) -> bool {
        valid_seconds(self.fade) && self.curve.validate().is_ok()
    }
}

impl FollowOnOptions {
    pub(crate) fn is_valid(&self) -> bool {
        valid_seconds(self.fade) && valid_seconds(self.early_fade) && self.curve.validate().is_ok()
    }
}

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
