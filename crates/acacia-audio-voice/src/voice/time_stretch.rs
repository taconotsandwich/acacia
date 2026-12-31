use acacia_audio_core::engine::Validate;
use serde::{Deserialize, Serialize};

pub mod mapping;
pub mod processor;
pub use processor::PreparedTimeStretch;

/// Analysis resolution for independent tempo and musical transposition.
/// Shorter windows need less lookahead; longer windows resolve low frequencies
/// more precisely. The frame counts are at the source sample rate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
#[serde(rename_all = "snake_case")]
pub enum AudioTimeStretchQuality {
    LowLatency = 0,
    #[default]
    Balanced = 1,
    HighQuality = 2,
}

impl TryFrom<u8> for AudioTimeStretchQuality {
    type Error = acacia_audio_core::AudioError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::LowLatency),
            1 => Ok(Self::Balanced),
            2 => Ok(Self::HighQuality),
            _ => Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "time stretch quality",
                reason: "must be LowLatency, Balanced, or HighQuality",
            }),
        }
    }
}

/// Tempo changes source duration without changing pitch. Transposition changes
/// pitch without changing source duration; one octave is twelve semitones.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioTimeStretchOptions {
    pub tempo: f32,
    pub transpose_semitones: f32,
    pub quality: AudioTimeStretchQuality,
}

impl Default for AudioTimeStretchOptions {
    fn default() -> Self {
        Self {
            tempo: 1.0,
            transpose_semitones: 0.0,
            quality: AudioTimeStretchQuality::Balanced,
        }
    }
}

impl AudioTimeStretchOptions {
    pub(crate) fn pitch_ratio(self) -> f64 {
        2.0_f64.powf(f64::from(self.transpose_semitones) / 12.0)
    }
}

impl Validate for AudioTimeStretchOptions {
    fn validate(&self) -> Result<(), acacia_audio_core::AudioError> {
        if !self.tempo.is_finite() || !(0.25..=4.0).contains(&self.tempo) {
            return Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "tempo",
                reason: "must be finite and in 0.25..=4.0",
            });
        }
        if !self.transpose_semitones.is_finite() || !(-24.0..=24.0).contains(&self.transpose_semitones) {
            return Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "transposition",
                reason: "must be finite and in -24..=24 semitones",
            });
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/voice/time_stretch.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/time_stretch_preparation.rs"]
mod preparation_tests;

pub trait TimeStretchOptionsInternal: Sized {
    fn active(self) -> bool;
}

impl TimeStretchOptionsInternal for AudioTimeStretchOptions {
    fn active(self) -> bool {
        self.tempo != 1.0 || self.transpose_semitones != 0.0
    }
}
