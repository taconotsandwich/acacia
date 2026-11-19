use super::{round_trip, round_trip_single, snake_case};

#[test]
fn numbers_read_like_the_managed_round_trip_format() {
    let cases = [
        (1.5, "1.5"),
        (100.0, "100"),
        (-0.25, "-0.25"),
        (0.0001, "0.0001"),
        (0.00001, "1E-05"),
        (1.5e-7, "1.5E-07"),
        (1e15, "1E+15"),
        (123_456_789_012_345.0, "123456789012345"),
        (9_007_199_254_740_992.0, "9007199254740992"),
        (1.7976931348623157e308, "1.7976931348623157E+308"),
        (f64::INFINITY, "Infinity"),
        (f64::NEG_INFINITY, "-Infinity"),
        (f64::NAN, "NaN"),
        (-0.0, "-0"),
        (0.1, "0.1"),
    ];
    for (value, text) in cases {
        assert_eq!(round_trip(value), text, "{value:e}");
    }
}

#[test]
fn singles_switch_to_exponents_past_seven_places() {
    let cases = [
        (1.5f32, "1.5"),
        (0.1, "0.1"),
        (16_777_216.0, "16777216"),
        (1e7, "1E+07"),
        (1_234_567.0, "1234567"),
        (-0.25, "-0.25"),
        (0.00001, "1E-05"),
        (f32::MAX, "3.4028235E+38"),
    ];
    for (value, text) in cases {
        assert_eq!(round_trip_single(value), text, "{value:e}");
    }
}

#[test]
fn snake_case_splits_before_capitals() {
    assert_eq!(snake_case("FireDamage"), "fire_damage");
    assert_eq!(snake_case("Ice"), "ice");
    assert_eq!(snake_case("HTTPCode"), "h_t_t_p_code");
}
