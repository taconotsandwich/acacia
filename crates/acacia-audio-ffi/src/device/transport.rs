//! Voice transport: seek, loop regions and scheduled stops, the managed
//! twin of the playhead methods on `AudioState`.

use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::read_resource;

use super::FFI_ERROR_BOOL;
use super::voice::with_audio_state_mut;
use crate::value;
use acacia_audio_core::VoiceId;
use acacia_audio_device::AudioState;

fn read<T>(operation: impl FnOnce(&AudioState) -> T) -> Result<T, StatusCode> {
    read_resource::<AudioState, _>(operation).inspect_err(|_| {
        set_last_error("AudioState resource or world not found");
    })
}

/// Move the voice to `seconds` from the start of its clip.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_seek(voice_id: u32, seconds: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| with_audio_state_mut(|state| state.seek(VoiceId(voice_id), seconds)))
}

/// Loop the source frames `start..end` from now on, or stop looping when
/// `has_region` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_loop_region(
    voice_id: u32,
    has_region: u8,
    start: u64,
    end: u64,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if has_region > 1 {
            return value::invalid("has_region must be 0 or 1");
        }
        let region = (has_region == 1).then_some(start..end);
        with_audio_state_mut(|state| state.set_loop_region(VoiceId(voice_id), region))
    })
}

/// Returns 1 with the voice's loop region written to `start` and `end`, 0
/// when the voice has none or is unknown, and -1 on failure.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_loop_region(voice_id: u32, start: Out<'_, u64>, end: Out<'_, u64>) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        if start.is_null() {
            report("start", ArgError::Null { len: None });
            return -1;
        }
        if end.is_null() {
            report("end", ArgError::Null { len: None });
            return -1;
        }
        match read(|state| state.voice_loop_region(VoiceId(voice_id))) {
            Ok(Some(region)) => {
                start.write(region.start);
                end.write(region.end);
                1
            }
            Ok(None) => 0,
            Err(_) => -1,
        }
    })
}

/// Turn looping on or off while keeping the voice's loop region.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_looping(voice_id: u32, looping: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if looping > 1 {
            return value::invalid("looping must be 0 or 1");
        }
        with_audio_state_mut(|state| state.set_looping(VoiceId(voice_id), looping == 1))
    })
}

/// 0 for an unknown voice, as in Rust.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_looping(voice_id: u32) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        read(|state| u8::from(state.voice_looping(VoiceId(voice_id)))).unwrap_or(FFI_ERROR_BOOL)
    })
}

/// Stop at a DSP sample (kind 0) or retained schedule handle (kind 1).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_stop_at(
    voice_id: u32,
    time_kind: u8,
    time_value: u64,
    fade_ms: u32,
    shape: u8,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_audio_state_mut(|state| {
            state.stop_at(
                VoiceId(voice_id),
                super::schedule::resolve(time_kind, time_value)?,
                crate::conversions::fade::resolve_fade(fade_ms as f32 / 1_000.0, shape)?,
            )
        })
    })
}
