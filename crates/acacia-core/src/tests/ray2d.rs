use glam::Vec2;

use crate::{Circle, Ray2D, Rect};

#[test]
fn new_get_point_and_closest_point() {
    let ray = Ray2D::new(Vec2::new(1.0, 2.0), Vec2::new(0.0, -2.0));
    assert_eq!(ray.origin, Vec2::new(1.0, 2.0));
    assert_eq!(ray.direction, Vec2::new(0.0, -2.0));
    assert_eq!(ray.get_point(1.5), Vec2::new(1.0, -1.0));
    assert_eq!(ray.closest_point(Vec2::new(4.0, -3.0)), Vec2::new(1.0, -3.0));
    assert_eq!(ray.closest_point(Vec2::new(4.0, 5.0)), ray.origin);
    assert_eq!(Ray2D::new(Vec2::ONE, Vec2::ZERO).closest_point(Vec2::ZERO), Vec2::ONE);
}

#[test]
fn intersect_rect_enters_on_the_later_axis() {
    let rect = Rect::new(-1.0, -1.0, 2.0, 2.0);
    assert_eq!(
        Ray2D::new(Vec2::new(-5.0, 0.0), Vec2::new(2.0, 0.0)).intersect_rect(&rect),
        Some(2.0)
    );
    assert_eq!(
        Ray2D::new(Vec2::new(-3.0, -1.75), Vec2::new(1.0, 0.25)).intersect_rect(&rect),
        Some(3.0)
    );
    assert_eq!(Ray2D::new(Vec2::new(-5.0, 0.0), Vec2::Y).intersect_rect(&rect), None);
    assert_eq!(Ray2D::new(Vec2::new(-5.0, 2.0), Vec2::X).intersect_rect(&rect), None);
    assert_eq!(Ray2D::new(Vec2::new(5.0, 0.0), Vec2::X).intersect_rect(&rect), None);
    assert_eq!(
        Ray2D::new(Vec2::new(-3.0, 0.0), Vec2::new(1.0, 1.0)).intersect_rect(&rect),
        None
    );
    assert_eq!(Ray2D::new(Vec2::ZERO, Vec2::X).intersect_rect(&rect), Some(0.0));
}

#[test]
fn intersect_circle_enters_at_the_near_edge() {
    let circle = Circle::new(Vec2::new(10.0, 0.0), 2.0);
    assert_eq!(Ray2D::new(Vec2::ZERO, Vec2::X).intersect_circle(&circle), Some(8.0));
    assert_eq!(
        Ray2D::new(Vec2::ZERO, Vec2::new(4.0, 0.0)).intersect_circle(&circle),
        Some(2.0)
    );
    assert_eq!(
        Ray2D::new(Vec2::new(9.0, 0.0), Vec2::Y).intersect_circle(&circle),
        Some(0.0)
    );
    assert_eq!(Ray2D::new(Vec2::ZERO, -Vec2::X).intersect_circle(&circle), None);
    assert_eq!(Ray2D::new(Vec2::new(0.0, 3.0), Vec2::X).intersect_circle(&circle), None);
    assert_eq!(
        Ray2D::new(Vec2::new(0.0, 2.0), Vec2::X).intersect_circle(&circle),
        Some(10.0)
    );
}

#[test]
fn intersect_segment_hits_within_both_spans() {
    let ray = Ray2D::new(Vec2::ZERO, Vec2::new(2.0, 0.0));
    let (start, end) = (Vec2::new(4.0, -1.0), Vec2::new(4.0, 3.0));
    assert_eq!(ray.intersect_segment(start, end), Some(2.0));
    assert_eq!(ray.intersect_segment(end, start), Some(2.0));
    assert_eq!(ray.intersect_segment(Vec2::new(4.0, 1.0), Vec2::new(4.0, 3.0)), None);
    assert_eq!(ray.intersect_segment(Vec2::new(4.0, -3.0), Vec2::new(4.0, -1.0)), None);
    assert_eq!(ray.intersect_segment(Vec2::new(-4.0, -1.0), Vec2::new(-4.0, 3.0)), None);
    assert_eq!(ray.intersect_segment(Vec2::new(1.0, 0.0), Vec2::new(3.0, 0.0)), None);
    assert_eq!(
        ray.intersect_segment(Vec2::new(4.0, 0.0), Vec2::new(4.0, 3.0)),
        Some(2.0)
    );
}
