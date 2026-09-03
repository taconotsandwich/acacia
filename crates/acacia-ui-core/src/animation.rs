//! Animations as a mounted document holds them: which timeline a node is
//! running, when it started, and whether its clock is moving.
//!
//! The timeline itself - the keys, the pacing, how many runs there are - is
//! [`acacia_ui_style::animation::timeline`], and the values it produces are
//! written by the one sampler beside it. What belongs here is the part a
//! mounted node owns and a stylesheet cannot state: the clock an animation is
//! read against, and what pausing does to it.

use std::collections::HashMap;

use acacia_ui_style::animation::timeline::Timeline;
use acacia_ui_style::property::PlayState;

/// One animation running on one node.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimationState {
    /// What the animation moves, and the timing it moves by.
    pub timeline: Timeline,
    /// When the animation was started, on the clock the animation tick reads.
    start_time_secs: f64,
    /// Where the clock stopped, for as long as the animation is paused.
    paused_elapsed_secs: Option<f32>,
}

impl AnimationState {
    /// An animation of `timeline` started at `start_time_secs` and running.
    pub fn new(timeline: Timeline, start_time_secs: f64) -> Self {
        Self {
            timeline,
            start_time_secs,
            paused_elapsed_secs: None,
        }
    }

    /// How long this animation has been running at `time_secs`.
    ///
    /// It is negative for as long as the animation is waiting out a delay, and
    /// it stands still while the animation is paused.
    pub fn elapsed(&self, time_secs: f64) -> f32 {
        match self.paused_elapsed_secs {
            Some(elapsed_secs) => elapsed_secs,
            None => (time_secs - self.start_time_secs) as f32,
        }
    }

    /// Whether the clock is moving.
    pub fn play_state(&self) -> PlayState {
        match self.paused_elapsed_secs {
            Some(_) => PlayState::Paused,
            None => PlayState::Running,
        }
    }

    /// Stop or restart the clock, keeping the place it had reached.
    ///
    /// A paused animation carries on from where it stopped rather than from
    /// where it would have been had it kept running, which is the whole of
    /// what `animation-play-state` says and the reason the clock is state a
    /// node owns rather than a subtraction anyone can do.
    pub fn set_play_state(&mut self, play_state: PlayState, time_secs: f64) {
        match (play_state, self.paused_elapsed_secs) {
            (PlayState::Paused, None) => {
                self.paused_elapsed_secs = Some(self.elapsed(time_secs));
            }
            (PlayState::Running, Some(elapsed_secs)) => {
                self.start_time_secs = time_secs - elapsed_secs as f64;
                self.paused_elapsed_secs = None;
            }
            _ => {}
        }
    }
}

/// Active animations for a canvas, keyed by DOM node index.
pub type ActiveAnimations = HashMap<u32, Vec<AnimationState>>;

#[cfg(test)]
#[path = "tests/animation/mod.rs"]
mod tests;
