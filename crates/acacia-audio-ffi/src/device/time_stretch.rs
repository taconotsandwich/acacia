use acacia_audio_core::engine::RawId as _;
use acacia_ffi_abi::{ArgError, Out};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::report;

use super::{status_from_audio_error, voice::with_audio_state_mut};
use crate::value;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_voice::{voice::time_stretch::AudioTimeStretchOptions, voice::time_stretch::AudioTimeStretchQuality};

#[cfg(test)]
#[path = "../tests/device/ffi_time_stretch.rs"]
pub(crate) mod tests;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_time_stretch(
    voice_id: u32,
    tempo: f32,
    transpose_semitones: f32,
    quality: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_audio_state_mut(|state| {
            state.set_time_stretch(
                AudioVoiceId::from_raw(voice_id),
                AudioTimeStretchOptions::default()
                    .with_tempo(tempo)
                    .with_transpose_semitones(transpose_semitones)
                    .with_quality(AudioTimeStretchQuality::try_from(quality)?),
            )
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_time_stretch(
    voice_id: u32,
    tempo: Out<'_, f32>,
    transpose_semitones: Out<'_, f32>,
    quality: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if tempo.is_null() {
            return report("tempo", ArgError::Null { len: None });
        }
        if transpose_semitones.is_null() {
            return report("transpose_semitones", ArgError::Null { len: None });
        }
        if quality.is_null() {
            return report("quality", ArgError::Null { len: None });
        }
        match crate::read_audio(|state| state.time_stretch(AudioVoiceId::from_raw(voice_id)))
            .and_then(|result| result.map_err(status_from_audio_error))
        {
            Ok(options) => {
                tempo.write(options.tempo);
                transpose_semitones.write(options.transpose_semitones);
                quality.write(options.quality as u8);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_tempo(voice_id: u32, tempo: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| with_audio_state_mut(|state| state.set_tempo(AudioVoiceId::from_raw(voice_id), tempo)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_transpose_semitones(voice_id: u32, semitones: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_audio_state_mut(|state| state.set_transpose_semitones(AudioVoiceId::from_raw(voice_id), semitones))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_time_stretch_lookahead(voice_id: u32, out_frames: Out<'_, u32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        value::write(
            out_frames,
            crate::read_audio(|state| state.time_stretch_lookahead_frames(AudioVoiceId::from_raw(voice_id)))
                .and_then(|result| result.map_err(status_from_audio_error)),
        )
    })
}
