use super::*;

#[test]
fn from_center_size_and_half_extents_round_trips() {
    let r = Aabb2D::from_center_size(Vec2::new(10.0, 20.0), Vec2::new(4.0, 6.0));
    assert_eq!(r.min, Vec2::new(8.0, 17.0));
    assert_eq!(r.max, Vec2::new(12.0, 23.0));
    assert_eq!(r.center(), Vec2::new(10.0, 20.0));
    assert_eq!(r.size(), Vec2::new(4.0, 6.0));
    assert_eq!(r.half_extents(), Vec2::new(2.0, 3.0));
    assert_eq!(r.width(), 4.0);
    assert_eq!(r.height(), 6.0);
    assert_eq!(r.area(), 24.0);
}

#[test]
fn contains_and_intersects_semantics() {
    let r = Aabb2D::from_min_max(Vec2::ZERO, Vec2::new(10.0, 10.0));
    assert!(r.contains_point(Vec2::new(5.0, 5.0)));
    assert!(r.contains_point(Vec2::new(10.0, 5.0)));
    assert!(r.contains_half_open(Vec2::new(5.0, 5.0)));
    assert!(!r.contains_half_open(Vec2::new(10.0, 5.0)));
    assert!(!r.contains_point(Vec2::new(-1.0, 5.0)));

    let touching = Aabb2D::from_min_max(Vec2::new(10.0, 0.0), Vec2::new(15.0, 10.0));
    assert!(r.intersects(&touching));
    assert!(!r.intersects_open(&touching));

    let overlapping = Aabb2D::from_min_max(Vec2::new(5.0, 5.0), Vec2::new(15.0, 15.0));
    assert!(r.intersects(&overlapping));
    assert!(r.intersects_open(&overlapping));

    let far = Aabb2D::from_min_max(Vec2::new(20.0, 20.0), Vec2::new(30.0, 30.0));
    assert!(!r.intersects(&far));
    assert!(!r.intersects_open(&far));
}

#[test]
fn circle_union_and_rect_conversions() {
    let r = Aabb2D::from_min_max(Vec2::ZERO, Vec2::ONE);
    assert!(r.intersects_circle(Vec2::new(1.5, 0.5), 0.5));
    assert!(!r.intersects_circle(Vec2::new(1.5, 0.5), 0.49));

    let merged = r.merged_with_point(Vec2::new(-2.0, 3.0));
    assert_eq!(merged, Aabb2D::from_min_max(Vec2::new(-2.0, 0.0), Vec2::new(1.0, 3.0)));
    assert_eq!(r.to_rect(), Rect::new(0.0, 0.0, 1.0, 1.0));
    assert_eq!(
        Aabb2D::from_rect(Rect::new(1.0, 2.0, 3.0, 4.0)),
        Aabb2D::from_min_max(Vec2::new(1.0, 2.0), Vec2::new(4.0, 6.0))
    );
}
