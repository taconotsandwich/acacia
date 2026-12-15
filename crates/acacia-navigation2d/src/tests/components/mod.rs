use super::*;

#[test]
fn remaining_distance_sums_remaining_2d_segments() {
    let agent = NavMeshAgent2D {
        state: acacia_navigation::agent::NavAgentState {
            path: NavPath2D::new(
                vec![
                    Vec2::ZERO,
                    Vec2::new(3.0, 0.0),
                    Vec2::new(3.0, 4.0),
                    Vec2::new(6.0, 8.0),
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

    agent.set_destination(Vec2::X);
    assert!(!agent.has_path());
    assert!(agent.path_pending());

    agent.state.path = NavPath2D::new(vec![Vec2::ZERO, Vec2::X], true, 1.0);
    assert!(agent.has_path());
    assert!(!agent.path_pending());

    agent.state.path = NavPath2D::empty();
    agent.state.has_reached = true;
    assert!(!agent.path_pending());
}

#[test]
fn move_by_queues_offset_without_clearing_destination_or_path() {
    let mut agent = NavMeshAgent2D::default();
    agent.set_destination(Vec2::new(10.0, 2.0));
    agent.state.path = NavPath2D::new(vec![Vec2::ZERO, Vec2::new(10.0, 2.0)], true, 10.2);

    agent.move_by(Vec2::new(1.5, -0.5));
    agent.move_by(Vec2::new(0.5, 2.5));
    agent.move_by(Vec2::new(f32::NAN, 1.0));

    assert_eq!(agent.destination(), Some(Vec2::new(10.0, 2.0)));
    assert!(agent.has_path());
    assert_eq!(agent.state.take_pending_move(), Vec2::new(2.0, 2.0));
    assert_eq!(agent.state.take_pending_move(), Vec2::ZERO);

    agent.move_by(Vec2::new(3.0, 4.0));
    agent.warp(Vec2::ZERO);
    assert_eq!(agent.state.take_pending_move(), Vec2::ZERO);
}
