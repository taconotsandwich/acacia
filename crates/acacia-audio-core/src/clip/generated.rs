//! The shapes of a tone made from a formula instead of a file.

use std::f64::consts::TAU;

/// The shape of a generated tone. Buffered reference clips use plain shapes;
/// live oscillators band-limit square, sawtooth and triangle harmonics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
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
