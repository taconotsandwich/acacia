use crate::ffi_types::FfiAudioBusCpuCost;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;

use acacia_audio_core::{AudioBusId, AudioError};

/// Bus wall time per processing block, exclusive and inclusive of upstream work.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_get_bus_cost(bus: u32, out: Out<'_, FfiAudioBusCpuCost>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let result = super::mixer::read(|mixer| {
            let cost = mixer
                .bus(AudioBusId::from_raw(bus))
                .ok_or_else(|| AudioError::InvalidBus(bus.to_string()))?
                .cost();
            Ok(FfiAudioBusCpuCost {
                exclusive_avg_micros: cost.exclusive.avg_micros,
                exclusive_max_micros: cost.exclusive.max_micros,
                inclusive_avg_micros: cost.inclusive.avg_micros,
                inclusive_max_micros: cost.inclusive.max_micros,
                exclusive_window: cost.exclusive.window,
                exclusive_measurements: cost.exclusive.measurements,
                inclusive_window: cost.inclusive.window,
                inclusive_measurements: cost.inclusive.measurements,
            })
        });
        crate::value::write(out, result)
    })
}

/// Start a new cost window for every bus and effect in the mixer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_reset_costs() -> StatusCode {
    acacia_ffi_abi::guard(|| {
        super::mixer::read(|mixer| {
            mixer.reset_costs();
            Ok(())
        })
        .map_or_else(|status| status, |()| StatusCode::Ok)
    })
}

/// Start a new cost window for one bus.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_reset_bus_cost(bus: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        super::mixer::read(|mixer| {
            mixer
                .bus(AudioBusId::from_raw(bus))
                .ok_or_else(|| AudioError::InvalidBus(bus.to_string()))?
                .reset_cost();
            Ok(())
        })
        .map_or_else(|status| status, |()| StatusCode::Ok)
    })
}
