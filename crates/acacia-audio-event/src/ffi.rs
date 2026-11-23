//! Event-domain C ABI entry points. The facade assembles the export registry.

/// The value bool-returning entry points return when they cannot answer.
///
/// `0` and `1` are the honest answers, so failures need a third value; the
/// managed side reads anything else as "the call failed, read the error
/// buffer".
pub const FFI_ERROR_BOOL: u8 = 255;
use acacia_audio_core::ffi::{channels, status_from_audio_error, value};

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
pub(crate) use acacia_audio_device::ffi::options::{
    FfiAudioPlayOptions, marker_positions, resolve_play_options,
};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(crate) use acacia_audio_device::ffi::clip::resolve_audio_clip_asset;
pub(crate) use acacia_audio_device::ffi::clip::resolve_audio_clip_handle;

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub mod source;

pub mod exports;

#[cfg(test)]
#[path = "tests/ffi_modulation/mod.rs"]
mod modulation_tests;
