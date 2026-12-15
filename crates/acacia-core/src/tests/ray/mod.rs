use glam::Vec3;

use crate::Ray;

#[test]
fn new_sets_origin_and_direction() {
    let origin = Vec3::new(1.0, 2.0, 3.0);
    let direction = Vec3::new(0.0, 1.0, 0.0);
    let ray = Ray::new(origin, direction);
    assert_eq!(ray.origin, origin);
    assert_eq!(ray.direction, direction);
}

#[test]
fn get_point_advances_along_direction() {
    let ray = Ray::new(Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 0.0, -1.0));
    assert_eq!(ray.get_point(0.0), Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(ray.get_point(4.5), Vec3::new(1.0, 2.0, -1.5));
}

#[test]
fn equality_compares_origin_and_direction() {
    let a = Ray::new(Vec3::ZERO, Vec3::Z);
    let b = Ray::new(Vec3::ZERO, Vec3::Z);
    let c = Ray::new(Vec3::X, Vec3::Z);
    assert_eq!(a, b);
    assert_ne!(a, c);
}
