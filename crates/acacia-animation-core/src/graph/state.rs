use acacia_core::playback::PlaybackOwner;
use acacia_curve::Ease;
use serde::{Deserialize, Serialize};

use super::ids::AnimationNodeId;

/// How many follow-ons a channel keeps; one more is rejected.
pub const MAX_FOLLOW_ONS: usize = 4;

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
#[non_exhaustive]
pub struct AnimationState {
    pub channel: AnimationNodeId,
    pub index: u16,
    pub name: String,
}

impl AnimationState {
    pub fn new(channel: AnimationNodeId, index: u16, name: impl Into<String>) -> Self {
        Self {
            channel,
            index,
            name: name.into(),
        }
    }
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
#[non_exhaustive]
pub struct AnimationFade {
    /// Seconds of blend from the pose shown. Zero cuts.
    pub seconds: f32,
    pub curve: Ease,
}

impl AnimationFade {
    pub const fn new(seconds: f32, curve: Ease) -> Self {
        Self { seconds, curve }
    }

    /// Replaces [`Self::seconds`].
    pub fn with_seconds(mut self, seconds: f32) -> Self {
        self.seconds = seconds;
        self
    }

    /// Replaces [`Self::curve`].
    pub fn with_curve(mut self, curve: Ease) -> Self {
        self.curve = curve;
        self
    }
}

/// Why an animator did not play a state or a montage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum AnimationPlayError {
    /// The fade's seconds are negative or not finite.
    #[error("fade must be finite and not negative")]
    InvalidFade,
    /// The speed is not finite.
    #[error("playback speed must be finite")]
    InvalidSpeed,
    /// The montage asset is not loaded.
    #[error("montage asset is not loaded")]
    MontageNotLoaded,
}

/// What a play does when its state already shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u8)]
#[non_exhaustive]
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
#[non_exhaustive]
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
#[non_exhaustive]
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
    pub fn is_valid(&self) -> bool {
        valid_seconds(self.fade)
    }
}

impl FollowOnOptions {
    pub fn is_valid(&self) -> bool {
        valid_seconds(self.fade) && valid_seconds(self.early_fade)
    }
}
