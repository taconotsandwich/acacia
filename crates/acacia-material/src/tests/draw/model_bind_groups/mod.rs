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
