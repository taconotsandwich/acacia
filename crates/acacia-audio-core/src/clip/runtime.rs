//! Clips a script makes.

use std::ops::Deref;
use std::sync::Arc;

use super::generated::WaveformInternal;
use super::{AudioClip, AudioWaveform};
use crate::engine::AudioClipInternal;
use crate::{AudioError, MAX_AUDIO_CHANNELS};

/// The peak of a generated tone: 6 dB under full scale, so a square or a
/// sawtooth is not painful at the default volume.
const PEAK: f64 = 0.5;

/// An audio clip a script made, from samples, from a formula or from another
/// clip: the twin of C# `RuntimeAudioClip`. It plays and reads as the
/// [`AudioClip`] it holds; clones share the samples.
#[derive(Debug, Clone)]
pub struct RuntimeAudioClip(pub(crate) AudioClip);

impl RuntimeAudioClip {
    /// A clip of complete interleaved frames, `channels` samples for each.
    pub fn buffered(samples: impl Into<Arc<[f32]>>, sample_rate: u32, channels: u16) -> Result<Self, AudioError> {
        let samples = samples.into();
        let width = usize::from(channels);
        if sample_rate == 0 || width == 0 || width > MAX_AUDIO_CHANNELS || !samples.len().is_multiple_of(width) {
            return Err(AudioError::InvalidParameter {
                name: "buffered clip",
                reason: "buffered audio requires a positive sample rate, 1..=64 channels, and whole frames",
            });
        }
        let frames = (samples.len() / width) as u64;
        let duration = frames as f64 / f64::from(sample_rate);
        Ok(Self(AudioClip::buffered(
            samples,
            sample_rate,
            channels,
            frames,
            duration,
        )))
    }

    /// A mono clip of `waveform` at `hz` for `seconds` at `sample_rate`,
    /// peaking at 0.5.
    pub fn generated(waveform: AudioWaveform, hz: f64, seconds: f64, sample_rate: u32) -> Result<Self, AudioError> {
        let invalid = |reason| {
            Err(AudioError::InvalidParameter {
                name: "generated clip",
                reason,
            })
        };
        if !hz.is_finite() || hz < 0.0 || !seconds.is_finite() || seconds < 0.0 {
            return invalid("generated audio frequency and duration must be finite and nonnegative");
        }
        if sample_rate == 0 || sample_rate > i32::MAX as u32 {
            return invalid("generated audio sample rate must fit a positive signed integer");
        }
        let rate = f64::from(sample_rate);
        let frames = (seconds * rate).round();
        let max_frames = isize::MAX as usize / size_of::<f32>();
        if !frames.is_finite() || frames >= max_frames as f64 || !(hz * frames).is_finite() {
            return invalid("generated audio clip exceeds the sample buffer limits");
        }
        let mut noise = 0x9E37_79B9;
        let samples: Arc<[f32]> = (0..frames as u64)
            .map(|frame| {
                let phase = (hz * frame as f64 / rate).rem_euclid(1.0);
                (waveform.sample(phase, &mut noise) * PEAK) as f32
            })
            .collect();
        Self::buffered(samples, sample_rate, 1)
    }
}

impl Deref for RuntimeAudioClip {
    type Target = AudioClip;

    fn deref(&self) -> &AudioClip {
        &self.0
    }
}

impl From<RuntimeAudioClip> for AudioClip {
    fn from(clip: RuntimeAudioClip) -> Self {
        clip.0
    }
}

#[cfg(test)]
#[path = "../tests/clip/runtime.rs"]
mod tests;
