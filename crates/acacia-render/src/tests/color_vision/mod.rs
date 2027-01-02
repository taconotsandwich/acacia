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

const TOLERANCE: f32 = 1e-5;

fn vision(deficiency: ColorVisionDeficiency, mode: ColorVisionMode, strength: f32) -> ColorVisionFilter {
    ColorVisionFilter {
        deficiency,
        mode,
        strength,
    }
}

fn matrix_of(deficiency: ColorVisionDeficiency, mode: ColorVisionMode, strength: f32) -> Matrix {
    vision(deficiency, mode, strength).matrix().expect("the filter draws")
}

fn assert_matrix_eq(actual: &Matrix, expected: &Matrix) {
    for (row, (actual_row, expected_row)) in actual.iter().zip(expected).enumerate() {
        for (column, (actual, expected)) in actual_row.iter().zip(expected_row).enumerate() {
            assert!(
                (actual - expected).abs() < TOLERANCE,
                "entry ({row}, {column}) is {actual}, expected {expected}: {actual_row:?}"
            );
        }
    }
}

fn apply(matrix: &Matrix, color: [f32; 3]) -> [f32; 3] {
    let mut out = [0.0; 3];
    for (row, value) in out.iter_mut().enumerate() {
        *value = (0..3).map(|k| matrix[row][k] * color[k]).sum();
    }
    out
}

fn length(color: [f32; 3]) -> f32 {
    color.iter().map(|channel| channel * channel).sum::<f32>().sqrt()
}

#[test]
fn the_filter_draws_nothing_when_off_or_at_no_strength() {
    for &deficiency in ColorVisionDeficiency::ALL {
        for strength in [0.0, 0.5, 1.0] {
            assert_eq!(vision(deficiency, ColorVisionMode::Off, strength).matrix(), None);
        }
        for mode in [ColorVisionMode::Simulate, ColorVisionMode::Correct] {
            assert_eq!(vision(deficiency, mode, 0.0).matrix(), None);
            assert!(vision(deficiency, mode, 0.01).matrix().is_some());
        }
    }
}

#[test]
fn full_strength_simulation_is_the_machado_dichromat_matrix() {
    let cases = [
        (
            ColorVisionDeficiency::Protanopia,
            [
                [0.152286, 1.052583, -0.204868],
                [0.114503, 0.786281, 0.099216],
                [-0.003882, -0.048116, 1.051998],
            ],
        ),
        (
            ColorVisionDeficiency::Deuteranopia,
            [
                [0.367322, 0.860646, -0.227968],
                [0.280085, 0.672501, 0.047413],
                [-0.011820, 0.042940, 0.968881],
            ],
        ),
        (
            ColorVisionDeficiency::Tritanopia,
            [
                [1.255528, -0.076749, -0.178779],
                [-0.078411, 0.930809, 0.147602],
                [0.004733, 0.691367, 0.303900],
            ],
        ),
    ];
    for (deficiency, expected) in cases {
        assert_matrix_eq(&matrix_of(deficiency, ColorVisionMode::Simulate, 1.0), &expected);
    }
}

#[test]
fn a_strength_on_a_tabulated_severity_is_that_severity() {
    assert_matrix_eq(
        &matrix_of(ColorVisionDeficiency::Deuteranopia, ColorVisionMode::Simulate, 0.3),
        &[
            [0.675425, 0.433850, -0.109275],
            [0.125303, 0.847755, 0.026942],
            [-0.007950, 0.018572, 0.989378],
        ],
    );
    assert_matrix_eq(
        &matrix_of(ColorVisionDeficiency::Tritanopia, ColorVisionMode::Simulate, 0.1),
        &[
            [0.926670, 0.092514, -0.019184],
            [0.021191, 0.964503, 0.014306],
            [0.008437, 0.054813, 0.936750],
        ],
    );
}

#[test]
fn a_strength_between_severities_blends_the_two_beside_it() {
    assert_matrix_eq(
        &matrix_of(ColorVisionDeficiency::Protanopia, ColorVisionMode::Simulate, 0.55),
        &[
            [0.421757, 0.7242915, -0.1460485],
            [0.0966555, 0.8380575, 0.0652875],
            [-0.0074680, -0.0194985, 1.0269665],
        ],
    );
    let near_zero = matrix_of(ColorVisionDeficiency::Protanopia, ColorVisionMode::Simulate, 0.05);
    assert_matrix_eq(
        &near_zero,
        &[
            [0.9280835, 0.091019, -0.0191025],
            [0.014671, 0.9775575, 0.007772],
            [-0.00144, -0.0007815, 1.0022215],
        ],
    );
}

#[test]
fn both_modes_keep_grays_gray_at_every_strength() {
    for &deficiency in ColorVisionDeficiency::ALL {
        for mode in [ColorVisionMode::Simulate, ColorVisionMode::Correct] {
            for step in 1..=20 {
                let strength = step as f32 / 20.0;
                let matrix = matrix_of(deficiency, mode, strength);
                for gray in [0.25, 1.0] {
                    for channel in apply(&matrix, [gray; 3]) {
                        assert!(
                            (channel - gray).abs() < TOLERANCE,
                            "{deficiency:?} {mode:?} at {strength} turns gray {gray} into {channel}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn correction_adds_the_lost_error_back_through_the_fidaner_shift() {
    assert_matrix_eq(
        &matrix_of(ColorVisionDeficiency::Protanopia, ColorVisionMode::Correct, 1.0),
        &[
            [1.0, 0.0, 0.0],
            [0.478897, 0.476911, 0.044192],
            [0.597282, -0.688692, 1.09141],
        ],
    );
    assert_matrix_eq(
        &matrix_of(ColorVisionDeficiency::Deuteranopia, ColorVisionMode::Correct, 1.0),
        &[
            [1.0, 0.0, 0.0],
            [0.162790, 0.725047, 0.112165],
            [0.454695, -0.645392, 1.190697],
        ],
    );
    assert_matrix_eq(
        &matrix_of(ColorVisionDeficiency::Tritanopia, ColorVisionMode::Correct, 1.0),
        &[
            [0.741159, -0.407208, 0.666049],
            [0.075098, 0.585234, 0.339668],
            [0.0, 0.0, 1.0],
        ],
    );
}

#[test]
fn correction_shows_the_difference_the_deficiency_hides() {
    for &deficiency in ColorVisionDeficiency::ALL {
        let simulation = matrix_of(deficiency, ColorVisionMode::Simulate, 1.0);
        let correction = matrix_of(deficiency, ColorVisionMode::Correct, 1.0);
        let [a, b] = [simulation[0], simulation[1]];
        let hidden = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        let hidden = hidden.map(|channel| channel / length(hidden));
        let seen_before = length(apply(&simulation, hidden));
        let seen_after = length(apply(&simulation, apply(&correction, hidden)));
        assert!(
            seen_after > 0.5 && seen_after > 3.0 * seen_before,
            "{deficiency:?}: the hidden difference shows {seen_before} before and {seen_after} after"
        );
    }
}

#[test]
fn the_error_code_is_the_place_of_the_csharp_enum() {
    let error = ColorVisionError::InvalidStrength { strength: 2.0 };
    assert_eq!(crate::engine::color_vision_error_code(error), 0);
}
