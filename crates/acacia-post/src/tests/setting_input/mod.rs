use super::finite_setting;

#[test]
fn a_finite_value_is_clamped_into_the_schema_range() {
    assert_eq!(finite_setting(0.5, 0.2, 0.0, 1.0), 0.5);
    assert_eq!(finite_setting(-3.0, 0.2, 0.0, 1.0), 0.0);
    assert_eq!(finite_setting(7.0, 0.2, 0.0, 1.0), 1.0);
}

#[test]
fn a_value_that_is_not_finite_keeps_the_current_setting() {
    assert_eq!(finite_setting(f32::NAN, 0.2, 0.0, 1.0), 0.2);
    assert_eq!(finite_setting(f32::INFINITY, 0.2, 0.0, 1.0), 0.2);
    assert_eq!(finite_setting(f32::NEG_INFINITY, 0.2, 0.0, 1.0), 0.2);
}
