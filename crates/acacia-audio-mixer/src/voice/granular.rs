use acacia_audio_core::{AudioClip, AudioClipData, AudioError};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub mod engine;
#[cfg(feature = "test-support")]
pub mod monitor;
#[cfg(not(feature = "test-support"))]
mod monitor;
pub use engine::Granulator;
pub use monitor::{GranularMonitor, GranularStatus};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
#[serde(rename_all = "snake_case")]
pub enum GrainEnvelope {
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
pub struct GranularOptions {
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
    pub envelope: GrainEnvelope,
    pub seed: u32,
}

impl Default for GranularOptions {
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
            envelope: GrainEnvelope::Hann,
            seed: 0x9E37_79B9,
        }
    }
}

impl GranularOptions {
    pub fn validate(self) -> Result<(), AudioError> {
        if !(1..=1024).contains(&self.max_grains) {
            return Err(invalid("max_grains", "must be in 1..=1024"));
        }
        for (name, value, min, max) in [
            ("grains_per_second", self.grains_per_second, 0.0, 1000.0),
            ("grain_seconds", self.grain_seconds, 0.001, 10.0),
            ("duration_spread", self.duration_spread, 0.0, 1.0),
            (
                "position_spread_seconds",
                self.position_spread_seconds,
                0.0,
                600.0,
            ),
            ("grain_pitch", self.grain_pitch, -4.0, 4.0),
            (
                "pitch_spread_semitones",
                self.pitch_spread_semitones,
                0.0,
                48.0,
            ),
            ("pan", self.pan, -1.0, 1.0),
            ("pan_spread", self.pan_spread, 0.0, 1.0),
            ("volume", self.volume, 0.0, 4.0),
            ("volume_spread", self.volume_spread, 0.0, 4.0),
            ("probability", self.probability, 0.0, 1.0),
            ("playback_rate", self.playback_rate, -16.0, 16.0),
        ] {
            if !value.is_finite() || !(min..=max).contains(&value) {
                return Err(invalid(
                    name,
                    "is outside the finite granular parameter range",
                ));
            }
        }
        Ok(())
    }
}

pub fn validate_clip(clip: &AudioClip) -> Result<&Arc<[f32]>, AudioError> {
    if !clip.load_type_matches_data() || clip.sample_rate == 0 || !(1..=2).contains(&clip.channels)
    {
        return Err(invalid(
            "granular clip",
            "must be a buffered mono or stereo clip",
        ));
    }
    match &clip.data {
        AudioClipData::Buffer(data)
            if !data.is_empty() && data.len() % usize::from(clip.channels) == 0 =>
        {
            Ok(data)
        }
        _ => Err(invalid(
            "granular clip",
            "must contain nonempty buffered PCM",
        )),
    }
}

pub fn invalid(name: &'static str, reason: &'static str) -> AudioError {
    AudioError::InvalidParameter { name, reason }
}
