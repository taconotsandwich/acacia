use crate::OcclusionParams;
use acacia_audio_core::AudioError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum GeometryDimension {
    TwoD = 2,
    #[default]
    ThreeD = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeometryOcclusionOptions {
    pub dimension: GeometryDimension,
    pub layer_mask: u32,
    pub include_triggers: bool,
    pub blocked: OcclusionParams,
    /// Minimum game-time interval between ray queries. Zero queries every update.
    pub query_interval_seconds: f32,
    /// Off, any hit applies `blocked` once. On, the transmission of every surface
    /// the ray crosses accumulates, and a collider without a usable
    /// `AudioSurface` material costs `blocked`.
    pub surface_materials: bool,
}

impl Default for GeometryOcclusionOptions {
    fn default() -> Self {
        Self {
            dimension: GeometryDimension::ThreeD,
            layer_mask: u32::MAX,
            include_triggers: false,
            blocked: OcclusionParams {
                occlusion: 1.0,
                obstruction: 0.0,
            },
            query_interval_seconds: 0.1,
            surface_materials: false,
        }
    }
}

impl GeometryOcclusionOptions {
    pub fn validate(self) -> Result<(), AudioError> {
        self.blocked.validate()?;
        if !self.query_interval_seconds.is_finite()
            || !(0.0..=60.0).contains(&self.query_interval_seconds)
        {
            return Err(invalid(
                "query interval must be finite and in 0..=60 seconds",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum GeometryOcclusionStatus {
    #[default]
    Pending,
    Ready,
    WorldUnavailable,
    NoPosition,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GeometryOcclusionState {
    pub options: GeometryOcclusionOptions,
    pub status: GeometryOcclusionStatus,
    pub checked_listeners: u8,
    pub blocked_listeners: u8,
}

pub struct GeometryVoice {
    pub state: GeometryOcclusionState,
    #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
    pub elapsed: f64,
}

impl GeometryVoice {
    pub fn new(options: GeometryOcclusionOptions) -> Self {
        Self {
            state: GeometryOcclusionState {
                options,
                status: GeometryOcclusionStatus::Pending,
                checked_listeners: 0,
                blocked_listeners: 0,
            },
            #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
            elapsed: 0.0,
        }
    }
}

pub fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "geometry occlusion",
        reason,
    }
}

pub trait GeometryOcclusionOptionsInternal: Sized {
    fn require_support(self) -> Result<(), AudioError>;
}

impl GeometryOcclusionOptionsInternal for GeometryOcclusionOptions {
    fn require_support(self) -> Result<(), AudioError> {
        let supported = match self.dimension {
            GeometryDimension::TwoD => cfg!(feature = "physics-2d"),
            GeometryDimension::ThreeD => cfg!(feature = "physics-3d"),
        };
        if supported {
            Ok(())
        } else {
            Err(invalid(
                "the requested audio physics integration is not enabled",
            ))
        }
    }
}
