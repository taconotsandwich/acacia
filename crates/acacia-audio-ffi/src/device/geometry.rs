use super::{status_from_audio_error, voice::with_audio_state_mut};
use crate::conversions::{FromFfi, IntoFfi};
use crate::ffi_types::FfiAudioGeometryOcclusionOptions;
use acacia_audio_core::VoiceId;
use acacia_audio_device::AudioState;
use acacia_audio_spatial::geometry::GeometryOcclusionOptions;
use acacia_scripting_core::abi::{ArgError, In, Out};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::{StatusCode, ffi::access::read_resource};

/// A null `options` disables automatic occlusion.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_geometry_occlusion(
    voice: u32,
    options: In<'_, FfiAudioGeometryOcclusionOptions>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_audio_state_mut(|audio| {
            let options = options.copied().map(GeometryOcclusionOptions::from_ffi).transpose()?;
            audio.set_geometry_occlusion(VoiceId(voice), options)
        })
    })
}

/// Outputs keep their values when the read fails.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_geometry_occlusion(
    voice: u32,
    options: Out<'_, FfiAudioGeometryOcclusionOptions>,
    status: Out<'_, u8>,
    checked: Out<'_, u8>,
    blocked: Out<'_, u8>,
    present: Out<'_, u8>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        for (name, null) in [
            ("options", options.is_null()),
            ("status", status.is_null()),
            ("checked", checked.is_null()),
            ("blocked", blocked.is_null()),
            ("present", present.is_null()),
        ] {
            if null {
                return report(name, ArgError::Null { len: None });
            }
        }
        match read_resource::<AudioState, _>(|audio| audio.voice_geometry_occlusion(VoiceId(voice)))
            .and_then(|result| result.map_err(status_from_audio_error))
        {
            Ok(result) => {
                options.write(result.map(|value| value.options).unwrap_or_default().into_ffi());
                status.write(result.map_or(0, |value| value.status as u8));
                checked.write(result.map_or(0, |value| value.checked_listeners));
                blocked.write(result.map_or(0, |value| value.blocked_listeners));
                present.write(u8::from(result.is_some()));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}
