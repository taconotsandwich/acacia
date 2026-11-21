pub use acacia_audio_mixer::clock::AutomationCurve;
pub use acacia_audio_mixer::clock::AutomationHandle;
pub use acacia_audio_mixer::clock::AutomationPoint;
pub use acacia_audio_mixer::clock::ClockAutomationTarget;
pub mod beat_clock;
pub use acacia_audio_mixer::clock::MusicalTime;
pub use acacia_audio_mixer::clock::ScheduledTime;
pub mod scheduling;
pub type BeatClock =
    acacia_audio_mixer::clock::beat_clock::BeatClock<crate::control_host::DeviceHost>;
pub use acacia_audio_mixer::clock::BeatNotice;
pub use acacia_audio_mixer::clock::DspClock;
pub use acacia_audio_mixer::clock::Quantization;
pub use acacia_audio_mixer::clock::TempoMap;
pub use acacia_audio_mixer::clock::TempoSegment;
pub use scheduling::BeatTracker;
