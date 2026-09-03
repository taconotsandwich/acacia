use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FadeShape {
    Linear,
    EaseIn,
    EaseOut,
    SCurve,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Fade {
    pub seconds: f32,
    pub shape: FadeShape,
}

impl Fade {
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

/// State for a gain fade. A1 records the requested shape while applying every
/// shape linearly; the shaped curves are evaluated by the A4 implementation.
#[derive(Debug, Clone)]
pub struct FadeState {
    pub current: f32,
    pub target: f32,
    /// Change per sample (positive for a rising fade, negative for a falling fade).
    pub rate: f32,
    pub active: bool,
    pub shape: FadeShape,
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
        if duration_samples == 0 {
            return Self {
                current: target,
                target,
                rate: 0.0,
                active: false,
                shape,
            };
        }
        Self {
            current,
            target,
            rate: (target - current) / duration_samples as f32,
            active: current != target,
            shape,
        }
    }

    pub fn new_instant(value: f32) -> Self {
        Self {
            current: value,
            target: value,
            rate: 0.0,
            active: false,
            shape: FadeShape::Linear,
        }
    }

    pub fn advance(&mut self) -> f32 {
        if !self.active {
            return self.current;
        }
        self.current += self.rate;
        let reached = if self.rate > 0.0 {
            self.current >= self.target
        } else {
            self.current <= self.target
        };
        if reached {
            self.current = self.target;
            self.active = false;
        }
        self.current
    }

    pub fn is_complete(&self) -> bool {
        !self.active
    }
}

#[cfg(test)]
#[path = "../tests/voice/fade/mod.rs"]
mod tests;
