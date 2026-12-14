//! Moving between two transforms by the moves they are made of.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

use super::*;

/// Two matrices are the same map: equal, once each is scaled to a `w` of one,
/// to within what a few float multiplies leave behind. Scaling a whole matrix
/// moves no point, and taking one apart scales it that way.
fn assert_near(actual: Transform, expected: Transform, what: &str) {
    let unit = |transform: Transform| {
        let matrix = transform.matrix();
        matrix.map(|entry| entry / matrix[15])
    };
    let (actual, expected) = (unit(actual), unit(expected));
    for (index, (actual_value, expected_value)) in actual.iter().zip(expected).enumerate() {
        assert!(
            (actual_value - expected_value).abs() < 1.0e-4,
            "{what}: entry {index} expected {expected:?}, got {actual:?}"
        );
    }
}

fn between(from: Transform, to: Transform, progress: f32) -> Transform {
    from.interpolate(to, progress).expect("neither end has collapsed")
}

#[test]
fn half_a_turn_in_the_plane_is_half_the_angle_not_half_the_numbers() {
    // Averaging the entries of `rotate(0)` and `rotate(90deg)` would shrink
    // the box by a third as it turned.
    assert_near(
        between(Transform::IDENTITY, Transform::rotation(FRAC_PI_2), 0.5),
        Transform::rotation(FRAC_PI_4),
        "half way to a quarter turn",
    );
    assert_near(
        between(Transform::rotation(3.0), Transform::rotation(-3.0), 0.5),
        Transform::rotation(PI),
        "never the long way round",
    );
}

#[test]
fn a_flat_move_and_grow_moves_and_grows_in_step() {
    let to = Transform::scaling(3.0, 2.0).then(Transform::translation(10.0, 20.0));

    let half = between(Transform::IDENTITY, to, 0.5);

    assert_near(
        half,
        Transform::scaling(2.0, 1.5).then(Transform::translation(5.0, 10.0)),
        "half the growth and half the move",
    );
    assert!(half.affine().is_some(), "two flat ends stay in the plane");
}

#[test]
fn either_end_is_reached_exactly() {
    let flat = Transform::scaling(-2.0, 0.5)
        .then(Transform::rotation(0.8))
        .then(Transform::translation(30.0, -4.0));
    let tilted = Transform::rotation_3d([1.0, 2.0, 0.5], 1.1)
        .then(Transform::scaling_3d(1.5, 0.75, 2.0))
        .then(Transform::translation_3d(5.0, 6.0, 7.0))
        .then(Transform::perspective(500.0));

    for (from, to, what) in [
        (Transform::IDENTITY, flat, "a flat pair"),
        (flat, tilted, "a flat end and a tilted one"),
        (tilted, Transform::IDENTITY, "a tilted end and the identity"),
    ] {
        assert_near(between(from, to, 0.0), from, what);
        assert_near(between(from, to, 1.0), to, what);
    }
}

#[test]
fn half_a_turn_about_a_tilted_axis_follows_the_arc() {
    let axis = [0.0, 1.0, 0.0];

    assert_near(
        between(Transform::IDENTITY, Transform::rotation_3d(axis, FRAC_PI_2), 0.5),
        Transform::rotation_3d(axis, FRAC_PI_4),
        "half way to a quarter turn about y",
    );
    assert_near(
        between(
            Transform::rotation_3d([1.0, 0.0, 0.0], 0.4),
            Transform::rotation_3d([1.0, 0.0, 0.0], 1.2),
            0.25,
        ),
        Transform::rotation_3d([1.0, 0.0, 0.0], 0.6),
        "a quarter of the way between two turns about x",
    );
}

#[test]
fn a_perspective_moves_by_its_matrix() {
    let mut expected = Transform::IDENTITY.matrix();
    expected[11] = -(1.0 / 400.0 + 1.0 / 200.0) / 2.0;

    assert_near(
        between(Transform::perspective(400.0), Transform::perspective(200.0), 0.5),
        Transform::from_matrix(expected),
        "CSS blends a perspective's entries, not its distance",
    );
}

#[test]
fn a_collapsed_tilted_end_has_no_moves_to_blend() {
    assert_eq!(
        Transform::IDENTITY.interpolate(Transform::scaling_3d(1.0, 1.0, 0.0), 0.5),
        None,
        "CSS steps to a matrix that crushes depth rather than blending"
    );
}

#[test]
fn near_half_turn_around_tilted_y_dominant_axis_interpolates_through_halfway_turn() {
    let axis = [1.0, 2.0, 0.0];
    assert_near(
        between(Transform::IDENTITY, Transform::rotation_3d(axis, 3.0), 0.5),
        Transform::rotation_3d(axis, 1.5),
        "half way to a 3-radian turn around a y-dominant tilted axis",
    );
}
