use super::{FromFfi, IntoFfi};
use acacia_audio_core::AudioError;
use acacia_audio_spatial::{GeometryDimension, GeometryOcclusionOptions};
use acacia_scripting_core::FfiAudioGeometryOcclusionOptions;

impl IntoFfi<FfiAudioGeometryOcclusionOptions> for GeometryOcclusionOptions {
    fn into_ffi(self) -> FfiAudioGeometryOcclusionOptions {
        let value = self;
        FfiAudioGeometryOcclusionOptions {
            occlusion: value.blocked.occlusion,
            obstruction: value.blocked.obstruction,
            query_interval_seconds: value.query_interval_seconds,
            layer_mask: value.layer_mask,
            dimension: value.dimension as u8,
            include_triggers: u8::from(value.include_triggers),
        }
    }
}

impl FromFfi<FfiAudioGeometryOcclusionOptions> for GeometryOcclusionOptions {
    fn from_ffi(value: FfiAudioGeometryOcclusionOptions) -> Result<Self, AudioError> {
        let dimension = match value.dimension {
            2 => GeometryDimension::TwoD,
            3 => GeometryDimension::ThreeD,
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
        let result = Self {
            dimension,
            layer_mask: value.layer_mask,
            include_triggers: value.include_triggers != 0,
            blocked: acacia_audio_spatial::OcclusionParams {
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
