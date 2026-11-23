use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn voice_tables_refuse_before_allocating_and_retain_their_original_budget_owner() {
    let memory = AudioMemory::default();
    memory.set_limit(Some(AudioMemoryCategory::Dsp), 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            VoiceTable::new(9, &memory),
            Err(AudioError::MemoryBudget { available: 0, .. })
        ));
        assert!(matches!(
            ScheduledTable::new(9, &memory),
            Err(AudioError::MemoryBudget { available: 0, .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory
        .set_limit(Some(AudioMemoryCategory::Dsp), u64::MAX)
        .unwrap();
    let active = VoiceTable::new(9, &memory).unwrap();
    let scheduled = ScheduledTable::new(9, &memory).unwrap();
    let expected = 9 * (size_of::<Option<ActiveVoice>>() + size_of::<Option<ScheduledVoice>>());
    assert_eq!(memory.usage(None).reserved_bytes, expected as u64);
    let observer = memory.clone();
    drop(memory);
    observer.set_limit(None, expected as u64).unwrap();
    assert!(matches!(
        active.reserve_restore(),
        Err(AudioError::MemoryBudget { available: 0, .. })
    ));
    assert!(matches!(
        scheduled.reserve_restore(),
        Err(AudioError::MemoryBudget { available: 0, .. })
    ));
    drop(active);
    assert_eq!(
        observer.usage(None).reserved_bytes,
        (9 * size_of::<Option<ScheduledVoice>>()) as u64
    );
    drop(scheduled);
    assert_eq!(observer.usage(None).reserved_bytes, 0);
}

#[test]
fn table_checkpoint_overlap_is_reserved_before_allocating_and_released_after_replacement() {
    let memory = AudioMemory::default();
    let mut active = VoiceTable::new(9, &memory).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    let original = active.slots.as_ptr();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            active.reserve_restore(),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(active.slots.as_ptr(), original);
    assert_eq!(active.capacity(), 9);
    memory.set_limit(None, 2 * retained).unwrap();
    let storage = active.reserve_restore().unwrap();
    assert_eq!(memory.usage(None).reserved_bytes, 2 * retained);
    let mut slots = Vec::with_capacity(9);
    slots.resize_with(9, || None);
    active.restore_slots(slots, storage);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    assert_eq!(memory.usage(None).peak_bytes, 2 * retained);
    assert_ne!(active.slots.as_ptr(), original);
    assert!(active.is_empty());
    drop(active);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn scheduled_checkpoint_overlap_and_partial_admission_release_both_reservations() {
    let memory = AudioMemory::default();
    let active = VoiceTable::new(1, &memory).unwrap();
    let mut scheduled = ScheduledTable::new(9, &memory).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    let active_bytes = size_of::<Option<ActiveVoice>>() as u64;
    memory.set_limit(None, retained + active_bytes).unwrap();
    let candidate = active.reserve_restore().unwrap();
    assert!(matches!(
        scheduled.reserve_restore(),
        Err(AudioError::MemoryBudget { .. })
    ));
    drop(candidate);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    memory.set_limit(None, u64::MAX).unwrap();
    let storage = scheduled.reserve_restore().unwrap();
    let mut slots = Vec::with_capacity(9);
    slots.resize_with(9, || None);
    scheduled.restore_slots(slots, storage);
    assert_eq!(scheduled.capacity(), 9);
    assert!(scheduled.is_empty());
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop((active, scheduled));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
