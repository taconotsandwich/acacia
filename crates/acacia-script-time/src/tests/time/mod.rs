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
    assert_eq!(t.scale, 1.0);
    assert!(!t.paused);
}

#[test]
fn a_snapshot_carries_the_game_clock_scale_and_pause() {
    let mut time = acacia_app::engine::TimeState::new().into_time();
    time.set_time_scale(0.25).unwrap();
    time.set_paused(true);
    let snapshot = TimeSnapshot::from_time(&time);
    assert_eq!((snapshot.scale, snapshot.paused), (0.25, true));
    let restored = snapshot.to_time();
    assert_eq!((restored.time_scale(), restored.paused()), (0.25, true));
}

#[test]
fn a_scale_time_refuses_leaves_the_restored_clock_at_normal_speed() {
    let restored = TimeSnapshot {
        scale: f32::NAN,
        ..Default::default()
    }
    .to_time();
    assert_eq!(restored.time_scale(), 1.0);
}
