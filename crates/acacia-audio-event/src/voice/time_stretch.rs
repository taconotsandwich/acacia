pub use acacia_audio_mixer::voice::time_stretch::PreparedTimeStretch;
pub use acacia_audio_mixer::voice::time_stretch::TimeStretchOptions;
pub use acacia_audio_mixer::voice::time_stretch::TimeStretchQuality;

#[cfg(test)]
#[path = "../tests/seams/voice/time_stretch/mapping.rs"]
pub(crate) mod mapping;

#[cfg(test)]
#[path = "../tests/seams/voice/time_stretch/processor.rs"]
pub(crate) mod processor;
