use crate::ffi_types::FfiAudioDiagnostics;
use acacia_audio_device::AudioState;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::access::read_resource_optional;
use acacia_scripting_core::{StatusCode, error_buffer::set_last_error};

pub fn read<T>(operation: impl FnOnce(&AudioState) -> T) -> Result<T, StatusCode> {
    read_resource_optional::<AudioState, _>(operation)
        .flatten()
        .ok_or_else(|| {
            set_last_error("AudioState resource or world not found");
            StatusCode::InternalError
        })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_get_web_autoplay_resumed() -> u8 {
    acacia_scripting_core::abi::guard(|| {
        read(|state| u8::from(state.web_autoplay_resumed())).unwrap_or(super::FFI_ERROR_BOOL)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_get_diagnostics(out: Out<'_, FfiAudioDiagnostics>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match crate::value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result = read(AudioState::diagnostics).map(|value| FfiAudioDiagnostics {
            voices_rejected: value.voices_rejected,
            scheduled_rejected: value.scheduled_rejected,
            commands_dropped: value.commands_dropped,
            callback_deadline_misses: value.callback_deadline_misses,
            render_avg_micros: value.render_avg_micros,
            render_max_micros: value.render_max_micros,
            output_starvations: value.output_starvations,
            output_underrun_frames: value.output_underrun_frames,
            stream_starvations: value.stream_starvations,
            stream_underrun_frames: value.stream_underrun_frames,
            reclaim_overflow: value.reclaim_overflow,
            render_avg_percent: value.render_avg_percent,
            render_max_percent: value.render_max_percent,
            stream_avg_micros: value.stream_avg_micros,
            stream_max_micros: value.stream_max_micros,
            stream_processing_avg_micros: value.stream_processing_avg_micros,
            stream_processing_max_micros: value.stream_processing_max_micros,
            stream_io_avg_micros: value.stream_io_avg_micros,
            stream_io_max_micros: value.stream_io_max_micros,
            stream_io_calls: value.stream_io_calls,
            stream_io_bytes: value.stream_io_bytes,
            render_window: value.render_window,
            render_measurements: value.render_measurements,
            stream_window: value.stream_window,
            stream_measurements: value.stream_measurements,
        });
        crate::value::write(out, result)
    })
}

/// Start new render and stream cost windows; lifetime counters keep counting.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_reset_costs() -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        read(AudioState::reset_costs).map_or_else(|status| status, |()| StatusCode::Ok)
    })
}

#[cfg(test)]
#[path = "../tests/device/ffi_status.rs"]
pub(crate) mod tests;
