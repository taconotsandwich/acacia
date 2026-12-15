use super::status_from_audio_error;
use super::voice::with_audio_state_mut;
use crate::ffi_types::FfiAudioCone;
use crate::value;
use acacia_audio_core::VoiceId;
use acacia_audio_device::AudioState;
use acacia_audio_spatial::{spatial::cone::DirectionalCone, spatial::occlusion::OcclusionParams};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{ArgError, In, Out};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::ffi::access::read_resource;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_listener_occlusion(
    voice: u32,
    listener: u32,
    enabled: u8,
    occlusion: f32,
    obstruction: f32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if enabled > 1 {
            return value::invalid("listener occlusion enabled must be zero or one");
        }
        with_audio_state_mut(|audio| {
            audio.set_listener_occlusion(
                VoiceId(voice),
                listener as usize,
                (enabled != 0).then_some(OcclusionParams { occlusion, obstruction }),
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
    acacia_scripting_core::abi::guard(|| {
        if occlusion.is_null() {
            return report("occlusion", ArgError::Null { len: None });
        }
        if obstruction.is_null() {
            return report("obstruction", ArgError::Null { len: None });
        }
        if present.is_null() {
            return report("present", ArgError::Null { len: None });
        }
        match read_resource::<AudioState, _>(|audio| audio.voice_listener_occlusion(VoiceId(voice), listener as usize))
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

pub(super) fn cone(value: FfiAudioCone) -> DirectionalCone {
    DirectionalCone {
        inner_angle: value.inner_angle,
        outer_angle: value.outer_angle,
        outer_gain: value.outer_gain,
        forward: glam::Vec3::new(value.forward_x, value.forward_y, value.forward_z),
    }
}

/// A null `value` clears the cone.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_cone(voice: u32, value: In<'_, FfiAudioCone>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let value = value.copied().map(cone);
        with_audio_state_mut(|audio| audio.set_cone(VoiceId(voice), value))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_occlusion(voice: u32, occlusion: f32, obstruction: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_audio_state_mut(|audio| audio.set_occlusion(VoiceId(voice), OcclusionParams { occlusion, obstruction }))
    })
}
