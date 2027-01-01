use crate::{Triangle, Vector3};

fn right_triangle() -> Triangle {
    Triangle::new(Vector3::ZERO, Vector3::new(4.0, 0.0, 0.0), Vector3::new(0.0, 4.0, 0.0))
}

#[test]
fn normal_and_area_follow_the_winding() {
    let triangle = right_triangle();
    assert_eq!(triangle.normal(), Vector3::UNIT_Z);
    assert_eq!(
        Triangle::new(triangle.a, triangle.c, triangle.b).normal(),
        -Vector3::UNIT_Z
    );
    assert_eq!(triangle.area(), 8.0);
    let line = Triangle::new(Vector3::ZERO, Vector3::UNIT_X, Vector3::new(2.0, 0.0, 0.0));
    assert_eq!(line.normal(), Vector3::ZERO);
    assert_eq!(line.area(), 0.0);
}

#[test]
fn closest_point_finds_every_region() {
    let triangle = right_triangle();
    let cases = [
        (Vector3::new(1.0, 1.0, 3.0), Vector3::new(1.0, 1.0, 0.0)),
        (Vector3::new(-1.0, -1.0, 0.0), triangle.a),
        (Vector3::new(6.0, -1.0, 0.0), triangle.b),
        (Vector3::new(-1.0, 6.0, 0.0), triangle.c),
        (Vector3::new(2.0, -3.0, 1.0), Vector3::new(2.0, 0.0, 0.0)),
        (Vector3::new(-3.0, 2.0, 1.0), Vector3::new(0.0, 2.0, 0.0)),
        (Vector3::new(3.0, 3.0, 0.0), Vector3::new(2.0, 2.0, 0.0)),
    ];
    for (point, expected) in cases {
        assert_eq!(triangle.closest_point(point), expected, "{point:?}");
    }
}

#[test]
fn closest_point_on_a_degenerate_triangle_stays_on_it() {
    let line = Triangle::new(Vector3::ZERO, Vector3::new(2.0, 0.0, 0.0), Vector3::new(4.0, 0.0, 0.0));
    let closest = line.closest_point(Vector3::new(3.0, 1.0, 0.0));
    assert_eq!(closest.y, 0.0);
    assert!((0.0..=4.0).contains(&closest.x));
    assert_eq!(
        Triangle::new(Vector3::ONE, Vector3::ONE, Vector3::ONE).closest_point(Vector3::ZERO),
        Vector3::ONE
    );
}
