use super::*;

#[test]
fn a_bar_shows_the_fraction_of_its_range_it_stands_at() {
    assert_eq!(
        progress_display(0.0, 10.0, 2.5, false),
        ProgressDisplay::Determinate(0.25)
    );
    assert_eq!(
        progress_display(10.0, 20.0, 15.0, false),
        ProgressDisplay::Determinate(0.5)
    );
}

#[test]
fn a_value_outside_the_range_fills_no_further_than_the_track() {
    assert_eq!(
        progress_display(0.0, 1.0, 4.0, false),
        ProgressDisplay::Determinate(1.0)
    );
    assert_eq!(
        progress_display(0.0, 1.0, -4.0, false),
        ProgressDisplay::Determinate(0.0)
    );
}

#[test]
fn a_range_that_spans_nothing_fills_nothing() {
    assert_eq!(
        progress_display(5.0, 5.0, 5.0, false),
        ProgressDisplay::Determinate(0.0)
    );
    assert_eq!(
        progress_display(5.0, 1.0, 3.0, false),
        ProgressDisplay::Determinate(0.0),
        "a maximum below the minimum collapses the range rather than inverting it"
    );
}

#[test]
fn work_that_cannot_say_how_far_along_it_is_shows_that_instead_of_a_value() {
    assert_eq!(
        progress_display(0.0, 10.0, 9.0, true),
        ProgressDisplay::Indeterminate,
        "a value the author told the bar not to believe is not a fraction"
    );
}
