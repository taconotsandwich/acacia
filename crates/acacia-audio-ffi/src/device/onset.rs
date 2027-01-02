use crate::ffi_types::{FfiAudioOnsetEvent, FfiAudioOnsetSnapshot};
#[cfg(feature = "analysis")]
use acacia_audio_core::engine::RawId as _;
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;

use super::FFI_ERROR_BOOL;
#[cfg(feature = "analysis")]
use super::mixer;
use crate::value;

#[cfg(not(feature = "analysis"))]
fn disabled() -> StatusCode {
    value::invalid("onset detection requires the audio_analysis build feature")
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_start_onset(
    bus: u32,
    window_size: u32,
    hop_size: u32,
    sensitivity: f32,
    history_ms: f32,
    min_interval_ms: f32,
    silence_db: f32,
    event_capacity: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        #[cfg(feature = "analysis")]
        {
            mixer::mutate(|mixer| {
                mixer.start_onset(
                    acacia_audio_core::AudioBusId::from_raw(bus),
                    &acacia_audio_analysis::AudioOnsetOptions::default()
                        .with_window_size(window_size as usize)
                        .with_hop_size(hop_size as usize)
                        .with_sensitivity(sensitivity)
                        .with_history_ms(history_ms)
                        .with_min_interval_ms(min_interval_ms)
                        .with_silence_db(silence_db)
                        .with_event_capacity(event_capacity as usize),
                )
            })
        }
        #[cfg(not(feature = "analysis"))]
        {
            let _ = (
                bus,
                window_size,
                hop_size,
                sensitivity,
                history_ms,
                min_interval_ms,
                silence_db,
                event_capacity,
            );
            disabled()
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_stop_onset(bus: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        #[cfg(feature = "analysis")]
        {
            mixer::mutate(|mixer| mixer.stop_onset(acacia_audio_core::AudioBusId::from_raw(bus)))
        }
        #[cfg(not(feature = "analysis"))]
        {
            let _ = bus;
            disabled()
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_reset_onset(bus: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        #[cfg(feature = "analysis")]
        {
            mixer::read(|mixer| mixer.reset_onset(acacia_audio_core::AudioBusId::from_raw(bus)))
                .err()
                .unwrap_or(StatusCode::Ok)
        }
        #[cfg(not(feature = "analysis"))]
        {
            let _ = bus;
            disabled()
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_is_onset_running(bus: u32) -> u8 {
    acacia_ffi_abi::guard(|| {
        #[cfg(feature = "analysis")]
        {
            mixer::read(|mixer| {
                Ok(u8::from(
                    mixer.onset_running(acacia_audio_core::AudioBusId::from_raw(bus)),
                ))
            })
            .unwrap_or(FFI_ERROR_BOOL)
        }
        #[cfg(not(feature = "analysis"))]
        {
            let _ = bus;
            disabled();
            FFI_ERROR_BOOL
        }
    })
}

/// Returns 1 with a snapshot, 0 before publication or without a tap, -1 on error.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_get_onset(bus: u32, out: Out<'_, FfiAudioOnsetSnapshot>) -> i32 {
    acacia_ffi_abi::guard(|| {
        let Ok(out) = value::output(out) else {
            return -1;
        };
        #[cfg(feature = "analysis")]
        {
            let result = mixer::read(|mixer| {
                Ok(mixer
                    .onset(acacia_audio_core::AudioBusId::from_raw(bus))
                    .map(|snapshot| FfiAudioOnsetSnapshot {
                        flux: snapshot.flux,
                        threshold: snapshot.threshold,
                        rms: snapshot.rms,
                        sample_rate: snapshot.sample_rate,
                        dsp_sample: snapshot.dsp_sample,
                        sequence: snapshot.sequence,
                        onset_count: snapshot.onset_count,
                        last_onset_sample: snapshot.last_onset_sample,
                        dropped_events: snapshot.dropped_events,
                    }))
            });
            value::write_optional(out, result)
        }
        #[cfg(not(feature = "analysis"))]
        {
            let _ = (bus, out);
            disabled();
            -1
        }
    })
}

/// Consume one queued event: 1 when written, 0 when empty, -1 on error. A
/// null `out` is rejected without consuming.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_poll_onset(bus: u32, out: Out<'_, FfiAudioOnsetEvent>) -> i32 {
    acacia_ffi_abi::guard(|| {
        let Ok(out) = value::output(out) else {
            return -1;
        };
        #[cfg(feature = "analysis")]
        {
            let result = mixer::read(|mixer| {
                Ok(mixer
                    .poll_onset(acacia_audio_core::AudioBusId::from_raw(bus))
                    .map(|event| FfiAudioOnsetEvent {
                        dsp_sample: event.dsp_sample,
                        strength: event.strength,
                        sample_rate: event.sample_rate,
                    }))
            });
            value::write_optional(out, result)
        }
        #[cfg(not(feature = "analysis"))]
        {
            let _ = (bus, out);
            disabled();
            -1
        }
    })
}

#[cfg(test)]
#[path = "../tests/device/ffi_onset.rs"]
pub(crate) mod tests;
