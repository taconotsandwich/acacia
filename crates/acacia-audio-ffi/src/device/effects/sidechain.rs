use super::*;
use crate::conversions::FromFfi;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_set_sidechain(effect: FfiAudioEffectHandle, enabled: u8, bus: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if enabled > 1 {
            return value::invalid("effect sidechain enabled must be 0 or 1");
        }
        with_effect!(effect, mutate, |owner| owner.set_effect_sidechain(
            EffectHandle::from_ffi(effect)?,
            (enabled != 0).then_some(BusId(bus)),
        ))
    })
}

/// Returns 1 with the detector bus written to `out`, 0 for an internal
/// detector, or -1 on failure.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_get_sidechain(effect: FfiAudioEffectHandle, out: Out<'_, u32>) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        let result = with_effect!(effect, read, |owner| owner
            .effect(EffectHandle::from_ffi(effect)?)
            .map(|effect| effect.sidechain.map(|bus| bus.0))
            .ok_or_else(missing_effect));
        value::write_optional(out, result)
    })
}
