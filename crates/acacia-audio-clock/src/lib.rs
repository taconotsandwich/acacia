//! Internal building block of `acacia-audio`; not a stable API.
//! Games use the `acacia-audio` facade.

#[cfg(feature = "test-support")]
macro_rules! test_access {
    ($(#[$attr:meta])* $vis:vis $kind:ident $($rest:tt)*) => {$(#[$attr])* pub $kind $($rest)*};
}
#[cfg(not(feature = "test-support"))]
macro_rules! test_access {
    ($(#[$attr:meta])* $vis:vis $kind:ident $($rest:tt)*) => {$(#[$attr])* $vis $kind $($rest)*};
}

pub mod clock;
mod effect_handle;
mod fade;
mod fade_shape;
#[cfg(feature = "ffi")]
pub mod ffi;
pub mod ports;
mod send_tap;
mod session;
pub mod transport;

pub use clock::{
    AudioClock, AutomationCurve, AutomationHandle, AutomationPoint, BeatClock, BeatNotice,
    BeatTracker, ClockAutomationTarget, DspClock, MusicalTime, Quantization, ScheduledTime,
    TempoMap, TempoSegment,
};
pub use effect_handle::{EffectHandle, EffectTarget};
pub use fade::{Fade, FadeInternal};
pub use fade_shape::FadeShape;
pub use send_tap::SendTap;
pub use session::AudioSessionState;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;
