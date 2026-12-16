//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.

#![forbid(unsafe_code)]

mod audio_effect;
mod audio_send_tap;
pub mod clock;
mod fade;
mod fade_shape;
pub mod ports;
mod session;
pub mod transport;

pub use audio_effect::{AudioEffect, AudioEffectTargetKind};
pub use audio_send_tap::AudioSendTap;
pub use clock::{
    AudioClock, AutomationCurve, AutomationHandle, AutomationPoint, BeatClock, BeatNotice, BeatTracker,
    ClockAutomationTarget, DspClock, MusicalTime, Quantization, ScheduledTime, TempoMap, TempoSegment,
};
pub use fade::{Fade, FadeInternal};
pub use fade_shape::FadeShape;
pub use session::AudioSessionState;

pub mod script;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;
