use acacia_audio_core::{AmbisonicFormat, AudioError};
use glam::Quat;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum AmbisonicSpace {
    #[default]
    World,
    Listener,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AmbisonicOptions {
    pub format: AmbisonicFormat,
    /// Source orientation in Acacia coordinates: +Z forward, +Y up, +X left.
    /// World playback composes an attached entity's orientation with this offset.
    pub rotation: Quat,
    pub space: AmbisonicSpace,
}

impl Default for AmbisonicOptions {
    fn default() -> Self {
        Self {
            format: AmbisonicFormat::Ambix,
            rotation: Quat::IDENTITY,
            space: AmbisonicSpace::World,
        }
    }
}

impl AmbisonicOptions {
    pub fn validate(self) -> Result<Self, AudioError> {
        Ok(Self {
            rotation: acacia_audio_core::channels::ambisonics::normalize_rotation(self.rotation)?,
            ..self
        })
    }
}

#[cfg(test)]
#[path = "tests/ambisonic.rs"]
mod tests;
