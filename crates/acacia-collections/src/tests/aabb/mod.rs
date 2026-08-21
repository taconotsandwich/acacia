use super::*;

fn unit_box() -> Aabb3D {
    Aabb3D::from_min_max(Vec3::ZERO, Vec3::ONE)
}

#[test]
fn from_center_half_extents_roundtrip() {
    let a = Aabb3D::from_center_half_extents(Vec3::new(1.0, 2.0, 3.0), Vec3::splat(0.5));
    assert_eq!(a.center(), Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(a.half_extents(), Vec3::splat(0.5));
    assert_eq!(a.extents(), Vec3::splat(1.0));
}

#[test]
fn surface_area_and_volume() {
    let a = Aabb3D::from_min_max(Vec3::ZERO, Vec3::new(2.0, 3.0, 4.0));
    assert_eq!(a.volume(), 24.0);
    assert_eq!(a.surface_area(), 2.0 * (6.0 + 12.0 + 8.0));
}

#[test]
fn intersects_touching_face_returns_true() {
    let a = Aabb3D::from_min_max(Vec3::ZERO, Vec3::ONE);
    let b = Aabb3D::from_min_max(Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 1.0, 1.0));
    assert!(a.intersects(&b));
}

#[test]
fn intersects_separated_returns_false() {
    let a = Aabb3D::from_min_max(Vec3::ZERO, Vec3::ONE);
    let b = Aabb3D::from_min_max(Vec3::new(2.0, 0.0, 0.0), Vec3::new(3.0, 1.0, 1.0));
    assert!(!a.intersects(&b));
}

#[test]
fn intersects_nested_returns_true() {
    let outer = Aabb3D::from_min_max(Vec3::splat(-2.0), Vec3::splat(2.0));
    let inner = unit_box();
    assert!(outer.intersects(&inner));
    assert!(inner.intersects(&outer));
}

#[test]
fn intersects_identical_returns_true() {
    let a = unit_box();
    assert!(a.intersects(&a));
}

#[test]
fn zero_volume_aabb_behaves() {
    let p = Vec3::new(0.5, 0.5, 0.5);
    let degenerate = Aabb3D::from_min_max(p, p);
    assert!(degenerate.contains_point(p));
    let outer = Aabb3D::from_min_max(Vec3::ZERO, Vec3::ONE);
    assert!(outer.intersects(&degenerate));
    assert!(degenerate.intersects(&outer));
}

#[test]
fn intersects_sphere_tangent_on_face() {
    let a = unit_box();
    let center = Vec3::new(1.5, 0.5, 0.5);
    assert!(a.intersects_sphere(center, 0.5));
    assert!(!a.intersects_sphere(center, 0.49));
}

#[test]
fn intersects_sphere_far_away() {
    let a = unit_box();
    assert!(!a.intersects_sphere(Vec3::splat(100.0), 1.0));
}

#[test]
fn plane_new_signed_distance() {
    let p = Plane::new(Vec3::X, 2.0);
    assert_eq!(p.signed_distance(Vec3::new(5.0, 0.0, 0.0)), 3.0);
    assert_eq!(p.signed_distance(Vec3::new(2.0, 9.0, -4.0)), 0.0);
}

#[test]
fn intersects_sphere_fully_inside() {
    let a = unit_box();
    assert!(a.intersects_sphere(Vec3::splat(0.5), 0.1));
}

#[test]
fn union_of_disjoint_aabbs() {
    let a = Aabb3D::from_min_max(Vec3::ZERO, Vec3::ONE);
    let b = Aabb3D::from_min_max(Vec3::splat(2.0), Vec3::splat(3.0));
    let u = a.union(&b);
    assert_eq!(u.min, Vec3::ZERO);
    assert_eq!(u.max, Vec3::splat(3.0));
}

#[test]
fn merged_with_point_expands_bounds() {
    let a = unit_box();
    let merged = a.merged_with_point(Vec3::new(-1.0, 2.0, 0.5));
    assert_eq!(merged.min, Vec3::new(-1.0, 0.0, 0.0));
    assert_eq!(merged.max, Vec3::new(1.0, 2.0, 1.0));
}

#[test]
fn corners_returns_eight_unique() {
    let a = unit_box();
    let cs = a.corners();
    for i in 0..8 {
        for j in (i + 1)..8 {
            assert_ne!(cs[i], cs[j], "corner {} == corner {}", i, j);
        }
    }
}

#[test]
fn closest_point_inside_returns_self() {
    let a = unit_box();
    let p = Vec3::new(0.3, 0.7, 0.2);
    assert_eq!(a.closest_point(p), p);
}

#[test]
fn closest_point_outside_projects_to_boundary() {
    let a = unit_box();
    let p = Vec3::new(2.0, -1.0, 0.5);
    assert_eq!(a.closest_point(p), Vec3::new(1.0, 0.0, 0.5));
}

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

#[test]
fn plane_signed_distance_sign_convention() {
    let plane = Plane::from_normal_and_point(Vec3::X, Vec3::ZERO);
    assert!(plane.signed_distance(Vec3::new(1.0, 0.0, 0.0)) > 0.0);
    assert!(plane.signed_distance(Vec3::new(-1.0, 0.0, 0.0)) < 0.0);
    assert_eq!(plane.signed_distance(Vec3::ZERO), 0.0);
}
