pub use acacia_audio_mixer::voice::monitor::PlaybackState;
pub use acacia_audio_mixer::voice::monitor::VoiceMarker;
pub use acacia_audio_mixer::voice::monitor::VoiceMonitor;
pub use acacia_audio_mixer::voice::monitor::VoiceStatus;

#[cfg(test)]
#[path = "../tests/voice/monitor.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "../tests/seams/voice/monitor/delivery.rs"]
pub(crate) mod delivery;

#[cfg(test)]
pub(crate) use acacia_audio_mixer::voice::monitor::timeline::RenderProgress;
