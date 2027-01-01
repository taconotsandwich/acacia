use crate::{Aabb3D, OrientedBox, Plane, Quaternion, Ray, Sphere, Triangle, Vector3};

#[test]
fn new_sets_origin_and_direction() {
    let origin = Vector3::new(1.0, 2.0, 3.0);
    let direction = Vector3::new(0.0, 1.0, 0.0);
    let ray = Ray::new(origin, direction);
    assert_eq!(ray.origin(), origin);
    assert_eq!(ray.direction(), direction);
}

#[test]
fn get_point_advances_along_direction() {
    let ray = Ray::new(Vector3::new(1.0, 2.0, 3.0), Vector3::new(0.0, 0.0, -1.0));
    assert_eq!(ray.get_point(0.0), Vector3::new(1.0, 2.0, 3.0));
    assert_eq!(ray.get_point(4.5), Vector3::new(1.0, 2.0, -1.5));
}

#[test]
fn equality_compares_origin_and_direction() {
    let a = Ray::new(Vector3::ZERO, Vector3::UNIT_Z);
    let b = Ray::new(Vector3::ZERO, Vector3::UNIT_Z);
    let c = Ray::new(Vector3::UNIT_X, Vector3::UNIT_Z);
    assert_eq!(a, b);
    assert_ne!(a, c);
}

fn unit_box() -> Aabb3D {
    Aabb3D::new(Vector3::splat(-1.0), Vector3::splat(1.0))
}

#[test]
fn closest_point_projects_onto_the_ray_and_stops_at_its_origin() {
    let ray = Ray::new(Vector3::new(1.0, 0.0, 0.0), Vector3::new(0.0, 2.0, 0.0));
    assert_eq!(
        ray.closest_point(Vector3::new(5.0, 3.0, -2.0)),
        Vector3::new(1.0, 3.0, 0.0)
    );
    assert_eq!(ray.closest_point(Vector3::new(5.0, -3.0, 0.0)), ray.origin());
}

#[test]
fn intersect_aabb_reports_the_distance_to_its_entry() {
    let ray = Ray::new(Vector3::new(0.0, 0.0, -5.0), Vector3::new(0.0, 0.0, 2.0));
    assert_eq!(ray.intersect_aabb(&unit_box()), Some(4.0));
    assert_eq!(
        Ray::new(Vector3::new(0.0, 0.0, -5.0), Vector3::UNIT_X).intersect_aabb(&unit_box()),
        None
    );
    assert_eq!(
        Ray::new(Vector3::new(0.0, 0.0, 5.0), Vector3::UNIT_Z).intersect_aabb(&unit_box()),
        None
    );
    assert_eq!(
        Ray::new(Vector3::new(0.5, 0.0, 0.0), Vector3::UNIT_Y).intersect_aabb(&unit_box()),
        Some(0.0)
    );
}

#[test]
fn intersect_aabb_handles_axis_parallel_and_diagonal_rays() {
    let grazing = Ray::new(Vector3::new(1.0, 0.0, -5.0), Vector3::UNIT_Z);
    assert_eq!(grazing.intersect_aabb(&unit_box()), Some(4.0));
    let outside = Ray::new(Vector3::new(1.5, 0.0, -5.0), Vector3::UNIT_Z);
    assert_eq!(outside.intersect_aabb(&unit_box()), None);
    let below = Ray::new(Vector3::new(0.0, -1.5, -5.0), Vector3::UNIT_Z);
    assert_eq!(below.intersect_aabb(&unit_box()), None);
    let diagonal = Ray::new(Vector3::splat(-3.0), Vector3::ONE);
    let entry = diagonal
        .intersect_aabb(&unit_box())
        .expect("the diagonal meets a corner");
    assert!(
        diagonal.get_point(entry).distance(Vector3::splat(-1.0)) < 1e-6,
        "{entry}"
    );
    let skew = Ray::new(Vector3::new(-3.0, 0.0, 0.0), Vector3::new(1.0, 1.0, 0.0));
    assert_eq!(skew.intersect_aabb(&unit_box()), None);
    let late = Ray::new(Vector3::new(-3.0, -1.75, 0.0), Vector3::new(1.0, 0.25, 0.0));
    let entry = late.intersect_aabb(&unit_box()).expect("the ray meets the lower face");
    assert!(
        late.get_point(entry).distance(Vector3::new(0.0, -1.0, 0.0)) < 1e-6,
        "{entry}"
    );
}

#[test]
fn intersect_oriented_box_follows_its_rotation_and_center() {
    let turned = OrientedBox::new(
        Vector3::new(0.0, 0.0, 10.0),
        Vector3::new(2.0, 0.5, 0.5),
        Quaternion::create_from_axis_angle(Vector3::UNIT_Y, core::f32::consts::FRAC_PI_2),
    );
    let ray = Ray::new(Vector3::ZERO, Vector3::UNIT_Z);
    let distance = ray
        .intersect_oriented_box(&turned)
        .expect("the turned box lies across the ray");
    assert!((distance - 8.0).abs() < 1e-5, "{distance}");
    let aside = Ray::new(Vector3::new(1.0, 0.0, 0.0), Vector3::UNIT_Z);
    assert_eq!(aside.intersect_oriented_box(&turned), None);
    let inside = Ray::new(Vector3::new(0.0, 0.0, 11.5), Vector3::UNIT_X);
    assert_eq!(inside.intersect_oriented_box(&turned), Some(0.0));
}

#[test]
fn intersect_plane_hits_from_either_side_and_ignores_planes_behind() {
    let floor = Plane::from_normal_and_point(Vector3::UNIT_Y, Vector3::new(0.0, 2.0, 0.0));
    let down = Ray::new(Vector3::new(0.0, 6.0, 0.0), Vector3::new(0.0, -2.0, 0.0));
    assert_eq!(down.intersect_plane(&floor), Some(4.0));
    let up = Ray::new(Vector3::new(3.0, -2.0, 1.0), Vector3::UNIT_Y);
    assert_eq!(up.intersect_plane(&floor), Some(4.0));
    assert_eq!(
        Ray::new(Vector3::new(0.0, 6.0, 0.0), Vector3::UNIT_Y).intersect_plane(&floor),
        None
    );
    assert_eq!(
        Ray::new(Vector3::new(0.0, 6.0, 0.0), Vector3::UNIT_X).intersect_plane(&floor),
        None
    );
    assert_eq!(
        Ray::new(Vector3::new(0.0, 2.0, 0.0), Vector3::UNIT_Y).intersect_plane(&floor),
        Some(0.0)
    );
}

#[test]
fn intersect_sphere_enters_at_the_near_surface() {
    let sphere = Sphere::new(Vector3::new(0.0, 0.0, 10.0), 2.0);
    assert_eq!(
        Ray::new(Vector3::ZERO, Vector3::UNIT_Z).intersect_sphere(&sphere),
        Some(8.0)
    );
    assert_eq!(
        Ray::new(Vector3::ZERO, Vector3::new(0.0, 0.0, 4.0)).intersect_sphere(&sphere),
        Some(8.0)
    );
    assert_eq!(
        Ray::new(Vector3::new(0.0, 0.0, 9.0), Vector3::UNIT_X).intersect_sphere(&sphere),
        Some(0.0)
    );
    assert_eq!(
        Ray::new(Vector3::ZERO, -Vector3::UNIT_Z).intersect_sphere(&sphere),
        None
    );
    assert_eq!(
        Ray::new(Vector3::new(3.0, 0.0, 0.0), Vector3::UNIT_Z).intersect_sphere(&sphere),
        None
    );
    assert_eq!(
        Ray::new(Vector3::new(2.0, 0.0, 0.0), Vector3::UNIT_Z).intersect_sphere(&sphere),
        Some(10.0)
    );
}

#[test]
fn intersect_triangle_hits_inside_from_both_sides() {
    let triangle = Triangle::new(
        Vector3::new(0.0, 0.0, 5.0),
        Vector3::new(4.0, 0.0, 5.0),
        Vector3::new(0.0, 4.0, 5.0),
    );
    let front = Ray::new(Vector3::new(1.0, 1.0, 0.0), Vector3::UNIT_Z);
    assert_eq!(front.intersect_triangle(&triangle), Some(5.0));
    let back = Ray::new(Vector3::new(1.0, 1.0, 9.0), Vector3::new(0.0, 0.0, -2.0));
    assert_eq!(back.intersect_triangle(&triangle), Some(4.0));
    assert_eq!(
        Ray::new(Vector3::new(3.0, 3.0, 0.0), Vector3::UNIT_Z).intersect_triangle(&triangle),
        None
    );
    assert_eq!(
        Ray::new(Vector3::new(-0.5, 1.0, 0.0), Vector3::UNIT_Z).intersect_triangle(&triangle),
        None
    );
    assert_eq!(
        Ray::new(Vector3::new(1.0, -0.5, 0.0), Vector3::UNIT_Z).intersect_triangle(&triangle),
        None
    );
    assert_eq!(
        Ray::new(Vector3::new(1.0, 1.0, 6.0), Vector3::UNIT_Z).intersect_triangle(&triangle),
        None
    );
    assert_eq!(
        Ray::new(Vector3::new(1.0, 1.0, 5.0), Vector3::UNIT_X).intersect_triangle(&triangle),
        None
    );
    assert_eq!(
        Ray::new(Vector3::new(2.0, 2.0, 0.0), Vector3::UNIT_Z).intersect_triangle(&triangle),
        Some(5.0)
    );
    assert_eq!(
        Ray::new(Vector3::new(4.0, 0.0, 0.0), Vector3::UNIT_Z).intersect_triangle(&triangle),
        Some(5.0)
    );
}

#[test]
fn intersect_triangle_misses_a_degenerate_triangle() {
    let line = Triangle::new(Vector3::ZERO, Vector3::UNIT_X, Vector3::new(2.0, 0.0, 0.0));
    assert_eq!(
        Ray::new(Vector3::new(0.5, 0.0, -1.0), Vector3::UNIT_Z).intersect_triangle(&line),
        None
    );
}
