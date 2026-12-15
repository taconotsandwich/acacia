use glam::{Vec2, Vec3};

use super::*;

#[test]
fn path_pending_is_false_once_destination_is_reached() {
    let mut state = NavAgentState::<Vec3>::default();
    assert!(!state.has_path());
    assert!(!state.path_pending());

    assert!(state.set_destination(Vec3::X));
    assert!(state.path_pending());

    state.path = NavPath::new(vec![Vec3::ZERO, Vec3::X], true, 1.0);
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
    let mut state = NavAgentState::<Vec3>::default();
    state.set_destination(Vec3::new(10.0, 0.0, 0.0));
    state.path = NavPath::new(vec![Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0)], true, 10.0);

    state.move_by(Vec3::new(1.0, 0.0, -2.0));
    state.move_by(Vec3::new(0.5, 2.0, 1.0));
    state.move_by(Vec3::new(f32::NAN, 0.0, 0.0));
    state.move_by(Vec3::new(0.0, f32::INFINITY, 0.0));

    assert_eq!(state.destination(), Some(Vec3::new(10.0, 0.0, 0.0)));
    assert!(state.has_path());
    assert_eq!(state.take_pending_move(), Vec3::new(1.5, 2.0, -1.0));
    assert_eq!(state.take_pending_move(), Vec3::ZERO);
}
