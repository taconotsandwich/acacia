use alloc::vec;
use alloc::vec::Vec;

use glam::{Vec2, Vec3};

use crate::{Geometry2D, Geometry3D};

fn square() -> Vec<Vec2> {
    vec![
        Vec2::ZERO,
        Vec2::new(2.0, 0.0),
        Vec2::new(2.0, 2.0),
        Vec2::new(0.0, 2.0),
    ]
}

#[test]
fn closest_point_on_segment_clamps_to_its_ends() {
    let (start, end) = (Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0));
    assert_eq!(
        Geometry2D::closest_point_on_segment(start, end, Vec2::new(1.0, 3.0)),
        Vec2::new(1.0, 0.0)
    );
    assert_eq!(
        Geometry2D::closest_point_on_segment(start, end, Vec2::new(-2.0, 1.0)),
        start
    );
    assert_eq!(
        Geometry2D::closest_point_on_segment(start, end, Vec2::new(9.0, 1.0)),
        end
    );
    assert_eq!(Geometry2D::closest_point_on_segment(end, end, Vec2::ZERO), end);
    let (start, end) = (Vec3::ZERO, Vec3::new(0.0, 0.0, 4.0));
    assert_eq!(
        Geometry3D::closest_point_on_segment(start, end, Vec3::new(1.0, 1.0, 3.0)),
        Vec3::new(0.0, 0.0, 3.0)
    );
    assert_eq!(
        Geometry3D::closest_point_on_segment(start, end, Vec3::new(0.0, 1.0, -3.0)),
        start
    );
    assert_eq!(
        Geometry3D::closest_point_on_segment(start, end, Vec3::new(0.0, 1.0, 7.0)),
        end
    );
    assert_eq!(Geometry3D::closest_point_on_segment(start, start, Vec3::ONE), start);
}

#[test]
fn signed_area_and_winding_follow_the_vertex_order() {
    let counterclockwise = square();
    assert_eq!(Geometry2D::polygon_signed_area(&counterclockwise), 4.0);
    assert!(!Geometry2D::is_polygon_clockwise(&counterclockwise));
    let clockwise: Vec<Vec2> = counterclockwise.iter().rev().copied().collect();
    assert_eq!(Geometry2D::polygon_signed_area(&clockwise), -4.0);
    assert!(Geometry2D::is_polygon_clockwise(&clockwise));
    assert_eq!(Geometry2D::polygon_signed_area(&[]), 0.0);
    assert!(!Geometry2D::is_polygon_clockwise(&[]));
}

#[test]
fn polygon_contains_point_uses_the_even_odd_rule() {
    let square = square();
    assert!(Geometry2D::polygon_contains_point(&square, Vec2::new(1.0, 1.0)));
    assert!(!Geometry2D::polygon_contains_point(&square, Vec2::new(3.0, 1.0)));
    assert!(!Geometry2D::polygon_contains_point(&square, Vec2::new(-1.0, 1.0)));
    assert!(!Geometry2D::polygon_contains_point(&square, Vec2::new(1.0, 3.0)));
    assert!(!Geometry2D::polygon_contains_point(&[], Vec2::ZERO));
    let notched = [
        Vec2::ZERO,
        Vec2::new(4.0, 0.0),
        Vec2::new(4.0, 4.0),
        Vec2::new(2.0, 1.0),
        Vec2::new(0.0, 4.0),
    ];
    assert!(Geometry2D::polygon_contains_point(&notched, Vec2::new(1.0, 1.0)));
    assert!(Geometry2D::polygon_contains_point(&notched, Vec2::new(3.5, 3.0)));
    assert!(!Geometry2D::polygon_contains_point(&notched, Vec2::new(2.0, 3.0)));
    let bow_tie = [
        Vec2::ZERO,
        Vec2::new(2.0, 2.0),
        Vec2::new(2.0, 0.0),
        Vec2::new(0.0, 2.0),
    ];
    assert!(Geometry2D::polygon_contains_point(&bow_tie, Vec2::new(0.2, 0.9)));
    assert!(!Geometry2D::polygon_contains_point(&bow_tie, Vec2::new(1.0, 0.5)));
}

#[test]
fn convex_hull_drops_interior_and_collinear_points() {
    let points = [
        Vec2::new(1.0, 1.0),
        Vec2::new(2.0, 2.0),
        Vec2::new(0.0, 2.0),
        Vec2::new(1.0, 0.0),
        Vec2::ZERO,
        Vec2::new(2.0, 0.0),
        Vec2::new(0.0, 1.0),
        Vec2::new(2.0, 2.0),
    ];
    assert_eq!(
        Geometry2D::convex_hull(&points),
        vec![
            Vec2::ZERO,
            Vec2::new(2.0, 0.0),
            Vec2::new(2.0, 2.0),
            Vec2::new(0.0, 2.0)
        ]
    );
    let hull = Geometry2D::convex_hull(&[Vec2::new(3.0, 1.0), Vec2::new(0.0, 0.0), Vec2::new(1.0, 3.0)]);
    assert_eq!(hull, vec![Vec2::ZERO, Vec2::new(3.0, 1.0), Vec2::new(1.0, 3.0)]);
    assert!(!Geometry2D::is_polygon_clockwise(&hull));
}

#[test]
fn convex_hull_of_few_or_collinear_points() {
    assert!(Geometry2D::convex_hull(&[]).is_empty());
    assert_eq!(Geometry2D::convex_hull(&[Vec2::ONE, Vec2::ONE]), vec![Vec2::ONE]);
    assert_eq!(
        Geometry2D::convex_hull(&[Vec2::X, Vec2::ZERO]),
        vec![Vec2::ZERO, Vec2::X]
    );
    let line = [Vec2::ZERO, Vec2::new(2.0, 2.0), Vec2::ONE];
    assert_eq!(Geometry2D::convex_hull(&line), vec![Vec2::ZERO, Vec2::new(2.0, 2.0)]);
}

#[test]
fn closest_points_between_crossing_and_skew_segments() {
    let (first, second) = Geometry3D::closest_points_between_segments(
        Vec3::new(-1.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, -1.0, 2.0),
        Vec3::new(0.0, 1.0, 2.0),
    );
    assert_eq!(first, Vec3::ZERO);
    assert_eq!(second, Vec3::new(0.0, 0.0, 2.0));
    let (first, second) = Geometry3D::closest_points_between_segments(
        Vec3::ZERO,
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(3.0, -1.0, 1.0),
        Vec3::new(3.0, 1.0, 1.0),
    );
    assert_eq!(first, Vec3::new(1.0, 0.0, 0.0));
    assert_eq!(second, Vec3::new(3.0, 0.0, 1.0));
}

#[test]
fn closest_points_clamp_the_second_segment_at_either_end() {
    let (first, second) = Geometry3D::closest_points_between_segments(
        Vec3::new(-1.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 2.0, 1.0),
        Vec3::new(0.0, 5.0, 1.0),
    );
    assert_eq!(first, Vec3::ZERO);
    assert_eq!(second, Vec3::new(0.0, 2.0, 1.0));
    let (first, second) = Geometry3D::closest_points_between_segments(
        Vec3::new(-1.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.5, -5.0, 1.0),
        Vec3::new(0.5, -2.0, 1.0),
    );
    assert_eq!(first, Vec3::new(0.5, 0.0, 0.0));
    assert_eq!(second, Vec3::new(0.5, -2.0, 1.0));
}

#[test]
fn closest_points_between_parallel_and_degenerate_segments() {
    let (first, second) = Geometry3D::closest_points_between_segments(
        Vec3::ZERO,
        Vec3::new(4.0, 0.0, 0.0),
        Vec3::new(1.0, 2.0, 0.0),
        Vec3::new(3.0, 2.0, 0.0),
    );
    assert_eq!((second - first).length(), 2.0);
    let point = Vec3::new(1.0, 1.0, 1.0);
    let (first, second) =
        Geometry3D::closest_points_between_segments(point, point, Vec3::ZERO, Vec3::new(0.0, 0.0, 4.0));
    assert_eq!((first, second), (point, Vec3::new(0.0, 0.0, 1.0)));
    let (first, second) =
        Geometry3D::closest_points_between_segments(Vec3::ZERO, Vec3::new(0.0, 0.0, 4.0), point, point);
    assert_eq!((first, second), (Vec3::new(0.0, 0.0, 1.0), point));
    assert_eq!(
        Geometry3D::closest_points_between_segments(point, point, Vec3::ZERO, Vec3::ZERO),
        (point, Vec3::ZERO)
    );
}
