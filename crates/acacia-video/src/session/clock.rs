//! Where a session's position comes from.
//!
//! v1 plays video against the audio sample cursor, which is the right master
//! when there is sound and the wrong one when there is not. Timeline scrubbing
//! and deterministic capture want a position handed to them outright, and a
//! silent clip wants engine time. Those are three answers to one question --
//! "what moved the position this tick?" -- so the question is named here and
//! the session asks it rather than assuming the audio answer.

/// What drives a clock's position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ClockSource {
    /// The audio sample cursor, falling back to engine time on any tick the
    /// mixer reports no master -- a silent clip, a voice that has not started,
    /// a build without the `audio` feature. Refusing to advance would stall
    /// the picture rather than keep it synchronised with anything.
    #[default]
    AudioMaster,
    /// Engine time alone, scaled by the session's speed.
    EngineTime,
    /// Nothing. The position only changes when its owner sets it, which is
    /// what a timeline scrub and a deterministic capture both need.
    Manual,
}

/// What one clock step did.
///
/// The clock reports the boundary it crossed; deciding what a crossing means
/// for the transport belongs to the session, which owns the transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockStep {
    /// The position did not move, or moved without crossing anything.
    Advanced,
    /// The position wrapped past the end of a looping clip.
    Looped,
    /// The position reached the end of a clip that does not loop.
    Ended,
}

/// How the clip is being played, for one step.
///
/// Passed in rather than stored because all three belong to the transport and
/// change under it -- a clock that cached them would answer with last tick's
/// speed after a `playback-speed` edit.
#[derive(Clone, Copy, Debug)]
pub struct Motion {
    pub duration: f64,
    pub speed: f32,
    pub looping: bool,
    /// Whether the transport is running. A held or stopped clip does not move
    /// even when a master position is available.
    pub playing: bool,
}

/// A session's position, and what moves it.
#[derive(Clone, Copy, Debug)]
pub struct PlaybackClock {
    source: ClockSource,
    position: f64,
    /// Which wrap of a looping clip the master is on, so a crossed loop
    /// boundary is reported once rather than every tick that stays past it.
    /// Only a master position needs this: engine time wraps the position
    /// itself and sees each crossing exactly once.
    loop_index: u64,
}

impl PlaybackClock {
    pub fn new(source: ClockSource) -> Self {
        Self {
            source,
            position: 0.0,
            loop_index: 0,
        }
    }

    pub fn source(&self) -> ClockSource {
        self.source
    }

    /// Change what drives the position. The position itself is left where it
    /// is, so handing a playing clip to a timeline does not make it jump.
    pub fn set_source(&mut self, source: ClockSource) {
        self.source = source;
        self.loop_index = 0;
    }

    pub fn position(&self) -> f64 {
        self.position
    }

    /// Move to `seconds`, clamped into the clip. A clip with no known length
    /// clamps to zero, because every position in it is equally unfounded.
    pub fn seek_to(&mut self, seconds: f64, duration: f64) {
        if !seconds.is_finite() {
            return;
        }
        let duration = finite_nonnegative(duration);
        self.position = if duration > 0.0 {
            seconds.clamp(0.0, duration)
        } else {
            0.0
        };
        self.loop_index = 0;
    }

    /// Back to the start, as a stop leaves it.
    pub fn rewind(&mut self) {
        self.position = 0.0;
        self.loop_index = 0;
    }

    /// Place the position without clamping or resetting anything else. For an
    /// owner that is the authority on where the clip is -- a timeline scrub, a
    /// capture stepping frame by frame.
    pub fn set_position(&mut self, seconds: f64) {
        if seconds.is_finite() {
            self.position = seconds;
        }
    }

    /// Forget which wrap of a looping clip the master was on. A voice that has
    /// been stopped and restarted counts wraps from zero again.
    pub fn reset_loop_index(&mut self) {
        self.loop_index = 0;
    }

    /// Move the position one tick and report the boundary it crossed.
    ///
    /// `master` is the sample cursor's position in seconds, when the mixer has
    /// one. It is consulted only by [`ClockSource::AudioMaster`].
    pub fn step(&mut self, master: Option<f64>, dt: f64, motion: Motion) -> ClockStep {
        if !self.position.is_finite() {
            self.position = 0.0;
        }
        let duration = finite_nonnegative(motion.duration);
        if !motion.playing || duration <= 0.0 {
            return ClockStep::Advanced;
        }
        match self.source {
            ClockSource::Manual => ClockStep::Advanced,
            ClockSource::AudioMaster => match master.filter(|value| value.is_finite()) {
                Some(master) => self.follow(master, duration, motion.looping),
                None => self.tick_forward(dt, duration, motion),
            },
            ClockSource::EngineTime => self.tick_forward(dt, duration, motion),
        }
    }

    /// Engine time: accumulate `dt` at the session's speed.
    fn tick_forward(&mut self, dt: f64, duration: f64, motion: Motion) -> ClockStep {
        let dt = finite_nonnegative(dt);
        let speed = finite_nonnegative_f32(motion.speed);
        self.position += dt * f64::from(speed);
        if self.position < duration {
            return ClockStep::Advanced;
        }
        if motion.looping {
            self.position = self.position.rem_euclid(duration);
            ClockStep::Looped
        } else {
            self.position = duration;
            ClockStep::Ended
        }
    }

    /// A master position: take it rather than integrate towards it, so drift
    /// cannot accumulate.
    fn follow(&mut self, master: f64, duration: f64, looping: bool) -> ClockStep {
        if looping {
            let loop_index = (master / duration).floor().max(0.0) as u64;
            let crossed = loop_index > self.loop_index;
            self.loop_index = loop_index;
            self.position = master.rem_euclid(duration);
            return if crossed {
                ClockStep::Looped
            } else {
                ClockStep::Advanced
            };
        }
        if master >= duration {
            self.position = duration;
            ClockStep::Ended
        } else {
            self.position = master.max(0.0);
            ClockStep::Advanced
        }
    }
}

impl Default for PlaybackClock {
    fn default() -> Self {
        Self::new(ClockSource::default())
    }
}

fn finite_nonnegative(value: f64) -> f64 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

fn finite_nonnegative_f32(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

#[cfg(test)]
#[path = "../tests/session/clock/mod.rs"]
mod tests;
