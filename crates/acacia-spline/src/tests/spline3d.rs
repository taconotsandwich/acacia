use acacia_core::engine::ToGlam;
use alloc::vec;
use alloc::vec::Vec;
use core::f32::consts::FRAC_PI_2;

use acacia_core::{Quaternion, Vector3};

use crate::{Spline3D, SplineError, SplinePoint3D, SplineTangentMode};

fn assert_near(actual: Vector3, expected: Vector3, tolerance: f32, what: &str) {
    assert!(
        (actual - expected).length() <= tolerance,
        "{what}: {actual} != {expected}"
    );
}

fn point(position: Vector3, roll: f32) -> SplinePoint3D {
    SplinePoint3D {
        position,
        roll,
        ..SplinePoint3D::default()
    }
}

fn spline(points: Vec<SplinePoint3D>, closed: bool) -> Spline3D {
    Spline3D::default()
        .with_points(points)
        .expect("finite points")
        .with_closed(closed)
}

#[test]
fn a_straight_path_is_walked_evenly_by_fraction_and_distance() {
    let path = spline(
        vec![point(Vector3::ZERO, 0.0), point(Vector3::new(0.0, 0.0, 10.0), 0.0)],
        false,
    );
    assert_eq!(path.segment_count(), 1);
    assert!((path.length() - 10.0).abs() < 1e-5);
    assert_near(path.position_at(0.3), Vector3::new(0.0, 0.0, 3.0), 1e-5, "fraction");
    assert_near(
        path.position_at_distance(7.0),
        Vector3::new(0.0, 0.0, 7.0),
        1e-5,
        "distance",
    );
    assert_near(path.tangent_at(0.5), Vector3::UNIT_Z, 1e-6, "tangent");
    assert_near(
        path.tangent_at_distance(2.0),
        Vector3::UNIT_Z,
        1e-6,
        "tangent by distance",
    );
    let rotation = path.rotation_at(0.5);
    assert_near(
        Vector3::UNIT_Z.transform_by_quaternion(rotation),
        Vector3::UNIT_Z,
        1e-6,
        "forward",
    );
    assert_near(
        Vector3::UNIT_Y.transform_by_quaternion(rotation),
        Vector3::UNIT_Y,
        1e-6,
        "up",
    );
    assert_near(
        Vector3::UNIT_X.transform_by_quaternion(path.rotation_at_distance(5.0)),
        Vector3::UNIT_X,
        1e-6,
        "right",
    );
}

#[test]
fn roll_turns_up_about_the_tangent_and_blends_between_points() {
    let path = spline(
        vec![
            point(Vector3::ZERO, 0.0),
            point(Vector3::new(10.0, 0.0, 0.0), FRAC_PI_2),
        ],
        false,
    );
    let start = path.rotation_at(0.0);
    assert_near(
        Vector3::UNIT_Z.transform_by_quaternion(start),
        Vector3::UNIT_X,
        1e-6,
        "forward along +x",
    );
    assert_near(
        Vector3::UNIT_Y.transform_by_quaternion(start),
        Vector3::UNIT_Y,
        1e-6,
        "up stays up",
    );
    let end = path.rotation_at(1.0);
    assert_near(
        Vector3::UNIT_Z.transform_by_quaternion(end),
        Vector3::UNIT_X,
        1e-6,
        "still forward",
    );
    assert_near(
        Vector3::UNIT_Y.transform_by_quaternion(end),
        Vector3::UNIT_Z,
        1e-6,
        "rolled a quarter turn",
    );
    let middle = Vector3::UNIT_Y.transform_by_quaternion(path.rotation_at(0.5));
    assert_near(middle, Vector3::new(0.0, 1.0, 1.0).normalize(), 1e-5, "half rolled");
    let middle_by_distance = Vector3::UNIT_Y.transform_by_quaternion(path.rotation_at_distance(5.0));
    assert_near(middle_by_distance, middle, 1e-5, "by distance");
}

#[test]
fn a_vertical_tangent_takes_world_x_as_its_reference() {
    let lift = spline(
        vec![point(Vector3::ZERO, 0.0), point(Vector3::new(0.0, 5.0, 0.0), 0.0)],
        false,
    );
    let rotation = lift.rotation_at(0.5);
    assert_near(
        Vector3::UNIT_Z.transform_by_quaternion(rotation),
        Vector3::UNIT_Y,
        1e-6,
        "forward up",
    );
    assert_near(
        Vector3::UNIT_Y.transform_by_quaternion(rotation),
        Vector3::UNIT_X,
        1e-6,
        "up toward x",
    );
    let still = spline(vec![point(Vector3::ONE, 0.5), point(Vector3::ONE, 0.5)], false);
    assert_eq!(still.tangent_at(0.5), Vector3::ZERO);
    assert!(
        still
            .rotation_at(0.5)
            .to_glam()
            .abs_diff_eq(Quaternion::create_from_axis_angle(Vector3::UNIT_Z, 0.5).to_glam(), 1e-6)
    );
    let single = spline(vec![point(Vector3::ONE, 0.25)], false);
    assert!(single.rotation_at(0.5).to_glam().abs_diff_eq(
        Quaternion::create_from_axis_angle(Vector3::UNIT_Z, 0.25).to_glam(),
        1e-6
    ));
    assert_eq!(Spline3D::default().rotation_at(0.5), Quaternion::IDENTITY);
    assert_eq!(single.position_at(0.5), Vector3::ONE);
    assert_eq!(Spline3D::default().position_at_distance(1.0), Vector3::ZERO);
}

#[test]
fn closest_point_and_split_work_in_three_dimensions() {
    let auto = SplineTangentMode::Auto;
    let points: Vec<SplinePoint3D> = [
        Vector3::ZERO,
        Vector3::new(4.0, 1.0, 0.0),
        Vector3::new(4.0, 2.0, 4.0),
        Vector3::new(0.0, 3.0, 4.0),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, position)| SplinePoint3D {
        position,
        mode: auto,
        roll: index as f32,
        ..SplinePoint3D::default()
    })
    .collect();
    let ring = spline(points, true);
    assert!(ring.closed());
    assert_eq!(ring.points().len(), 4);
    let query = Vector3::new(6.0, 0.0, 2.0);
    let nearest = ring.closest_point(query).expect("segments");
    assert_near(
        ring.position_at(nearest.fraction),
        nearest.position,
        1e-4,
        "on the curve",
    );
    assert!((nearest.distance - nearest.position.distance(query)).abs() < 1e-5);
    let best = (0..=4_000)
        .map(|index| ring.position_at(index as f32 / 4_000.0).distance(query))
        .fold(f32::INFINITY, f32::min);
    assert!(nearest.distance <= best + 1e-4);

    let split = ring.split(0.375).expect("segments");
    assert_eq!(split.points().len(), 5);
    assert!((split.points()[2].roll - 1.5).abs() < 1e-6, "roll blends");
    assert_eq!(split.points()[1].mode, SplineTangentMode::Continuous);
    assert!((split.length() - ring.length()).abs() < 1e-3);
    for index in 0..=100 {
        let on = ring.position_at(index as f32 / 100.0);
        assert!(split.closest_point(on).expect("segments").distance < 1e-3);
    }
    assert_eq!(Spline3D::default().split(0.5), None);
    assert_eq!(Spline3D::default().closest_point(Vector3::ZERO), None);
}

#[test]
fn rolls_must_be_finite() {
    let mut bad = point(Vector3::ZERO, f32::NAN);
    assert_eq!(
        Spline3D::default().with_points(vec![bad]),
        Err(SplineError::NonFinitePoint)
    );
    bad.roll = 0.0;
    bad.in_tangent.z = f32::INFINITY;
    assert_eq!(
        Spline3D::default().with_points(vec![bad]),
        Err(SplineError::NonFinitePoint)
    );
}

#[test]
fn points_serialize_with_their_roll() {
    let point = SplinePoint3D {
        position: Vector3::new(1.0, 2.0, 3.0),
        mode: SplineTangentMode::Auto,
        roll: 0.5,
        ..SplinePoint3D::default()
    };
    let json = serde_json::to_value(point).unwrap();
    assert_eq!(json["roll"], serde_json::json!(0.5));
    assert_eq!(json["mode"], serde_json::json!("Auto"));
    assert_eq!(serde_json::from_value::<SplinePoint3D>(json).unwrap(), point);
}
