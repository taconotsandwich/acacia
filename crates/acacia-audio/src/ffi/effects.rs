use super::{mixer, value};
use crate::{AudioError, BusId, DspEffectConfig, DspEffectKind, EffectSlot};
use acacia_scripting_core::abi::{self, Out};
use acacia_scripting_core::{FfiAudioCpuCost, StatusCode};

fn handle(bus: u32, slot: u32) -> EffectSlot {
    EffectSlot {
        bus: BusId(bus),
        slot: slot as usize,
    }
}
fn missing_effect() -> AudioError {
    AudioError::InvalidParameter {
        name: "effect",
        reason: "no effect in slot",
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_add_effect(bus: u32, kind: u8, out: Out<'_, u32>) -> StatusCode {
    let out = match value::output(out) {
        Ok(out) => out,
        Err(status) => return status,
    };
    let result = mixer::change(|mixer| {
        let config = DspEffectConfig::for_kind(DspEffectKind::try_from(kind)?)?;
        mixer
            .add_effect(BusId(bus), &config)
            .map(|handle| handle.slot as u32)
    });
    value::write(out, result)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_remove_effect(bus: u32, slot: u32) -> StatusCode {
    mixer::mutate(|mixer| mixer.remove_effect(handle(bus, slot)))
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_set_effect_param(
    bus: u32,
    slot: u32,
    index: u32,
    value: f32,
) -> StatusCode {
    mixer::mutate(|mixer| mixer.set_effect_param(handle(bus, slot), index as usize, value))
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_get_effect_param(bus: u32, slot: u32, index: u32) -> f32 {
    mixer::read(|mixer| {
        mixer
            .effect_param(handle(bus, slot), index as usize)
            .ok_or_else(missing_effect)
    })
    .unwrap_or(f32::NAN)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_set_effect_bypass(
    bus: u32,
    slot: u32,
    bypass: u8,
) -> StatusCode {
    if bypass > 1 {
        return value::invalid("effect bypass must be 0 or 1");
    }
    mixer::mutate(|mixer| mixer.set_effect_bypass(handle(bus, slot), bypass != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_get_effect_bypass(bus: u32, slot: u32) -> u8 {
    mixer::read(|mixer| {
        mixer
            .effect(handle(bus, slot))
            .map(|effect| u8::from(effect.bypass))
            .ok_or_else(missing_effect)
    })
    .unwrap_or(super::FFI_ERROR_BOOL)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_get_effect_count(bus: u32) -> i32 {
    mixer::read(|mixer| mixer.effect_count(BusId(bus)).map(|count| count as i32)).unwrap_or(-1)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_get_effect_type(bus: u32, slot: u32) -> i32 {
    mixer::read(|mixer| {
        mixer
            .effect_kind(handle(bus, slot))
            .map(|kind| i32::from(kind as u8))
            .ok_or_else(missing_effect)
    })
    .unwrap_or(-1)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_set_impulse_response(
    bus: u32,
    slot: u32,
    clip_handle: u64,
) -> StatusCode {
    let clip = match super::resolve_audio_clip_handle(clip_handle) {
        Ok(clip) => clip,
        Err(status) => return status,
    };
    mixer::mutate(|mixer| mixer.set_impulse_response(handle(bus, slot), &clip))
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_get_effect_load_state(bus: u32, slot: u32) -> i32 {
    mixer::read(|mixer| {
        let effect = mixer.effect(handle(bus, slot)).ok_or_else(missing_effect)?;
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
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_bus_get_effect_error(
    bus: u32,
    slot: u32,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    mixer::read(|mixer| {
        let effect = mixer.effect(handle(bus, slot)).ok_or_else(missing_effect)?;
        let message = match &effect.load_state {
            crate::mixer::control::EffectLoadState::Failed(message) => message.as_str(),
            _ => "",
        };
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        Ok(value::copy_text(message, out))
    })
    .unwrap_or(-1)
}

/// What the effect in the slot costs the render thread per block.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_get_effect_cost(
    bus: u32,
    slot: u32,
    out: Out<'_, FfiAudioCpuCost>,
) -> StatusCode {
    let result = mixer::read(|mixer| {
        let cost = mixer
            .effect_cost(handle(bus, slot))
            .ok_or_else(missing_effect)?;
        Ok(FfiAudioCpuCost {
            avg_micros: cost.avg_micros,
            max_micros: cost.max_micros,
        })
    });
    value::write(out, result)
}
