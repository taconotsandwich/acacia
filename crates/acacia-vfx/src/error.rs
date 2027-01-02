//! Why a particle system refused a value.

use std::fmt;

/// A particle system refused a value and keeps the state it had.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ParticleSystemError {
    /// The simulation speed is negative or not finite.
    SimulationSpeedOutOfRange,
    /// The time to simulate is negative or not finite.
    SecondsOutOfRange,
    /// The emitter's position or rotation is not finite, or a 3D rotation has
    /// no length.
    PoseOutOfRange,
    /// A parameter value is not finite.
    ParameterNotFinite,
    /// An emit override is not finite, its lifetime is not above zero or its
    /// size is negative.
    EmitParamsOutOfRange,
    /// A particle holds a value that is not finite, or a negative age,
    /// lifetime or size.
    ParticleOutOfRange,
}

impl fmt::Display for ParticleSystemError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::SimulationSpeedOutOfRange => "simulation speed must be finite and not negative",
            Self::SecondsOutOfRange => "the time to simulate must be finite and not negative",
            Self::PoseOutOfRange => "the emitter's position and rotation must be finite, and a 3D rotation not zero",
            Self::ParameterNotFinite => "a parameter value must be finite",
            Self::EmitParamsOutOfRange => {
                "emit overrides must be finite, with a lifetime above zero and a size that is not negative"
            }
            Self::ParticleOutOfRange => {
                "a particle's values must be finite, and its age, lifetime and size not negative"
            }
        })
    }
}

impl std::error::Error for ParticleSystemError {}

/// Refuses a time no system can simulate.
pub(crate) fn check_seconds(seconds: f32) -> Result<(), ParticleSystemError> {
    if seconds.is_finite() && seconds >= 0.0 {
        Ok(())
    } else {
        Err(ParticleSystemError::SecondsOutOfRange)
    }
}

/// Refuses a speed no system can run at.
pub fn check_simulation_speed(speed: f32) -> Result<(), ParticleSystemError> {
    if speed.is_finite() && speed >= 0.0 {
        Ok(())
    } else {
        Err(ParticleSystemError::SimulationSpeedOutOfRange)
    }
}
