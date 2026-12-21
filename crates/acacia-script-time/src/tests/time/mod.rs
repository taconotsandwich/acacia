use super::*;

#[test]
fn default_values() {
    let t = TimeSnapshot::default();
    assert_eq!(t.elapsed, 0.0);
    assert_eq!(t.delta_time, 0.0);
    assert_eq!(t.unscaled_elapsed, 0.0);
    assert_eq!(t.unscaled_delta_time, 0.0);
    assert_eq!(t.fixed_delta_time, acacia_ecs::DEFAULT_FIXED_DELTA_SECS);
    assert_eq!(t.frame_count, 0);
}
