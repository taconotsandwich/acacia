use super::*;
use alloc::string::ToString;

#[test]
fn rect_min_max_center_and_queries() {
    let r = Rect::new(2.0, 3.0, 4.0, 6.0);
    assert_eq!(r.position(), Vector2::new(2.0, 3.0));
    assert_eq!(r.size(), Vector2::new(4.0, 6.0));
    assert_eq!(r.min(), Vector2::new(2.0, 3.0));
    assert_eq!(r.max(), Vector2::new(6.0, 9.0));
    assert_eq!(r.center(), Vector2::new(4.0, 6.0));

    assert!(r.contains(Vector2::new(2.0, 3.0)));
    assert!(r.contains(Vector2::new(6.0, 9.0)));
    assert!(!r.contains(Vector2::new(6.1, 5.0)));

    let overlap = Rect::new(5.0, 8.0, 2.0, 2.0);
    let disjoint = Rect::new(10.0, 10.0, 1.0, 1.0);
    assert!(r.intersects(overlap));
    assert!(!r.intersects(disjoint));
    assert_eq!(r, Rect::from_min_max(Vector2::new(2.0, 3.0), Vector2::new(6.0, 9.0)));
    assert_eq!(r.to_string(), "Rect(2.00, 3.00, 4.00, 6.00)");
}

#[test]
fn rect_intersects_up_to_the_other_far_edge() {
    let other = Rect::new(1.0, 1.0, 2.0, 2.0);

    assert!(Rect::new(2.5, 2.5, 1.0, 1.0).intersects(other));
    assert!(Rect::new(3.0, 3.0, 1.0, 1.0).intersects(other));
    assert!(!Rect::new(3.5, 1.0, 1.0, 1.0).intersects(other));
    assert!(!Rect::new(1.0, 3.5, 1.0, 1.0).intersects(other));
    assert!(!Rect::new(-0.5, 1.0, 1.0, 1.0).intersects(other));
    assert!(!Rect::new(1.0, -0.5, 1.0, 1.0).intersects(other));
}

#[test]
fn from_center_size_and_half_extents_round_trips() {
    let r = Rect::from_center_size(Vector2::new(10.0, 20.0), Vector2::new(4.0, 6.0));
    assert_eq!(r.min(), Vector2::new(8.0, 17.0));
    assert_eq!(r.max(), Vector2::new(12.0, 23.0));
    assert_eq!(r.center(), Vector2::new(10.0, 20.0));
    assert_eq!(r.size(), Vector2::new(4.0, 6.0));
    assert_eq!(r.half_extents(), Vector2::new(2.0, 3.0));
    assert_eq!(r.area(), 24.0);
    assert_eq!(
        Rect::from_center_half_extents(Vector2::new(1.0, 1.0), Vector2::new(1.0, 2.0)),
        Rect::new(0.0, -1.0, 2.0, 4.0)
    );
}

#[test]
fn contains_and_intersects_edges() {
    let r = Rect::from_min_max(Vector2::ZERO, Vector2::new(10.0, 10.0));
    assert!(r.contains(Vector2::new(5.0, 5.0)));
    assert!(r.contains(Vector2::new(10.0, 5.0)));
    assert!(r.contains_half_open(Vector2::new(5.0, 5.0)));
    assert!(r.contains_half_open(Vector2::new(0.0, 0.0)));
    assert!(!r.contains_half_open(Vector2::new(10.0, 5.0)));
    assert!(!r.contains_half_open(Vector2::new(5.0, 10.0)));
    assert!(!r.contains(Vector2::new(-1.0, 5.0)));

    let touching = Rect::from_min_max(Vector2::new(10.0, 0.0), Vector2::new(15.0, 10.0));
    assert!(r.intersects(touching));
    assert!(!r.intersects_open(touching));

    let overlapping = Rect::from_min_max(Vector2::new(5.0, 5.0), Vector2::new(15.0, 15.0));
    assert!(r.intersects(overlapping));
    assert!(r.intersects_open(overlapping));

    let far = Rect::from_min_max(Vector2::new(20.0, 20.0), Vector2::new(30.0, 30.0));
    assert!(!r.intersects(far));
    assert!(!r.intersects_open(far));
}

#[test]
fn circle_closest_point_and_merges() {
    let r = Rect::from_min_max(Vector2::ZERO, Vector2::ONE);
    assert!(r.intersects_circle(Vector2::new(1.5, 0.5), 0.5));
    assert!(!r.intersects_circle(Vector2::new(1.5, 0.5), 0.49));
    assert!(r.intersects_circle(Vector2::new(0.5, 0.5), 0.0));
    assert!(!r.intersects_circle(Vector2::new(1.5, 0.5), 0.0));
    assert_eq!(r.closest_point(Vector2::new(3.0, -2.0)), Vector2::new(1.0, 0.0));
    assert_eq!(r.closest_point(Vector2::new(0.25, 0.5)), Vector2::new(0.25, 0.5));

    let merged = r.merged_with_point(Vector2::new(-2.0, 3.0));
    assert_eq!(
        merged,
        Rect::from_min_max(Vector2::new(-2.0, 0.0), Vector2::new(1.0, 3.0))
    );
    let other = Rect::from_min_max(Vector2::new(2.0, -1.0), Vector2::new(3.0, 0.5));
    assert_eq!(
        r.union(other),
        Rect::from_min_max(Vector2::new(0.0, -1.0), Vector2::new(3.0, 1.0))
    );
}

#[test]
fn negative_size_is_empty_and_overlaps_nothing() {
    let empty = Rect::new(5.0, 5.0, -2.0, 1.0);
    let everything = Rect::new(-100.0, -100.0, 200.0, 200.0);
    assert!(empty.is_empty());
    assert!(!Rect::ZERO.is_empty());
    assert!(Rect::new(0.0, 0.0, 1.0, -1.0).is_empty());
    assert_eq!(empty.area(), 0.0);
    assert!(!empty.intersects(everything));
    assert!(!everything.intersects(empty));
    assert!(!empty.intersects_open(everything));
    assert!(!everything.intersects_open(empty));
    assert!(!empty.intersects_circle(Vector2::new(4.0, 5.5), 10.0));
    assert!(!empty.contains(Vector2::new(4.0, 5.5)));
    assert!(!empty.contains_half_open(Vector2::new(4.0, 5.5)));

    assert_eq!(empty.union(everything), everything);
    assert_eq!(everything.union(empty), everything);
    assert_eq!(
        empty.merged_with_point(Vector2::new(1.0, 2.0)),
        Rect::from_min_max(Vector2::new(1.0, 2.0), Vector2::new(1.0, 2.0))
    );
}

#[test]
fn stored_form_is_origin_and_size_and_rejects_unknown_fields() {
    let r = Rect::new(1.0, 2.0, 3.0, 4.0);
    let text = toml::to_string(&r).unwrap();
    assert_eq!(toml::from_str::<Rect>(&text).unwrap(), r);
    assert_eq!(
        toml::from_str::<Rect>("x = 1.0\ny = 2.0\nwidth = 3.0\nheight = 4.0\n").unwrap(),
        r
    );
    assert!(toml::from_str::<Rect>("x = 1.0\ny = 2.0\nwidth = 3.0\nheight = 4.0\nmin = [0.0, 0.0]\n").is_err());
}
