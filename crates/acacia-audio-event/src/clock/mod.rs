pub use acacia_audio_mixer::clock::AutomationCurve;
pub use acacia_audio_mixer::clock::AutomationHandle;
pub use acacia_audio_mixer::clock::AutomationPoint;
pub use acacia_audio_mixer::clock::ClockAutomationTarget;
pub mod beat_clock;
pub mod deadline;
pub use acacia_audio_device::clock::BeatClock;
pub use acacia_audio_device::clock::BeatTracker;
pub use acacia_audio_mixer::clock::BeatNotice;
pub use acacia_audio_mixer::clock::DspClock;
pub use acacia_audio_mixer::clock::MusicalTime;
pub use acacia_audio_mixer::clock::Quantization;
pub use acacia_audio_mixer::clock::ScheduledTime;
pub use acacia_audio_mixer::clock::TempoMap;
pub use acacia_audio_mixer::clock::TempoSegment;

#[cfg(test)]
#[path = "../tests/seams/clock/automation.rs"]
pub(crate) mod automation;
