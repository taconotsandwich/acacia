use super::*;
use acacia_audio_core::AudioMemoryCategory;

#[test]
fn rejected_growth_preserves_ids_and_rollback_releases_candidate_capacity() {
    let memory = AudioMemory::default();
    let mut pool = VoicePool::with_memory(8, memory.clone());
    memory.set_limit(Some(AudioMemoryCategory::Dsp), 0).unwrap();
    assert!(matches!(
        pool.allocate(make_voice_at(Vec3::ZERO, 128)),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert!(pool.virtual_voices.is_empty());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    memory.set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX).unwrap();
    let first = pool.allocate(make_voice_at(Vec3::ZERO, 128)).unwrap();
    assert_eq!(first, AudioVoiceId::from_raw(1));
    pool.allocate(make_voice_at(Vec3::ZERO, 128)).unwrap();
    let baseline = memory.usage(None).reserved_bytes;
    memory.set_limit(Some(AudioMemoryCategory::Dsp), baseline).unwrap();
    assert!(matches!(
        pool.allocate(make_voice_at(Vec3::ZERO, 128)),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(pool.virtual_count(), 2);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    memory.set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX).unwrap();
    let allocation = pool.allocate_reversible(make_voice_at(Vec3::ZERO, 128)).unwrap();
    assert_eq!(allocation.id, AudioVoiceId::from_raw(3));
    assert!(memory.usage(None).reserved_bytes > baseline);
    pool.rollback(allocation);
    assert_eq!(pool.virtual_count(), 2);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    for id in [AudioVoiceId::from_raw(1), AudioVoiceId::from_raw(2)] {
        pool.free(id);
    }
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    memory.set_limit(Some(AudioMemoryCategory::Dsp), baseline).unwrap();
    pool.allocate(make_voice_at(Vec3::ZERO, 128)).unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    drop(pool);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn stealing_and_rollback_reuse_storage_and_restore_original_order() {
    let memory = AudioMemory::default();
    let mut pool = VoicePool::with_memory(3, memory.clone());
    for priority in [100, 50, 200] {
        pool.allocate(make_voice_at(Vec3::ZERO, priority)).unwrap();
    }
    let baseline = memory.usage(None).reserved_bytes;
    memory.set_limit(Some(AudioMemoryCategory::Dsp), baseline).unwrap();
    let allocation = pool.allocate_reversible(make_voice_at(Vec3::ZERO, 150)).unwrap();
    assert_eq!(allocation.evicted_voice(), Some(AudioVoiceId::from_raw(2)));
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    pool.rollback(allocation);
    let ids: Vec<_> = pool.virtual_voices.iter().map(|voice| voice.id).collect();
    assert_eq!(
        ids,
        [
            AudioVoiceId::from_raw(1),
            AudioVoiceId::from_raw(2),
            AudioVoiceId::from_raw(3)
        ]
    );
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
}

#[test]
fn transition_checkpoint_admits_peak_ownership_before_swapping_sources() {
    let memory = AudioMemory::default();
    let mut pool = VoicePool::with_memory(4, memory.clone());
    let id = pool.allocate(make_voice_at(Vec3::ZERO, 128)).unwrap();
    let baseline = memory.usage(None).reserved_bytes;
    memory.set_limit(Some(AudioMemoryCategory::Dsp), baseline).unwrap();
    assert!(matches!(pool.checkpoint(), Err(AudioError::MemoryBudget { .. })));
    assert_eq!(pool.virtual_voices[0].id, id);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    memory.set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX).unwrap();
    let original = pool.checkpoint().unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, 2 * baseline);
    pool.free(id);
    pool.allocate(make_voice_at(Vec3::ZERO, 200)).unwrap();
    pool.virtual_voices = original;
    assert_eq!(pool.virtual_voices[0].id, id);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    drop(pool);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
