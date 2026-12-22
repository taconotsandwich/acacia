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
    let proj = Mat4::from_rows(
        Vec4::new(1.0, 0.0, 0.0, 0.0),
        Vec4::new(0.0, 1.0, 0.0, 0.0),
        Vec4::new(0.0, 0.0, -11.0 / 9.0, -20.0 / 9.0),
        Vec4::new(0.0, 0.0, -1.0, 0.0),
    );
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
