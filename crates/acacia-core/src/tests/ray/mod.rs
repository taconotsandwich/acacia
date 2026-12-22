use glam::{Quat, Vec3};

use crate::{Aabb3D, OrientedBox, Plane, Ray, Sphere, Triangle};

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

fn unit_box() -> Aabb3D {
    Aabb3D::new(Vec3::splat(-1.0), Vec3::splat(1.0))
}

#[test]
fn closest_point_projects_onto_the_ray_and_stops_at_its_origin() {
    let ray = Ray::new(Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 2.0, 0.0));
    assert_eq!(ray.closest_point(Vec3::new(5.0, 3.0, -2.0)), Vec3::new(1.0, 3.0, 0.0));
    assert_eq!(ray.closest_point(Vec3::new(5.0, -3.0, 0.0)), ray.origin);
    assert_eq!(Ray::new(Vec3::ONE, Vec3::ZERO).closest_point(Vec3::ZERO), Vec3::ONE);
}

#[test]
fn intersect_aabb_reports_entry_in_direction_multiples() {
    let ray = Ray::new(Vec3::new(0.0, 0.0, -5.0), Vec3::new(0.0, 0.0, 2.0));
    assert_eq!(ray.intersect_aabb(&unit_box()), Some(2.0));
    assert_eq!(
        Ray::new(Vec3::new(0.0, 0.0, -5.0), Vec3::X).intersect_aabb(&unit_box()),
        None
    );
    assert_eq!(
        Ray::new(Vec3::new(0.0, 0.0, 5.0), Vec3::Z).intersect_aabb(&unit_box()),
        None
    );
    assert_eq!(
        Ray::new(Vec3::new(0.5, 0.0, 0.0), Vec3::Y).intersect_aabb(&unit_box()),
        Some(0.0)
    );
}

#[test]
fn intersect_aabb_handles_axis_parallel_and_diagonal_rays() {
    let grazing = Ray::new(Vec3::new(1.0, 0.0, -5.0), Vec3::Z);
    assert_eq!(grazing.intersect_aabb(&unit_box()), Some(4.0));
    let outside = Ray::new(Vec3::new(1.5, 0.0, -5.0), Vec3::Z);
    assert_eq!(outside.intersect_aabb(&unit_box()), None);
    let below = Ray::new(Vec3::new(0.0, -1.5, -5.0), Vec3::Z);
    assert_eq!(below.intersect_aabb(&unit_box()), None);
    let diagonal = Ray::new(Vec3::splat(-3.0), Vec3::ONE);
    assert_eq!(diagonal.intersect_aabb(&unit_box()), Some(2.0));
    let skew = Ray::new(Vec3::new(-3.0, 0.0, 0.0), Vec3::new(1.0, 1.0, 0.0));
    assert_eq!(skew.intersect_aabb(&unit_box()), None);
    let late = Ray::new(Vec3::new(-3.0, -1.75, 0.0), Vec3::new(1.0, 0.25, 0.0));
    assert_eq!(late.intersect_aabb(&unit_box()), Some(3.0));
}

#[test]
fn intersect_oriented_box_follows_its_rotation_and_center() {
    let turned = OrientedBox::new(
        Vec3::new(0.0, 0.0, 10.0),
        Vec3::new(2.0, 0.5, 0.5),
        Quat::from_rotation_y(core::f32::consts::FRAC_PI_2),
    );
    let ray = Ray::new(Vec3::ZERO, Vec3::Z);
    let distance = ray
        .intersect_oriented_box(&turned)
        .expect("the turned box lies across the ray");
    assert!((distance - 8.0).abs() < 1e-5, "{distance}");
    let aside = Ray::new(Vec3::new(1.0, 0.0, 0.0), Vec3::Z);
    assert_eq!(aside.intersect_oriented_box(&turned), None);
    let inside = Ray::new(Vec3::new(0.0, 0.0, 11.5), Vec3::X);
    assert_eq!(inside.intersect_oriented_box(&turned), Some(0.0));
}

#[test]
fn intersect_plane_hits_from_either_side_and_ignores_planes_behind() {
    let floor = Plane::from_normal_and_point(Vec3::Y, Vec3::new(0.0, 2.0, 0.0));
    let down = Ray::new(Vec3::new(0.0, 6.0, 0.0), Vec3::new(0.0, -2.0, 0.0));
    assert_eq!(down.intersect_plane(&floor), Some(2.0));
    let up = Ray::new(Vec3::new(3.0, -2.0, 1.0), Vec3::Y);
    assert_eq!(up.intersect_plane(&floor), Some(4.0));
    assert_eq!(
        Ray::new(Vec3::new(0.0, 6.0, 0.0), Vec3::Y).intersect_plane(&floor),
        None
    );
    assert_eq!(
        Ray::new(Vec3::new(0.0, 6.0, 0.0), Vec3::X).intersect_plane(&floor),
        None
    );
    assert_eq!(
        Ray::new(Vec3::new(0.0, 2.0, 0.0), Vec3::Y).intersect_plane(&floor),
        Some(0.0)
    );
}

#[test]
fn intersect_sphere_enters_at_the_near_surface() {
    let sphere = Sphere::new(Vec3::new(0.0, 0.0, 10.0), 2.0);
    assert_eq!(Ray::new(Vec3::ZERO, Vec3::Z).intersect_sphere(&sphere), Some(8.0));
    assert_eq!(
        Ray::new(Vec3::ZERO, Vec3::new(0.0, 0.0, 4.0)).intersect_sphere(&sphere),
        Some(2.0)
    );
    assert_eq!(
        Ray::new(Vec3::new(0.0, 0.0, 9.0), Vec3::X).intersect_sphere(&sphere),
        Some(0.0)
    );
    assert_eq!(Ray::new(Vec3::ZERO, -Vec3::Z).intersect_sphere(&sphere), None);
    assert_eq!(
        Ray::new(Vec3::new(3.0, 0.0, 0.0), Vec3::Z).intersect_sphere(&sphere),
        None
    );
    assert_eq!(
        Ray::new(Vec3::new(2.0, 0.0, 0.0), Vec3::Z).intersect_sphere(&sphere),
        Some(10.0)
    );
}

#[test]
fn intersect_triangle_hits_inside_from_both_sides() {
    let triangle = Triangle::new(
        Vec3::new(0.0, 0.0, 5.0),
        Vec3::new(4.0, 0.0, 5.0),
        Vec3::new(0.0, 4.0, 5.0),
    );
    let front = Ray::new(Vec3::new(1.0, 1.0, 0.0), Vec3::Z);
    assert_eq!(front.intersect_triangle(&triangle), Some(5.0));
    let back = Ray::new(Vec3::new(1.0, 1.0, 9.0), Vec3::new(0.0, 0.0, -2.0));
    assert_eq!(back.intersect_triangle(&triangle), Some(2.0));
    assert_eq!(
        Ray::new(Vec3::new(3.0, 3.0, 0.0), Vec3::Z).intersect_triangle(&triangle),
        None
    );
    assert_eq!(
        Ray::new(Vec3::new(-0.5, 1.0, 0.0), Vec3::Z).intersect_triangle(&triangle),
        None
    );
    assert_eq!(
        Ray::new(Vec3::new(1.0, -0.5, 0.0), Vec3::Z).intersect_triangle(&triangle),
        None
    );
    assert_eq!(
        Ray::new(Vec3::new(1.0, 1.0, 6.0), Vec3::Z).intersect_triangle(&triangle),
        None
    );
    assert_eq!(
        Ray::new(Vec3::new(1.0, 1.0, 5.0), Vec3::X).intersect_triangle(&triangle),
        None
    );
    assert_eq!(
        Ray::new(Vec3::new(2.0, 2.0, 0.0), Vec3::Z).intersect_triangle(&triangle),
        Some(5.0)
    );
    assert_eq!(
        Ray::new(Vec3::new(4.0, 0.0, 0.0), Vec3::Z).intersect_triangle(&triangle),
        Some(5.0)
    );
}

#[test]
fn intersect_triangle_misses_a_degenerate_triangle() {
    let line = Triangle::new(Vec3::ZERO, Vec3::X, Vec3::new(2.0, 0.0, 0.0));
    assert_eq!(
        Ray::new(Vec3::new(0.5, 0.0, -1.0), Vec3::Z).intersect_triangle(&line),
        None
    );
}
