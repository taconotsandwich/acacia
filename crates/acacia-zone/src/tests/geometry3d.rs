use acacia_core::Vector3;
use acacia_core::engine::ToScript;
use glam::{Quat, Vec3};

use crate::{Zone3D, ZoneBounds3D, ZoneErrorCode, ZoneGeometry3D, ZoneShape3D};

fn assert_approx(actual: f32, expected: f32, eps: f32) {
    assert!(
        (actual - expected).abs() <= eps,
        "expected {expected} +/- {eps}, got {actual}"
    );
}

fn assert_vec3_approx(actual: Vec3, expected: Vec3, eps: f32) {
    assert!(
        actual.distance(expected) <= eps,
        "expected {expected:?} +/- {eps}, got {actual:?}"
    );
}

#[test]
fn global_ignores_placement_and_projects_inside_everywhere() {
    let geom = ZoneGeometry3D::prepare(
        &ZoneShape3D::Global,
        Vec3::splat(f32::NAN),
        Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
        Vec3::ZERO,
    )
    .unwrap();
    assert_eq!(geom.bounds(), None);

    let p = Vec3::new(1.0, -2.0, 3.5);
    let proj = geom.project(p);
    assert!(proj.inside);
    assert_eq!(proj.point, p);
    assert_eq!(proj.distance, 0.0);
}

#[test]
fn box_sphere_capsule_and_cylinder_project_correctly() {
    // Non-unit finite quaternion is normalized during preparation.
    let unnormalized = Quat::from_xyzw(0.0, 3.0, 0.0, 3.0); // 90 deg around Y (scaled by ~4.24)
    let box_geom = ZoneGeometry3D::prepare(
        &ZoneShape3D::Box {
            size: Vector3::new(4.0, 2.0, 2.0),
        },
        Vec3::new(1.0, 2.0, 3.0),
        unnormalized,
        Vec3::new(-1.0, 1.0, 2.0),
    )
    .unwrap();
    // Scaled extents in local: X=4 (half 2), Y=2 (half 1), Z=4 (half 2).
    // Rotated 90 deg around Y keeps symmetric world half-extents (2, 1, 2).
    let expected_bounds = ZoneBounds3D::new(Vec3::new(-1.0, 1.0, 1.0), Vec3::new(3.0, 3.0, 5.0));
    let bounds = box_geom.bounds().unwrap();
    assert_vec3_approx(bounds.min, expected_bounds.min, 1e-4);
    assert_vec3_approx(bounds.max, expected_bounds.max, 1e-4);
    assert!(box_geom.project(Vec3::new(2.5, 2.0, 4.0)).inside);

    let cyl = ZoneGeometry3D::prepare(
        &ZoneShape3D::Cylinder {
            radius: 1.0,
            half_height: 2.0,
        },
        Vec3::ZERO,
        Quat::IDENTITY,
        Vec3::new(2.0, 1.5, -3.0),
    )
    .unwrap();
    // Scaled cylinder: radius = 1 * max(2, 3) = 3, half_height = 2 * 1.5 = 3.
    let cap_top = cyl.project(Vec3::new(1.0, 5.0, 0.0));
    assert!(!cap_top.inside);
    assert_vec3_approx(cap_top.point, Vec3::new(1.0, 3.0, 0.0), 1e-4);
    assert_approx(cap_top.distance, 2.0, 1e-4);

    let rim = cyl.project(Vec3::new(5.0, 4.0, 0.0));
    assert!(!rim.inside);
    assert_vec3_approx(rim.point, Vec3::new(3.0, 3.0, 0.0), 1e-4);
    assert_approx(rim.distance, 5.0_f32.sqrt(), 1e-4);

    let cap = ZoneGeometry3D::prepare(
        &ZoneShape3D::Capsule {
            radius: 1.0,
            half_height: 0.0,
        },
        Vec3::ZERO,
        Quat::IDENTITY,
        Vec3::new(0.5, 5.0, 2.0),
    )
    .unwrap();
    // Half-height 0 behaves as a sphere of radius 1 * max(0.5, 2.0) = 2.0.
    let sphere_proj = cap.project(Vec3::new(0.0, 5.0, 0.0));
    assert!(!sphere_proj.inside);
    assert_vec3_approx(sphere_proj.point, Vec3::new(0.0, 2.0, 0.0), 1e-4);
    assert_approx(sphere_proj.distance, 3.0, 1e-4);
}

#[test]
fn convex_hull_supports_interior_points_and_mirrored_scale() {
    let shape = ZoneShape3D::ConvexHull {
        points: vec![
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(2.0, 0.0, 0.0),
            Vector3::new(0.0, 2.0, 0.0),
            Vector3::new(0.0, 0.0, 2.0),
            // Interior point should be accepted seamlessly.
            Vector3::new(0.25, 0.25, 0.25),
        ],
    };
    let geom = ZoneGeometry3D::prepare(&shape, Vec3::ZERO, Quat::IDENTITY, Vec3::new(-1.0, 1.0, 1.0)).unwrap();
    assert!(geom.project(Vec3::new(-0.25, 0.25, 0.25)).inside);
    let out = geom.project(Vec3::new(1.0, 0.25, 0.25));
    assert!(!out.inside);
    assert_vec3_approx(out.point, Vec3::new(0.0, 0.25, 0.25), 1e-4);
    assert_approx(out.distance, 1.0, 1e-4);
}

#[test]
fn invalid_3d_shapes_coplanar_hulls_and_bad_transforms_are_rejected() {
    let invalid_shapes = [
        ZoneShape3D::Box {
            size: Vector3::new(1.0, 0.0, 1.0),
        },
        ZoneShape3D::Sphere { radius: -1.0 },
        ZoneShape3D::Capsule {
            radius: 0.0,
            half_height: 1.0,
        },
        ZoneShape3D::Capsule {
            radius: 1.0,
            half_height: -0.01,
        },
        ZoneShape3D::Cylinder {
            radius: 1.0,
            half_height: 0.0,
        },
        ZoneShape3D::ConvexHull {
            points: vec![Vector3::ZERO, Vector3::UNIT_X, Vector3::UNIT_Y],
        },
        // Coplanar quad (zero 3D volume)
        ZoneShape3D::ConvexHull {
            points: vec![
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(1.0, 0.0, 0.0),
                Vector3::new(1.0, 1.0, 0.0),
                Vector3::new(0.0, 1.0, 0.0),
            ],
        },
        // Collinear line
        ZoneShape3D::ConvexHull {
            points: vec![
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(1.0, 1.0, 1.0),
                Vector3::new(2.0, 2.0, 2.0),
                Vector3::new(3.0, 3.0, 3.0),
            ],
        },
    ];
    for shape in invalid_shapes {
        let err = shape.validate().unwrap_err();
        assert_eq!(err.code, ZoneErrorCode::InvalidShape, "{shape:?}");
    }

    assert_eq!(
        ZoneGeometry3D::prepare(
            &ZoneShape3D::Sphere { radius: 1.0 },
            Vec3::ZERO,
            Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
            Vec3::ONE
        )
        .unwrap_err()
        .code,
        ZoneErrorCode::InvalidTransform
    );
    assert_eq!(
        ZoneGeometry3D::prepare(
            &ZoneShape3D::Cylinder {
                radius: 1.0,
                half_height: 1.0
            },
            Vec3::ZERO,
            Quat::IDENTITY,
            Vec3::new(1.0, 0.0, 1.0)
        )
        .unwrap_err()
        .code,
        ZoneErrorCode::InvalidTransform
    );

    let bad_zone = Zone3D {
        weight: f32::NAN,
        ..Zone3D::default()
    };
    assert_eq!(bad_zone.validate().unwrap_err().code, ZoneErrorCode::InvalidValue);
}

#[test]
fn rays_respect_surface_distance_range_and_solid_interiors() {
    let geometry = ZoneGeometry3D::prepare(
        &ZoneShape3D::Sphere { radius: 2.0 },
        Vec3::new(2.0, 0.0, 0.0),
        Quat::IDENTITY,
        Vec3::ONE,
    )
    .unwrap();
    let origin = Vec3::new(-5.0, 0.0, 0.0);
    assert_eq!(geometry.ray_toi(origin, Vec3::X, 6.0, true), Some(5.0));
    assert_eq!(geometry.ray_toi(origin, Vec3::X, 4.0, true), None);
    assert_eq!(geometry.ray_toi(origin, Vec3::Y, 10.0, true), None);
    let inside = Vec3::new(2.0, 0.0, 0.0);
    assert_eq!(geometry.ray_toi(inside, Vec3::X, 3.0, true), Some(0.0));
    assert_eq!(geometry.ray_toi(inside, Vec3::X, 3.0, false), Some(2.0));
}

#[test]
fn hull_validation_uses_edges_independently_of_the_coordinate_origin() {
    let vertices = [
        Vec3::new(1.0, 1.0, 1.0),
        Vec3::new(-1.0, -1.0, -1.0),
        Vec3::new(1.0, -1.0, -1.0),
        Vec3::new(-1.0, 1.0, -1.0),
    ];
    for offset in [Vec3::ZERO, Vec3::new(7.0, 5.0, 3.0)] {
        let shape = ZoneShape3D::ConvexHull {
            points: vertices.iter().map(|point| (*point + offset).to_script()).collect(),
        };
        let geometry = ZoneGeometry3D::prepare(&shape, Vec3::ZERO, Quat::IDENTITY, Vec3::ONE).unwrap();
        assert!(geometry.project(Vec3::new(0.0, 0.0, -0.5) + offset).inside);
    }
}
