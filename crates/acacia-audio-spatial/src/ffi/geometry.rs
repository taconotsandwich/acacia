use crate::{GeometryDimension, GeometryOcclusionOptions};
use acacia_audio_core::AudioError;
use acacia_scripting_core::FfiAudioGeometryOcclusionOptions;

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
