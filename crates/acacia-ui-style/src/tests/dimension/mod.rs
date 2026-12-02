use super::*;
/// The degrees `css` writes, which it must write.
fn degrees(css: &str) -> f32 {
    parse_angle(css)
        .unwrap_or_else(|| panic!("`{css}` must be an angle"))
        .degrees()
}

/// The seconds `css` writes, which it must write.
fn seconds(css: &str) -> f32 {
    parse_time(css).unwrap_or_else(|| panic!("`{css}` must be a time"))
}

/// Whether two readings are the same angle, allowing for the rounding a
/// conversion through radians costs.
fn close(left: f32, right: f32) -> bool {
    (left - right).abs() < 1e-3
}

#[test]
fn deg_rad_and_turn_say_one_angle_in_three_ways() {
    assert_eq!(degrees("90deg"), 90.0);
    assert_eq!(degrees("0.25turn"), 90.0);
    assert!(close(degrees("1.5707964rad"), 90.0));
    assert_eq!(degrees("-1turn"), -360.0);
}

#[test]
fn an_angle_reads_back_in_whichever_unit_is_asked_for() {
    let half = Angle::from_turns(0.5).expect("half a turn");

    assert_eq!(half.degrees(), 180.0);
    assert_eq!(half.turns(), 0.5);
    assert!(close(half.radians(), std::f32::consts::PI));
    assert_eq!(Angle::ZERO.degrees(), 0.0);
}

#[test]
fn angle_and_time_units_are_case_insensitive() {
    assert_eq!(degrees("90DEG"), 90.0);
    assert_eq!(degrees("1Turn"), 360.0);
    assert_eq!(seconds("500MS"), 0.5);
    assert_eq!(seconds("2S"), 2.0);
}

#[test]
fn an_angle_and_a_time_each_need_a_unit() {
    assert_eq!(
        parse_angle("90"),
        None,
        "a length may be a unitless zero, an angle never is"
    );
    assert_eq!(parse_angle("0"), None);
    assert_eq!(parse_time("1"), None);
    assert_eq!(parse_time("0"), None);
}

#[test]
fn a_unit_of_another_dimension_is_neither() {
    for css in ["90px", "1s", "50%"] {
        assert_eq!(parse_angle(css), None, "css: {css}");
    }
    for css in ["1px", "90deg", "50%"] {
        assert_eq!(parse_time(css), None, "css: {css}");
    }
}

#[test]
fn a_unit_this_engine_does_not_read_is_refused_rather_than_guessed() {
    assert_eq!(
        parse_angle("100gon"),
        None,
        "an angle unit with no reading here is no angle, not a hundred degrees"
    );
    assert_eq!(parse_time("1min"), None);
}

#[test]
fn an_angle_or_a_duration_that_is_not_finite_is_no_value() {
    assert_eq!(Angle::from_degrees(f32::INFINITY), None);
    assert_eq!(Angle::from_degrees(f32::NAN), None);
    assert_eq!(
        Angle::from_turns(f32::MAX),
        None,
        "the degrees a turn works out to are what has to be finite"
    );
    assert_eq!(Angle::from_radians(f32::MAX), None);
    assert_eq!(parse_angle("1e39deg"), None);
    assert_eq!(parse_time("1e39s"), None);
}

#[test]
fn a_time_is_read_in_seconds() {
    assert_eq!(seconds("1.5s"), 1.5);
    assert_eq!(seconds("500ms"), 0.5);
    assert_eq!(seconds("0s"), 0.0);
}

#[test]
fn a_negative_time_is_a_reading_of_its_own() {
    assert_eq!(
        seconds("-0.5s"),
        -0.5,
        "whether a property takes one is the property's answer, not the unit's"
    );
    assert_eq!(seconds("-250ms"), -0.25);
}

#[test]
fn a_math_function_carries_these_dimensions_too() {
    assert_eq!(degrees("calc(1turn / 4)"), 90.0);
    assert_eq!(degrees("calc(30deg + 60deg)"), 90.0);
    assert_eq!(degrees("clamp(0deg, 1turn, 90deg)"), 90.0);
    assert_eq!(seconds("calc(250ms * 2)"), 0.5);
    assert_eq!(seconds("min(1s, 500ms)"), 0.5);
    assert_eq!(
        seconds("max(1s, 500ms)"),
        1.0,
        "the two are compared in one unit, whichever each was written in"
    );
}

#[test]
fn a_math_function_of_another_dimension_is_no_angle_and_no_time() {
    for css in ["calc(1s * 2)", "calc(45deg + 1px)", "calc(2 * 3)"] {
        assert_eq!(parse_angle(css), None, "css: {css}");
    }
    for css in ["calc(1turn / 4)", "calc(1s + 1)", "calc(100% * 2)"] {
        assert_eq!(parse_time(css), None, "css: {css}");
    }
}

#[test]
fn a_reading_takes_the_whole_value_and_nothing_more() {
    assert_eq!(degrees(" 45deg "), 45.0, "the space around it is not part of it");
    assert_eq!(parse_angle("45deg 90deg"), None);
    assert_eq!(parse_angle("45deg banana"), None);
    assert_eq!(parse_time("1s 2s"), None);
    assert_eq!(parse_time(""), None);
}

#[test]
fn grad_angles_convert_across_units_and_calc() {
    assert_eq!(degrees("100grad"), 90.0);
    assert_eq!(degrees("200GRAD"), 180.0);
    assert_eq!(degrees("400grad"), 360.0);
    assert_eq!(degrees("calc(100grad * 2)"), 180.0);
}
