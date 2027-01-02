use acacia_audio_core::AudioAmbisonicFormat;
use acacia_core::Quaternion;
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
#[non_exhaustive]
pub struct AudioAmbisonicOptions {
    pub format: AudioAmbisonicFormat,
    /// Source orientation in Acacia coordinates: +Z forward, +Y up, +X left.
    /// World playback composes an attached entity's orientation with this offset.
    pub rotation: Quaternion,
    pub space: AudioAmbisonicSpace,
}

impl AudioAmbisonicOptions {
    /// Replaces [`Self::format`].
    pub fn with_format(mut self, format: AudioAmbisonicFormat) -> Self {
        self.format = format;
        self
    }

    /// Replaces [`Self::rotation`].
    pub fn with_rotation(mut self, rotation: Quaternion) -> Self {
        self.rotation = rotation;
        self
    }

    /// Replaces [`Self::space`].
    pub fn with_space(mut self, space: AudioAmbisonicSpace) -> Self {
        self.space = space;
        self
    }
}

impl Default for AudioAmbisonicOptions {
    fn default() -> Self {
        Self {
            format: AudioAmbisonicFormat::Ambix,
            rotation: Quaternion::IDENTITY,
            space: AudioAmbisonicSpace::World,
        }
    }
}

#[cfg(test)]
#[path = "tests/ambisonic.rs"]
mod tests;
