use super::*;

#[test]
fn remaining_distance_sums_remaining_2d_segments() {
    let agent = NavMeshAgent2D {
        state: acacia_navigation::agent::NavAgentState {
            path: acacia_navigation::engine::nav_path(
                vec![
                    Vector2::ZERO,
                    Vector2::new(3.0, 0.0),
                    Vector2::new(3.0, 4.0),
                    Vector2::new(6.0, 8.0),
                ],
                true,
                12.0,
            ),
            waypoint_index: 1,
            ..Default::default()
        },
        ..Default::default()
    };

    assert!((agent.remaining_distance() - 9.0).abs() < 1e-5);
}

#[test]
fn path_state_methods_follow_destination_and_path() {
    let mut agent = NavMeshAgent2D::default();
    assert!(!agent.has_path());
    assert!(!agent.path_pending());

    agent.set_destination(Vector2::UNIT_X).unwrap();
    assert!(!agent.has_path());
    assert!(agent.path_pending());

    agent.state.path = acacia_navigation::engine::nav_path(vec![Vector2::ZERO, Vector2::UNIT_X], true, 1.0);
    assert!(agent.has_path());
    assert!(!agent.path_pending());

    agent.state.path = NavPath2D::empty();
    agent.state.has_reached = true;
    assert!(!agent.path_pending());
}

#[test]
fn move_by_queues_offset_without_clearing_destination_or_path() {
    let mut agent = NavMeshAgent2D::default();
    agent.set_destination(Vector2::new(10.0, 2.0)).unwrap();
    agent.state.path = acacia_navigation::engine::nav_path(vec![Vector2::ZERO, Vector2::new(10.0, 2.0)], true, 10.2);

    agent.move_by(Vector2::new(1.5, -0.5)).unwrap();
    agent.move_by(Vector2::new(0.5, 2.5)).unwrap();
    assert_eq!(
        agent.move_by(Vector2::new(f32::NAN, 1.0)),
        Err(NavAgentError::NotFinite("delta"))
    );

    assert_eq!(agent.destination(), Some(Vector2::new(10.0, 2.0)));
    assert!(agent.has_path());
    assert_eq!(agent.state.take_pending_move(), Vector2::new(2.0, 2.0));
    assert_eq!(agent.state.take_pending_move(), Vector2::ZERO);
}
