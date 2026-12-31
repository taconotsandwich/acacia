use super::{FromFfi, IntoFfi};
use crate::ffi_types::FfiAudioGeometryOcclusionOptions;
use acacia_audio_core::AudioError;
use acacia_audio_core::engine::Validate;
use acacia_audio_spatial::{AudioGeometryDimension, AudioGeometryOcclusion};

impl IntoFfi<FfiAudioGeometryOcclusionOptions> for AudioGeometryOcclusion {
    fn into_ffi(self) -> FfiAudioGeometryOcclusionOptions {
        let value = self;
        FfiAudioGeometryOcclusionOptions {
            occlusion: value.blocked.occlusion,
            obstruction: value.blocked.obstruction,
            query_interval_seconds: value.query_interval_seconds,
            layer_mask: value.layer_mask,
            dimension: value.dimension as u8,
            include_triggers: u8::from(value.include_triggers),
            surface_materials: u8::from(value.surface_materials),
        }
    }
}

impl FromFfi<FfiAudioGeometryOcclusionOptions> for AudioGeometryOcclusion {
    fn from_ffi(value: FfiAudioGeometryOcclusionOptions) -> Result<Self, AudioError> {
        let dimension = match value.dimension {
            2 => AudioGeometryDimension::TwoD,
            3 => AudioGeometryDimension::ThreeD,
            _ => {
                return Err(acacia_audio_spatial::geometry::invalid(
                    "dimension must be two (2) or three (3)",
                ));
            }
        };
        if value.include_triggers > 1 {
            return Err(acacia_audio_spatial::geometry::invalid(
                "include_triggers must be zero or one",
            ));
        }
        if value.surface_materials > 1 {
            return Err(acacia_audio_spatial::geometry::invalid(
                "surface_materials must be zero or one",
            ));
        }
        let result = Self {
            dimension,
            layer_mask: value.layer_mask,
            include_triggers: value.include_triggers != 0,
            blocked: acacia_audio_spatial::AudioOcclusion {
                occlusion: value.occlusion,
                obstruction: value.obstruction,
            },
            query_interval_seconds: value.query_interval_seconds,
            surface_materials: value.surface_materials != 0,
        };
        result.validate()?;
        Ok(result)
    }
}
