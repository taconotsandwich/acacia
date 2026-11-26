use super::*;

#[test]
fn wake_refuses_before_allocation_and_retains_its_budget_until_last_owner() {
    let memory = acacia_audio_core::AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert!(matches!(
            RenderWake::new(&memory),
            Err(acacia_audio_core::AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    let bytes = acacia_audio_core::memory::arc_storage_bytes::<WakeState>() as u64;
    memory.set_limit(None, bytes).unwrap();
    let producer = RenderWake::new(&memory).unwrap();
    let consumer = producer.clone();
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(producer);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(consumer);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
