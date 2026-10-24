//! Configuration resource for volumetric lighting.

use acacia_core::Resource;
use glam::UVec3;

/// Renderer quality for volumetric lighting. The scene supplies its medium.
#[derive(Debug, Clone)]
pub struct VolumetricConfig {
    /// Froxel grid dimensions (x, y, z).
    pub grid_size: UVec3,
    /// Whether volumetric lighting is enabled.
    pub enabled: bool,
}

impl Resource for VolumetricConfig {}

impl Default for VolumetricConfig {
    fn default() -> Self {
        Self {
            grid_size: UVec3::new(160, 90, 64),
            enabled: true,
        }
    }
}

#[cfg(test)]
#[path = "tests/volumetric_config/mod.rs"]
mod tests;
