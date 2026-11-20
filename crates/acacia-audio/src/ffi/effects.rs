use super::{mixer, value};
use crate::{
    AudioError, BusId, DspEffectConfig, DspEffectKind, EffectHandle, EffectTarget, VoiceId,
};
use acacia_scripting_core::abi::{self, Out};
use acacia_scripting_core::{FfiAudioCpuCost, FfiAudioEffectHandle, StatusCode};

mod voice;
pub use voice::{
    acacia_audio_voice_add_effect, acacia_audio_voice_get_effect,
    acacia_audio_voice_get_effect_count,
};

macro_rules! with_effect {
    ($effect:expr, $mode:ident, |$owner:ident| $operation:expr) => {
        match $effect.target_kind {
            1 => voice::$mode(|$owner| $operation),
            _ => mixer::$mode(|$owner| $operation),
        }
    };
}

mod sidechain;
pub use sidechain::*;

mod parameters;
pub(crate) use parameters::encode_parameter;
pub use parameters::*;

impl From<EffectHandle> for FfiAudioEffectHandle {
    fn from(handle: EffectHandle) -> Self {
        let (target_kind, target_id) = match handle.target {
            EffectTarget::Bus(bus) => (0, bus.0),
            EffectTarget::Voice(voice) => (1, voice.0),
        };
        Self {
            generation: handle.generation,
            target_id,
            slot: handle.slot as u32,
            target_kind,
        }
    }
}

impl TryFrom<FfiAudioEffectHandle> for EffectHandle {
    type Error = AudioError;

    fn try_from(handle: FfiAudioEffectHandle) -> Result<Self, Self::Error> {
        let target = match handle.target_kind {
            0 => EffectTarget::Bus(BusId(handle.target_id)),
            1 => EffectTarget::Voice(VoiceId(handle.target_id)),
            _ => return Err(missing_effect()),
        };
        if handle.generation == 0 {
            return Err(missing_effect());
        }
        Ok(Self {
            target,
            slot: handle.slot as usize,
            generation: handle.generation,
        })
    }
}
fn missing_effect() -> AudioError {
    AudioError::InvalidParameter {
        name: "effect",
        reason: "no effect in slot",
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_add_effect(
    bus: u32,
    kind: u8,
    out: Out<'_, FfiAudioEffectHandle>,
) -> StatusCode {
    let out = match value::output(out) {
        Ok(out) => out,
        Err(status) => return status,
    };
    let result = mixer::change(|mixer| {
        let config = DspEffectConfig::for_kind(DspEffectKind::try_from(kind)?)?;
        mixer.add_effect(BusId(bus), &config).map(Into::into)
    });
    value::write(out, result)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_get_effect(
    bus: u32,
    slot: u32,
    out: Out<'_, FfiAudioEffectHandle>,
) -> StatusCode {
    let result = mixer::read(|mixer| {
        mixer
            .effect_handle(BusId(bus), slot as usize)
            .map(Into::into)
            .ok_or_else(missing_effect)
    });
    value::write(out, result)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_get_position(effect: FfiAudioEffectHandle) -> i32 {
    with_effect!(effect, read, |owner| owner
        .effect_position(effect.try_into()?)
        .map(|position| position as i32)
        .ok_or_else(missing_effect))
    .unwrap_or(-1)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_move(
    effect: FfiAudioEffectHandle,
    position: u32,
) -> StatusCode {
    with_effect!(effect, mutate, |owner| owner
        .move_effect(effect.try_into()?, position as usize))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_remove(effect: FfiAudioEffectHandle) -> StatusCode {
    with_effect!(effect, mutate, |mixer| mixer
        .remove_effect(effect.try_into()?))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_set_param(
    effect: FfiAudioEffectHandle,
    index: u32,
    value: f32,
) -> StatusCode {
    with_effect!(effect, mutate, |mixer| mixer.set_effect_param(
        effect.try_into()?,
        index as usize,
        value
    ))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_get_param(effect: FfiAudioEffectHandle, index: u32) -> f32 {
    with_effect!(effect, read, |mixer| {
        mixer
            .effect_param(effect.try_into()?, index as usize)
            .and_then(|value| value.float())
            .ok_or_else(parameters::invalid_parameter)
    })
    .unwrap_or(f32::NAN)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_set_bypass(
    effect: FfiAudioEffectHandle,
    bypass: u8,
) -> StatusCode {
    if bypass > 1 {
        return value::invalid("effect bypass must be 0 or 1");
    }
    with_effect!(effect, mutate, |mixer| mixer
        .set_effect_bypass(effect.try_into()?, bypass != 0))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_get_bypass(effect: FfiAudioEffectHandle) -> u8 {
    with_effect!(effect, read, |mixer| {
        mixer
            .effect(effect.try_into()?)
            .map(|effect| u8::from(effect.bypass))
            .ok_or_else(missing_effect)
    })
    .unwrap_or(super::FFI_ERROR_BOOL)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_get_effect_count(bus: u32) -> i32 {
    mixer::read(|mixer| mixer.effect_count(BusId(bus)).map(|count| count as i32)).unwrap_or(-1)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_get_type(effect: FfiAudioEffectHandle) -> i32 {
    with_effect!(effect, read, |mixer| {
        mixer
            .effect_kind(effect.try_into()?)
            .map(|kind| i32::from(kind as u8))
            .ok_or_else(missing_effect)
    })
    .unwrap_or(-1)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_set_impulse_response(
    effect: FfiAudioEffectHandle,
    clip_handle: u64,
) -> StatusCode {
    let clip = match super::resolve_audio_clip_handle(clip_handle) {
        Ok(clip) => clip,
        Err(status) => return status,
    };
    with_effect!(effect, mutate, |mixer| mixer
        .set_impulse_response(effect.try_into()?, &clip))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_get_load_state(effect: FfiAudioEffectHandle) -> i32 {
    with_effect!(effect, read, |mixer| {
        let effect = mixer
            .effect(effect.try_into()?)
            .ok_or_else(missing_effect)?;
        Ok(match effect.load_state {
            crate::mixer::control::EffectLoadState::Ready => 0,
            crate::mixer::control::EffectLoadState::NeedsImpulse => 1,
            crate::mixer::control::EffectLoadState::Loading => 2,
            crate::mixer::control::EffectLoadState::Failed(_) => 3,
        })
    })
    .unwrap_or(-1)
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
    with_effect!(effect, read, |mixer| {
        let effect = mixer
            .effect(effect.try_into()?)
            .ok_or_else(missing_effect)?;
        let message = match &effect.load_state {
            crate::mixer::control::EffectLoadState::Failed(message) => message.as_ref(),
            _ => "",
        };
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        Ok(value::copy_text(message, out))
    })
    .unwrap_or(-1)
}

/// Start a new cost window for the effect.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_reset_cost(effect: FfiAudioEffectHandle) -> StatusCode {
    with_effect!(effect, read, |owner| owner
        .reset_effect_cost(effect.try_into()?))
    .map_or_else(|status| status, |()| StatusCode::Ok)
}

/// What the effect costs the render thread per block.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_get_cost(
    effect: FfiAudioEffectHandle,
    out: Out<'_, FfiAudioCpuCost>,
) -> StatusCode {
    let result = with_effect!(effect, read, |mixer| {
        let cost = mixer
            .effect_cost(effect.try_into()?)
            .ok_or_else(missing_effect)?;
        Ok(FfiAudioCpuCost {
            avg_micros: cost.avg_micros,
            max_micros: cost.max_micros,
            window: cost.window,
            measurements: cost.measurements,
        })
    });
    value::write(out, result)
}

/// The effect's intrinsic processing delay in output frames.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_get_latency_frames(
    effect: FfiAudioEffectHandle,
    out: Out<'_, u64>,
) -> StatusCode {
    let result = with_effect!(effect, read, |owner| owner
        .effect_latency_frames(effect.try_into()?)
        .map(|frames| frames as u64)
        .ok_or_else(missing_effect));
    value::write(out, result)
}

/// The summed intrinsic delay of every effect on `bus`, in output frames.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_get_effect_latency_frames(
    bus: u32,
    out: Out<'_, u64>,
) -> StatusCode {
    let result = mixer::read(|mixer| {
        mixer
            .bus_effect_latency_frames(BusId(bus))
            .map(|frames| frames as u64)
            .ok_or_else(|| AudioError::InvalidBus(bus.to_string()))
    });
    value::write(out, result)
}

/// The summed intrinsic delay of every effect on `voice`, in output frames.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_effect_latency_frames(
    voice: u32,
    out: Out<'_, u64>,
) -> StatusCode {
    let result = voice::read(|state| {
        state
            .voice_effect_latency_frames(VoiceId(voice))
            .map(|frames| frames as u64)
            .ok_or_else(missing_effect)
    });
    value::write(out, result)
}
