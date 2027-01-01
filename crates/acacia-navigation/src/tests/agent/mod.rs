use acacia_core::{Vector2, Vector3};

use super::*;

#[test]
fn path_pending_is_false_once_destination_is_reached() {
    let mut state = NavAgentState::<Vector3>::default();
    assert!(!state.has_path());
    assert!(!state.path_pending());

    assert!(state.set_destination(Vector3::UNIT_X).unwrap());
    assert!(state.path_pending());

    state.path = NavPath::new(vec![Vector3::ZERO, Vector3::UNIT_X], true, 1.0);
    assert!(state.has_path());
    assert!(!state.path_pending());

    state.path = NavPath::empty();
    state.has_reached = true;
    assert!(!state.path_pending());
}

#[test]
fn remaining_distance_sums_from_current_waypoint_index() {
    let state = NavAgentState {
        path: NavPath::new(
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
    };

    assert!((state.remaining_distance() - 9.0).abs() < 1e-5);
}

#[test]
fn shortest_angle_delta_and_step_wrap_across_pi() {
    let target = -std::f32::consts::FRAC_PI_4 * 3.0;
    let current = std::f32::consts::FRAC_PI_4 * 3.0;
    let delta = shortest_angle_delta(current, target);
    assert!((delta - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
    let stepped = step_angle_toward(current, target, 0.2);
    assert!((stepped - (current + 0.2)).abs() < 1e-5);
}

#[test]
fn move_by_accumulates_finite_deltas_without_clearing_path() {
    let mut state = NavAgentState::<Vector3>::default();
    state.set_destination(Vector3::new(10.0, 0.0, 0.0)).unwrap();
    state.path = NavPath::new(vec![Vector3::ZERO, Vector3::new(10.0, 0.0, 0.0)], true, 10.0);

    state.move_by(Vector3::new(1.0, 0.0, -2.0)).unwrap();
    state.move_by(Vector3::new(0.5, 2.0, 1.0)).unwrap();
    for delta in [Vector3::new(f32::NAN, 0.0, 0.0), Vector3::new(0.0, f32::INFINITY, 0.0)] {
        assert_eq!(state.move_by(delta), Err(NavAgentError::NotFinite("delta")));
    }

    assert_eq!(state.destination(), Some(Vector3::new(10.0, 0.0, 0.0)));
    assert!(state.has_path());
    assert_eq!(state.take_pending_move(), Vector3::new(1.5, 2.0, -1.0));
    assert_eq!(state.take_pending_move(), Vector3::ZERO);
}

#[test]
fn a_destination_that_is_not_finite_is_refused() {
    let mut state = NavAgentState::<Vector2>::default();
    state.set_destination(Vector2::UNIT_X).unwrap();

    assert_eq!(
        state.set_destination(Vector2::new(f32::NAN, 0.0)),
        Err(NavAgentError::NotFinite("target"))
    );
    assert_eq!(state.destination(), Some(Vector2::UNIT_X));
}

#[test]
fn reset_motion_forgets_where_the_agent_was_going() {
    let mut state = NavAgentState::<Vector2>::default();
    state.set_destination(Vector2::UNIT_X).unwrap();
    state.path = NavPath::new(vec![Vector2::ZERO, Vector2::UNIT_X], true, 1.0);
    state.waypoint_index = 1;
    state.velocity = Vector2::UNIT_Y;
    state.preferred_velocity = Vector2::UNIT_Y;
    state.move_by(Vector2::UNIT_X).unwrap();

    state.reset_motion();

    assert_eq!(state.destination(), None);
    assert!(!state.has_path());
    assert_eq!(state.waypoint_index, 0);
    assert_eq!(state.velocity, Vector2::ZERO);
    assert_eq!(state.preferred_velocity, Vector2::ZERO);
    assert_eq!(state.take_pending_move(), Vector2::ZERO);
}
