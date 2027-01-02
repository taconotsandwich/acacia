use acacia_audio_core::engine::Validate;
use acacia_audio_effects::CurveShape;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct AudioFade {
    pub seconds: f32,
    pub shape: CurveShape,
}

impl AudioFade {
    pub const fn new(seconds: f32, shape: CurveShape) -> Self {
        Self { seconds, shape }
    }

    /// Replaces [`Self::seconds`].
    pub const fn with_seconds(mut self, seconds: f32) -> Self {
        self.seconds = seconds;
        self
    }

    /// Replaces [`Self::shape`].
    pub const fn with_shape(mut self, shape: CurveShape) -> Self {
        self.shape = shape;
        self
    }
}

impl AudioFade {
    pub const IMMEDIATE: Self = Self {
        seconds: 0.0,
        shape: CurveShape::Linear,
    };

    pub const fn linear(seconds: f32) -> Self {
        Self {
            seconds,
            shape: CurveShape::Linear,
        }
    }

    pub const fn ease_in(seconds: f32) -> Self {
        Self {
            seconds,
            shape: CurveShape::EaseIn,
        }
    }

    pub const fn ease_out(seconds: f32) -> Self {
        Self {
            seconds,
            shape: CurveShape::EaseOut,
        }
    }

    pub const fn s_curve(seconds: f32) -> Self {
        Self {
            seconds,
            shape: CurveShape::SCurve,
        }
    }
}

impl Validate for AudioFade {
    fn validate(&self) -> Result<(), acacia_audio_core::AudioError> {
        if self.seconds.is_finite() && self.seconds >= 0.0 {
            Ok(())
        } else {
            Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "seconds",
                reason: "must be finite and non-negative",
            })
        }
    }
}

pub trait FadeInternal: Sized {
    fn duration_samples(self, sample_rate: u32) -> u32;
}

impl FadeInternal for AudioFade {
    fn duration_samples(self, sample_rate: u32) -> u32 {
        if !self.seconds.is_finite() || self.seconds <= 0.0 {
            return 0;
        }
        (f64::from(self.seconds) * f64::from(sample_rate)).min(f64::from(u32::MAX)) as u32
    }
}

#[cfg(test)]
#[path = "tests/fade.rs"]
mod tests;
