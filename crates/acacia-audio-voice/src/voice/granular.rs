use acacia_audio_core::engine::Validate;
use acacia_audio_core::{AudioClip, AudioClipData, AudioError};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub mod engine;
#[cfg(feature = "test-support")]
pub mod monitor;
#[cfg(not(feature = "test-support"))]
mod monitor;
pub use engine::Granulator;
pub use monitor::{AudioGranularStatus, GranularMonitor};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum AudioGrainEnvelope {
    #[default]
    Hann,
    Triangle,
    Sine,
    Trapezoid,
}

/// Grain controls are captured when a grain starts. Voice playback rate also bends
/// existing grains. The playhead advances independently of grain pitch;
/// zero playback rate scrubs a fixed position, and negative rates scan backward.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct AudioGranularOptions {
    /// Preallocated voices within this generator, 1..=1024. Immutable after start.
    pub max_grains: u16,
    pub grains_per_second: f32,
    pub grain_seconds: f32,
    pub duration_spread: f32,
    pub position_spread_seconds: f32,
    /// Signed source playback ratio within each grain, -4..=4.
    pub grain_pitch: f32,
    pub pitch_spread_semitones: f32,
    pub pan: f32,
    pub pan_spread: f32,
    pub volume: f32,
    pub volume_spread: f32,
    pub probability: f32,
    pub playback_rate: f32,
    pub looping: bool,
    pub envelope: AudioGrainEnvelope,
    pub seed: u32,
}

impl AudioGranularOptions {
    /// Replaces [`Self::max_grains`].
    pub fn with_max_grains(mut self, max_grains: u16) -> Self {
        self.max_grains = max_grains;
        self
    }

    /// Replaces [`Self::grains_per_second`].
    pub fn with_grains_per_second(mut self, grains_per_second: f32) -> Self {
        self.grains_per_second = grains_per_second;
        self
    }

    /// Replaces [`Self::grain_seconds`].
    pub fn with_grain_seconds(mut self, grain_seconds: f32) -> Self {
        self.grain_seconds = grain_seconds;
        self
    }

    /// Replaces [`Self::duration_spread`].
    pub fn with_duration_spread(mut self, duration_spread: f32) -> Self {
        self.duration_spread = duration_spread;
        self
    }

    /// Replaces [`Self::position_spread_seconds`].
    pub fn with_position_spread_seconds(mut self, position_spread_seconds: f32) -> Self {
        self.position_spread_seconds = position_spread_seconds;
        self
    }

    /// Replaces [`Self::grain_pitch`].
    pub fn with_grain_pitch(mut self, grain_pitch: f32) -> Self {
        self.grain_pitch = grain_pitch;
        self
    }

    /// Replaces [`Self::pitch_spread_semitones`].
    pub fn with_pitch_spread_semitones(mut self, pitch_spread_semitones: f32) -> Self {
        self.pitch_spread_semitones = pitch_spread_semitones;
        self
    }

    /// Replaces [`Self::pan`].
    pub fn with_pan(mut self, pan: f32) -> Self {
        self.pan = pan;
        self
    }

    /// Replaces [`Self::pan_spread`].
    pub fn with_pan_spread(mut self, pan_spread: f32) -> Self {
        self.pan_spread = pan_spread;
        self
    }

    /// Replaces [`Self::volume`].
    pub fn with_volume(mut self, volume: f32) -> Self {
        self.volume = volume;
        self
    }

    /// Replaces [`Self::volume_spread`].
    pub fn with_volume_spread(mut self, volume_spread: f32) -> Self {
        self.volume_spread = volume_spread;
        self
    }

    /// Replaces [`Self::probability`].
    pub fn with_probability(mut self, probability: f32) -> Self {
        self.probability = probability;
        self
    }

    /// Replaces [`Self::playback_rate`].
    pub fn with_playback_rate(mut self, playback_rate: f32) -> Self {
        self.playback_rate = playback_rate;
        self
    }

    /// Replaces [`Self::looping`].
    pub fn with_looping(mut self, looping: bool) -> Self {
        self.looping = looping;
        self
    }

    /// Replaces [`Self::envelope`].
    pub fn with_envelope(mut self, envelope: AudioGrainEnvelope) -> Self {
        self.envelope = envelope;
        self
    }

    /// Replaces [`Self::seed`].
    pub fn with_seed(mut self, seed: u32) -> Self {
        self.seed = seed;
        self
    }
}

impl Default for AudioGranularOptions {
    fn default() -> Self {
        Self {
            max_grains: 64,
            grains_per_second: 20.0,
            grain_seconds: 0.1,
            duration_spread: 0.0,
            position_spread_seconds: 0.0,
            grain_pitch: 1.0,
            pitch_spread_semitones: 0.0,
            pan: 0.0,
            pan_spread: 0.0,
            volume: 1.0,
            volume_spread: 0.0,
            probability: 1.0,
            playback_rate: 1.0,
            looping: true,
            envelope: AudioGrainEnvelope::Hann,
            seed: 0x9E37_79B9,
        }
    }
}

impl Validate for AudioGranularOptions {
    fn validate(&self) -> Result<(), AudioError> {
        if !(1..=1024).contains(&self.max_grains) {
            return Err(invalid("max_grains", "must be in 1..=1024"));
        }
        for (name, value, min, max) in [
            ("grains_per_second", self.grains_per_second, 0.0, 1000.0),
            ("grain_seconds", self.grain_seconds, 0.001, 10.0),
            ("duration_spread", self.duration_spread, 0.0, 1.0),
            ("position_spread_seconds", self.position_spread_seconds, 0.0, 600.0),
            ("grain_pitch", self.grain_pitch, -4.0, 4.0),
            ("pitch_spread_semitones", self.pitch_spread_semitones, 0.0, 48.0),
            ("pan", self.pan, -1.0, 1.0),
            ("pan_spread", self.pan_spread, 0.0, 1.0),
            ("volume", self.volume, 0.0, 4.0),
            ("volume_spread", self.volume_spread, 0.0, 4.0),
            ("probability", self.probability, 0.0, 1.0),
            ("playback_rate", self.playback_rate, -16.0, 16.0),
        ] {
            if !value.is_finite() || !(min..=max).contains(&value) {
                return Err(invalid(name, "is outside the finite granular parameter range"));
            }
        }
        Ok(())
    }
}

pub fn validate_clip(clip: &AudioClip) -> Result<&Arc<[f32]>, AudioError> {
    if !acacia_audio_core::engine::load_type_matches_data(clip)
        || clip.sample_rate == 0
        || !(1..=2).contains(&clip.channels)
    {
        return Err(invalid("granular clip", "must be a buffered mono or stereo clip"));
    }
    match acacia_audio_core::engine::clip_data(clip) {
        AudioClipData::Buffer(data) if !data.is_empty() && data.len() % usize::from(clip.channels) == 0 => Ok(data),
        _ => Err(invalid("granular clip", "must contain nonempty buffered PCM")),
    }
}

pub fn invalid(name: &'static str, reason: &'static str) -> AudioError {
    AudioError::InvalidParameter { name, reason }
}
