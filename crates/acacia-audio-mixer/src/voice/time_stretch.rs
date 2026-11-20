use serde::{Deserialize, Serialize};

#[cfg(feature = "test-support")]
pub mod mapping;
#[cfg(not(feature = "test-support"))]
pub(crate) mod mapping;
pub mod processor;
pub use processor::PreparedTimeStretch;

/// Analysis resolution for independent tempo and musical transposition.
/// Shorter windows need less lookahead; longer windows resolve low frequencies
/// more precisely. The frame counts are at the source sample rate.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
#[serde(rename_all = "snake_case")]
pub enum TimeStretchQuality {
    LowLatency = 0,
    #[default]
    Balanced = 1,
    HighQuality = 2,
}

impl TimeStretchQuality {
    /// Upper bound in native source frames across the supported tempo,
    /// transposition and playback-rate ranges.
    pub const fn max_lookahead_frames(self) -> u32 {
        (self.window_frames()
            + self.window_frames() / 32
            + (acacia_audio_core::resample::MAX_FILTER_LOOKAHEAD + 1) * 16
            + processor::PCM_CAPACITY * 4
            + 4) as u32
    }

    pub const fn window_frames(self) -> usize {
        match self {
            Self::LowLatency => 512,
            Self::Balanced => 2048,
            Self::HighQuality => 4096,
        }
    }
}

impl TryFrom<u8> for TimeStretchQuality {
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
pub struct TimeStretchOptions {
    pub tempo: f32,
    pub transpose_semitones: f32,
    pub quality: TimeStretchQuality,
}

impl Default for TimeStretchOptions {
    fn default() -> Self {
        Self {
            tempo: 1.0,
            transpose_semitones: 0.0,
            quality: TimeStretchQuality::Balanced,
        }
    }
}

impl TimeStretchOptions {
    pub fn validate(self) -> Result<(), acacia_audio_core::AudioError> {
        if !self.tempo.is_finite() || !(0.25..=4.0).contains(&self.tempo) {
            return Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "tempo",
                reason: "must be finite and in 0.25..=4.0",
            });
        }
        if !self.transpose_semitones.is_finite()
            || !(-24.0..=24.0).contains(&self.transpose_semitones)
        {
            return Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "transposition",
                reason: "must be finite and in -24..=24 semitones",
            });
        }
        Ok(())
    }

    pub(crate) fn pitch_ratio(self) -> f64 {
        2.0_f64.powf(f64::from(self.transpose_semitones) / 12.0)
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

impl TimeStretchOptionsInternal for TimeStretchOptions {
    fn active(self) -> bool {
        self.tempo != 1.0 || self.transpose_semitones != 0.0
    }
}
