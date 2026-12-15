use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::ffi::access::read_resource;

use super::{status_from_audio_error, voice::with_audio_state_mut};
use crate::value;
use acacia_audio_core::VoiceId;
use acacia_audio_device::AudioState;
use acacia_audio_voice::{voice::time_stretch::TimeStretchOptions, voice::time_stretch::TimeStretchQuality};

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
    acacia_scripting_core::abi::guard(|| {
        with_audio_state_mut(|state| {
            state.set_time_stretch(
                VoiceId(voice_id),
                TimeStretchOptions {
                    tempo,
                    transpose_semitones,
                    quality: TimeStretchQuality::try_from(quality)?,
                },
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
    acacia_scripting_core::abi::guard(|| {
        if tempo.is_null() {
            return report("tempo", ArgError::Null { len: None });
        }
        if transpose_semitones.is_null() {
            return report("transpose_semitones", ArgError::Null { len: None });
        }
        if quality.is_null() {
            return report("quality", ArgError::Null { len: None });
        }
        match read_resource::<AudioState, _>(|state| state.time_stretch(VoiceId(voice_id)))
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
    acacia_scripting_core::abi::guard(|| with_audio_state_mut(|state| state.set_tempo(VoiceId(voice_id), tempo)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_transpose_semitones(voice_id: u32, semitones: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_audio_state_mut(|state| state.set_transpose_semitones(VoiceId(voice_id), semitones))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_time_stretch_lookahead(voice_id: u32, out_frames: Out<'_, u32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        value::write(
            out_frames,
            read_resource::<AudioState, _>(|state| state.time_stretch_lookahead_frames(VoiceId(voice_id)))
                .and_then(|result| result.map_err(status_from_audio_error)),
        )
    })
}
