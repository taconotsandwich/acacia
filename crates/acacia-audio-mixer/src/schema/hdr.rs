use acacia_audio_core::engine::Validate;
use serde::{Deserialize, Serialize};

use super::{require, require_finite, require_non_negative};
use acacia_audio_core::AudioError;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioHdrReleaseMode {
    /// The window falls 10 dB every `release_seconds`.
    Linear,
    /// The window closes on its target with `release_seconds` as time constant.
    #[default]
    Exponential,
}

/// The loudest voices lower the rest of the bus so quiet detail stays audible.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioHdrConfig {
    /// Window top in decibels. Louder input moves the window up.
    pub threshold_db: f32,
    /// Input decibels per output decibel above the threshold, at least one.
    pub ratio: f32,
    /// Time constant of the window moving up. Zero moves it within 32 frames.
    pub attack_seconds: f32,
    /// How fast the window falls back, read by `release_mode`.
    pub release_seconds: f32,
    pub release_mode: AudioHdrReleaseMode,
}

impl Default for AudioHdrConfig {
    fn default() -> Self {
        Self {
            threshold_db: -12.0,
            ratio: 4.0,
            attack_seconds: 0.0,
            release_seconds: 1.0,
            release_mode: AudioHdrReleaseMode::Exponential,
        }
    }
}

impl Validate for AudioHdrConfig {
    fn validate(&self) -> Result<(), AudioError> {
        require_finite("threshold_db", self.threshold_db)?;
        require(
            self.ratio.is_finite() && self.ratio >= 1.0,
            "ratio",
            "must be finite and at least 1",
        )?;
        require_non_negative("attack_seconds", self.attack_seconds)?;
        require_non_negative("release_seconds", self.release_seconds)
    }
}
