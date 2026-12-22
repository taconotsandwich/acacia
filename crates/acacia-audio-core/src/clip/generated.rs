//! Reference tones made from a formula instead of a file.

use std::f64::consts::TAU;
use std::sync::Arc;

use super::AudioClip;

/// The shape of a generated tone. Buffered reference clips use plain shapes;
/// live oscillators band-limit square, sawtooth and triangle harmonics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioWaveform {
    Sine,
    Square,
    Sawtooth,
    Triangle,
    /// White noise from a fixed seed; `hz` is ignored.
    Noise,
}

/// Sampling used by the internal audio renderers.
pub trait WaveformInternal {
    /// The sample at `phase` in `0..1`, or the next noise value.
    fn sample(self, phase: f64, noise: &mut u32) -> f64;
}

impl WaveformInternal for AudioWaveform {
    fn sample(self, phase: f64, noise: &mut u32) -> f64 {
        match self {
            Self::Sine => (TAU * phase).sin(),
            Self::Square => {
                if phase < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            Self::Sawtooth => 2.0 * phase - 1.0,
            Self::Triangle => 1.0 - 4.0 * (phase - 0.5).abs(),
            Self::Noise => {
                let mut state = *noise;
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                *noise = state;
                f64::from(state) / f64::from(u32::MAX) * 2.0 - 1.0
            }
        }
    }
}

/// The peak of a generated tone: 6 dB under full scale, so a square or a
/// sawtooth is not painful at the default volume.
const PEAK: f64 = 0.5;

impl AudioClip {
    /// A mono buffered clip of `waveform` at `hz` for `seconds` at
    /// `sample_rate`, peaking at 0.5.
    pub fn generated(waveform: AudioWaveform, hz: f64, seconds: f64, sample_rate: u32) -> Self {
        let rate = f64::from(sample_rate.max(1));
        let frames = (seconds.max(0.0) * rate).round() as u64;
        let mut noise = 0x9E37_79B9;
        let data: Arc<[f32]> = (0..frames)
            .map(|frame| {
                let phase = (hz * frame as f64 / rate).rem_euclid(1.0);
                (waveform.sample(phase, &mut noise) * PEAK) as f32
            })
            .collect();
        Self::buffered(data, sample_rate.max(1), 1, frames, frames as f64 / rate)
    }
}

#[cfg(test)]
#[path = "../tests/clip/generated.rs"]
mod tests;
