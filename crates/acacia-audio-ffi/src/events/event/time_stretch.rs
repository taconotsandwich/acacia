use acacia_audio_core::engine::RawId as _;
use acacia_ffi_abi::{ArgError, Out};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::report;

use super::{instance, mutate, read};

use acacia_audio_core::AudioEventId;
use acacia_audio_voice::{voice::time_stretch::AudioTimeStretchOptions, voice::time_stretch::AudioTimeStretchQuality};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_time_stretch(
    id: u32,
    tempo: f32,
    transpose_semitones: f32,
    quality: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        mutate(|events| {
            events.set_time_stretch(
                AudioEventId::from_raw(id),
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
pub extern "C" fn acacia_audio_event_get_time_stretch(
    id: u32,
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
        match read(|events| Ok(instance(events, id)?.time_stretch())) {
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
pub extern "C" fn acacia_audio_event_set_tempo(id: u32, tempo: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| mutate(|events| events.set_tempo(AudioEventId::from_raw(id), tempo)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_transpose_semitones(id: u32, semitones: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| mutate(|events| events.set_transpose_semitones(AudioEventId::from_raw(id), semitones)))
}
