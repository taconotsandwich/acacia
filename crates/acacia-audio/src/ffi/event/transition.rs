use super::*;
use acacia_scripting_core::FfiAudioTransitionStatus;

/// Returns 1 for a status, 0 if no request has been accepted, or -1 on error.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_transition_status(
    id: u32,
    out: Out<'_, FfiAudioTransitionStatus>,
) -> i32 {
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
                }))
        }),
    )
}
