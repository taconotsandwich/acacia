use super::*;
use acacia_core::Vector3;

#[test]
fn box_footprint_has_four_segments() {
    let segments = footprint_segments(
        Vec3::ZERO,
        &ObstacleShape3D::Box {
            half_extents: Vector3::splat(1.0),
        },
    );
    assert_eq!(segments.len(), 4);
}

#[test]
fn cylinder_footprint_uses_radius_for_both_axes() {
    let segments = footprint_segments(
        Vec3::new(2.0, 0.0, 3.0),
        &ObstacleShape3D::Cylinder {
            radius: 0.5,
            height: 2.0,
        },
    );
    assert_eq!(segments.len(), 4);
    let (start, end) = segments[0];
    assert!((start.x - 1.5).abs() < 1e-5);
    assert!((end.x - 2.5).abs() < 1e-5);
}
