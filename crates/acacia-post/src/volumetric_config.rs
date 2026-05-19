//! Configuration resource for volumetric lighting.

use acacia_core::Resource;
use glam::UVec3;

/// Configuration for volumetric lighting.
#[derive(Debug, Clone)]
pub struct VolumetricConfig {
    /// Froxel grid dimensions (x, y, z).
    pub grid_size: UVec3,
    /// Fog density.
    pub density: f32,
    /// Scattering coefficient.
    pub scattering: f32,
    /// Absorption coefficient.
    pub absorption: f32,
    /// Whether volumetric lighting is enabled.
    pub enabled: bool,
}

impl Resource for VolumetricConfig {}

impl Default for VolumetricConfig {
    fn default() -> Self {
        Self {
            grid_size: UVec3::new(160, 90, 64),
            density: 0.02,
            scattering: 0.5,
            absorption: 0.1,
            enabled: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_values() {
        let config = VolumetricConfig::default();
        assert_eq!(config.grid_size, UVec3::new(160, 90, 64));
        assert!((config.density - 0.02).abs() < f32::EPSILON);
        assert!((config.scattering - 0.5).abs() < f32::EPSILON);
        assert!((config.absorption - 0.1).abs() < f32::EPSILON);
        assert!(config.enabled);
    }
}
