use alloc::vec;
use alloc::vec::Vec;

use crate::{Geometry2D, Geometry3D, Vector2, Vector3};

fn square() -> Vec<Vector2> {
    vec![
        Vector2::ZERO,
        Vector2::new(2.0, 0.0),
        Vector2::new(2.0, 2.0),
        Vector2::new(0.0, 2.0),
    ]
}

#[test]
fn closest_point_on_segment_clamps_to_its_ends() {
    let (start, end) = (Vector2::new(0.0, 0.0), Vector2::new(4.0, 0.0));
    assert_eq!(
        Geometry2D::closest_point_on_segment(start, end, Vector2::new(1.0, 3.0)),
        Vector2::new(1.0, 0.0)
    );
    assert_eq!(
        Geometry2D::closest_point_on_segment(start, end, Vector2::new(-2.0, 1.0)),
        start
    );
    assert_eq!(
        Geometry2D::closest_point_on_segment(start, end, Vector2::new(9.0, 1.0)),
        end
    );
    assert_eq!(Geometry2D::closest_point_on_segment(end, end, Vector2::ZERO), end);
    let (start, end) = (Vector3::ZERO, Vector3::new(0.0, 0.0, 4.0));
    assert_eq!(
        Geometry3D::closest_point_on_segment(start, end, Vector3::new(1.0, 1.0, 3.0)),
        Vector3::new(0.0, 0.0, 3.0)
    );
    assert_eq!(
        Geometry3D::closest_point_on_segment(start, end, Vector3::new(0.0, 1.0, -3.0)),
        start
    );
    assert_eq!(
        Geometry3D::closest_point_on_segment(start, end, Vector3::new(0.0, 1.0, 7.0)),
        end
    );
    assert_eq!(Geometry3D::closest_point_on_segment(start, start, Vector3::ONE), start);
}

#[test]
fn signed_area_and_winding_follow_the_vertex_order() {
    let counterclockwise = square();
    assert_eq!(Geometry2D::polygon_signed_area(&counterclockwise), 4.0);
    assert!(!Geometry2D::is_polygon_clockwise(&counterclockwise));
    let clockwise: Vec<Vector2> = counterclockwise.iter().rev().copied().collect();
    assert_eq!(Geometry2D::polygon_signed_area(&clockwise), -4.0);
    assert!(Geometry2D::is_polygon_clockwise(&clockwise));
    assert_eq!(Geometry2D::polygon_signed_area(&[]), 0.0);
    assert!(!Geometry2D::is_polygon_clockwise(&[]));
}

#[test]
fn polygon_contains_point_uses_the_even_odd_rule() {
    let square = square();
    assert!(Geometry2D::polygon_contains_point(&square, Vector2::new(1.0, 1.0)));
    assert!(!Geometry2D::polygon_contains_point(&square, Vector2::new(3.0, 1.0)));
    assert!(!Geometry2D::polygon_contains_point(&square, Vector2::new(-1.0, 1.0)));
    assert!(!Geometry2D::polygon_contains_point(&square, Vector2::new(1.0, 3.0)));
    assert!(!Geometry2D::polygon_contains_point(&[], Vector2::ZERO));
    let notched = [
        Vector2::ZERO,
        Vector2::new(4.0, 0.0),
        Vector2::new(4.0, 4.0),
        Vector2::new(2.0, 1.0),
        Vector2::new(0.0, 4.0),
    ];
    assert!(Geometry2D::polygon_contains_point(&notched, Vector2::new(1.0, 1.0)));
    assert!(Geometry2D::polygon_contains_point(&notched, Vector2::new(3.5, 3.0)));
    assert!(!Geometry2D::polygon_contains_point(&notched, Vector2::new(2.0, 3.0)));
    let bow_tie = [
        Vector2::ZERO,
        Vector2::new(2.0, 2.0),
        Vector2::new(2.0, 0.0),
        Vector2::new(0.0, 2.0),
    ];
    assert!(Geometry2D::polygon_contains_point(&bow_tie, Vector2::new(0.2, 0.9)));
    assert!(!Geometry2D::polygon_contains_point(&bow_tie, Vector2::new(1.0, 0.5)));
}

#[test]
fn convex_hull_drops_interior_and_collinear_points() {
    let points = [
        Vector2::new(1.0, 1.0),
        Vector2::new(2.0, 2.0),
        Vector2::new(0.0, 2.0),
        Vector2::new(1.0, 0.0),
        Vector2::ZERO,
        Vector2::new(2.0, 0.0),
        Vector2::new(0.0, 1.0),
        Vector2::new(2.0, 2.0),
    ];
    assert_eq!(
        Geometry2D::convex_hull(&points),
        vec![
            Vector2::ZERO,
            Vector2::new(2.0, 0.0),
            Vector2::new(2.0, 2.0),
            Vector2::new(0.0, 2.0)
        ]
    );
    let hull = Geometry2D::convex_hull(&[Vector2::new(3.0, 1.0), Vector2::new(0.0, 0.0), Vector2::new(1.0, 3.0)]);
    assert_eq!(
        hull,
        vec![Vector2::ZERO, Vector2::new(3.0, 1.0), Vector2::new(1.0, 3.0)]
    );
    assert!(!Geometry2D::is_polygon_clockwise(&hull));
}

#[test]
fn convex_hull_of_few_or_collinear_points() {
    assert!(Geometry2D::convex_hull(&[]).is_empty());
    assert_eq!(
        Geometry2D::convex_hull(&[Vector2::ONE, Vector2::ONE]),
        vec![Vector2::ONE]
    );
    assert_eq!(
        Geometry2D::convex_hull(&[Vector2::UNIT_X, Vector2::ZERO]),
        vec![Vector2::ZERO, Vector2::UNIT_X]
    );
    let line = [Vector2::ZERO, Vector2::new(2.0, 2.0), Vector2::ONE];
    assert_eq!(
        Geometry2D::convex_hull(&line),
        vec![Vector2::ZERO, Vector2::new(2.0, 2.0)]
    );
}

#[test]
fn closest_points_between_crossing_and_skew_segments() {
    let (first, second) = Geometry3D::closest_points_between_segments(
        Vector3::new(-1.0, 0.0, 0.0),
        Vector3::new(1.0, 0.0, 0.0),
        Vector3::new(0.0, -1.0, 2.0),
        Vector3::new(0.0, 1.0, 2.0),
    );
    assert_eq!(first, Vector3::ZERO);
    assert_eq!(second, Vector3::new(0.0, 0.0, 2.0));
    let (first, second) = Geometry3D::closest_points_between_segments(
        Vector3::ZERO,
        Vector3::new(1.0, 0.0, 0.0),
        Vector3::new(3.0, -1.0, 1.0),
        Vector3::new(3.0, 1.0, 1.0),
    );
    assert_eq!(first, Vector3::new(1.0, 0.0, 0.0));
    assert_eq!(second, Vector3::new(3.0, 0.0, 1.0));
}

#[test]
fn closest_points_clamp_the_second_segment_at_either_end() {
    let (first, second) = Geometry3D::closest_points_between_segments(
        Vector3::new(-1.0, 0.0, 0.0),
        Vector3::new(1.0, 0.0, 0.0),
        Vector3::new(0.0, 2.0, 1.0),
        Vector3::new(0.0, 5.0, 1.0),
    );
    assert_eq!(first, Vector3::ZERO);
    assert_eq!(second, Vector3::new(0.0, 2.0, 1.0));
    let (first, second) = Geometry3D::closest_points_between_segments(
        Vector3::new(-1.0, 0.0, 0.0),
        Vector3::new(1.0, 0.0, 0.0),
        Vector3::new(0.5, -5.0, 1.0),
        Vector3::new(0.5, -2.0, 1.0),
    );
    assert_eq!(first, Vector3::new(0.5, 0.0, 0.0));
    assert_eq!(second, Vector3::new(0.5, -2.0, 1.0));
}

#[test]
fn closest_points_between_parallel_and_degenerate_segments() {
    let (first, second) = Geometry3D::closest_points_between_segments(
        Vector3::ZERO,
        Vector3::new(4.0, 0.0, 0.0),
        Vector3::new(1.0, 2.0, 0.0),
        Vector3::new(3.0, 2.0, 0.0),
    );
    assert_eq!((second - first).length(), 2.0);
    let point = Vector3::new(1.0, 1.0, 1.0);
    let (first, second) =
        Geometry3D::closest_points_between_segments(point, point, Vector3::ZERO, Vector3::new(0.0, 0.0, 4.0));
    assert_eq!((first, second), (point, Vector3::new(0.0, 0.0, 1.0)));
    let (first, second) =
        Geometry3D::closest_points_between_segments(Vector3::ZERO, Vector3::new(0.0, 0.0, 4.0), point, point);
    assert_eq!((first, second), (Vector3::new(0.0, 0.0, 1.0), point));
    assert_eq!(
        Geometry3D::closest_points_between_segments(point, point, Vector3::ZERO, Vector3::ZERO),
        (point, Vector3::ZERO)
    );
}
