use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn delay_history_is_admitted_before_allocation_and_released_with_processor() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let operations = measure_memory_operations(|| {
        assert!(matches!(
            Delay::new(2, 1000, &memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory.set_limit(None, u64::MAX).unwrap();
    let delay = Delay::new(2, 1000, &memory).unwrap();
    assert_eq!(
        memory.usage(None).reserved_bytes,
        2 * 2001 * size_of::<f32>() as u64
    );
    drop(delay);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn delay_snapshot_restore_needs_no_headroom_and_rejects_truncation_before_mutation() {
    let memory = AudioMemory::default();
    let mut original = Delay::new(1, 1000, &memory).unwrap();
    original.set_param(Delay::TIME_MS, 10.0.into());
    original.process(&mut [0.5; 19], 19, 1, 1000, None);
    let mut encoded = Vec::new();
    original.write_snapshot(&mut encoded).unwrap();
    let mut restored = Delay::new(1, 1000, &memory).unwrap();
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    let operations = measure_memory_operations(|| restored.restore_snapshot(&encoded).unwrap());
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    let mut restored_bytes = Vec::new();
    restored.write_snapshot(&mut restored_bytes).unwrap();
    assert_eq!(restored_bytes, encoded);
    let truncated = &encoded[..encoded.len() - 1];
    let operations =
        measure_memory_operations(|| assert!(restored.restore_snapshot(truncated).is_err()));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    restored_bytes.clear();
    restored.write_snapshot(&mut restored_bytes).unwrap();
    assert_eq!(restored_bytes, encoded);
    assert_eq!(memory.usage(None).reserved_bytes, retained);
}
