//! The projective half of a transform: depth, perspective, which way a plane
//! faces, and the ray a pointer casts at it.

use std::f32::consts::{FRAC_PI_2, PI};

use super::*;

fn assert_near(actual: [f32; 16], expected: [f32; 16], what: &str) {
    for (index, (actual_value, expected_value)) in actual.iter().zip(expected).enumerate() {
        assert!(
            (actual_value - expected_value).abs() < 1.0e-4,
            "{what}: entry {index} expected {expected:?}, got {actual:?}"
        );
    }
}

fn assert_at(actual: [f32; 2], expected: [f32; 2], what: &str) {
    assert!(
        (actual[0] - expected[0]).abs() < 1.0e-3 && (actual[1] - expected[1]).abs() < 1.0e-3,
        "{what}: expected {expected:?}, got {actual:?}"
    );
}

/// A box tilted about its vertical centre line and seen through a parent's
/// perspective, the shape every 3D card flip is.
fn tilted_card() -> Transform {
    Transform::rotation_3d([0.0, 1.0, 0.0], 0.6)
        .about([50.0, 25.0])
        .then(Transform::perspective(300.0).about([50.0, 25.0]))
}

#[test]
fn the_inverse_of_a_tilted_matrix_undoes_it() {
    let matrix = Transform::rotation_3d([1.0, 1.0, 0.0], 0.7)
        .then(Transform::translation_3d(10.0, 20.0, 30.0))
        .then(Transform::perspective(400.0))
        .matrix();

    let undo = inverse(&matrix).expect("a tilt with perspective has an inverse");

    assert_near(
        product(&matrix, &undo),
        Transform::IDENTITY.matrix(),
        "a matrix times its inverse",
    );
    assert!(
        inverse(&Transform::scaling_3d(1.0, 1.0, 0.0).matrix()).is_none(),
        "a matrix that crushes depth has none"
    );
}

#[test]
fn a_turn_about_the_viewing_axis_is_the_turn_in_the_plane() {
    assert_near(
        Transform::rotation_3d([0.0, 0.0, 3.0], 0.5).matrix(),
        Transform::rotation(0.5).matrix(),
        "rotate3d(0, 0, 1, a) is rotate(a)",
    );
    // `rotateX(90deg)` stands the box on edge: its y axis points straight at
    // the viewer, so a point down the box moves towards the eye, not down.
    let on_edge = Transform::rotation_3d([1.0, 0.0, 0.0], FRAC_PI_2).matrix();
    assert!((on_edge[5]).abs() < 1.0e-6 && (on_edge[6] - 1.0).abs() < 1.0e-6);
    assert_eq!(
        Transform::rotation_3d([0.0, 0.0, 0.0], 1.0),
        Transform::IDENTITY,
        "an axis of no length turns nothing"
    );
}

#[test]
fn a_point_nearer_the_eye_is_drawn_larger() {
    let half_way = Transform::translation_3d(0.0, 0.0, 200.0).then(Transform::perspective(400.0));

    assert_at(
        half_way.apply([10.0, 10.0]),
        [20.0, 20.0],
        "half way to the eye is twice the size",
    );
    assert_eq!(
        Transform::perspective(0.25),
        Transform::perspective(1.0),
        "nearer than a pixel is a pixel"
    );
}

#[test]
fn a_point_behind_the_eye_projects_nowhere() {
    let behind = Transform::translation_3d(0.0, 0.0, 500.0).then(Transform::perspective(400.0));

    assert_eq!(behind.project([1.0, 1.0]), None);
    assert_eq!(
        Transform::translation(3.0, 4.0).project([1.0, 1.0]),
        Some([4.0, 5.0]),
        "a flat matrix always lands"
    );
}

#[test]
fn the_pointer_ray_meets_a_flattened_plane_where_it_is_drawn() {
    let card = tilted_card().flattened();
    let undo = card.inverse().expect("a tilted card has an inverse");

    for point in [[0.0, 0.0], [100.0, 0.0], [30.0, 40.0], [99.0, 49.0]] {
        let drawn = card.project(point).expect("every corner is in front");
        assert_at(
            undo.project(drawn)
                .expect("the ray meets the plane in front"),
            point,
            "the ray through a drawn point meets the plane at that point",
        );
    }
}

#[test]
fn flattening_drops_depth_and_leaves_a_flat_matrix_alone() {
    let flat = Transform::rotation(0.3).then(Transform::translation(4.0, 5.0));
    assert_eq!(flat.flattened(), flat);

    let tilted = Transform::rotation_3d([1.0, 0.0, 0.0], 0.4).then(Transform::perspective(200.0));
    let flattened = tilted.flattened();
    for point in [[0.0, 0.0], [10.0, 20.0], [-7.0, 3.0]] {
        assert_at(
            flattened.apply(point),
            tilted.apply(point),
            "a point with no depth lands where it did",
        );
    }
    let matrix = flattened.matrix();
    assert_eq!(
        [
            matrix[2], matrix[6], matrix[8], matrix[9], matrix[11], matrix[14], matrix[10]
        ],
        [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0],
    );
}

#[test]
fn only_a_plane_turned_away_shows_its_back() {
    let yaw = |radians| Transform::rotation_3d([0.0, 1.0, 0.0], radians);

    assert!(yaw(PI).is_back_facing(), "a half turn about y");
    assert!(yaw(0.7 * PI).is_back_facing(), "past a quarter turn");
    assert!(!yaw(0.3 * PI).is_back_facing(), "short of a quarter turn");
    assert!(
        Transform::scaling_3d(1.0, 1.0, -1.0).is_back_facing(),
        "a mirrored depth points the face away"
    );
    assert!(
        !Transform::scaling(-1.0, 1.0).is_back_facing(),
        "a mirror in the plane still faces the viewer"
    );
    assert!(
        yaw(0.6 * PI)
            .about([50.0, 0.0])
            .then(Transform::perspective(300.0))
            .is_back_facing(),
        "perspective does not turn a plane round"
    );
}

#[test]
fn a_projected_box_is_bounded_by_its_corners() {
    let card = tilted_card();
    let [x, y, width, height] = card.map_rect([0.0, 0.0, 100.0, 50.0]);
    let corners =
        [[0.0, 0.0], [100.0, 0.0], [0.0, 50.0], [100.0, 50.0]].map(|corner| card.apply(corner));

    let min_x = corners
        .iter()
        .map(|corner| corner[0])
        .fold(f32::INFINITY, f32::min);
    let max_y = corners
        .iter()
        .map(|corner| corner[1])
        .fold(f32::NEG_INFINITY, f32::max);
    assert!((x - min_x).abs() < 1.0e-3, "left edge {x} vs {min_x}");
    assert!(
        (y + height - max_y).abs() < 1.0e-3,
        "bottom edge {} vs {max_y}",
        y + height
    );
    assert!(width < 100.0, "a tilted card is narrower than a flat one");
}

#[test]
fn a_box_reaching_behind_the_eye_is_bounded_by_its_front_part() {
    // W falls from one at the left edge to minus one at the right, so the box
    // passes the eye half way across.
    let mut matrix = Transform::IDENTITY.matrix();
    matrix[3] = -0.01;
    let [x, y, width, height] = Transform::from_matrix(matrix).map_rect([0.0, 0.0, 200.0, 10.0]);

    assert_eq!([x, y], [0.0, 0.0]);
    assert!(
        width.is_finite() && height.is_finite() && width > 200.0,
        "the front part is magnified, never infinite: {width} x {height}"
    );

    let mut behind = Transform::IDENTITY.matrix();
    behind[15] = -1.0;
    assert_eq!(
        Transform::from_matrix(behind).map_rect([0.0, 0.0, 10.0, 10.0]),
        [0.0; 4],
        "a box wholly behind the eye covers nothing"
    );
}
