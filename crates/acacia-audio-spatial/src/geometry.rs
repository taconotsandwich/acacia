use crate::AudioOcclusion;
use acacia_audio_core::AudioError;
use acacia_audio_core::engine::Validate;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum AudioGeometryDimension {
    #[default]
    ThreeD,
    TwoD,
}

impl TryFrom<u8> for AudioGeometryDimension {
    type Error = AudioError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::ThreeD),
            1 => Ok(Self::TwoD),
            _ => Err(invalid("dimension must be three (0) or two (1)")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct AudioGeometryOcclusion {
    pub dimension: AudioGeometryDimension,
    pub layer_mask: acacia_ecs::PhysicsLayerMask,
    pub include_triggers: bool,
    pub blocked: AudioOcclusion,
    /// Minimum game-time interval between ray queries. Zero queries every update.
    pub query_interval_seconds: f32,
    /// Off, any hit applies `blocked` once. On, the transmission of every surface
    /// the ray crosses accumulates, and a collider without a usable
    /// `AudioSurface` material costs `blocked`.
    pub surface_materials: bool,
}

impl AudioGeometryOcclusion {
    /// Replaces [`Self::dimension`].
    pub fn with_dimension(mut self, dimension: AudioGeometryDimension) -> Self {
        self.dimension = dimension;
        self
    }

    /// Replaces [`Self::layer_mask`].
    pub fn with_layer_mask(mut self, layer_mask: acacia_ecs::PhysicsLayerMask) -> Self {
        self.layer_mask = layer_mask;
        self
    }

    /// Replaces [`Self::include_triggers`].
    pub fn with_include_triggers(mut self, include_triggers: bool) -> Self {
        self.include_triggers = include_triggers;
        self
    }

    /// Replaces [`Self::blocked`].
    pub fn with_blocked(mut self, blocked: AudioOcclusion) -> Self {
        self.blocked = blocked;
        self
    }

    /// Replaces [`Self::query_interval_seconds`].
    pub fn with_query_interval_seconds(mut self, query_interval_seconds: f32) -> Self {
        self.query_interval_seconds = query_interval_seconds;
        self
    }

    /// Replaces [`Self::surface_materials`].
    pub fn with_surface_materials(mut self, surface_materials: bool) -> Self {
        self.surface_materials = surface_materials;
        self
    }
}

impl Default for AudioGeometryOcclusion {
    fn default() -> Self {
        Self {
            dimension: AudioGeometryDimension::ThreeD,
            layer_mask: acacia_ecs::PhysicsLayerMask::ALL,
            include_triggers: false,
            blocked: AudioOcclusion {
                occlusion: 1.0,
                obstruction: 0.0,
            },
            query_interval_seconds: 0.1,
            surface_materials: false,
        }
    }
}

impl Validate for AudioGeometryOcclusion {
    fn validate(&self) -> Result<(), AudioError> {
        self.blocked.validate()?;
        if !self.query_interval_seconds.is_finite() || !(0.0..=60.0).contains(&self.query_interval_seconds) {
            return Err(invalid("query interval must be finite and in 0..=60 seconds"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(u8)]
#[non_exhaustive]
pub enum AudioGeometryOcclusionStatus {
    #[default]
    Pending,
    Ready,
    WorldUnavailable,
    NoPosition,
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct AudioGeometryOcclusionState {
    pub options: AudioGeometryOcclusion,
    pub status: AudioGeometryOcclusionStatus,
    pub checked_listeners: u8,
    pub blocked_listeners: u8,
}

impl AudioGeometryOcclusionState {
    pub const fn new(
        options: AudioGeometryOcclusion,
        status: AudioGeometryOcclusionStatus,
        checked_listeners: u8,
        blocked_listeners: u8,
    ) -> Self {
        Self {
            options,
            status,
            checked_listeners,
            blocked_listeners,
        }
    }
}

pub struct GeometryVoice {
    pub state: AudioGeometryOcclusionState,
    #[cfg(any(feature = "physics-2d", feature = "physics-3d"))]
    pub elapsed: f64,
}

impl GeometryVoice {
    pub fn new(options: AudioGeometryOcclusion) -> Self {
        Self {
            state: AudioGeometryOcclusionState {
                options,
                status: AudioGeometryOcclusionStatus::Pending,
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

impl GeometryOcclusionOptionsInternal for AudioGeometryOcclusion {
    fn require_support(self) -> Result<(), AudioError> {
        let supported = match self.dimension {
            AudioGeometryDimension::TwoD => cfg!(feature = "physics-2d"),
            AudioGeometryDimension::ThreeD => cfg!(feature = "physics-3d"),
        };
        if supported {
            Ok(())
        } else {
            Err(invalid("the requested audio physics integration is not enabled"))
        }
    }
}
