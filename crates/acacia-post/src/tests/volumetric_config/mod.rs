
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
