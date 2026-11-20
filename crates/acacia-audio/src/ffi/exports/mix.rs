use acacia_scripting_core::StatusCode;

use crate::ffi::voice::with_audio_state_mut;
use crate::{AudioError, BusId, HdrConfig, HdrReleaseMode};

/// `enabled` zero clears the window and the other values are not read.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mix_set_bus_hdr(
    bus_id: u32,
    enabled: u8,
    threshold_db: f32,
    ratio: f32,
    attack_seconds: f32,
    release_seconds: f32,
    release_mode: u8,
) -> StatusCode {
    with_audio_state_mut(|state| {
        let config = if enabled == 0 {
            None
        } else {
            Some(HdrConfig {
                threshold_db,
                ratio,
                attack_seconds,
                release_seconds,
                release_mode: match release_mode {
                    0 => HdrReleaseMode::Linear,
                    1 => HdrReleaseMode::Exponential,
                    _ => {
                        return Err(AudioError::InvalidParameter {
                            name: "HDR release mode",
                            reason: "must be in 0..=1",
                        });
                    }
                },
            })
        };
        state.set_bus_hdr(BusId(bus_id), config)
    })
}

macro_rules! with_mix_exports {
    ($($exports:tt)*) => {
        use mix::acacia_audio_mix_set_bus_hdr;
        reflect::with_reflect_exports! {
            acacia_audio_mix_set_bus_hdr,
            $($exports)*
        }
    };
}
pub(super) use with_mix_exports;

#[cfg(test)]
#[path = "../../tests/ffi_mix.rs"]
mod tests;
