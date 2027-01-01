//! Why a `Terrain3D` setting is refused.

use crate::engine::terrain3d::MIN_COLLISION_RESOLUTION;
use crate::{MAX_BASE_RESOLUTION, MAX_CLIPMAP_LEVELS, MIN_BASE_RESOLUTION};

/// Why a [`Terrain3D`](crate::Terrain3D) setting was refused; the terrain keeps the value
/// it had. C# `Terrain3DError` lists the same reasons in the same order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Terrain3DError {
    #[error("clipmap_levels must be in [1, {MAX_CLIPMAP_LEVELS}]")]
    ClipmapLevels,
    #[error("clipmap_base_resolution must be in [{MIN_BASE_RESOLUTION}, {MAX_BASE_RESOLUTION}]")]
    ClipmapBaseResolution,
    #[error("collision_resolution must be 0 or a power of two of at least {MIN_COLLISION_RESOLUTION}")]
    CollisionResolution,
    #[error("collision_resolution must not exceed the heightmap resolution {limit}")]
    #[non_exhaustive]
    CollisionResolutionLimit { limit: u32 },
    #[error("load_distance and hysteresis_margin must be finite and non-negative")]
    StreamingDistance,
    #[error("load_distance + hysteresis_margin must be finite")]
    UnloadDistance,
    #[error("max_concurrent_loads must be at least 1")]
    ZeroConcurrentLoads,
    #[error("the world origin must be finite")]
    NonFiniteWorldOrigin,
}

impl Terrain3DError {
    /// The place of the error in C# `Terrain3DError`.
    pub(crate) const fn code(&self) -> u8 {
        match self {
            Self::ClipmapLevels => 0,
            Self::ClipmapBaseResolution => 1,
            Self::CollisionResolution => 2,
            Self::CollisionResolutionLimit { .. } => 3,
            Self::StreamingDistance => 4,
            Self::UnloadDistance => 5,
            Self::ZeroConcurrentLoads => 6,
            Self::NonFiniteWorldOrigin => 7,
        }
    }
}
