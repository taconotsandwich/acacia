use super::*;

#[test]
fn render_worker_control_refuses_before_allocation_and_retains_its_charge() {
    let memory = AudioMemory::default();
    let category = Some(AudioMemoryCategory::Streams);
    memory.set_limit(category, 0).unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert!(matches!(
            WorkerControl::new(&memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(memory.usage(None).reserved_bytes, 0);
    let bytes = acacia_audio_core::memory::arc_storage_bytes::<WorkerControl>() as u64;
    memory.set_limit(category, bytes).unwrap();
    let owner = WorkerControl::new(&memory).unwrap();
    let running = owner.clone();
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(owner);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(running);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
