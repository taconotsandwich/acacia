//! The authored sprite animation clip and its on-disk representation.
//!
//! `SpriteAnimationClip` holds `Handle<Sprite>` frames — runtime handles, not
//! on-disk data — following the same split as `acacia-render2d`'s sprite
//! assets: the `Stored*` sibling carries the serde shape the loader
//! deserialises, and the loader bridges ids into handles.
//!
//! The playback helpers below are the single source of truth for directional
//! traversal semantics: `Animator2D` and the loader's validation both go
//! through them, so an authored clip samples identically wherever it is read.

use acacia_core::{Asset, AssetId, Resource};
use acacia_loader::Handle;
use acacia_render2d::sprite_asset::Sprite;
use serde::{Deserialize, Serialize};

/// Playback direction for a sprite animation.
///
/// Ping-pong directions reach the far endpoint and then return without
/// replaying that turning frame. Each authored repeat is one traversal, so
/// successive ping-pong repeats alternate direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackDirection {
    /// Frames `[0..N)` in order.
    #[default]
    Forward,
    /// First traversal is forward; each subsequent traversal reverses.
    PingPong,
    /// Frames `[N-1..=0]` per cycle.
    Reverse,
    /// First traversal is reverse; each subsequent traversal reverses.
    PingPongReverse,
}

/// Resolve a variable-duration frame sequence at absolute playback `time`.
/// `frame_offsets` contains one start offset per frame plus the traversal end.
/// `repeat_count == 0` means indefinite playback; positive counts clamp to the
/// endpoint reached by the final authored traversal.
pub fn playback_frame_at(
    time: f32,
    frame_offsets: &[f32],
    repeat_count: u32,
    direction: PlaybackDirection,
) -> Option<usize> {
    let timing = validate_frame_offsets(frame_offsets)?;
    if !time.is_finite() {
        return None;
    }
    let cycle_duration = playback_cycle_duration(frame_offsets, direction)?;
    let cycle_time = if repeat_count == 0 {
        time.rem_euclid(cycle_duration)
    } else {
        let playback_duration = playback_repeat_duration(frame_offsets, repeat_count, direction)?;
        if time >= playback_duration {
            return Some(final_frame_index(timing.frame_count, repeat_count, direction));
        }
        time.max(0.0).rem_euclid(cycle_duration)
    };
    if timing.frame_count == 1 {
        return Some(0);
    }
    let sample_time = match direction {
        PlaybackDirection::Forward => cycle_time,
        PlaybackDirection::Reverse => preceding_time(timing.traversal_duration - cycle_time),
        PlaybackDirection::PingPong if cycle_time < timing.traversal_duration => cycle_time,
        PlaybackDirection::PingPong => {
            let reverse_time = cycle_time - timing.traversal_duration;
            preceding_time(frame_offsets[timing.frame_count - 1] - reverse_time)
        }
        PlaybackDirection::PingPongReverse if cycle_time < timing.traversal_duration => {
            preceding_time(timing.traversal_duration - cycle_time)
        }
        PlaybackDirection::PingPongReverse => frame_offsets[1] + (cycle_time - timing.traversal_duration),
    };
    Some(frame_index_at(frame_offsets, sample_time))
}

/// Shortest repeating duration for indefinite playback.
///
/// Ping-pong playback includes each endpoint once per continuous loop.
pub fn playback_cycle_duration(frame_offsets: &[f32], direction: PlaybackDirection) -> Option<f32> {
    let timing = validate_frame_offsets(frame_offsets)?;
    let duration = match direction {
        PlaybackDirection::Forward | PlaybackDirection::Reverse => timing.traversal_duration,
        PlaybackDirection::PingPong | PlaybackDirection::PingPongReverse if timing.frame_count > 1 => {
            timing.traversal_duration + (frame_offsets[timing.frame_count - 1] - frame_offsets[1])
        }
        PlaybackDirection::PingPong | PlaybackDirection::PingPongReverse => timing.traversal_duration,
    };
    (duration.is_finite() && duration > 0.0).then_some(duration)
}

/// Total duration of a positive authored repeat count.
///
/// A ping-pong repeat is one directional traversal. `repeat_count == 0` is
/// indefinite and therefore has no finite duration.
pub fn playback_repeat_duration(frame_offsets: &[f32], repeat_count: u32, direction: PlaybackDirection) -> Option<f32> {
    if repeat_count == 0 {
        return None;
    }
    let timing = validate_frame_offsets(frame_offsets)?;
    let duration = match direction {
        PlaybackDirection::Forward | PlaybackDirection::Reverse => timing.traversal_duration * repeat_count as f32,
        PlaybackDirection::PingPong | PlaybackDirection::PingPongReverse if timing.frame_count == 1 => {
            timing.traversal_duration * repeat_count as f32
        }
        PlaybackDirection::PingPong | PlaybackDirection::PingPongReverse => {
            let complete_cycles = repeat_count / 2;
            let tail_duration = if repeat_count % 2 == 1 {
                timing.traversal_duration
            } else if direction == PlaybackDirection::PingPong {
                timing.first_frame_duration
            } else {
                timing.last_frame_duration
            };
            playback_cycle_duration(frame_offsets, direction)? * complete_cycles as f32 + tail_duration
        }
    };
    (duration.is_finite() && duration > 0.0).then_some(duration)
}

struct FrameTiming {
    frame_count: usize,
    traversal_duration: f32,
    first_frame_duration: f32,
    last_frame_duration: f32,
}

fn validate_frame_offsets(frame_offsets: &[f32]) -> Option<FrameTiming> {
    let frame_count = frame_offsets.len().checked_sub(1)?;
    if frame_count == 0 || frame_offsets.first().copied()? != 0.0 {
        return None;
    }
    for offsets in frame_offsets.windows(2) {
        if !offsets[0].is_finite() || !offsets[1].is_finite() || offsets[1] <= offsets[0] {
            return None;
        }
    }
    let traversal_duration = *frame_offsets.last()?;
    Some(FrameTiming {
        frame_count,
        traversal_duration,
        first_frame_duration: frame_offsets[1],
        last_frame_duration: traversal_duration - frame_offsets[frame_count - 1],
    })
}

fn final_frame_index(frame_count: usize, repeat_count: u32, direction: PlaybackDirection) -> usize {
    let last = frame_count - 1;
    match direction {
        PlaybackDirection::Forward => last,
        PlaybackDirection::Reverse => 0,
        PlaybackDirection::PingPong if repeat_count % 2 == 1 => last,
        PlaybackDirection::PingPong => 0,
        PlaybackDirection::PingPongReverse if repeat_count % 2 == 1 => 0,
        PlaybackDirection::PingPongReverse => last,
    }
}

fn frame_index_at(frame_offsets: &[f32], sample_time: f32) -> usize {
    let frame_count = frame_offsets.len() - 1;
    let mut lo = 0usize;
    let mut hi = frame_count;
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if frame_offsets[mid] <= sample_time {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo.min(frame_count - 1)
}

/// Frame-based sprite animation.
///
/// `frame_offsets` contains one cumulative start time per frame plus the
/// traversal end. `repeat_count` is the authored number of traversals (`0`
/// means indefinitely); ping-pong traversals alternate direction.
#[derive(Debug, Clone)]
pub struct SpriteAnimationClip {
    #[doc(hidden)]
    pub frames: Vec<Handle<Sprite>>,
    /// Cumulative frame start times followed by the traversal end. Its length
    /// is always `frames.len() + 1`.
    #[doc(hidden)]
    pub frame_offsets: Vec<f32>,
    /// Number of authored traversals. `0` means indefinite playback.
    #[doc(hidden)]
    pub repeat_count: u32,
    #[doc(hidden)]
    pub direction: PlaybackDirection,
}

impl SpriteAnimationClip {
    /// Duration of one complete traversal of the authored frame range.
    #[doc(hidden)]
    pub fn traversal_duration(&self) -> f32 {
        if self.frame_offsets.len() != self.frames.len() + 1 {
            return 0.0;
        }
        validate_frame_offsets(&self.frame_offsets)
            .map(|timing| timing.traversal_duration)
            .unwrap_or(0.0)
    }

    /// Total duration for finite playback. Indefinite clips return `None`.
    pub fn playback_duration(&self) -> Option<f32> {
        if self.frame_offsets.len() != self.frames.len() + 1 {
            return None;
        }
        playback_repeat_duration(&self.frame_offsets, self.repeat_count, self.direction)
    }

    /// Shortest repeating duration for indefinite playback.
    #[doc(hidden)]
    pub fn cycle_duration(&self) -> f32 {
        if self.frame_offsets.len() != self.frames.len() + 1 {
            return 0.0;
        }
        playback_cycle_duration(&self.frame_offsets, self.direction).unwrap_or(0.0)
    }

    /// Frame index at absolute playback `time`, including traversal direction
    /// and repeat-count semantics. Finite playback clamps to its first or final
    /// frame; indefinite playback wraps. Returns `0` when there are no frames.
    #[doc(hidden)]
    pub fn frame_at(&self, time: f32) -> usize {
        if self.frames.is_empty() {
            return 0;
        }
        if self.frame_offsets.len() != self.frames.len() + 1 {
            return 0;
        }
        playback_frame_at(time, &self.frame_offsets, self.repeat_count, self.direction).unwrap_or(0)
    }

    /// Timing parameters used by [`ClipTiming::advance`] and [`ClipTiming::progress`].
    #[doc(hidden)]
    pub fn timing(&self) -> ClipTiming {
        ClipTiming {
            traversal_duration: self.traversal_duration(),
            cycle_duration: self.cycle_duration(),
            playback_duration: self.playback_duration(),
        }
    }
}

/// Validation error from [`build_frame_offsets`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FrameOffsetsError {
    InvalidDuration { frame: usize, duration: f32 },
    Overflow,
}

/// Validates per-frame durations, accumulates cumulative `frame_offsets`
/// starting at `0.0`, and verifies finite cycle and repeat durations.
pub fn build_frame_offsets(
    frame_durations: &[f32],
    repeat_count: u32,
    direction: PlaybackDirection,
) -> Result<Vec<f32>, FrameOffsetsError> {
    let mut frame_offsets = Vec::with_capacity(frame_durations.len() + 1);
    frame_offsets.push(0.0);
    let mut elapsed = 0.0;
    for (frame, &duration) in frame_durations.iter().enumerate() {
        if !duration.is_finite() || duration <= 0.0 {
            return Err(FrameOffsetsError::InvalidDuration { frame, duration });
        }
        elapsed += duration;
        if !elapsed.is_finite() {
            return Err(FrameOffsetsError::Overflow);
        }
        frame_offsets.push(elapsed);
    }
    if !frame_durations.is_empty() {
        playback_cycle_duration(&frame_offsets, direction).ok_or(FrameOffsetsError::Overflow)?;
        if repeat_count != 0 && playback_repeat_duration(&frame_offsets, repeat_count, direction).is_none() {
            return Err(FrameOffsetsError::Overflow);
        }
    }
    Ok(frame_offsets)
}

/// Duration parameters shared by finite and indefinite clip playback cursors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipTiming {
    pub traversal_duration: f32,
    pub cycle_duration: f32,
    pub playback_duration: Option<f32>,
}

/// Result of advancing a frame-clip playback cursor by `dt` seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackStep {
    Unchanged,
    Updated,
    Finished,
    InvalidClip,
}

/// Shared mutable view over the playback fields of a sprite or tilemap
/// animator component.
pub struct ClipPlaybackCursor<'a> {
    pub time: &'a mut f32,
    pub speed: f32,
    pub playing: &'a mut bool,
    pub finished_pulse: &'a mut bool,
}

impl ClipTiming {
    /// Progress in `[0, 1]`, or `None` when `traversal_duration` is missing or non-positive.
    pub fn progress(self, time: f32) -> Option<f32> {
        if !self.traversal_duration.is_finite() || self.traversal_duration <= 0.0 {
            return None;
        }
        match self.playback_duration {
            Some(duration) => Some((time / duration).clamp(0.0, 1.0)),
            None => {
                let period = self.cycle_duration.max(f32::EPSILON);
                Some(time.rem_euclid(period) / period)
            }
        }
    }

    /// Advances `cursor` by `dt * cursor.speed` seconds, wrapping indefinite clips
    /// and clamping/finishing finite ones.
    pub fn advance(self, cursor: ClipPlaybackCursor<'_>, dt: f32) -> PlaybackStep {
        *cursor.finished_pulse = false;
        if !*cursor.playing || dt == 0.0 {
            return PlaybackStep::Unchanged;
        }
        if !self.traversal_duration.is_finite() || self.traversal_duration <= 0.0 {
            return PlaybackStep::InvalidClip;
        }
        let advance = dt * cursor.speed;
        if advance == 0.0 {
            return PlaybackStep::Unchanged;
        }
        match self.playback_duration {
            None => {
                let period = self.cycle_duration.max(f32::EPSILON);
                *cursor.time = (*cursor.time + advance).rem_euclid(period);
                PlaybackStep::Updated
            }
            Some(duration) => {
                let current = cursor.time.clamp(0.0, duration);
                let next = current + advance;
                if advance > 0.0 && next >= duration {
                    *cursor.time = duration;
                    *cursor.playing = false;
                    *cursor.finished_pulse = true;
                    PlaybackStep::Finished
                } else if advance < 0.0 && next <= 0.0 {
                    *cursor.time = 0.0;
                    *cursor.playing = false;
                    *cursor.finished_pulse = true;
                    PlaybackStep::Finished
                } else {
                    *cursor.time = next;
                    PlaybackStep::Updated
                }
            }
        }
    }
}

fn preceding_time(value: f32) -> f32 {
    if value <= 0.0 {
        0.0
    } else {
        f32::from_bits(value.to_bits() - 1)
    }
}

impl Resource for SpriteAnimationClip {}
impl Asset for SpriteAnimationClip {
    const TYPE_NAME: &'static str = "acacia.animation2d.spriteanimationclip";
}

impl Default for SpriteAnimationClip {
    fn default() -> Self {
        Self {
            frames: Vec::new(),
            frame_offsets: vec![0.0],
            repeat_count: 0,
            direction: PlaybackDirection::Forward,
        }
    }
}

/// Sole on-disk representation of a [`SpriteAnimationClip`]. Frames reference
/// `Sprite` assets by id and carry one explicit duration each.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredSpriteAnimationClip {
    pub frames: Vec<AssetId>,
    pub frame_durations: Vec<f32>,
    pub repeat_count: u32,
    pub direction: PlaybackDirection,
}

#[cfg(test)]
#[path = "tests/clip/mod.rs"]
mod tests;
