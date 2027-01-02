use super::status_from_audio_error;
use super::voice::with_audio_state_mut;
use crate::ffi_types::FfiAudioCone;
use crate::value;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_spatial::{spatial::cone::AudioCone, spatial::occlusion::AudioOcclusion};
use acacia_core::Vector3;
use acacia_ffi_abi::{ArgError, In, Out};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::report;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_listener_occlusion(
    voice: u32,
    listener: u32,
    enabled: u8,
    occlusion: f32,
    obstruction: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if enabled > 1 {
            return value::invalid("listener occlusion enabled must be zero or one");
        }
        with_audio_state_mut(|audio| {
            audio.set_listener_occlusion(
                AudioVoiceId::from_raw(voice),
                listener as usize,
                (enabled != 0).then_some(
                    AudioOcclusion::default()
                        .with_occlusion(occlusion)
                        .with_obstruction(obstruction),
                ),
            )
        })
    })
}

/// Outputs keep their values when the read fails.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_listener_occlusion(
    voice: u32,
    listener: u32,
    occlusion: Out<'_, f32>,
    obstruction: Out<'_, f32>,
    present: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if occlusion.is_null() {
            return report("occlusion", ArgError::Null { len: None });
        }
        if obstruction.is_null() {
            return report("obstruction", ArgError::Null { len: None });
        }
        if present.is_null() {
            return report("present", ArgError::Null { len: None });
        }
        match crate::read_audio(|audio| {
            audio.voice_listener_occlusion(AudioVoiceId::from_raw(voice), listener as usize)
        })
        .and_then(|result| result.map_err(status_from_audio_error))
        {
            Ok(value) => {
                let params = value.unwrap_or_default();
                occlusion.write(params.occlusion);
                obstruction.write(params.obstruction);
                present.write(u8::from(value.is_some()));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

pub(super) fn cone(value: FfiAudioCone) -> AudioCone {
    AudioCone::default()
        .with_inner_angle(value.inner_angle)
        .with_outer_angle(value.outer_angle)
        .with_outer_gain(value.outer_gain)
        .with_forward(Vector3::new(value.forward_x, value.forward_y, value.forward_z))
}

/// A null `value` clears the cone.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_cone(voice: u32, value: In<'_, FfiAudioCone>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let value = value.copied().map(cone);
        with_audio_state_mut(|audio| audio.set_cone(AudioVoiceId::from_raw(voice), value))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_occlusion(voice: u32, occlusion: f32, obstruction: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_audio_state_mut(|audio| {
            audio.set_occlusion(
                AudioVoiceId::from_raw(voice),
                AudioOcclusion::default()
                    .with_occlusion(occlusion)
                    .with_obstruction(obstruction),
            )
        })
    })
}
