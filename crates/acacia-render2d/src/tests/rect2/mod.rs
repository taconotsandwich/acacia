use super::*;

#[test]
fn from_center_size_round_trips() {
    let r = Rect2::from_center_size(Vec2::new(10.0, 20.0), Vec2::new(4.0, 6.0));
    assert_eq!(r.min, Vec2::new(8.0, 17.0));
    assert_eq!(r.max, Vec2::new(12.0, 23.0));
    assert_eq!(r.center(), Vec2::new(10.0, 20.0));
    assert_eq!(r.size(), Vec2::new(4.0, 6.0));
    assert_eq!(r.width(), 4.0);
    assert_eq!(r.height(), 6.0);
}

#[test]
fn contains_and_intersects() {
    let r = Rect2::new(Vec2::ZERO, Vec2::new(10.0, 10.0));
    assert!(r.contains(Vec2::new(5.0, 5.0)));
    assert!(!r.contains(Vec2::new(-1.0, 5.0)));
    assert!(!r.contains(Vec2::new(10.0, 5.0))); // exclusive max edge

    let q = Rect2::new(Vec2::new(5.0, 5.0), Vec2::new(15.0, 15.0));
    assert!(r.intersects(&q));
    let far = Rect2::new(Vec2::new(20.0, 20.0), Vec2::new(30.0, 30.0));
    assert!(!r.intersects(&far));
}
