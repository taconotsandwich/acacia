use glam::{Mat4, Vec3};

use super::*;

fn at(x: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, 0.0, 0.0))
}

#[test]
fn an_entity_first_drawn_has_no_motion() {
    let motion = ModelMotion::new(at(1.0), 1);
    assert!(!motion.is_moving());
    assert_eq!(
        motion.matrices(),
        [at(1.0).to_cols_array(), at(1.0).to_cols_array()]
    );
}

#[test]
fn the_next_frame_moves_from_the_matrix_of_the_frame_before() {
    let moved = ModelMotion::new(at(1.0), 1).drawn(at(2.0), 2);
    assert!(moved.is_moving());
    assert_eq!(
        moved.matrices(),
        [at(2.0).to_cols_array(), at(1.0).to_cols_array()]
    );
    assert!(!moved.drawn(at(2.0), 3).is_moving());
}

#[test]
fn a_later_camera_of_the_frame_keeps_the_previous_matrix() {
    let first = ModelMotion::new(at(1.0), 1).drawn(at(2.0), 2);
    assert_eq!(first.drawn(at(2.0), 2), first);
}

#[test]
fn an_entity_not_drawn_the_frame_before_has_no_motion() {
    let returned = ModelMotion::new(at(1.0), 1).drawn(at(5.0), 3);
    assert!(!returned.is_moving());
    assert_eq!(returned.frame, 3);
}

#[test]
fn a_binding_stays_for_the_frame_after_it_was_last_drawn() {
    let motion = ModelMotion::new(at(1.0), 4);
    assert!(!motion.is_stale(4));
    assert!(!motion.is_stale(5));
    assert!(motion.is_stale(6));
}

#[test]
fn teleport_removes_the_jump_but_keeps_later_motion() {
    let previous = ModelMotion::new(at(1.0), 1);
    let teleported = previous.teleported(at(10.0), 2);
    let moved_after = teleported.drawn(at(11.0), 2);
    assert_eq!(moved_after.previous, at(10.0));
    assert!(moved_after.is_moving());
    assert_eq!(moved_after.drawn(at(11.0), 2), moved_after);
    assert!(!moved_after.drawn(at(11.0), 3).is_moving());
}

#[test]
fn a_teleport_does_not_bridge_a_visibility_gap() {
    let previous = ModelMotion::new(at(1.0), 1);
    let returned = previous.teleported(at(10.0), 3).drawn(at(11.0), 3);
    assert_eq!(returned.previous, at(11.0));
    assert!(!returned.is_moving());
}
