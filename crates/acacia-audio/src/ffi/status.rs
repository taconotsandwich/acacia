use crate::AudioState;
use acacia_scripting_core::ffi::access::read_resource_optional;
use acacia_scripting_core::{FfiAudioDiagnostics, StatusCode, error_buffer::set_last_error};

fn read<T>(operation: impl FnOnce(&AudioState) -> T) -> Result<T, StatusCode> {
    read_resource_optional::<AudioState, _>(operation)
        .flatten()
        .ok_or_else(|| {
            set_last_error("AudioState resource or world not found");
            StatusCode::InternalError
        })
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_get_web_autoplay_resumed() -> u8 {
    read(|state| u8::from(state.web_autoplay_resumed())).unwrap_or(super::FFI_ERROR_BOOL)
}

/// # Safety
/// `out` must be null or point to writable diagnostic storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_get_diagnostics(out: *mut FfiAudioDiagnostics) -> StatusCode {
    if out.is_null() {
        return super::value::invalid("audio diagnostics output pointer is null");
    }
    match read(AudioState::diagnostics) {
        Ok(value) => {
            unsafe {
                out.write(FfiAudioDiagnostics {
                    voices_rejected: value.voices_rejected,
                    scheduled_rejected: value.scheduled_rejected,
                    commands_dropped: value.commands_dropped,
                    callback_deadline_misses: value.callback_deadline_misses,
                    output_starvations: value.output_starvations,
                    output_underrun_frames: value.output_underrun_frames,
                    stream_starvations: value.stream_starvations,
                    stream_underrun_frames: value.stream_underrun_frames,
                    reclaim_overflow: value.reclaim_overflow,
                });
            }
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

#[cfg(test)]
#[path = "../tests/ffi_status.rs"]
mod tests;
