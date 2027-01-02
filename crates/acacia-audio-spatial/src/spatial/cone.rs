use std::f32::consts::TAU;

use acacia_audio_core::engine::Validate;
use acacia_core::Vector3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct AudioCone {
    pub forward: Vector3,
    /// Full cone angles in radians, up to a whole turn.
    pub inner_angle: f32,
    pub outer_angle: f32,
    pub outer_gain: f32,
}

impl AudioCone {
    /// Replaces [`Self::forward`].
    pub fn with_forward(mut self, forward: Vector3) -> Self {
        self.forward = forward;
        self
    }

    /// Replaces [`Self::inner_angle`].
    pub fn with_inner_angle(mut self, inner_angle: f32) -> Self {
        self.inner_angle = inner_angle;
        self
    }

    /// Replaces [`Self::outer_angle`].
    pub fn with_outer_angle(mut self, outer_angle: f32) -> Self {
        self.outer_angle = outer_angle;
        self
    }

    /// Replaces [`Self::outer_gain`].
    pub fn with_outer_gain(mut self, outer_gain: f32) -> Self {
        self.outer_gain = outer_gain;
        self
    }
}

impl Default for AudioCone {
    fn default() -> Self {
        Self {
            forward: Vector3::UNIT_Z,
            inner_angle: TAU,
            outer_angle: TAU,
            outer_gain: 1.0,
        }
    }
}

impl Validate for AudioCone {
    fn validate(&self) -> Result<(), acacia_audio_core::AudioError> {
        let cone = self;
        if !cone.forward.is_finite()
            || !cone.forward.length_squared().is_finite()
            || cone.forward.length_squared() == 0.0
            || !cone.inner_angle.is_finite()
            || !cone.outer_angle.is_finite()
            || !(0.0..=TAU).contains(&cone.inner_angle)
            || !(cone.inner_angle..=TAU).contains(&cone.outer_angle)
            || !cone.outer_gain.is_finite()
            || !(0.0..=1.0).contains(&cone.outer_gain)
        {
            return Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "cone",
                reason: "requires a finite nonzero forward, 0 <= inner <= outer <= a whole turn in radians \
                         and gain in 0..=1",
            });
        }
        Ok(())
    }
}

pub(crate) fn finite(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}
