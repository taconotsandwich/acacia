use super::*;

#[test]
fn defaults_match_spec() {
    assert_eq!(InterpolationConfig::default().interpolation_delay, 1);
}
