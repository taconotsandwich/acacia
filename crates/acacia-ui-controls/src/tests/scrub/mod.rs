use super::*;

#[test]
fn maps_pointer_through_scale() {
    assert_eq!(linear_value(50.0, 0.0, 10.0, 0.0, 100.0), 5.0);
    assert_eq!(linear_value(30.0, 10.0, 2.0, 0.0, 100.0), 10.0);
}

#[test]
fn clamps_to_bounds() {
    assert_eq!(linear_value(100.0, 0.0, 10.0, 0.0, 5.0), 5.0);
    assert_eq!(linear_value(-20.0, 0.0, 10.0, 0.0, 100.0), 0.0);
}

#[test]
fn non_positive_scale_returns_min() {
    assert_eq!(linear_value(50.0, 0.0, 0.0, 0.0, 100.0), 0.0);
    assert_eq!(linear_value(50.0, 0.0, -5.0, 1.0, 100.0), 1.0);
}

// Timeline: px-per-second = lane-area-width / duration-floor. With
// lane-area-width = 400 and duration = 8, px-per-second = 50, so a 100px
// delta is 2.0s, matching `delta / px-per-second`.
#[test]
fn reproduces_timeline_px_to_seconds() {
    let px_per_second = 400.0 / 8.0_f32;
    assert_eq!(linear_value(100.0, 0.0, px_per_second, 0.0, 8.0), 2.0);
    assert_eq!(linear_value(500.0, 0.0, px_per_second, 0.0, 8.0), 8.0);
}
