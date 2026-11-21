pub type BeatClock =
    acacia_audio_mixer::clock::beat_clock::BeatClock<crate::control_host::DeviceHost>;
pub use acacia_audio_mixer::clock::beat_clock::TempoMap;
pub use acacia_audio_mixer::clock::beat_clock::TempoSegment;
