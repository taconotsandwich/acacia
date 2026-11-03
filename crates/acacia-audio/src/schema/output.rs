use serde::{Deserialize, Serialize};

use super::{invalid, non_empty};
use crate::{AudioBackend, AudioError, Spatializer};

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
    /// Fails while the runtime cannot open secondary outputs.
    pub fn require_runtime_support() -> Result<(), AudioError> {
        crate::event::gate::output::secondary_outputs()
    }

    pub fn validate(&self) -> Result<(), AudioError> {
        non_empty("name", &self.name)?;
        non_empty("bus", &self.bus)?;
        if let Some(device) = &self.device {
            non_empty("device", device)?;
        }
        if !self.volume_db.is_finite() {
            return Err(invalid("volume_db: must be finite"));
        }
        Ok(())
    }
}

/// An ambisonic order from first to fifth.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AmbisonicOrder(pub u8);

impl Default for AmbisonicOrder {
    fn default() -> Self {
        Self(1)
    }
}

impl AmbisonicOrder {
    /// Fails while the runtime stops at first order.
    pub fn require_runtime_support() -> Result<(), AudioError> {
        crate::event::gate::output::ambisonic_orders()
    }

    pub fn validate(&self) -> Result<(), AudioError> {
        if !(1..=5).contains(&self.0) {
            return Err(invalid(format!(
                "order: {} must be between 1 and 5",
                self.0
            )));
        }
        Ok(())
    }

    pub fn channel_count(self) -> u16 {
        let side = u16::from(self.0) + 1;
        side * side
    }
}

/// Voices of one bus rendered as objects, and the spatializer for those over budget.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioObjectConfig {
    pub bus: String,
    pub max_objects: u32,
    #[serde(default)]
    pub fallback: Spatializer,
}

impl AudioObjectConfig {
    /// Fails while the runtime has no object pipeline.
    pub fn require_runtime_support() -> Result<(), AudioError> {
        crate::event::gate::output::audio_objects()
    }

    pub fn validate(&self) -> Result<(), AudioError> {
        non_empty("bus", &self.bus)?;
        if self.max_objects == 0 {
            return Err(invalid("max_objects: must be at least 1"));
        }
        Ok(())
    }
}
