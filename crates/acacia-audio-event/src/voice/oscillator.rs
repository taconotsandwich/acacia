pub use acacia_audio_mixer::voice::oscillator::Oscillator;
pub use acacia_audio_mixer::voice::oscillator::OscillatorOptions;

#[cfg(test)]
#[path = "../tests/voice/oscillator.rs"]
pub(crate) mod tests;

#[cfg(test)]
use acacia_audio_core::{AudioError, Waveform};
