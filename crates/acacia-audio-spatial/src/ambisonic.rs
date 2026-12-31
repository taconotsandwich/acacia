use acacia_audio_core::{AudioAmbisonicFormat, AudioError};
use glam::Quat;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum AudioAmbisonicSpace {
    #[default]
    World,
    Listener,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioAmbisonicOptions {
    pub format: AudioAmbisonicFormat,
    /// Source orientation in Acacia coordinates: +Z forward, +Y up, +X left.
    /// World playback composes an attached entity's orientation with this offset.
    pub rotation: Quat,
    pub space: AudioAmbisonicSpace,
}

impl Default for AudioAmbisonicOptions {
    fn default() -> Self {
        Self {
            format: AudioAmbisonicFormat::Ambix,
            rotation: Quat::IDENTITY,
            space: AudioAmbisonicSpace::World,
        }
    }
}

impl AudioAmbisonicOptions {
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
