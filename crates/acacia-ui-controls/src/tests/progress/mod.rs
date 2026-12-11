use super::*;

#[test]
fn a_bar_shows_the_fraction_of_its_maximum_it_stands_at() {
    assert_eq!(progress_display(10.0, Some(2.5)), ProgressDisplay::Determinate(0.25));
    assert_eq!(progress_display(1.0, Some(0.5)), ProgressDisplay::Determinate(0.5));
}

#[test]
fn a_value_outside_zero_to_max_clamps_to_the_track() {
    assert_eq!(progress_display(1.0, Some(4.0)), ProgressDisplay::Determinate(1.0));
    assert_eq!(progress_display(1.0, Some(-4.0)), ProgressDisplay::Determinate(0.0));
}

#[test]
fn non_positive_or_non_finite_max_defaults_to_one() {
    assert_eq!(progress_display(0.0, Some(0.5)), ProgressDisplay::Determinate(0.5));
    assert_eq!(progress_display(-5.0, Some(0.25)), ProgressDisplay::Determinate(0.25));
    assert_eq!(
        progress_display(f32::NAN, Some(0.75)),
        ProgressDisplay::Determinate(0.75)
    );
    assert_eq!(
        progress_display(f32::INFINITY, Some(0.75)),
        ProgressDisplay::Determinate(0.75)
    );
}

#[test]
fn missing_or_non_finite_value_is_indeterminate() {
    assert_eq!(progress_display(10.0, None), ProgressDisplay::Indeterminate);
    assert_eq!(progress_display(10.0, Some(f32::NAN)), ProgressDisplay::Indeterminate);
    assert_eq!(
        progress_display(10.0, Some(f32::INFINITY)),
        ProgressDisplay::Indeterminate
    );
}
