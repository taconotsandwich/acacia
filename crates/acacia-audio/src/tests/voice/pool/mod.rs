use super::*;
use crate::BusId;
use crate::spatial::attenuation::AttenuationModel;
use glam::Vec3;

fn make_voice_at(position: Vec3, priority: u8) -> VirtualVoice {
    VirtualVoice {
        id: VoiceId(0), // will be overwritten by allocate
        position,
        velocity: Vec3::ZERO,
        volume: 1.0,
        playback_rate: 1.0,
        pan: 0.0,
        priority,
        protected: false,
        min_distance: 1.0,
        max_distance: 100.0,
        attenuation_model: AttenuationModel::InverseSquared,
        state: VoiceState::Playing,
        bus: BusId(1),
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
fn update_physical_fills_slots() {
    let mut pool = VoicePool::new(4);
    for i in 0..4 {
        pool.allocate(make_voice_at(Vec3::new(i as f32, 0.0, 0.0), 128))
            .unwrap();
    }
    let listener = ListenerState::default();
    pool.update_physical(&listener);
    assert_eq!(pool.physical_count(), 4);
}

#[test]
fn voice_stealing_when_full() {
    let mut pool = VoicePool::new(2);
    // Add 4 voices at increasing distances (closer = higher score)
    pool.allocate(make_voice_at(Vec3::new(1.0, 0.0, 0.0), 128))
        .unwrap(); // closest
    pool.allocate(make_voice_at(Vec3::new(5.0, 0.0, 0.0), 128))
        .unwrap();
    pool.allocate(make_voice_at(Vec3::new(20.0, 0.0, 0.0), 128))
        .unwrap();
    pool.allocate(make_voice_at(Vec3::new(50.0, 0.0, 0.0), 128))
        .unwrap(); // furthest

    let listener = ListenerState::default();
    pool.update_physical(&listener);

    assert_eq!(pool.physical_count(), 2);
    // The two furthest voices should be virtualized
    let virtualized: Vec<_> = pool
        .virtual_voices
        .iter()
        .filter(|v| v.state == VoiceState::Virtualized)
        .collect();
    assert_eq!(virtualized.len(), 2);
}

#[test]
fn high_priority_beats_distance() {
    let mut pool = VoicePool::new(1);
    // Far but high priority
    pool.allocate(make_voice_at(Vec3::new(50.0, 0.0, 0.0), 255))
        .unwrap();
    // Close but low priority
    pool.allocate(make_voice_at(Vec3::new(1.0, 0.0, 0.0), 0))
        .unwrap();

    let listener = ListenerState::default();
    pool.update_physical(&listener);

    assert_eq!(pool.physical_count(), 1);
    // The physical slot should have the high-priority voice
    let physical_id = pool.physical_slots[0];
    let physical_voice = pool
        .virtual_voices
        .iter()
        .find(|v| v.id == physical_id)
        .unwrap();
    assert_eq!(physical_voice.priority, 255);
}

#[test]
fn nan_score_does_not_panic() {
    let mut pool = VoicePool::new(2);
    // Normal voice
    pool.allocate(make_voice_at(Vec3::new(1.0, 0.0, 0.0), 128))
        .unwrap();
    // Voice with NaN position -- will produce NaN score
    pool.allocate(make_voice_at(Vec3::new(f32::NAN, 0.0, 0.0), 128))
        .unwrap();
    // Another normal voice
    pool.allocate(make_voice_at(Vec3::new(2.0, 0.0, 0.0), 128))
        .unwrap();

    let listener = ListenerState::default();
    pool.update_physical(&listener);

    // Should not panic and NaN-scored voice should sort last (not physical)
    assert_eq!(pool.physical_count(), 2);
    // The two physical voices should be the non-NaN ones
    for &slot_id in pool.active_physical() {
        let voice = pool
            .virtual_voices
            .iter()
            .find(|v| v.id == slot_id)
            .unwrap();
        assert!(
            !voice.position.x.is_nan(),
            "NaN-scored voice should not be physical"
        );
    }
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
    pool.allocate(make_voice_at(Vec3::new(100.0, 0.0, 0.0), 200))
        .unwrap();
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
    assert!(result.is_none(), "lower priority voice should be rejected");
    assert_eq!(pool.virtual_count(), 2);

    // Equal priority should also be rejected
    let result = pool.allocate(make_voice_at(Vec3::ZERO, 100));
    assert!(result.is_none(), "equal priority voice should be rejected");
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
    let pool = VoicePool::new(32);
    assert_eq!(pool.max_virtual_voices, 512);
}

#[test]
fn virtualized_voice_promoted_on_update() {
    let mut pool = VoicePool::new(1);
    let id1 = pool
        .allocate(make_voice_at(Vec3::new(50.0, 0.0, 0.0), 128))
        .unwrap();
    let id2 = pool
        .allocate(make_voice_at(Vec3::new(1.0, 0.0, 0.0), 128))
        .unwrap();

    let listener = ListenerState::default();
    pool.update_physical(&listener);

    // id2 should be physical (closer), id1 virtualized
    assert!(pool.physical_slots.contains(&id2));
    let v1 = pool.virtual_voices.iter().find(|v| v.id == id1).unwrap();
    assert_eq!(v1.state, VoiceState::Virtualized);

    // Now free id2 and update -- id1 should be promoted
    pool.free(id2);
    pool.update_physical(&listener);
    assert_eq!(pool.physical_count(), 1);
    assert!(pool.physical_slots.contains(&id1));
    let v1 = pool.virtual_voices.iter().find(|v| v.id == id1).unwrap();
    assert_eq!(v1.state, VoiceState::Playing);
}
