use super::*;
use crate::ffi_types::FfiAudioTransitionStatus;

/// Returns 1 when a cancellation attempt was queued, 0 when ineligible, or -1
/// on error. Inspect transition status after event updates for the outcome.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_cancel_transition(id: u32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        change(|events| events.cancel_transition(AudioEventId(id))).map_or(-1, i32::from)
    })
}

/// Returns 1 for a status, 0 if no request has been accepted, or -1 on error.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_transition_status(id: u32, out: Out<'_, FfiAudioTransitionStatus>) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        value::write_optional(
            out,
            read(|events| {
                Ok(events
                    .transition_status(AudioEventId(id))?
                    .map(|status| FfiAudioTransitionStatus {
                        destination_seconds: status.destination_seconds,
                        start_sample: status.start_sample.unwrap_or(0),
                        phase: status.phase as u8,
                        late_policy: status.late_policy as u8,
                        has_start_sample: u8::from(status.start_sample.is_some()),
                        cancellation_requested: u8::from(status.cancellation_requested),
                    }))
            }),
        )
    })
}
