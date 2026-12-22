use glam::Vec3;

use crate::Triangle;

fn right_triangle() -> Triangle {
    Triangle::new(Vec3::ZERO, Vec3::new(4.0, 0.0, 0.0), Vec3::new(0.0, 4.0, 0.0))
}

#[test]
fn normal_and_area_follow_the_winding() {
    let triangle = right_triangle();
    assert_eq!(triangle.normal(), Vec3::Z);
    assert_eq!(Triangle::new(triangle.a, triangle.c, triangle.b).normal(), -Vec3::Z);
    assert_eq!(triangle.area(), 8.0);
    let line = Triangle::new(Vec3::ZERO, Vec3::X, Vec3::new(2.0, 0.0, 0.0));
    assert_eq!(line.normal(), Vec3::ZERO);
    assert_eq!(line.area(), 0.0);
}

#[test]
fn closest_point_finds_every_region() {
    let triangle = right_triangle();
    let cases = [
        (Vec3::new(1.0, 1.0, 3.0), Vec3::new(1.0, 1.0, 0.0)),
        (Vec3::new(-1.0, -1.0, 0.0), triangle.a),
        (Vec3::new(6.0, -1.0, 0.0), triangle.b),
        (Vec3::new(-1.0, 6.0, 0.0), triangle.c),
        (Vec3::new(2.0, -3.0, 1.0), Vec3::new(2.0, 0.0, 0.0)),
        (Vec3::new(-3.0, 2.0, 1.0), Vec3::new(0.0, 2.0, 0.0)),
        (Vec3::new(3.0, 3.0, 0.0), Vec3::new(2.0, 2.0, 0.0)),
    ];
    for (point, expected) in cases {
        assert_eq!(triangle.closest_point(point), expected, "{point:?}");
    }
}

#[test]
fn closest_point_on_a_degenerate_triangle_stays_on_it() {
    let line = Triangle::new(Vec3::ZERO, Vec3::new(2.0, 0.0, 0.0), Vec3::new(4.0, 0.0, 0.0));
    let closest = line.closest_point(Vec3::new(3.0, 1.0, 0.0));
    assert_eq!(closest.y, 0.0);
    assert!((0.0..=4.0).contains(&closest.x));
    assert_eq!(
        Triangle::new(Vec3::ONE, Vec3::ONE, Vec3::ONE).closest_point(Vec3::ZERO),
        Vec3::ONE
    );
}
