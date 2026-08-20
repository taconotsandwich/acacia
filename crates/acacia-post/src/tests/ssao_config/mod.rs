
use super::*;

#[test]
fn default_config_values() {
    let config = SsaoConfig::default();
    assert!((config.radius - 0.5).abs() < f32::EPSILON);
    assert!((config.bias - 0.025).abs() < f32::EPSILON);
    assert_eq!(config.sample_count, 32);
    assert!(config.enabled);
    assert!((config.history_weight - 0.9).abs() < f32::EPSILON);
}
