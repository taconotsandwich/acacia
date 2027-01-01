use super::*;
use acacia_core::Vector3;
use acacia_core::engine::ToScript;

#[test]
fn push_circle_xz_has_one_line_per_segment() {
    let mut output = Vec::new();
    push_circle_xz(Vec3::ZERO, 1.0, 12, [1.0; 4], &mut output);
    assert_eq!(output.len(), 12);
}

#[test]
fn push_circle_xz_zero_segments_emits_nothing() {
    let mut output = Vec::new();
    push_circle_xz(Vec3::ZERO, 1.0, 0, [1.0; 4], &mut output);
    assert!(output.is_empty());
}

#[test]
fn next_waypoint_returns_destination_when_path_empty() {
    let mut agent = NavMeshAgent3D::default();
    agent.set_destination(Vector3::new(5.0, 0.0, 0.0)).unwrap();
    assert_eq!(
        next_waypoint(&agent, Vector3::ZERO),
        Some(Vec3::new(5.0, 0.0, 0.0)).to_script()
    );
}

#[test]
fn push_obstacle_carve_box_emits_four_lines() {
    let mut output = Vec::new();
    push_obstacle_carve(
        Vec3::ZERO,
        &ObstacleShape3D::Box {
            half_extents: Vector3::splat(1.0),
        },
        0.5,
        &mut output,
    );
    assert_eq!(output.len(), 4);
}

#[test]
fn push_obstacle_carve_cylinder_emits_ring_segments() {
    let mut output = Vec::new();
    push_obstacle_carve(
        Vec3::ZERO,
        &ObstacleShape3D::Cylinder {
            radius: 1.0,
            height: 2.0,
        },
        0.5,
        &mut output,
    );
    assert_eq!(output.len(), OBSTACLE_RING_SEGMENTS);
}
