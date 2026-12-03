use super::*;
#[test]
fn a_gradient_is_at_least_two_stops() {
    assert!(NormalizedGradient::normalize(linear(), &[]).is_none());
    assert!(NormalizedGradient::normalize(linear(), &[unplaced(RED)]).is_none());
    assert!(NormalizedGradient::normalize(linear(), &[unplaced(RED), unplaced(BLUE)]).is_some());
}

#[test]
fn unplaced_ends_sit_at_the_ends_of_the_line() {
    let gradient = normalize(&[unplaced(RED), unplaced(BLUE)]);

    assert_positions(&gradient, &[0.0, 1.0]);
    assert_eq!(gradient.stops()[0].color, RED);
    assert_eq!(gradient.stops()[1].color, BLUE);
}

#[test]
fn unplaced_stops_spread_evenly_between_the_placed_ones() {
    let even = normalize(&[unplaced(RED), unplaced(BLUE), unplaced(RED), unplaced(BLUE)]);
    assert_positions(&even, &[0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0]);

    let bounded = normalize(&[stop(RED, 0.2), unplaced(BLUE), unplaced(RED), stop(BLUE, 0.8)]);
    assert_positions(&bounded, &[0.0, 0.2, 0.4, 0.6, 0.8, 1.0]);

    let late = normalize(&[
        stop(RED, 0.0),
        stop(BLUE, 0.2),
        unplaced(RED),
        unplaced(BLUE),
        unplaced(RED),
        stop(BLUE, 1.0),
    ]);
    assert_positions(&late, &[0.0, 0.2, 0.4, 0.6, 0.8, 1.0]);
}

#[test]
fn a_stop_placed_before_its_predecessor_takes_that_position() {
    let gradient = normalize(&[stop(RED, 0.6), stop(BLUE, 0.3)]);

    assert_positions(&gradient, &[0.0, 0.6, 0.6, 1.0]);
    assert_eq!(gradient.stops()[1].color, RED);
    assert_eq!(gradient.stops()[2].color, BLUE);
}

#[test]
fn positions_outside_the_line_are_pulled_onto_it() {
    let gradient = normalize(&[stop(RED, -0.5), stop(BLUE, 1.5)]);

    assert_positions(&gradient, &[0.0, 1.0]);
}

#[test]
fn the_end_colours_reach_the_ends_of_the_line() {
    let gradient = normalize(&[stop(RED, 0.3), stop(BLUE, 0.6)]);

    assert_positions(&gradient, &[0.0, 0.3, 0.6, 1.0]);
    assert_eq!(gradient.stops()[0].color, RED);
    assert_eq!(gradient.stops()[3].color, BLUE);
}

#[test]
fn only_the_colours_arriving_and_leaving_a_position_survive() {
    let gradient = normalize(&[stop(RED, 0.5), stop(WHITE, 0.5), stop(BLUE, 0.5)]);

    assert_positions(&gradient, &[0.0, 0.5, 0.5, 1.0]);
    assert_eq!(gradient.stops()[1].color, RED);
    assert_eq!(gradient.stops()[2].color, BLUE);
}

#[test]
fn a_stop_repeated_exactly_says_nothing() {
    let gradient = normalize(&[stop(RED, 0.0), stop(RED, 0.0), stop(BLUE, 1.0)]);

    assert_positions(&gradient, &[0.0, 1.0]);
    assert_eq!(gradient.stops()[0].color, RED);
}

#[test]
fn colour_channels_are_pulled_into_range() {
    let gradient = normalize(&[stop([-1.0, 2.0, f32::NAN, 0.5], 0.0), stop(BLUE, 1.0)]);

    assert_eq!(gradient.stops()[0].color, [0.0, 1.0, 0.0, 0.5]);
}

#[test]
fn geometry_is_carried_through_untouched() {
    let gradient =
        NormalizedGradient::normalize(radial(), &[unplaced(RED), unplaced(BLUE)]).expect("two stops normalize");

    assert_eq!(gradient.geometry(), radial());
}
