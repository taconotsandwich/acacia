pub use acacia_audio_mixer::voice::granular::GrainEnvelope;
pub use acacia_audio_mixer::voice::granular::GranularMonitor;
pub use acacia_audio_mixer::voice::granular::GranularOptions;
pub use acacia_audio_mixer::voice::granular::GranularStatus;
pub use acacia_audio_mixer::voice::granular::Granulator;

#[cfg(test)]
#[path = "../tests/voice/granular.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "../tests/seams/voice/granular/engine.rs"]
pub(crate) mod engine;

#[cfg(test)]
use acacia_audio_core::AudioClip;
