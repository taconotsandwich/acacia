use super::*;

#[test]
fn output_frame_counters_refuse_before_allocation_and_follow_last_endpoint() {
    let memory = AudioMemory::default();
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), 0)
        .unwrap();
    let bytes = arc_storage_bytes::<FrameCounters>() as u64;
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert!(matches!(FrameCounters::new(256, 128, &memory),
            Err(AudioError::MemoryBudget { requested, available: 0, .. }) if requested == bytes));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), bytes)
        .unwrap();
    let producer = FrameCounters::new(256, 128, &memory).unwrap();
    assert_eq!(
        producer
            .requested_frames
            .load(std::sync::atomic::Ordering::Relaxed),
        128
    );
    assert_eq!(
        producer
            .device_frames
            .load(std::sync::atomic::Ordering::Relaxed),
        256
    );
    let consumer = producer.clone();
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(producer);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(consumer);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
