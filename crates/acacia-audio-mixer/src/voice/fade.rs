use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FadeShape {
    #[default]
    Linear,
    EaseIn,
    EaseOut,
    SCurve,
}

impl FadeShape {
    test_access! {
        pub(crate) fn sample(self, t: f32) -> f32 {
            match self {
                Self::Linear => t,
                Self::EaseIn => t * t,
                Self::EaseOut => 1.0 - (1.0 - t) * (1.0 - t),
                Self::SCurve => t * t * (3.0 - 2.0 * t),
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Fade {
    pub seconds: f32,
    pub shape: FadeShape,
}

impl Fade {
    pub fn validate(self) -> Result<(), acacia_audio_core::AudioError> {
        if self.seconds.is_finite() && self.seconds >= 0.0 {
            Ok(())
        } else {
            Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "seconds",
                reason: "must be finite and non-negative",
            })
        }
    }
    pub const NONE: Self = Self {
        seconds: 0.0,
        shape: FadeShape::Linear,
    };

    pub const fn linear(seconds: f32) -> Self {
        Self {
            seconds,
            shape: FadeShape::Linear,
        }
    }

    pub const fn ease_in(seconds: f32) -> Self {
        Self {
            seconds,
            shape: FadeShape::EaseIn,
        }
    }

    pub const fn ease_out(seconds: f32) -> Self {
        Self {
            seconds,
            shape: FadeShape::EaseOut,
        }
    }

    pub const fn s_curve(seconds: f32) -> Self {
        Self {
            seconds,
            shape: FadeShape::SCurve,
        }
    }
}

#[cfg(feature = "test-support")]
pub mod state;
#[cfg(not(feature = "test-support"))]
mod state;

pub(crate) use state::FadeState;

pub use state::RecordedFade;

#[cfg(test)]
#[path = "../tests/voice/fade/mod.rs"]
mod tests;

pub trait FadeInternal: Sized {
    fn duration_samples(self, sample_rate: u32) -> u32;
}

impl FadeInternal for Fade {
    fn duration_samples(self, sample_rate: u32) -> u32 {
        if !self.seconds.is_finite() || self.seconds <= 0.0 {
            return 0;
        }
        (f64::from(self.seconds) * f64::from(sample_rate)).min(f64::from(u32::MAX)) as u32
    }
}
