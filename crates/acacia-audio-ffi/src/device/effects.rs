use super::mixer;
use crate::conversions::effects::missing_effect;
use crate::conversions::{FromFfi, IntoFfi};
use crate::ffi_types::{FfiAudioCpuCost, FfiAudioEffectHandle};
use crate::value;
use acacia_audio_clock::EffectHandle;
use acacia_audio_core::{AudioError, BusId, VoiceId};
use acacia_audio_effects::{dsp::AudioEffectConfig, dsp::AudioEffectKind};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{self, Out};

pub mod voice;
pub use voice::{acacia_audio_voice_add_effect, acacia_audio_voice_get_effect, acacia_audio_voice_get_effect_count};

macro_rules! with_effect {
    ($effect:expr, $mode:ident, |$owner:ident| $operation:expr) => {
        match $effect.target_kind {
            1 => $crate::device::effects::voice::$mode(|$owner| $operation),
            _ => $crate::device::mixer::$mode(|$owner| $operation),
        }
    };
}

pub mod sidechain;
pub use sidechain::{acacia_audio_effect_get_sidechain, acacia_audio_effect_set_sidechain};

pub mod parameters;
pub use parameters::encode_parameter;
pub use parameters::{
    acacia_audio_effect_get_param_bool, acacia_audio_effect_get_param_count, acacia_audio_effect_get_param_data,
    acacia_audio_effect_get_param_info, acacia_audio_effect_get_param_int, acacia_audio_effect_get_param_name,
    acacia_audio_effect_set_param_bool, acacia_audio_effect_set_param_data, acacia_audio_effect_set_param_int,
};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_add_effect(bus: u32, kind: u8, out: Out<'_, FfiAudioEffectHandle>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result = mixer::change(|mixer| {
            let config = AudioEffectConfig::for_kind(AudioEffectKind::try_from(kind)?)?;
            mixer.add_effect(BusId(bus), &config).map(IntoFfi::into_ffi)
        });
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_get_effect(bus: u32, slot: u32, out: Out<'_, FfiAudioEffectHandle>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = mixer::read(|mixer| {
            mixer
                .effect_handle(BusId(bus), slot as usize)
                .map(IntoFfi::into_ffi)
                .ok_or_else(missing_effect)
        });
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_get_position(effect: FfiAudioEffectHandle) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        with_effect!(effect, read, |owner| owner
            .effect_position(EffectHandle::from_ffi(effect)?)
            .map(|position| position as i32)
            .ok_or_else(missing_effect))
        .unwrap_or(-1)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_move(effect: FfiAudioEffectHandle, position: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_effect!(effect, mutate, |owner| owner
            .move_effect(EffectHandle::from_ffi(effect)?, position as usize))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_remove(effect: FfiAudioEffectHandle) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_effect!(effect, mutate, |mixer| mixer
            .remove_effect(EffectHandle::from_ffi(effect)?))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_set_param(effect: FfiAudioEffectHandle, index: u32, value: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_effect!(effect, mutate, |mixer| mixer.set_effect_param(
            EffectHandle::from_ffi(effect)?,
            index as usize,
            value
        ))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_get_param(effect: FfiAudioEffectHandle, index: u32) -> f32 {
    acacia_scripting_core::abi::guard(|| {
        with_effect!(effect, read, |mixer| {
            mixer
                .effect_param(EffectHandle::from_ffi(effect)?, index as usize)
                .and_then(|value| value.float())
                .ok_or_else(parameters::invalid_parameter)
        })
        .unwrap_or(f32::NAN)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_set_bypass(effect: FfiAudioEffectHandle, bypass: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if bypass > 1 {
            return value::invalid("effect bypass must be 0 or 1");
        }
        with_effect!(effect, mutate, |mixer| mixer
            .set_effect_bypass(EffectHandle::from_ffi(effect)?, bypass != 0))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_get_bypass(effect: FfiAudioEffectHandle) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        with_effect!(effect, read, |mixer| {
            mixer
                .effect(EffectHandle::from_ffi(effect)?)
                .map(|effect| u8::from(effect.bypass))
                .ok_or_else(missing_effect)
        })
        .unwrap_or(super::FFI_ERROR_BOOL)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_get_effect_count(bus: u32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        mixer::read(|mixer| mixer.effect_count(BusId(bus)).map(|count| count as i32)).unwrap_or(-1)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_get_kind(effect: FfiAudioEffectHandle) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        with_effect!(effect, read, |mixer| {
            mixer
                .effect_kind(EffectHandle::from_ffi(effect)?)
                .map(|kind| i32::from(kind as u8))
                .ok_or_else(missing_effect)
        })
        .unwrap_or(-1)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_set_impulse_response(
    effect: FfiAudioEffectHandle,
    clip_handle: u64,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let clip = match super::resolve_audio_clip_handle(clip_handle) {
            Ok(clip) => clip,
            Err(status) => return status,
        };
        with_effect!(effect, mutate, |mixer| mixer
            .set_impulse_response(EffectHandle::from_ffi(effect)?, &clip))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_get_load_state(effect: FfiAudioEffectHandle) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        with_effect!(effect, read, |mixer| {
            let effect = mixer
                .effect(EffectHandle::from_ffi(effect)?)
                .ok_or_else(missing_effect)?;
            Ok(match effect.load_state {
                acacia_audio_mixer_control::control::EffectLoadState::Ready => 0,
                acacia_audio_mixer_control::control::EffectLoadState::NeedsImpulse => 1,
                acacia_audio_mixer_control::control::EffectLoadState::Loading => 2,
                acacia_audio_mixer_control::control::EffectLoadState::Failed(_) => 3,
            })
        })
        .unwrap_or(-1)
    })
}

/// # Safety
/// `out` must be null or writable for `capacity` bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_effect_get_error(
    effect: FfiAudioEffectHandle,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        with_effect!(effect, read, |mixer| {
            let effect = mixer
                .effect(EffectHandle::from_ffi(effect)?)
                .ok_or_else(missing_effect)?;
            let message = match &effect.load_state {
                acacia_audio_mixer_control::control::EffectLoadState::Failed(message) => message.as_ref(),
                _ => "",
            };
            // SAFETY: the caller passes `out` as null or writable for `capacity`
            // bytes, as this export's contract states.
            let out = unsafe { abi::query_out_slice(out, capacity) };
            Ok(value::copy_text(message, out))
        })
        .unwrap_or(-1)
    })
}

/// Start a new cost window for the effect.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_reset_cost(effect: FfiAudioEffectHandle) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_effect!(effect, read, |owner| owner
            .reset_effect_cost(EffectHandle::from_ffi(effect)?))
        .map_or_else(|status| status, |()| StatusCode::Ok)
    })
}

/// What the effect costs the render thread per block.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_get_cost(
    effect: FfiAudioEffectHandle,
    out: Out<'_, FfiAudioCpuCost>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = with_effect!(effect, read, |mixer| {
            let cost = mixer
                .effect_cost(EffectHandle::from_ffi(effect)?)
                .ok_or_else(missing_effect)?;
            Ok(FfiAudioCpuCost {
                avg_micros: cost.avg_micros,
                max_micros: cost.max_micros,
                window: cost.window,
                measurements: cost.measurements,
            })
        });
        value::write(out, result)
    })
}

/// The effect's intrinsic processing delay in output frames.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_get_latency_frames(
    effect: FfiAudioEffectHandle,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = with_effect!(effect, read, |owner| owner
            .effect_latency_frames(EffectHandle::from_ffi(effect)?)
            .map(|frames| frames as u64)
            .ok_or_else(missing_effect));
        value::write(out, result)
    })
}

/// The summed intrinsic delay of every effect on `bus`, in output frames.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_get_effect_latency_frames(bus: u32, out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = mixer::read(|mixer| {
            mixer
                .bus_effect_latency_frames(BusId(bus))
                .map(|frames| frames as u64)
                .ok_or_else(|| AudioError::InvalidBus(bus.to_string()))
        });
        value::write(out, result)
    })
}

/// The summed intrinsic delay of every effect on `voice`, in output frames.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_effect_latency_frames(voice: u32, out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = voice::read(|state| {
            state
                .voice_effect_latency_frames(VoiceId(voice))
                .map(|frames| frames as u64)
                .ok_or_else(missing_effect)
        });
        value::write(out, result)
    })
}
