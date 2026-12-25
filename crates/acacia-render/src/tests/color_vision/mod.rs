use super::*;

#[test]
fn the_authored_filter_starts_off_for_a_complete_protanopia() {
    let filter = ColorVisionFilter::default();
    assert_eq!(filter.mode, ColorVisionMode::Off);
    assert_eq!(filter.deficiency, ColorVisionDeficiency::Protanopia);
    assert_eq!(filter.strength, 1.0);
}

#[test]
fn the_runtime_choice_starts_with_every_option_left_to_the_settings() {
    let vision = ColorVision::default();
    assert_eq!(vision.deficiency(), None);
    assert_eq!(vision.mode(), None);
    assert_eq!(vision.strength(), None);
}

#[test]
fn setters_store_the_deficiency_and_the_mode_and_none_gives_them_back() {
    let mut vision = ColorVision::default();
    vision.set_deficiency(Some(ColorVisionDeficiency::Tritanopia));
    vision.set_mode(Some(ColorVisionMode::Correct));
    assert_eq!(vision.deficiency(), Some(ColorVisionDeficiency::Tritanopia));
    assert_eq!(vision.mode(), Some(ColorVisionMode::Correct));
    vision.set_deficiency(None);
    vision.set_mode(None);
    assert_eq!(vision, ColorVision::default());
}

#[test]
fn strength_takes_the_unit_range_ends_included() {
    let mut vision = ColorVision::default();
    for strength in [0.0, 0.25, 1.0] {
        vision.set_strength(Some(strength)).unwrap();
        assert_eq!(vision.strength(), Some(strength));
    }
    vision.set_strength(None).unwrap();
    assert_eq!(vision.strength(), None);
}

#[test]
fn strength_refuses_values_outside_the_unit_range_or_not_finite_and_keeps_its_own() {
    let mut vision = ColorVision::default();
    vision.set_strength(Some(0.5)).unwrap();
    for strength in [
        1.0 + f32::EPSILON,
        1.5,
        -0.5,
        -f32::MIN_POSITIVE,
        f32::INFINITY,
        f32::NEG_INFINITY,
    ] {
        assert_eq!(
            vision.set_strength(Some(strength)),
            Err(ColorVisionError::InvalidStrength { strength })
        );
        assert_eq!(vision.strength(), Some(0.5));
    }
    let Err(ColorVisionError::InvalidStrength { strength }) = vision.set_strength(Some(f32::NAN)) else {
        panic!("a strength that is not a number is refused");
    };
    assert!(strength.is_nan());
    assert_eq!(vision.strength(), Some(0.5));
}

#[test]
fn the_options_set_replace_the_authored_ones_and_the_rest_fall_back() {
    let authored = ColorVisionFilter {
        deficiency: ColorVisionDeficiency::Deuteranopia,
        mode: ColorVisionMode::Simulate,
        strength: 0.75,
    };
    assert_eq!(ColorVision::default().over(authored), authored);

    let mut vision = ColorVision::default();
    vision.set_mode(Some(ColorVisionMode::Correct));
    assert_eq!(
        vision.over(authored),
        ColorVisionFilter {
            mode: ColorVisionMode::Correct,
            ..authored
        }
    );
    vision.set_deficiency(Some(ColorVisionDeficiency::Tritanopia));
    vision.set_strength(Some(0.25)).unwrap();
    assert_eq!(
        vision.over(authored),
        ColorVisionFilter {
            deficiency: ColorVisionDeficiency::Tritanopia,
            mode: ColorVisionMode::Correct,
            strength: 0.25,
        }
    );
}

#[test]
fn the_names_follow_the_counting_order() {
    let deficiencies: Vec<_> = ColorVisionDeficiency::ALL.iter().map(|kind| kind.name()).collect();
    assert_eq!(deficiencies, ["Protanopia", "Deuteranopia", "Tritanopia"]);
    let modes: Vec<_> = ColorVisionMode::ALL.iter().map(|mode| mode.name()).collect();
    assert_eq!(modes, ["Off", "Simulate", "Correct"]);
}
