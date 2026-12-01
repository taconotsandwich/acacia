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
