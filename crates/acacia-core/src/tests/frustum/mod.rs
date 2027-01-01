use super::*;
use crate::engine::ToScript;

fn unit_frustum() -> Frustum {
    Frustum::new(
        Plane::from_normal_and_point(Vector3::UNIT_X, Vector3::new(-1.0, 0.0, 0.0)),
        Plane::from_normal_and_point(-Vector3::UNIT_X, Vector3::new(1.0, 0.0, 0.0)),
        Plane::from_normal_and_point(Vector3::UNIT_Y, Vector3::new(0.0, -1.0, 0.0)),
        Plane::from_normal_and_point(-Vector3::UNIT_Y, Vector3::new(0.0, 1.0, 0.0)),
        Plane::from_normal_and_point(Vector3::UNIT_Z, Vector3::new(0.0, 0.0, -1.0)),
        Plane::from_normal_and_point(-Vector3::UNIT_Z, Vector3::new(0.0, 0.0, 1.0)),
    )
}

#[test]
fn plane_new_signed_distance() {
    let p = Plane::new(Vector3::UNIT_X, -2.0);
    assert_eq!(p.signed_distance(Vector3::new(5.0, 0.0, 0.0)), 3.0);
    assert_eq!(p.signed_distance(Vector3::new(2.0, 9.0, -4.0)), 0.0);
}

#[test]
fn plane_offset_follows_the_dotnet_convention() {
    let plane = Plane::from_normal_and_point(Vector3::new(0.0, 2.0, 0.0), Vector3::new(10.0, 3.0, -5.0)).normalized();
    assert_eq!(plane, Plane::new(Vector3::UNIT_Y, -3.0));
    assert_eq!(plane.signed_distance(Vector3::new(0.0, 5.0, 0.0)), 2.0);
    assert_eq!(plane.signed_distance(Vector3::new(0.0, -1.0, 0.0)), -4.0);
}

#[test]
fn plane_signed_distance_sign_convention() {
    let plane = Plane::from_normal_and_point(Vector3::UNIT_X, Vector3::ZERO);
    assert!(plane.signed_distance(Vector3::new(1.0, 0.0, 0.0)) > 0.0);
    assert!(plane.signed_distance(Vector3::new(-1.0, 0.0, 0.0)) < 0.0);
    assert_eq!(plane.signed_distance(Vector3::ZERO), 0.0);
}

#[test]
fn frustum_aabb_fully_inside() {
    let f = unit_frustum();
    let a = Aabb3D::from_min_max(Vector3::splat(-0.5), Vector3::splat(0.5));
    assert!(f.intersects_aabb(&a));
}

#[test]
fn frustum_aabb_fully_outside() {
    let f = unit_frustum();
    let a = Aabb3D::from_min_max(Vector3::splat(9.0), Vector3::splat(11.0));
    assert!(!f.intersects_aabb(&a));
}

#[test]
fn frustum_aabb_straddling_face() {
    let f = unit_frustum();
    let a = Aabb3D::from_min_max(Vector3::new(0.5, -0.5, -0.5), Vector3::new(1.5, 0.5, 0.5));
    assert!(f.intersects_aabb(&a));
}

#[test]
fn frustum_aabb_touching_face_from_inside() {
    let f = unit_frustum();
    let a = Aabb3D::from_min_max(Vector3::new(-1.0, -0.5, -0.5), Vector3::new(0.0, 0.5, 0.5));
    assert!(f.intersects_aabb(&a));
}

/// A camera at `z = 5` looking down `-z`, with its near plane at `z = 4`, its
/// far plane at `z = -5` and a 90 degree field of view on both axes.
fn camera_frustum() -> Frustum {
    let view = Matrix4x4::create_translation(Vector3::new(0.0, 0.0, -5.0));
    let proj = glam::camera::rh::proj::directx::perspective(core::f32::consts::FRAC_PI_2, 1.0, 1.0, 10.0);
    Frustum::from_view_proj(view * proj.to_script())
}

#[test]
fn frustum_from_view_proj_excludes_a_point_beyond_any_one_plane() {
    let frustum = camera_frustum();
    let beyond_one_plane = [
        Vector3::new(-20.0, 0.0, 0.0),
        Vector3::new(20.0, 0.0, 0.0),
        Vector3::new(0.0, -20.0, 0.0),
        Vector3::new(0.0, 20.0, 0.0),
        Vector3::new(0.0, 0.0, 4.5),
        Vector3::new(0.0, 0.0, -6.0),
    ];

    assert!(frustum.contains_sphere(Vector3::ZERO, 0.01));
    for point in beyond_one_plane {
        assert!(!frustum.contains_sphere(point, 0.01), "{point}");
    }
}

#[test]
fn frustum_from_view_proj_unifies_plane_sign_for_sphere_and_aabb() {
    let frustum = camera_frustum();

    assert!(frustum.contains_sphere(Vector3::ZERO, 0.5));
    assert!(!frustum.contains_sphere(Vector3::new(0.0, 0.0, 10.0), 0.5));
    assert!(!frustum.contains_sphere(Vector3::new(20.0, 0.0, 0.0), 0.5));

    let inside = Aabb3D::from_center_half_extents(Vector3::ZERO, Vector3::splat(0.5));
    let behind = Aabb3D::from_center_half_extents(Vector3::new(0.0, 0.0, 10.0), Vector3::splat(0.5));
    assert!(frustum.intersects_aabb(&inside));
    assert!(!frustum.intersects_aabb(&behind));
}

#[test]
fn frustum_from_view_proj_near_plane_uses_zero_to_one_depth_for_perspective() {
    let proj = glam::camera::rh::proj::directx::perspective(core::f32::consts::FRAC_PI_2, 1.0, 1.0, 10.0);
    let frustum = Frustum::from_view_proj(proj.to_script());

    let near_dist = frustum.near().signed_distance(Vector3::new(0.0, 0.0, -1.0));
    assert!(near_dist.abs() < 1.0e-5, "point on near plane had distance {near_dist}");
    let far_dist = frustum.far().signed_distance(Vector3::new(0.0, 0.0, -10.0));
    assert!(far_dist.abs() < 1.0e-5, "point on far plane had distance {far_dist}");

    assert!(!frustum.contains_sphere(Vector3::new(0.0, 0.0, -0.5), 0.1));
    assert!(!frustum.contains_sphere(Vector3::new(0.0, 0.0, -0.75), 0.1));
    assert!(frustum.contains_sphere(Vector3::new(0.0, 0.0, -1.1), 0.05));
    assert!(frustum.contains_sphere(Vector3::new(0.0, 0.0, -9.9), 0.05));
    assert!(!frustum.contains_sphere(Vector3::new(0.0, 0.0, -10.2), 0.1));

    let in_front_of_near = Aabb3D::from_min_max(Vector3::new(-0.2, -0.2, -0.8), Vector3::new(0.2, 0.2, -0.4));
    let straddling_near = Aabb3D::from_min_max(Vector3::new(-0.2, -0.2, -1.2), Vector3::new(0.2, 0.2, -0.8));
    assert!(!frustum.intersects_aabb(&in_front_of_near));
    assert!(frustum.intersects_aabb(&straddling_near));
}

#[test]
fn frustum_from_view_proj_near_plane_uses_zero_to_one_depth_for_orthographic() {
    let proj = glam::camera::rh::proj::directx::orthographic(-2.0, 2.0, -2.0, 2.0, 1.0, 10.0);
    let frustum = Frustum::from_view_proj(proj.to_script());

    let near_dist = frustum.near().signed_distance(Vector3::new(0.0, 0.0, -1.0));
    assert!(near_dist.abs() < 1.0e-5, "point on near plane had distance {near_dist}");
    let far_dist = frustum.far().signed_distance(Vector3::new(0.0, 0.0, -10.0));
    assert!(far_dist.abs() < 1.0e-5, "point on far plane had distance {far_dist}");

    assert!(!frustum.contains_sphere(Vector3::new(0.0, 0.0, -0.5), 0.1));
    assert!(frustum.contains_sphere(Vector3::new(0.0, 0.0, -1.1), 0.05));
    assert!(frustum.contains_sphere(Vector3::new(0.0, 0.0, -9.9), 0.05));
    assert!(!frustum.contains_sphere(Vector3::new(0.0, 0.0, -10.2), 0.1));

    let in_front_of_near = Aabb3D::from_min_max(Vector3::new(-0.2, -0.2, -0.8), Vector3::new(0.2, 0.2, -0.4));
    let straddling_near = Aabb3D::from_min_max(Vector3::new(-0.2, -0.2, -1.2), Vector3::new(0.2, 0.2, -0.8));
    assert!(!frustum.intersects_aabb(&in_front_of_near));
    assert!(frustum.intersects_aabb(&straddling_near));
}

#[test]
fn each_plane_of_a_camera_faces_the_middle_from_its_own_side() {
    let frustum = camera_frustum();
    assert!(frustum.left().normal.x > 0.0 && frustum.right().normal.x < 0.0);
    assert!(frustum.bottom().normal.y > 0.0 && frustum.top().normal.y < 0.0);
    assert!(frustum.near().signed_distance(Vector3::new(0.0, 0.0, 4.0)).abs() < 1e-5);
    assert!(frustum.far().signed_distance(Vector3::new(0.0, 0.0, -5.0)).abs() < 1e-5);
    assert!(frustum.near().normal.z < 0.0 && frustum.far().normal.z > 0.0);
}
