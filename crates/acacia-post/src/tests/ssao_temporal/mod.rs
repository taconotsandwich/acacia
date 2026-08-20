
use super::*;
use glam::Vec3;

#[test]
fn build_state_defaults_to_no_history() {
    let state = SsaoTemporalState::new();
    let bs = state.build_state();
    assert!(!bs.has_history);
    assert_eq!(bs.width, 0);
    assert_eq!(bs.height, 0);
}

#[test]
fn record_history_sets_flag_and_matrix() {
    let state = SsaoTemporalState::new();
    let m = Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0));
    state.record_history(m);
    assert!(state.build_state().has_history);
    assert_eq!(state.prev_view_proj(), m);
}
