use super::*;

#[test]
fn default_config_values() {
    let config = VolumetricConfig::default();
    assert_eq!(config.grid_size, UVec3::new(160, 90, 64));
    assert!(config.enabled);
}
