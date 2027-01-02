use super::*;
use crate::conversions::IntoFfi;
use acacia_audio_device::AudioState;
use acacia_scripting_core::error_buffer::set_last_error;

pub(super) fn mutate(operation: impl FnOnce(&mut AudioState) -> Result<(), AudioError>) -> StatusCode {
    change(operation).map_or_else(|status| status, |()| StatusCode::Ok)
}

fn change<T>(operation: impl FnOnce(&mut AudioState) -> Result<T, AudioError>) -> Result<T, StatusCode> {
    match crate::write_audio(operation) {
        Ok(result) => result.map_err(super::super::status_from_audio_error),
        Err(_) => {
            set_last_error("AudioState resource or world not found");
            Err(StatusCode::InternalError)
        }
    }
}

pub(super) fn read<T>(operation: impl FnOnce(&AudioState) -> Result<T, AudioError>) -> Result<T, StatusCode> {
    match crate::read_audio_optional(operation) {
        Some(Some(result)) => result.map_err(super::super::status_from_audio_error),
        _ => {
            set_last_error("AudioState resource or world not found");
            Err(StatusCode::InternalError)
        }
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_add_effect(
    voice: u32,
    kind: u8,
    out: Out<'_, FfiAudioEffectHandle>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result = change(|state| {
            let config = AudioEffectConfig::for_kind(AudioEffectKind::try_from(kind)?)?;
            state
                .add_effect(AudioVoiceId::from_raw(voice), &config)
                .map(IntoFfi::into_ffi)
        });
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_effect(
    voice: u32,
    slot: u32,
    out: Out<'_, FfiAudioEffectHandle>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let result = read(|state| {
            state
                .effect_handle(AudioVoiceId::from_raw(voice), slot as usize)
                .map(IntoFfi::into_ffi)
                .ok_or_else(missing_effect)
        });
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_effect_count(voice: u32) -> i32 {
    acacia_ffi_abi::guard(|| {
        read(|state| {
            state
                .effect_count(AudioVoiceId::from_raw(voice))
                .map(|count| count as i32)
        })
        .unwrap_or(-1)
    })
}
