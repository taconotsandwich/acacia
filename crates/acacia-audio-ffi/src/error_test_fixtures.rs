//! The audio error fixture of the managed bridge integration suite.
use acacia_scripting_core::StatusCode;

use crate::value;

/// Fail the way an audio call fails with a sample error of the variant that
/// crosses as `code`. A code no variant has fails as a refused argument, which
/// is not an audio error.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_audio_error(code: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| match value::sample(code) {
        Some(error) => value::status_from_audio_error(error),
        None => value::invalid("no audio error has this code"),
    })
}
