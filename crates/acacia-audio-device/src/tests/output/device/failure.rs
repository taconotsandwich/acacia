use super::*;
use std::sync::atomic::Ordering;

#[test]
fn device_failure_storage_is_admitted_before_allocation_and_outlives_the_stream_owner() {
    let memory = AudioMemory::default();
    memory.set_limit(None, 0).unwrap();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        assert!(matches!(
            DeviceFailure::new(&memory),
            Err(AudioError::MemoryBudget { .. })
        ));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    let bytes = acacia_audio_core::memory::arc_storage_bytes::<DeviceFailure>() as u64;
    memory.set_limit(None, bytes).unwrap();
    let stream = DeviceFailure::new(&memory).unwrap();
    let callback = stream.clone();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        callback.failed.store(true, Ordering::Release);
        assert!(stream.failed.load(Ordering::Acquire));
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    drop(stream);
    assert_eq!(memory.usage(None).reserved_bytes, bytes);
    drop(callback);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}
