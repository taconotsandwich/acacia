use acacia_navigation::agent::NavAgentState;

use super::*;

#[test]
fn set_destination_writes_field() {
    let mut agent = NavMeshAgent3D::default();
    let target = Vector3::new(1.0, 0.0, 2.0);
    assert!(agent.set_destination(target));
    assert_eq!(agent.destination(), Some(target));
    assert!(!agent.set_destination(target));
}

#[test]
fn set_destination_clears_cached_path() {
    let mut agent = NavMeshAgent3D {
        state: NavAgentState {
            path: NavPath3D::new(vec![Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0)], true, 1.0),
            waypoint_index: 1,
            has_reached: true,
            ..Default::default()
        },
        ..Default::default()
    };
    agent.set_destination(Vector3::new(5.0, 0.0, 5.0));
    assert!(agent.path().is_empty());
    assert_eq!(agent.state.waypoint_index, 0);
    assert!(!agent.has_reached_destination());
}

#[test]
fn reset_path_clears_destination() {
    let mut agent = NavMeshAgent3D::default();
    agent.set_destination(Vector3::new(3.0, 0.0, 4.0));
    agent.reset_path();
    assert!(agent.destination().is_none());
    assert!(agent.path().is_empty());
    assert!(!agent.has_reached_destination());
    assert_eq!(agent.velocity(), Vector3::ZERO);
}

#[test]
fn warp_clears_path_and_destination() {
    let mut agent = NavMeshAgent3D::default();
    agent.set_destination(Vector3::new(10.0, 0.0, 0.0));
    agent.state.path = NavPath3D::new(vec![Vector3::ZERO, Vector3::new(10.0, 0.0, 0.0)], true, 10.0);
    agent.state.waypoint_index = 0;
    agent.on_off_mesh_link = true;
    agent.state.velocity = Vector3::new(1.0, 0.0, 0.0);
    agent.state.preferred_velocity = Vector3::new(1.0, 0.0, 0.0);
    agent.current_off_mesh_link = Some(crate::off_mesh_link::OffMeshLink::default());
    agent.warp(Vector3::new(50.0, 0.0, 50.0));
    assert!(agent.destination().is_none());
    assert!(agent.path().is_empty());
    assert!(!agent.is_on_off_mesh_link());
    assert_eq!(agent.velocity(), Vector3::ZERO);
    assert_eq!(agent.desired_velocity(), Vector3::ZERO);
    assert!(agent.current_off_mesh_link().is_none());
}

#[test]
fn complete_off_mesh_link_clears_flag() {
    let mut agent = NavMeshAgent3D {
        on_off_mesh_link: true,
        current_off_mesh_link: Some(crate::off_mesh_link::OffMeshLink::default()),
        ..Default::default()
    };
    agent.complete_off_mesh_link();
    assert!(!agent.is_on_off_mesh_link());
    assert!(agent.current_off_mesh_link().is_none());
}

#[test]
fn default_radius_is_humanoid() {
    let agent = NavMeshAgent3D::default();
    assert!((agent.radius - 0.5).abs() < 1e-6);
}

#[test]
fn desired_velocity_defaults_zero() {
    let agent = NavMeshAgent3D::default();
    assert_eq!(agent.desired_velocity(), Vector3::ZERO);
}

#[test]
fn remaining_distance_sums_remaining_segments() {
    let mut agent = NavMeshAgent3D {
        state: NavAgentState {
            path: NavPath3D::new(
                vec![
                    Vector3::new(0.0, 0.0, 0.0),
                    Vector3::new(3.0, 0.0, 0.0),
                    Vector3::new(3.0, 0.0, 4.0),
                ],
                true,
                7.0,
            ),
            ..Default::default()
        },
        ..Default::default()
    };
    agent.state.waypoint_index = 0;
    assert!((agent.remaining_distance() - 7.0).abs() < 1e-5);
    agent.state.waypoint_index = 1;
    assert!((agent.remaining_distance() - 4.0).abs() < 1e-5);
}

#[test]
fn remaining_distance_empty_path_is_zero() {
    let agent = NavMeshAgent3D::default();
    assert_eq!(agent.remaining_distance(), 0.0);
}

#[test]
fn path_state_methods_follow_destination_and_path() {
    let mut agent = NavMeshAgent3D::default();
    assert!(!agent.has_path());
    assert!(!agent.path_pending());

    agent.set_destination(Vector3::UNIT_X);
    assert!(!agent.has_path());
    assert!(agent.path_pending());

    agent.state.path = NavPath3D::new(vec![Vector3::ZERO, Vector3::UNIT_X], true, 1.0);
    assert!(agent.has_path());
    assert!(!agent.path_pending());

    agent.state.path = NavPath3D::empty();
    agent.state.has_reached = true;
    assert!(!agent.path_pending());
}

#[test]
fn move_by_queues_offset_without_clearing_destination_or_path() {
    let mut agent = NavMeshAgent3D::default();
    agent.set_destination(Vector3::new(10.0, 0.0, 4.0));
    agent.state.path = NavPath3D::new(vec![Vector3::ZERO, Vector3::new(10.0, 0.0, 4.0)], true, 10.77);

    agent.move_by(Vector3::new(1.0, 0.5, -2.0));
    agent.move_by(Vector3::new(0.5, -0.5, 3.0));
    agent.move_by(Vector3::new(0.0, f32::NAN, 0.0));

    assert_eq!(agent.destination(), Some(Vector3::new(10.0, 0.0, 4.0)));
    assert!(agent.has_path());
    assert_eq!(agent.state.take_pending_move(), Vector3::new(1.5, 0.0, 1.0));
    assert_eq!(agent.state.take_pending_move(), Vector3::ZERO);

    agent.move_by(Vector3::new(2.0, 0.0, 0.0));
    agent.warp(Vector3::ZERO);
    assert_eq!(agent.state.take_pending_move(), Vector3::ZERO);
}
