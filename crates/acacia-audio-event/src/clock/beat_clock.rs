pub use acacia_audio_device::clock::beat_clock::BeatClock;
pub use acacia_audio_mixer::clock::beat_clock::TempoMap;
pub use acacia_audio_mixer::clock::beat_clock::TempoSegment;

#[cfg(test)]
#[path = "../tests/clock/beat_clock/mod.rs"]
pub(crate) mod tests;

#[cfg(test)]
use super::DspClock;
