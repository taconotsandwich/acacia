use super::*;
use acacia_audio_core::AudioBusId;
use glam::Vec3;

mod storage;

fn make_voice_at(position: Vec3, priority: u8) -> VirtualVoice {
    VirtualVoice {
        id: AudioVoiceId::from_raw(0), // will be overwritten by allocate
        position,
        velocity: Vec3::ZERO,
        volume: 1.0,
        playback_rate: 1.0,
        pan: 0.0,
        priority,
        protected: false,
        min_distance: 1.0,
        max_distance: 100.0,
        attenuation_model: acacia_audio_spatial::PreparedAttenuation::default(),
        state: AudioPlaybackState::Playing,
        bus: AudioBusId::from_raw(1),
        playback_position: 0,
    }
}

#[test]
fn allocate_returns_unique_ids() {
    let mut pool = VoicePool::new(4);
    let id1 = pool.allocate(make_voice_at(Vec3::ZERO, 128)).unwrap();
    let id2 = pool.allocate(make_voice_at(Vec3::ZERO, 128)).unwrap();
    assert_ne!(id1, id2);
}

#[test]
fn free_removes_voice() {
    let mut pool = VoicePool::new(4);
    let id = pool.allocate(make_voice_at(Vec3::ZERO, 128)).unwrap();
    assert_eq!(pool.virtual_count(), 1);
    pool.free(id);
    assert_eq!(pool.virtual_count(), 0);
}

#[test]
fn max_virtual_voices_cap_enforced() {
    let mut pool = VoicePool::new(4);
    pool.max_virtual_voices = 4;

    // Fill the pool to capacity
    for i in 0..4 {
        pool.allocate(make_voice_at(Vec3::new(i as f32, 0.0, 0.0), 128))
            .unwrap();
    }
    assert_eq!(pool.virtual_count(), 4);

    // Allocating one more with higher priority should evict one
    pool.allocate(make_voice_at(Vec3::new(100.0, 0.0, 0.0), 200)).unwrap();
    assert_eq!(pool.virtual_count(), 4); // Still at cap, not over
}

#[test]
fn max_virtual_voices_rejects_lower_priority() {
    let mut pool = VoicePool::new(4);
    pool.max_virtual_voices = 2;

    pool.allocate(make_voice_at(Vec3::ZERO, 100)).unwrap();
    pool.allocate(make_voice_at(Vec3::ZERO, 200)).unwrap();
    assert_eq!(pool.virtual_count(), 2);

    // Incoming voice with priority <= min existing (100) should be rejected
    let result = pool.allocate(make_voice_at(Vec3::ZERO, 50));
    assert!(
        matches!(result, Err(AudioError::NoVoiceSlot)),
        "lower priority voice should be rejected"
    );
    assert_eq!(pool.virtual_count(), 2);

    // Equal priority should also be rejected
    let result = pool.allocate(make_voice_at(Vec3::ZERO, 100));
    assert!(
        matches!(result, Err(AudioError::NoVoiceSlot)),
        "equal priority voice should be rejected"
    );
    assert_eq!(pool.virtual_count(), 2);
}

#[test]
fn max_virtual_voices_evicts_lowest_priority() {
    let mut pool = VoicePool::new(4);
    pool.max_virtual_voices = 3;

    pool.allocate(make_voice_at(Vec3::ZERO, 100)).unwrap();
    pool.allocate(make_voice_at(Vec3::ZERO, 50)).unwrap(); // lowest priority
    pool.allocate(make_voice_at(Vec3::ZERO, 200)).unwrap();

    assert_eq!(pool.virtual_count(), 3);

    // This allocation should evict the priority-50 voice
    let new_id = pool.allocate(make_voice_at(Vec3::ZERO, 150)).unwrap();
    assert_eq!(pool.virtual_count(), 3);

    // The new voice should be present
    assert!(pool.virtual_voices.iter().any(|v| v.id == new_id));

    // No voice with priority 50 should remain
    assert!(!pool.virtual_voices.iter().any(|v| v.priority == 50));
}

#[test]
fn default_max_virtual_voices_is_512() {
    let pool = VoicePool::default();
    assert_eq!(pool.max_virtual_voices, 512);
}
