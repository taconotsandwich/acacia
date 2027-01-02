use acacia_audio_core::engine::RawId as _;
use acacia_scripting_core::StatusCode;

use crate::device::voice::with_audio_state_mut;
use acacia_audio_core::{AudioBusId, AudioError};
use acacia_audio_mixer::{schema::hdr::AudioHdrConfig, schema::hdr::AudioHdrReleaseMode};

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
    acacia_ffi_abi::guard(|| {
        with_audio_state_mut(|state| {
            let config = if enabled == 0 {
                None
            } else {
                Some(
                    AudioHdrConfig::default()
                        .with_threshold_db(threshold_db)
                        .with_ratio(ratio)
                        .with_attack_seconds(attack_seconds)
                        .with_release_seconds(release_seconds)
                        .with_release_mode(match release_mode {
                            0 => AudioHdrReleaseMode::Exponential,
                            1 => AudioHdrReleaseMode::Linear,
                            _ => {
                                return Err(AudioError::InvalidParameter {
                                    name: "HDR release mode",
                                    reason: "must be in 0..=1",
                                });
                            }
                        }),
                )
            };
            state.set_bus_hdr(AudioBusId::from_raw(bus_id), config)
        })
    })
}

#[cfg(test)]
#[path = "../../tests/events/ffi_mix.rs"]
pub(crate) mod tests;
