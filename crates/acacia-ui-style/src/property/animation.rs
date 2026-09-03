//! The value types an animation's timing is stated in.
//!
//! They are grouped here because they are one concern: how many times an
//! animation runs, which way round each run plays, what it writes outside its
//! runs, and whether its clock is moving. A compiled timeline is made of these
//! and of the pacing types beside them, so the runtime never reads authored
//! syntax to answer a question about time.

use serde::{Deserialize, Serialize};

/// CSS `animation-iteration-count`: how many times an animation runs.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum IterationCount {
    /// A number of runs, which may be fractional: `2.5` stops half way through
    /// the third.
    Finite(f32),
    /// Runs that never stop being asked for.
    Infinite,
}

impl Default for IterationCount {
    fn default() -> Self {
        Self::Finite(1.0)
    }
}

impl IterationCount {
    /// How many runs this is, with an endless animation counting as infinity
    /// so that one comparison answers for both kinds.
    pub fn count(self) -> f32 {
        match self {
            Self::Finite(count) => count,
            Self::Infinite => f32::INFINITY,
        }
    }
}

/// CSS `animation-direction`: which way round each run plays.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlaybackDirection {
    /// Every run plays from the first keyframe to the last.
    #[default]
    Normal,
    /// Every run plays from the last keyframe to the first.
    Reverse,
    /// The first run plays forwards and every other run after it backwards, so
    /// the value never jumps back to where the run began.
    Alternate,
    /// `alternate` starting from the other end: the first run plays backwards.
    AlternateReverse,
}

impl PlaybackDirection {
    /// Whether run number `iteration`, counting from zero, plays backwards.
    pub fn reverses(self, iteration: f32) -> bool {
        let odd = iteration % 2.0 != 0.0;
        match self {
            Self::Normal => false,
            Self::Reverse => true,
            Self::Alternate => odd,
            Self::AlternateReverse => !odd,
        }
    }
}

/// CSS `animation-fill-mode`: what an animation writes outside its runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FillMode {
    /// Nothing. The element shows what the cascade resolved until the first
    /// run starts, and again once the last one ends.
    #[default]
    None,
    /// The last run's final values stay after it ends.
    Forwards,
    /// The first run's opening values apply while the animation waits out its
    /// delay.
    Backwards,
    /// Both: the animation covers everything from the moment it is mounted.
    Both,
}

impl FillMode {
    /// Whether the animation holds its opening values while it waits.
    pub fn fills_before(self) -> bool {
        matches!(self, Self::Backwards | Self::Both)
    }

    /// Whether the animation keeps its final values once it is over.
    pub fn fills_after(self) -> bool {
        matches!(self, Self::Forwards | Self::Both)
    }
}

/// CSS `animation-play-state`: whether an animation's clock is moving.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayState {
    #[default]
    Running,
    Paused,
}
