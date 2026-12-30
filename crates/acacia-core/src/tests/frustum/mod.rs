use super::*;

fn unit_frustum() -> Frustum {
    Frustum::new([
        Plane::from_normal_and_point(Vec3::X, Vec3::new(-1.0, 0.0, 0.0)),
        Plane::from_normal_and_point(Vec3::NEG_X, Vec3::new(1.0, 0.0, 0.0)),
        Plane::from_normal_and_point(Vec3::Y, Vec3::new(0.0, -1.0, 0.0)),
        Plane::from_normal_and_point(Vec3::NEG_Y, Vec3::new(0.0, 1.0, 0.0)),
        Plane::from_normal_and_point(Vec3::Z, Vec3::new(0.0, 0.0, -1.0)),
        Plane::from_normal_and_point(Vec3::NEG_Z, Vec3::new(0.0, 0.0, 1.0)),
    ])
}

#[test]
fn plane_new_signed_distance() {
    let p = Plane::new(Vec3::X, -2.0);
    assert_eq!(p.signed_distance(Vec3::new(5.0, 0.0, 0.0)), 3.0);
    assert_eq!(p.signed_distance(Vec3::new(2.0, 9.0, -4.0)), 0.0);
}

#[test]
fn plane_offset_follows_the_dotnet_convention() {
    let plane = Plane::from_normal_and_point(Vec3::new(0.0, 2.0, 0.0), Vec3::new(10.0, 3.0, -5.0)).normalized();
    assert_eq!(plane, Plane::new(Vec3::Y, -3.0));
    assert_eq!(plane.signed_distance(Vec3::new(0.0, 5.0, 0.0)), 2.0);
    assert_eq!(plane.signed_distance(Vec3::new(0.0, -1.0, 0.0)), -4.0);
}

#[test]
fn plane_signed_distance_sign_convention() {
    let plane = Plane::from_normal_and_point(Vec3::X, Vec3::ZERO);
    assert!(plane.signed_distance(Vec3::new(1.0, 0.0, 0.0)) > 0.0);
    assert!(plane.signed_distance(Vec3::new(-1.0, 0.0, 0.0)) < 0.0);
    assert_eq!(plane.signed_distance(Vec3::ZERO), 0.0);
}

#[test]
fn frustum_aabb_fully_inside() {
    let f = unit_frustum();
    let a = Aabb3D::from_min_max(Vec3::splat(-0.5), Vec3::splat(0.5));
    assert!(f.intersects_aabb(&a));
}

#[test]
fn frustum_aabb_fully_outside() {
    let f = unit_frustum();
    let a = Aabb3D::from_min_max(Vec3::splat(9.0), Vec3::splat(11.0));
    assert!(!f.intersects_aabb(&a));
}

#[test]
fn frustum_aabb_straddling_face() {
    let f = unit_frustum();
    let a = Aabb3D::from_min_max(Vec3::new(0.5, -0.5, -0.5), Vec3::new(1.5, 0.5, 0.5));
    assert!(f.intersects_aabb(&a));
}

#[test]
fn frustum_aabb_touching_face_from_inside() {
    let f = unit_frustum();
    let a = Aabb3D::from_min_max(Vec3::new(-1.0, -0.5, -0.5), Vec3::new(0.0, 0.5, 0.5));
    assert!(f.intersects_aabb(&a));
}

/// A camera at `z = 5` looking down `-z`, with its near plane at `z = 4`, its
/// far plane at `z = -5` and a 90 degree field of view on both axes.
fn camera_frustum() -> Frustum {
    let view = Mat4::from_translation(Vec3::new(0.0, 0.0, -5.0));
    let proj = glam::camera::rh::proj::directx::perspective(core::f32::consts::FRAC_PI_2, 1.0, 1.0, 10.0);
    Frustum::from_view_proj(proj * view)
}

#[test]
fn frustum_from_view_proj_excludes_a_point_beyond_any_one_plane() {
    let frustum = camera_frustum();
    let beyond_one_plane = [
        Vec3::new(-20.0, 0.0, 0.0),
        Vec3::new(20.0, 0.0, 0.0),
        Vec3::new(0.0, -20.0, 0.0),
        Vec3::new(0.0, 20.0, 0.0),
        Vec3::new(0.0, 0.0, 4.5),
        Vec3::new(0.0, 0.0, -6.0),
    ];

    assert!(frustum.contains_sphere(Vec3::ZERO, 0.01));
    for point in beyond_one_plane {
        assert!(!frustum.contains_sphere(point, 0.01), "{point}");
    }
}

#[test]
fn frustum_from_view_proj_unifies_plane_sign_for_sphere_and_aabb() {
    let frustum = camera_frustum();

    assert!(frustum.contains_sphere(Vec3::ZERO, 0.5));
    assert!(!frustum.contains_sphere(Vec3::new(0.0, 0.0, 10.0), 0.5));
    assert!(!frustum.contains_sphere(Vec3::new(20.0, 0.0, 0.0), 0.5));

    let inside = Aabb3D::from_center_half_extents(Vec3::ZERO, Vec3::splat(0.5));
    let behind = Aabb3D::from_center_half_extents(Vec3::new(0.0, 0.0, 10.0), Vec3::splat(0.5));
    assert!(frustum.intersects_aabb(&inside));
    assert!(!frustum.intersects_aabb(&behind));
}

#[test]
fn frustum_from_view_proj_near_plane_uses_zero_to_one_depth_for_perspective() {
    let proj = glam::camera::rh::proj::directx::perspective(core::f32::consts::FRAC_PI_2, 1.0, 1.0, 10.0);
    let frustum = Frustum::from_view_proj(proj);

    let near_dist = frustum.planes[4].signed_distance(Vec3::new(0.0, 0.0, -1.0));
    assert!(near_dist.abs() < 1.0e-5, "point on near plane had distance {near_dist}");
    let far_dist = frustum.planes[5].signed_distance(Vec3::new(0.0, 0.0, -10.0));
    assert!(far_dist.abs() < 1.0e-5, "point on far plane had distance {far_dist}");

    assert!(!frustum.contains_sphere(Vec3::new(0.0, 0.0, -0.5), 0.1));
    assert!(!frustum.contains_sphere(Vec3::new(0.0, 0.0, -0.75), 0.1));
    assert!(frustum.contains_sphere(Vec3::new(0.0, 0.0, -1.1), 0.05));
    assert!(frustum.contains_sphere(Vec3::new(0.0, 0.0, -9.9), 0.05));
    assert!(!frustum.contains_sphere(Vec3::new(0.0, 0.0, -10.2), 0.1));

    let in_front_of_near = Aabb3D::from_min_max(Vec3::new(-0.2, -0.2, -0.8), Vec3::new(0.2, 0.2, -0.4));
    let straddling_near = Aabb3D::from_min_max(Vec3::new(-0.2, -0.2, -1.2), Vec3::new(0.2, 0.2, -0.8));
    assert!(!frustum.intersects_aabb(&in_front_of_near));
    assert!(frustum.intersects_aabb(&straddling_near));
}

#[test]
fn frustum_from_view_proj_near_plane_uses_zero_to_one_depth_for_orthographic() {
    let proj = glam::camera::rh::proj::directx::orthographic(-2.0, 2.0, -2.0, 2.0, 1.0, 10.0);
    let frustum = Frustum::from_view_proj(proj);

    let near_dist = frustum.planes[4].signed_distance(Vec3::new(0.0, 0.0, -1.0));
    assert!(near_dist.abs() < 1.0e-5, "point on near plane had distance {near_dist}");
    let far_dist = frustum.planes[5].signed_distance(Vec3::new(0.0, 0.0, -10.0));
    assert!(far_dist.abs() < 1.0e-5, "point on far plane had distance {far_dist}");

    assert!(!frustum.contains_sphere(Vec3::new(0.0, 0.0, -0.5), 0.1));
    assert!(frustum.contains_sphere(Vec3::new(0.0, 0.0, -1.1), 0.05));
    assert!(frustum.contains_sphere(Vec3::new(0.0, 0.0, -9.9), 0.05));
    assert!(!frustum.contains_sphere(Vec3::new(0.0, 0.0, -10.2), 0.1));

    let in_front_of_near = Aabb3D::from_min_max(Vec3::new(-0.2, -0.2, -0.8), Vec3::new(0.2, 0.2, -0.4));
    let straddling_near = Aabb3D::from_min_max(Vec3::new(-0.2, -0.2, -1.2), Vec3::new(0.2, 0.2, -0.8));
    assert!(!frustum.intersects_aabb(&in_front_of_near));
    assert!(frustum.intersects_aabb(&straddling_near));
}
