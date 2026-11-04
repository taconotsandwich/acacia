use serde::{Deserialize, Serialize};

use super::invalid;
use crate::AudioError;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HdrReleaseMode {
    /// The window falls 10 dB every `release_seconds`.
    Linear,
    /// The window closes on its target with `release_seconds` as time constant.
    #[default]
    Exponential,
}

/// The loudest voices lower the rest of the bus so quiet detail stays audible.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HdrConfig {
    /// Window top in decibels. Louder input moves the window up.
    pub threshold_db: f32,
    /// Input decibels per output decibel above the threshold, at least one.
    pub ratio: f32,
    /// Time constant of the window moving up. Zero moves it within 32 frames.
    pub attack_seconds: f32,
    /// How fast the window falls back, read by `release_mode`.
    pub release_seconds: f32,
    pub release_mode: HdrReleaseMode,
}

impl Default for HdrConfig {
    fn default() -> Self {
        Self {
            threshold_db: -12.0,
            ratio: 4.0,
            attack_seconds: 0.0,
            release_seconds: 1.0,
            release_mode: HdrReleaseMode::Exponential,
        }
    }
}

impl HdrConfig {
    /// Fails while the mixer cannot run HDR.
    pub fn require_runtime_support() -> Result<(), AudioError> {
        crate::event::gate::mix::hdr()
    }

    pub fn validate(&self) -> Result<(), AudioError> {
        if !self.threshold_db.is_finite() {
            return Err(invalid("threshold_db: must be finite"));
        }
        if !(self.ratio.is_finite() && self.ratio >= 1.0) {
            return Err(invalid("ratio: must be finite and at least 1"));
        }
        if !(self.attack_seconds.is_finite() && self.attack_seconds >= 0.0) {
            return Err(invalid("attack_seconds: must be finite and non-negative"));
        }
        if !(self.release_seconds.is_finite() && self.release_seconds >= 0.0) {
            return Err(invalid("release_seconds: must be finite and non-negative"));
        }
        Ok(())
    }
}
