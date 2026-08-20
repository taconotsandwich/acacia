use super::*;

#[test]
fn audio_state_construction() {
    let (tx, _rx) = crossbeam_channel::unbounded();
    let state = AudioState {
        command_tx: tx,
        voice_pool: VoicePool::new(64),
        tracked_audio_sources: HashMap::new(),
    };
    assert_eq!(state.voice_pool.virtual_count(), 0);
    assert!(state.tracked_audio_sources.is_empty());
}

#[test]
fn velocity_first_observation_is_zero() {
    let v = velocity_from_delta(None, Vec3::new(5.0, 0.0, 0.0), 0.1);
    assert_eq!(v, Vec3::ZERO);
}

#[test]
fn velocity_from_continuous_motion_is_nonzero() {
    let v = velocity_from_delta(Some(Vec3::ZERO), Vec3::new(2.0, 0.0, 0.0), 0.5);
    assert_eq!(v, Vec3::new(4.0, 0.0, 0.0));
}

#[test]
fn velocity_teleport_is_zero() {
    let v = velocity_from_delta(Some(Vec3::ZERO), Vec3::new(150.0, 0.0, 0.0), 0.1);
    assert_eq!(v, Vec3::ZERO);
}

#[test]
fn velocity_tiny_dt_is_zero() {
    let v = velocity_from_delta(Some(Vec3::ZERO), Vec3::new(1.0, 0.0, 0.0), 0.0);
    assert_eq!(v, Vec3::ZERO);
}
