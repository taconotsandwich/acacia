use acacia_audio_effects::{CurveShape, CurveShapeInternal as _};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RecordedGroupGate {
    Waiting,
    Started { dsp_sample: u64, render_frame: u64 },
    Cancelled { render_frame: Option<u64> },
    Rejected { render_frame: Option<u64> },
}

#[derive(Debug, Clone)]
pub struct FadeState {
    pub current: f32,
    pub target: f32,
    pub active: bool,
    pub shape: CurveShape,
    start: f32,
    elapsed: u32,
    duration: u32,
}

impl FadeState {
    pub fn new_fade_in(duration_samples: u32, shape: CurveShape) -> Self {
        Self::new_transition(0.0, 1.0, duration_samples, shape)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn new_fade_out(duration_samples: u32, shape: CurveShape) -> Self {
        Self::new_transition(1.0, 0.0, duration_samples, shape)
    }

    pub fn new_transition(current: f32, target: f32, duration_samples: u32, shape: CurveShape) -> Self {
        Self {
            current: if duration_samples == 0 { target } else { current },
            target,
            active: duration_samples != 0 && current != target,
            shape,
            start: current,
            elapsed: 0,
            duration: duration_samples,
        }
    }

    pub fn new_instant(value: f32) -> Self {
        Self::new_transition(value, value, 0, CurveShape::Linear)
    }

    pub fn advance(&mut self) -> f32 {
        self.advance_frames(1)
    }

    /// Total duration of this fade envelope in samples (`0` if instant).
    pub fn duration_samples(&self) -> u32 {
        self.duration
    }

    /// Samples elapsed within the current fade envelope.
    pub fn elapsed_samples(&self) -> u32 {
        self.elapsed.min(self.duration)
    }

    /// Normalized linear progress (`0.0..=1.0`, `1.0` when complete or instant).
    pub fn progress(&self) -> f32 {
        if !self.active || self.duration == 0 {
            1.0
        } else {
            (self.elapsed as f32 / self.duration as f32).clamp(0.0, 1.0)
        }
    }

    pub fn advance_frames(&mut self, frames: u32) -> f32 {
        if !self.active {
            return self.current;
        }
        self.elapsed = self.elapsed.saturating_add(frames);
        if self.elapsed >= self.duration {
            self.current = self.target;
            self.active = false;
            return self.current;
        }
        let t = self.elapsed as f32 / self.duration as f32;
        let weight = self.shape.sample(f64::from(t)) as f32;
        self.current = self.start + (self.target - self.start) * weight;
        self.current
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn is_complete(&self) -> bool {
        !self.active
    }

    pub fn remaining_samples(&self) -> u32 {
        if self.active {
            self.duration.saturating_sub(self.elapsed)
        } else {
            0
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct RecordedFade {
    pub current: f32,
    pub target: f32,
    pub active: bool,
    pub shape: CurveShape,
    pub start: f32,
    pub elapsed: u32,
    pub duration: u32,
}

impl RecordedFade {
    pub fn capture(fade: &FadeState) -> Option<Self> {
        let result = Self {
            current: fade.current,
            target: fade.target,
            active: fade.active,
            shape: fade.shape,
            start: fade.start,
            elapsed: fade.elapsed,
            duration: fade.duration,
        };
        result.validate().ok().map(|()| result)
    }

    pub fn validate(self) -> Result<(), acacia_audio_core::AudioError> {
        if [self.current, self.target, self.start]
            .iter()
            .all(|value| value.is_finite())
            && (!self.active || self.elapsed < self.duration)
        {
            Ok(())
        } else {
            Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "recorded fade",
                reason: "invalid fade levels or cursor",
            })
        }
    }

    pub fn prepare(self) -> FadeState {
        FadeState {
            current: self.current,
            target: self.target,
            active: self.active,
            shape: self.shape,
            start: self.start,
            elapsed: self.elapsed,
            duration: self.duration,
        }
    }
}

#[cfg(test)]
#[path = "tests/fade.rs"]
mod tests;
