//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.

#![forbid(unsafe_code)]

mod audio_effect;
mod audio_send_tap;
pub mod clock;
pub mod engine;
mod fade;
mod fade_shape;
pub mod ports;
mod session;
pub mod transport;

pub use audio_effect::{AudioEffect, AudioEffectInternal, AudioEffectTargetKind};
pub use audio_send_tap::AudioSendTap;
pub use clock::{
    AudioAutomation, AudioAutomationPoint, AudioAutomationTarget, AudioClock, AudioScheduledTime, AutomationCurve,
    BeatClock, BeatNotice, BeatTracker, DspClock, MusicalTime, Quantization, TempoMap, TempoSegment,
};
pub use fade::{AudioFade, FadeInternal};
pub use fade_shape::FadeShape;
pub use session::AudioSessionState;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;
