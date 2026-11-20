use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DirectionalCone {
    pub forward: Vec3,
    /// Full cone angles in degrees.
    pub inner_angle: f32,
    pub outer_angle: f32,
    pub outer_gain: f32,
}

impl Default for DirectionalCone {
    fn default() -> Self {
        Self {
            forward: Vec3::Z,
            inner_angle: 360.0,
            outer_angle: 360.0,
            outer_gain: 1.0,
        }
    }
}

impl DirectionalCone {
    pub fn validate(self) -> Result<(), acacia_audio_core::AudioError> {
        let cone = self;
        if !cone.forward.is_finite()
            || !cone.forward.length_squared().is_finite()
            || cone.forward.length_squared() == 0.0
            || !cone.inner_angle.is_finite()
            || !cone.outer_angle.is_finite()
            || !(0.0..=360.0).contains(&cone.inner_angle)
            || !(cone.inner_angle..=360.0).contains(&cone.outer_angle)
            || !cone.outer_gain.is_finite()
            || !(0.0..=1.0).contains(&cone.outer_gain)
        {
            return Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "cone",
                reason: "requires a finite nonzero forward, 0 <= inner <= outer <= 360 degrees and gain in 0..=1",
            });
        }
        Ok(())
    }

    pub fn gain(self, toward_listener: Vec3) -> f32 {
        let forward = self.forward.normalize_or_zero();
        let direction = toward_listener.normalize_or_zero();
        if !forward.is_finite()
            || !direction.is_finite()
            || forward == Vec3::ZERO
            || direction == Vec3::ZERO
        {
            return 1.0;
        }
        let inner = finite(self.inner_angle, 360.0).clamp(0.0, 360.0) * 0.5;
        let outer = finite(self.outer_angle, 360.0).clamp(inner * 2.0, 360.0) * 0.5;
        let outer_gain = finite(self.outer_gain, 1.0).clamp(0.0, 1.0);
        let angle = forward.dot(direction).clamp(-1.0, 1.0).acos().to_degrees();
        if angle <= inner {
            1.0
        } else if angle >= outer {
            outer_gain
        } else {
            1.0 + (outer_gain - 1.0) * (angle - inner) / (outer - inner)
        }
    }
}

fn finite(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}
