use super::*;

fn polygon_aabb(poly: &[Vec2]) -> (Vec2, Vec2) {
    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = Vec2::splat(f32::NEG_INFINITY);
    for v in poly {
        min = min.min(*v);
        max = max.max(*v);
    }
    (min, max)
}

#[test]
fn box_footprint_expanded_by_agent_radius_has_correct_aabb() {
    // 2x2 box centered at origin (half-extents (1,?,1)), agent radius 0.5
    // => expanded footprint AABB is (-1.5, -1.5) .. (1.5, 1.5).
    let volumes = obstacle_footprint(
        &ObstacleShape3D::Box {
            half_extents: Vec3::new(1.0, 1.0, 1.0),
        },
        Vec3::ZERO,
        Quat::IDENTITY,
        0.5,
    );
    assert_eq!(volumes.len(), 1);
    let (mn, mx) = polygon_aabb(&volumes[0].footprint_xz);
    let eps = 1e-4_f32;
    assert!((mn.x + 1.5).abs() < eps, "min x expected -1.5 got {}", mn.x);
    assert!((mn.y + 1.5).abs() < eps, "min z expected -1.5 got {}", mn.y);
    assert!((mx.x - 1.5).abs() < eps, "max x expected 1.5 got {}", mx.x);
    assert!((mx.y - 1.5).abs() < eps, "max z expected 1.5 got {}", mx.y);
    // Y extent of an axis-aligned box centered at origin with half-Y=1
    // is exactly [-1, 1].
    assert!(
        (volumes[0].y_min + 1.0).abs() < eps,
        "y_min {}",
        volumes[0].y_min
    );
    assert!(
        (volumes[0].y_max - 1.0).abs() < eps,
        "y_max {}",
        volumes[0].y_max
    );
}

#[test]
fn cylinder_footprint_is_16_gon() {
    // Cylinder radius 1.0 expanded by 0.5 => 16-vertex polygon at
    // approximate world-space radius 1.5 from the center.
    let volumes = obstacle_footprint(
        &ObstacleShape3D::Cylinder {
            radius: 1.0,
            height: 2.0,
        },
        Vec3::new(2.0, 0.0, 3.0),
        Quat::IDENTITY,
        0.5,
    );
    assert_eq!(volumes.len(), 1);
    let poly = &volumes[0].footprint_xz;
    assert_eq!(poly.len(), 16);
    for v in poly {
        let d = (*v - Vec2::new(2.0, 3.0)).length();
        assert!(
            (d - 1.5).abs() < 1e-4,
            "vertex at distance {} expected 1.5",
            d
        );
    }
    // Cylinder height 2.0 centered on pos.y=0 => Y extent [-1, 1].
    assert!(
        (volumes[0].y_min + 1.0).abs() < 1e-4,
        "y_min {}",
        volumes[0].y_min
    );
    assert!(
        (volumes[0].y_max - 1.0).abs() < 1e-4,
        "y_max {}",
        volumes[0].y_max
    );
}

#[test]
fn box_footprint_with_zero_radius_collapses_to_rectangle_corners() {
    let volumes = obstacle_footprint(
        &ObstacleShape3D::Box {
            half_extents: Vec3::new(2.0, 1.0, 1.0),
        },
        Vec3::new(5.0, 0.0, 7.0),
        Quat::IDENTITY,
        0.0,
    );
    let (mn, mx) = polygon_aabb(&volumes[0].footprint_xz);
    assert!((mn.x - 3.0).abs() < 1e-4);
    assert!((mx.x - 7.0).abs() < 1e-4);
    assert!((mn.y - 6.0).abs() < 1e-4);
    assert!((mx.y - 8.0).abs() < 1e-4);
}

#[test]
fn box_footprint_rotates_with_quat() {
    // Rotate a 4x2 box (half-extents (2,?,1)) by 90 degrees about Y.
    // With agent_radius=0 the AABB should swap extents.
    let rot = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
    let volumes = obstacle_footprint(
        &ObstacleShape3D::Box {
            half_extents: Vec3::new(2.0, 1.0, 1.0),
        },
        Vec3::ZERO,
        rot,
        0.0,
    );
    let (mn, mx) = polygon_aabb(&volumes[0].footprint_xz);
    // After 90-deg yaw the box's x-extent becomes z-extent.
    // Allow small slack for floating-point rotation precision.
    assert!((mx.x - 1.0).abs() < 1e-4, "max x {}", mx.x);
    assert!((mn.x + 1.0).abs() < 1e-4, "min x {}", mn.x);
    assert!((mx.y - 2.0).abs() < 1e-4, "max z {}", mx.y);
    assert!((mn.y + 2.0).abs() < 1e-4, "min z {}", mn.y);
}
