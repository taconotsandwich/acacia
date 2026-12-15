use crate::ffi_types::FfiAudioConcurrencyDiagnostics;
use crate::value;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;

#[cfg(test)]
#[path = "../tests/events/ffi_concurrency_notices.rs"]
mod tests;

/// Writes the concurrency rejection, stealing and dropped-notice counters to
/// `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_concurrency_get_diagnostics(out: Out<'_, FfiAudioConcurrencyDiagnostics>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = crate::device::status::read(|audio| {
            let diagnostics = audio.concurrency_diagnostics();
            FfiAudioConcurrencyDiagnostics {
                rejected: diagnostics.rejected,
                stolen: diagnostics.stolen,
                dropped_notices: diagnostics.dropped_notices,
            }
        });
        value::write(out, result)
    })
}
