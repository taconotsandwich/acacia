use super::*;

#[test]
fn unit_conversions_stay_within_bounds() {
    assert_eq!(unit_f32_from_u32(0), 0.0);
    assert!(unit_f32_from_u32(u32::MAX) < 1.0);
    assert!(unit_f32_open0_closed1(0) > 0.0);
    assert_eq!(unit_f32_open0_closed1(u64::MAX), 1.0);
}

#[test]
fn split_mix_differs_from_input() {
    assert_ne!(split_mix64(0), 0);
    assert_ne!(split_mix64_mix(1, 2), split_mix64_mix(2, 1));
}
