use crate::ffi_types::FfiAudioEnvelopeSnapshot;
use acacia_audio_core::engine::RawId as _;
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;

use super::{FFI_ERROR_BOOL, mixer};
use crate::value;
use acacia_audio_analysis::{AudioEnvelopeMode, AudioEnvelopeOptions};
use acacia_audio_core::AudioBusId;

pub(crate) fn options(
    attack_ms: f32,
    release_ms: f32,
    hop_size: u32,
    mode: u8,
) -> Result<AudioEnvelopeOptions, StatusCode> {
    let mode = match mode {
        0 => AudioEnvelopeMode::Peak,
        1 => AudioEnvelopeMode::Rms,
        _ => return Err(value::invalid("envelope mode must be Peak (0) or Rms (1)")),
    };
    Ok(AudioEnvelopeOptions::default()
        .with_attack_ms(attack_ms)
        .with_release_ms(release_ms)
        .with_hop_size(hop_size as usize)
        .with_mode(mode))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_start_envelope(
    bus: u32,
    attack_ms: f32,
    release_ms: f32,
    hop_size: u32,
    mode: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let options = match options(attack_ms, release_ms, hop_size, mode) {
            Ok(options) => options,
            Err(status) => return status,
        };
        mixer::mutate(|mixer| mixer.start_envelope(AudioBusId::from_raw(bus), &options))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_stop_envelope(bus: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| mixer::mutate(|mixer| mixer.stop_envelope(AudioBusId::from_raw(bus))))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_reset_envelope(bus: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        mixer::read(|mixer| mixer.reset_envelope(AudioBusId::from_raw(bus)))
            .map_or_else(|error| error, |()| StatusCode::Ok)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_is_envelope_running(bus: u32) -> u8 {
    acacia_ffi_abi::guard(|| {
        mixer::read(|mixer| Ok(u8::from(mixer.envelope_running(AudioBusId::from_raw(bus))))).unwrap_or(FFI_ERROR_BOOL)
    })
}

/// Returns 1 with the newest reading written to `out`, 0 before publication
/// or without a tap, and -1 on failure.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_get_envelope(bus: u32, out: Out<'_, FfiAudioEnvelopeSnapshot>) -> i32 {
    acacia_ffi_abi::guard(|| {
        let reading = mixer::read(|mixer| {
            Ok(mixer
                .envelope(AudioBusId::from_raw(bus))
                .map(|snapshot| FfiAudioEnvelopeSnapshot {
                    level: snapshot.level,
                    sample_rate: snapshot.sample_rate,
                    dsp_sample: snapshot.dsp_sample,
                    sequence: snapshot.sequence,
                }))
        });
        value::write_optional(out, reading)
    })
}

#[cfg(test)]
#[path = "../tests/device/ffi_envelope.rs"]
pub(crate) mod tests;
