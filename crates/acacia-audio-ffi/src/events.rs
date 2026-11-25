//! Event-domain C ABI entry points. The facade assembles the export registry.

/// The value bool-returning entry points return when they cannot answer.
///
/// `0` and `1` are the honest answers, so failures need a third value; the
/// managed side reads anything else as "the call failed, read the error
/// buffer".
pub const FFI_ERROR_BOOL: u8 = 255;
use acacia_audio_core::ffi::status_from_audio_error;

pub mod clock;
mod concurrency_notices;
pub mod device_changes;
pub mod event;
pub mod inspection;
pub mod live_update;
pub mod modulator_control;
pub mod notices;
mod output;
pub mod snapshots;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub mod source;

pub mod exports;

#[cfg(test)]
#[path = "tests/events/ffi_modulation/mod.rs"]
mod modulation_tests;

#[cfg(test)]
#[path = "tests/events/runtime.rs"]
mod runtime_tests;

#[cfg(test)]
#[path = "tests/events/input.rs"]
mod input_tests;

#[cfg(test)]
#[path = "tests/events/pcm_push.rs"]
mod pcm_push_tests;

#[cfg(test)]
#[path = "tests/events/processor.rs"]
mod processor_tests;

#[cfg(test)]
#[path = "tests/events/processor_shared.rs"]
mod processor_shared_tests;

#[cfg(test)]
#[path = "tests/events/session.rs"]
mod session_tests;

#[cfg(test)]
#[path = "tests/events/voice_monitor.rs"]
mod voice_monitor_tests;
