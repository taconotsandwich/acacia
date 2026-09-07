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
    pub(crate) fn sample(self, t: f32) -> f32 {
        match self {
            Self::Linear => t,
            Self::EaseIn => t * t,
            Self::EaseOut => 1.0 - (1.0 - t) * (1.0 - t),
            Self::SCurve => t * t * (3.0 - 2.0 * t),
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
    pub fn validate(self) -> Result<(), crate::AudioError> {
        if self.seconds.is_finite() && self.seconds >= 0.0 {
            Ok(())
        } else {
            Err(crate::AudioError::InvalidParameter {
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

    pub(crate) fn duration_samples(self, sample_rate: u32) -> u32 {
        if !self.seconds.is_finite() || self.seconds <= 0.0 {
            return 0;
        }
        (f64::from(self.seconds) * f64::from(sample_rate)).min(f64::from(u32::MAX)) as u32
    }
}

#[derive(Debug, Clone)]
pub struct FadeState {
    pub current: f32,
    pub target: f32,
    pub active: bool,
    pub shape: FadeShape,
    start: f32,
    elapsed: u32,
    duration: u32,
}

impl FadeState {
    pub fn new_fade_in(duration_samples: u32, shape: FadeShape) -> Self {
        Self::new_transition(0.0, 1.0, duration_samples, shape)
    }

    pub fn new_fade_out(duration_samples: u32, shape: FadeShape) -> Self {
        Self::new_transition(1.0, 0.0, duration_samples, shape)
    }

    pub fn new_transition(
        current: f32,
        target: f32,
        duration_samples: u32,
        shape: FadeShape,
    ) -> Self {
        Self {
            current: if duration_samples == 0 {
                target
            } else {
                current
            },
            target,
            active: duration_samples != 0 && current != target,
            shape,
            start: current,
            elapsed: 0,
            duration: duration_samples,
        }
    }

    pub fn new_instant(value: f32) -> Self {
        Self::new_transition(value, value, 0, FadeShape::Linear)
    }

    pub fn advance(&mut self) -> f32 {
        if !self.active {
            return self.current;
        }
        self.elapsed += 1;
        if self.elapsed >= self.duration {
            self.current = self.target;
            self.active = false;
            return self.current;
        }
        let t = self.elapsed as f32 / self.duration as f32;
        let weight = self.shape.sample(t);
        self.current = self.start + (self.target - self.start) * weight;
        self.current
    }

    pub fn is_complete(&self) -> bool {
        !self.active
    }

    pub(crate) fn remaining_samples(&self) -> u32 {
        if self.active {
            self.duration.saturating_sub(self.elapsed)
        } else {
            0
        }
    }
}

#[cfg(test)]
#[path = "../tests/voice/fade/mod.rs"]
mod tests;
