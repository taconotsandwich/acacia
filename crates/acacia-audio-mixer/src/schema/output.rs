use serde::{Deserialize, Serialize};

use super::{require, require_finite, require_text};
use crate::AudioBackend;
use acacia_audio_core::AudioError;
use acacia_audio_spatial::AudioSpatializer;

/// A second device fed from one bus, independent of the main output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SecondaryOutputConfig {
    pub name: String,
    pub bus: String,
    /// The default device of the backend when absent.
    #[serde(default)]
    pub device: Option<String>,
    #[serde(default)]
    pub backend: Option<AudioBackend>,
    #[serde(default)]
    pub volume_db: f32,
}

impl SecondaryOutputConfig {
    pub fn validate(&self) -> Result<(), AudioError> {
        require_text("name", &self.name)?;
        require_text("bus", &self.bus)?;
        if let Some(device) = &self.device {
            require_text("device", device)?;
        }
        require_finite("volume_db", self.volume_db)
    }
}

/// An ambisonic order from first to fifth.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct AmbisonicOrder(u8);

impl Default for AmbisonicOrder {
    fn default() -> Self {
        Self(1)
    }
}

impl AmbisonicOrder {
    /// The order `value`, from 1 to 5.
    pub fn new(value: u8) -> Result<Self, AudioError> {
        require((1..=5).contains(&value), "order", "must be between 1 and 5")?;
        Ok(Self(value))
    }

    pub fn value(self) -> u8 {
        self.0
    }

    pub fn channel_count(self) -> u16 {
        let side = u16::from(self.0) + 1;
        side * side
    }
}

impl TryFrom<u8> for AmbisonicOrder {
    type Error = AudioError;

    fn try_from(value: u8) -> Result<Self, AudioError> {
        Self::new(value)
    }
}

impl From<AmbisonicOrder> for u8 {
    fn from(order: AmbisonicOrder) -> Self {
        order.0
    }
}

/// Voices of one bus rendered as objects, and the spatializer for those over budget.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioObjectConfig {
    pub bus: String,
    pub max_objects: u32,
    #[serde(default)]
    pub fallback: AudioSpatializer,
}

impl AudioObjectConfig {
    pub fn validate(&self) -> Result<(), AudioError> {
        require_text("bus", &self.bus)?;
        require_text("fallback", self.fallback.name())?;
        require(self.max_objects > 0, "max_objects", "must be at least 1")
    }
}
