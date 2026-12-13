//! What every particle starts with.

use serde::{Deserialize, Serialize};

use crate::value::ParticleValue;
use crate::value::color::ParticleColor;

fn one() -> ParticleValue<f32> {
    ParticleValue::Constant(1.0)
}

fn zero() -> ParticleValue<f32> {
    ParticleValue::Constant(0.0)
}

/// Each particle's start values, sampled once at spawn at the emitter's cycle
/// progress.
///
/// Over-lifetime modifiers build on these: size and color modifiers multiply
/// the start size and color, a rotation modifier adds to the start rotation,
/// and the rotation advances by the start angular velocity every second.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct InitialValues {
    /// Seconds a particle lives.
    #[serde(default = "one")]
    pub lifetime: ParticleValue<f32>,
    /// Speed along the shape's direction, in units per second.
    #[serde(default = "one")]
    pub speed: ParticleValue<f32>,
    /// Size in world units (a billboard's width and height, a mesh's scale).
    #[serde(default = "one")]
    pub size: ParticleValue<f32>,
    /// Rotation in radians (a billboard's roll, a mesh's angle about its
    /// facing axis).
    #[serde(default = "zero")]
    pub rotation: ParticleValue<f32>,
    /// Spin in radians per second.
    #[serde(default = "zero")]
    pub angular_velocity: ParticleValue<f32>,
    /// Linear RGBA color.
    pub color: ParticleColor,
}

impl Default for InitialValues {
    fn default() -> Self {
        Self {
            lifetime: one(),
            speed: one(),
            size: one(),
            rotation: zero(),
            angular_velocity: zero(),
            color: ParticleColor::default(),
        }
    }
}
