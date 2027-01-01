use crate::{Circle, Ray2D, Rect, Vector2};

#[test]
fn new_get_point_and_closest_point() {
    let ray = Ray2D::new(Vector2::new(1.0, 2.0), Vector2::new(0.0, -2.0));
    assert_eq!(ray.origin(), Vector2::new(1.0, 2.0));
    assert_eq!(ray.direction(), Vector2::new(0.0, -1.0));
    assert_eq!(ray.get_point(1.5), Vector2::new(1.0, 0.5));
    assert_eq!(ray.closest_point(Vector2::new(4.0, -3.0)), Vector2::new(1.0, -3.0));
    assert_eq!(ray.closest_point(Vector2::new(4.0, 5.0)), ray.origin());
}

#[test]
fn intersect_rect_enters_on_the_later_axis() {
    let rect = Rect::new(-1.0, -1.0, 2.0, 2.0);
    assert_eq!(
        Ray2D::new(Vector2::new(-5.0, 0.0), Vector2::new(2.0, 0.0)).intersect_rect(&rect),
        Some(4.0)
    );
    let late = Ray2D::new(Vector2::new(-3.0, -1.75), Vector2::new(1.0, 0.25));
    let entry = late.intersect_rect(&rect).expect("the ray meets the lower edge");
    assert!(
        late.get_point(entry).distance(Vector2::new(0.0, -1.0)) < 1e-6,
        "{entry}"
    );
    assert_eq!(
        Ray2D::new(Vector2::new(-5.0, 0.0), Vector2::UNIT_Y).intersect_rect(&rect),
        None
    );
    assert_eq!(
        Ray2D::new(Vector2::new(-5.0, 2.0), Vector2::UNIT_X).intersect_rect(&rect),
        None
    );
    assert_eq!(
        Ray2D::new(Vector2::new(5.0, 0.0), Vector2::UNIT_X).intersect_rect(&rect),
        None
    );
    assert_eq!(
        Ray2D::new(Vector2::new(-3.0, 0.0), Vector2::new(1.0, 1.0)).intersect_rect(&rect),
        None
    );
    assert_eq!(
        Ray2D::new(Vector2::ZERO, Vector2::UNIT_X).intersect_rect(&rect),
        Some(0.0)
    );
}

#[test]
fn intersect_circle_enters_at_the_near_edge() {
    let circle = Circle::new(Vector2::new(10.0, 0.0), 2.0);
    assert_eq!(
        Ray2D::new(Vector2::ZERO, Vector2::UNIT_X).intersect_circle(&circle),
        Some(8.0)
    );
    assert_eq!(
        Ray2D::new(Vector2::ZERO, Vector2::new(4.0, 0.0)).intersect_circle(&circle),
        Some(8.0)
    );
    assert_eq!(
        Ray2D::new(Vector2::new(9.0, 0.0), Vector2::UNIT_Y).intersect_circle(&circle),
        Some(0.0)
    );
    assert_eq!(
        Ray2D::new(Vector2::ZERO, -Vector2::UNIT_X).intersect_circle(&circle),
        None
    );
    assert_eq!(
        Ray2D::new(Vector2::new(0.0, 3.0), Vector2::UNIT_X).intersect_circle(&circle),
        None
    );
    assert_eq!(
        Ray2D::new(Vector2::new(0.0, 2.0), Vector2::UNIT_X).intersect_circle(&circle),
        Some(10.0)
    );
}

#[test]
fn intersect_segment_hits_within_both_spans() {
    let ray = Ray2D::new(Vector2::ZERO, Vector2::new(2.0, 0.0));
    let (start, end) = (Vector2::new(4.0, -1.0), Vector2::new(4.0, 3.0));
    assert_eq!(ray.intersect_segment(start, end), Some(4.0));
    assert_eq!(ray.intersect_segment(end, start), Some(4.0));
    assert_eq!(
        ray.intersect_segment(Vector2::new(4.0, 1.0), Vector2::new(4.0, 3.0)),
        None
    );
    assert_eq!(
        ray.intersect_segment(Vector2::new(4.0, -3.0), Vector2::new(4.0, -1.0)),
        None
    );
    assert_eq!(
        ray.intersect_segment(Vector2::new(-4.0, -1.0), Vector2::new(-4.0, 3.0)),
        None
    );
    assert_eq!(
        ray.intersect_segment(Vector2::new(1.0, 0.0), Vector2::new(3.0, 0.0)),
        None
    );
    assert_eq!(
        ray.intersect_segment(Vector2::new(4.0, 0.0), Vector2::new(4.0, 3.0)),
        Some(4.0)
    );
}
