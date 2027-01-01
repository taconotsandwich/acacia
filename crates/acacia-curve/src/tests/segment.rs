use alloc::vec::Vec;

use acacia_core::Vector2;

use crate::engine::CubicSegment;

fn assert_close(actual: f64, expected: f64, what: &str) {
    assert!((actual - expected).abs() < 1e-9, "{what}: {actual} != {expected}");
}

fn assert_near(actual: Vector2, expected: Vector2, what: &str) {
    assert!((actual - expected).length() < 1e-6, "{what}: {actual} != {expected}");
}

#[test]
fn a_hermite_segment_leaves_and_arrives_at_its_velocities() {
    let segment = CubicSegment::hermite(1.0_f64, 3.0, 4.0, -6.0);
    assert_eq!(segment.points, [1.0, 2.0, 6.0, 4.0]);
    assert_eq!(segment.value(0.0), 1.0);
    assert_eq!(segment.value(1.0), 4.0);
    assert_eq!(segment.derivative(0.0), 3.0);
    assert_eq!(segment.derivative(1.0), -6.0);
    // The Bernstein weights at one half are 1/8, 3/8, 3/8 and 1/8.
    assert_eq!(segment.value(0.5), (1.0 + 6.0 + 18.0 + 4.0) / 8.0);
    assert_eq!(segment.derivative(0.5), 0.75 * (1.0 + 2.0 * 4.0 - 2.0));
}

#[test]
fn a_catmull_rom_segment_runs_between_its_middle_points_at_half_the_neighbour_spread() {
    let (previous, start, end, next) = (
        Vector2::ZERO,
        Vector2::new(1.0, 2.0),
        Vector2::new(4.0, 2.0),
        Vector2::new(7.0, -4.0),
    );
    let segment = CubicSegment::catmull_rom(previous, start, end, next);
    assert_eq!(segment.value(0.0), start);
    assert_eq!(segment.value(1.0), end);
    assert_near(segment.derivative(0.0), Vector2::new(2.0, 1.0), "leaving");
    assert_near(segment.derivative(1.0), Vector2::new(3.0, -3.0), "arriving");
}

#[test]
fn splitting_a_segment_keeps_its_shape_on_both_halves() {
    let segment = CubicSegment::new([0.0_f32, 3.0, -1.0, 2.0]);
    let (before, after) = segment.split(0.25);
    assert_eq!(before.points[0], 0.0);
    assert_eq!(after.points[3], 2.0);
    assert_eq!(before.points[3], after.points[0]);
    assert!((before.points[3] - segment.value(0.25)).abs() < 1e-6);
    for u in [0.0, 0.3, 0.7, 1.0] {
        assert!(
            (before.value(u) - segment.value(0.25 * u)).abs() < 1e-6,
            "before at {u}"
        );
        assert!(
            (after.value(u) - segment.value(0.25 + 0.75 * u)).abs() < 1e-6,
            "after at {u}"
        );
    }
}

#[test]
fn the_parameter_solver_lands_where_a_rising_segment_reaches_the_target() {
    let straight = CubicSegment::new([2.0_f32, 2.0 + 4.0 / 3.0, 2.0 + 8.0 / 3.0, 6.0]);
    assert_eq!(straight.parameter_at(1.0), 0.0);
    assert_eq!(straight.parameter_at(2.0), 0.0);
    assert_eq!(straight.parameter_at(6.0), 1.0);
    assert_eq!(straight.parameter_at(9.0), 1.0);
    assert!((straight.parameter_at(3.0) - 0.25).abs() < 1e-6);

    // The slope vanishes at one half, where Newton steps stall and bisection takes over.
    let pausing = CubicSegment::new([0.0_f32, 1.0, 0.0, 1.0]);
    for target in [0.01, 0.2, 0.45, 0.5, 0.55, 0.9, 0.999] {
        let u = pausing.parameter_at(target);
        assert!((0.0..=1.0).contains(&u), "{target}: {u}");
        assert!((pausing.value(u) - target).abs() < 1e-4, "{target}: {u}");
    }
}

#[test]
fn turning_parameters_are_the_roots_of_the_derivative_inside_the_segment() {
    let rising = CubicSegment::new([0.0, 1.0 / 3.0, 2.0 / 3.0, 1.0]);
    assert_eq!(rising.turning_parameters().count(), 0);

    let hump = CubicSegment::new([0.0, 1.0, 1.0, 0.0]);
    let turns: Vec<f64> = hump.turning_parameters().collect();
    assert_eq!(turns, [0.5]);

    let wave = CubicSegment::new([0.0, 1.0, -1.0, 0.0]);
    let mut turns: Vec<f64> = wave.turning_parameters().collect();
    turns.sort_by(f64::total_cmp);
    assert_eq!(turns.len(), 2, "{turns:?}");
    let offset = libm::sqrt(3.0) / 6.0;
    assert_close(turns[0], 0.5 - offset, "first turn");
    assert_close(turns[1], 0.5 + offset, "second turn");
    for u in turns {
        assert_close(wave.derivative(u), 0.0, "slope at a turn");
    }

    let flat = CubicSegment::new([2.0, 2.0, 2.0, 2.0]);
    assert_eq!(flat.turning_parameters().count(), 0);
}

#[test]
fn higher_derivatives_bend_and_jerk_the_segment() {
    // 1 + 3u - 3u^2 + 2u^3 in Bernstein form: points 1, 2, 2, 3.
    let segment = CubicSegment::new([1.0_f64, 2.0, 2.0, 3.0]);
    assert_eq!(segment.value(0.5), 1.0 + 1.5 - 0.75 + 0.25);
    assert_eq!(segment.derivative(0.5), 3.0 - 3.0 + 1.5);
    assert_eq!(segment.second_derivative(0.0), -6.0);
    assert_eq!(segment.second_derivative(0.5), 0.0);
    assert_eq!(segment.second_derivative(1.0), 6.0);
    assert_eq!(segment.third_derivative(), 12.0);
}
