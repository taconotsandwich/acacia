use acacia_scripting_core::StatusCode;

use crate::device::voice::with_audio_state_mut;
use acacia_audio_core::{AudioError, BusId};
use acacia_audio_mixer::{schema::hdr::HdrConfig, schema::hdr::HdrReleaseMode};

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
    acacia_scripting_core::abi::guard(|| {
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
    })
}

#[cfg(test)]
#[path = "../../tests/events/ffi_mix.rs"]
pub(crate) mod tests;
