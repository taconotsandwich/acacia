use super::*;
use alloc::string::ToString;

#[test]
fn rect_min_max_center_and_queries() {
    let r = Rect::new(2.0, 3.0, 4.0, 6.0);
    assert_eq!(r.position(), Vec2::new(2.0, 3.0));
    assert_eq!(r.size(), Vec2::new(4.0, 6.0));
    assert_eq!(r.min(), Vec2::new(2.0, 3.0));
    assert_eq!(r.max(), Vec2::new(6.0, 9.0));
    assert_eq!(r.center(), Vec2::new(4.0, 6.0));

    assert!(r.contains(Vec2::new(2.0, 3.0)));
    assert!(r.contains(Vec2::new(6.0, 9.0)));
    assert!(!r.contains(Vec2::new(6.1, 5.0)));

    let overlap = Rect::new(5.0, 8.0, 2.0, 2.0);
    let disjoint = Rect::new(10.0, 10.0, 1.0, 1.0);
    assert!(r.intersects(overlap));
    assert!(!r.intersects(disjoint));
    assert_eq!(r.to_aabb(), Aabb2D::new(Vec2::new(2.0, 3.0), Vec2::new(6.0, 9.0)));
    assert_eq!(r.to_string(), "Rect(2.00, 3.00, 4.00, 6.00)");
}
