use super::{status_from_audio_error, voice::with_audio_state_mut};
use crate::{AudioError, AudioState, GeometryDimension, GeometryOcclusionOptions, VoiceId};
use acacia_scripting_core::abi::{ArgError, In, Out};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::{
    FfiAudioGeometryOcclusionOptions, StatusCode, ffi::access::read_resource,
};

impl From<GeometryOcclusionOptions> for FfiAudioGeometryOcclusionOptions {
    fn from(value: GeometryOcclusionOptions) -> Self {
        Self {
            occlusion: value.blocked.occlusion,
            obstruction: value.blocked.obstruction,
            query_interval_seconds: value.query_interval_seconds,
            layer_mask: value.layer_mask,
            dimension: value.dimension as u8,
            include_triggers: u8::from(value.include_triggers),
        }
    }
}

impl TryFrom<FfiAudioGeometryOcclusionOptions> for GeometryOcclusionOptions {
    type Error = AudioError;
    fn try_from(value: FfiAudioGeometryOcclusionOptions) -> Result<Self, Self::Error> {
        let dimension = match value.dimension {
            2 => GeometryDimension::TwoD,
            3 => GeometryDimension::ThreeD,
            _ => {
                return Err(crate::geometry::invalid(
                    "dimension must be two (2) or three (3)",
                ));
            }
        };
        if value.include_triggers > 1 {
            return Err(crate::geometry::invalid(
                "include_triggers must be zero or one",
            ));
        }
        let result = Self {
            dimension,
            layer_mask: value.layer_mask,
            include_triggers: value.include_triggers != 0,
            blocked: crate::OcclusionParams {
                occlusion: value.occlusion,
                obstruction: value.obstruction,
            },
            query_interval_seconds: value.query_interval_seconds,
            ..Self::default()
        };
        result.validate()?;
        Ok(result)
    }
}

/// A null `options` disables automatic occlusion.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_geometry_occlusion(
    voice: u32,
    options: In<'_, FfiAudioGeometryOcclusionOptions>,
) -> StatusCode {
    with_audio_state_mut(|audio| {
        let options = options
            .copied()
            .map(GeometryOcclusionOptions::try_from)
            .transpose()?;
        audio.set_geometry_occlusion(VoiceId(voice), options)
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
            options.write(result.map(|value| value.options).unwrap_or_default().into());
            status.write(result.map_or(0, |value| value.status as u8));
            checked.write(result.map_or(0, |value| value.checked_listeners));
            blocked.write(result.map_or(0, |value| value.blocked_listeners));
            present.write(u8::from(result.is_some()));
            StatusCode::Ok
        }
        Err(status) => status,
    }
}
